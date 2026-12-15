use std::path::Path;

use dw_core::models::{AudioFormat, ProjectConfigPatch, ScriptLineInput, TtsMode};
use dw_core::DraftWhisperEngine;
use serde_json::{json, Value};

use crate::protocol::{tool_error_result, tool_text_result};

pub fn is_known_tool(name: &str) -> bool {
    matches!(
        name,
        "list_projects"
            | "get_project"
            | "create_project"
            | "delete_project"
            | "list_api_configs"
            | "list_voice_resources"
            | "configure_project"
            | "import_script"
            | "add_sentence"
            | "update_sentence"
            | "delete_sentence"
            | "reorder_sentences"
            | "generate_audio"
            | "retry_failed"
            | "export_project_audio"
            | "get_audio_versions"
            | "switch_audio_version"
    )
}

pub fn list_tools() -> Value {
    json!({
        "tools": [
            {
                "name": "list_projects",
                "description": "List all DraftWhisper projects (including the default unnamed workspace) with sentence counts, completion status, and active voice mode.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            },
            {
                "name": "get_project",
                "description": "Get the full configuration, voice settings, sentences, and generated audio file paths of a project. Omit `project` for the default workspace.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"], "description": "Named project name. Omit or null for default workspace." }
                    }
                }
            },
            {
                "name": "create_project",
                "description": "Create a new named DraftWhisper project and optionally configure its initial API config, TTS mode, or voice.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "New project name." },
                        "apiConfigId": { "type": ["string", "null"] },
                        "mode": { "type": "string", "enum": ["basic", "voice-design", "voice-clone"] },
                        "outputFormat": { "type": "string", "enum": ["wav", "mp3"] },
                        "voice": { "type": "string" },
                        "voiceDesignPresetId": { "type": ["string", "null"] },
                        "voiceDesignPrompt": { "type": "string" },
                        "voiceCloneSampleId": { "type": ["string", "null"] },
                        "voiceClonePath": { "type": ["string", "null"] },
                        "performancePrompt": { "type": "string" }
                    },
                    "required": ["name"]
                }
            },
            {
                "name": "delete_project",
                "description": "Delete a named project and clean up its cached audio files.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "name": { "type": "string", "description": "Project name to delete." }
                    },
                    "required": ["name"]
                }
            },
            {
                "name": "list_api_configs",
                "description": "List all configured TTS API providers, enabled capabilities, model IDs, and available voices. Never returns raw API keys.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            },
            {
                "name": "list_voice_resources",
                "description": "List reusable voice-design presets and voice-clone audio samples stored in DraftWhisper.",
                "inputSchema": {
                    "type": "object",
                    "properties": {},
                    "additionalProperties": false
                }
            },
            {
                "name": "configure_project",
                "description": "Update a project's TTS provider/API configuration, mode (basic / voice-design / voice-clone), output format, voice ID, voice design preset/prompt, voice clone sample, or project-level performance prompt.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"], "description": "Project name (omit or null for default workspace)." },
                        "apiConfigId": { "type": ["string", "null"] },
                        "mode": { "type": "string", "enum": ["basic", "voice-design", "voice-clone"] },
                        "outputFormat": { "type": "string", "enum": ["wav", "mp3"] },
                        "voice": { "type": "string", "description": "Voice ID for basic mode." },
                        "voiceDesignPresetId": { "type": ["string", "null"] },
                        "voiceDesignPrompt": { "type": "string" },
                        "voiceCloneSampleId": { "type": ["string", "null"] },
                        "voiceClonePath": { "type": ["string", "null"] },
                        "performancePrompt": { "type": "string", "description": "Optional free-text performance/delivery instruction for basic or voice-clone mode." }
                    }
                }
            },
            {
                "name": "import_script",
                "description": "Import a multi-line voiceover script (via `script`) or structured line items with per-sentence `styleInstruction` (via `items`). By default diffs against existing lines to keep unchanged audio; set `replaceAll: true` to overwrite.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"], "description": "Project name (omit or null for default workspace)." },
                        "script": { "type": "string", "description": "Line-separated voiceover script." },
                        "items": {
                            "type": "array",
                            "description": "Structured lines with optional per-sentence styleInstruction.",
                            "items": {
                                "type": "object",
                                "properties": {
                                    "text": { "type": "string" },
                                    "styleInstruction": { "type": "string" }
                                },
                                "required": ["text"]
                            }
                        },
                        "replaceAll": { "type": "boolean", "description": "If true, replace all existing sentences instead of diffing." }
                    }
                }
            },
            {
                "name": "add_sentence",
                "description": "Add a single sentence (optionally with a per-sentence director/style instruction) at a specific index or at the end of a project.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] },
                        "text": { "type": "string" },
                        "styleInstruction": { "type": "string", "description": "Optional per-sentence director instruction (supported by MiMo basic voices)." },
                        "index": { "type": "integer", "minimum": 0 }
                    },
                    "required": ["text"]
                }
            },
            {
                "name": "update_sentence",
                "description": "Edit a sentence's text and/or per-sentence director instruction (`styleInstruction`). Marks the sentence pending for regeneration.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] },
                        "sentenceId": { "type": "string" },
                        "text": { "type": "string" },
                        "styleInstruction": { "type": "string" }
                    },
                    "required": ["sentenceId"]
                }
            },
            {
                "name": "delete_sentence",
                "description": "Delete a sentence from a project and clean up its unreferenced audio files.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] },
                        "sentenceId": { "type": "string" }
                    },
                    "required": ["sentenceId"]
                }
            },
            {
                "name": "reorder_sentences",
                "description": "Reorder sentences in a project by providing the full list of sentence IDs in the desired order.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] },
                        "orderedIds": {
                            "type": "array",
                            "items": { "type": "string" }
                        }
                    },
                    "required": ["orderedIds"]
                }
            },
            {
                "name": "generate_audio",
                "description": "Synthesize audio for specified `sentenceIds`, or for all pending/failed sentences (or all sentences when `regenerateAll: true`). Returns each sentence's status, duration, and local audio path, and can also export directly into `outputDir`.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] },
                        "sentenceIds": {
                            "type": "array",
                            "items": { "type": "string" },
                            "description": "Specific sentence IDs to generate. Omit to generate project sentences."
                        },
                        "regenerateAll": {
                            "type": "boolean",
                            "description": "When `sentenceIds` is omitted, set true to regenerate all sentences instead of only pending/failed ones."
                        },
                        "outputDir": {
                            "type": "string",
                            "description": "Optional workspace directory to export completed audio files and manifest.json after generation."
                        }
                    }
                }
            },
            {
                "name": "retry_failed",
                "description": "Retry audio generation for all failed sentences in a project.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] }
                    }
                }
            },
            {
                "name": "export_project_audio",
                "description": "Copy completed audio files in script order and write manifest.json (with duration) into a target workspace directory.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] },
                        "outputDir": { "type": "string", "description": "Target directory inside the current workspace." }
                    },
                    "required": ["outputDir"]
                }
            },
            {
                "name": "get_audio_versions",
                "description": "Inspect the active audio path and up to 5 recent audio versions for a sentence.",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] },
                        "sentenceId": { "type": "string" }
                    },
                    "required": ["sentenceId"]
                }
            },
            {
                "name": "switch_audio_version",
                "description": "Switch a sentence's active audio to a specific version index from its history (0-based).",
                "inputSchema": {
                    "type": "object",
                    "properties": {
                        "project": { "type": ["string", "null"] },
                        "sentenceId": { "type": "string" },
                        "historyIndex": { "type": "integer", "minimum": 0 }
                    },
                    "required": ["sentenceId", "historyIndex"]
                }
            }
        ]
    })
}

fn opt_str<'a>(args: &'a Value, key: &str) -> Option<&'a str> {
    args.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
}

fn parse_mode(value: &Value) -> Result<TtsMode, String> {
    serde_json::from_value(value.clone()).map_err(|e| format!("Invalid mode: {e}"))
}

fn parse_format(value: &Value) -> Result<AudioFormat, String> {
    serde_json::from_value(value.clone()).map_err(|e| format!("Invalid outputFormat: {e}"))
}

fn parse_nullable_string(args: &Value, key: &str) -> Option<Option<String>> {
    let val = args.get(key)?;
    if val.is_null() {
        Some(None)
    } else {
        val.as_str().map(|s| Some(s.to_string()))
    }
}

fn parse_config_patch(args: &Value) -> Result<ProjectConfigPatch, String> {
    let mode = match args.get("mode") {
        Some(v) if !v.is_null() => Some(parse_mode(v)?),
        _ => None,
    };
    let output_format = match args.get("outputFormat") {
        Some(v) if !v.is_null() => Some(parse_format(v)?),
        _ => None,
    };

    Ok(ProjectConfigPatch {
        api_config_id: parse_nullable_string(args, "apiConfigId"),
        mode,
        output_format,
        voice: args
            .get("voice")
            .and_then(Value::as_str)
            .map(str::to_string),
        voice_design_preset_id: parse_nullable_string(args, "voiceDesignPresetId"),
        voice_design_prompt: args
            .get("voiceDesignPrompt")
            .and_then(Value::as_str)
            .map(str::to_string),
        voice_clone_sample_id: parse_nullable_string(args, "voiceCloneSampleId"),
        voice_clone_path: parse_nullable_string(args, "voiceClonePath"),
        performance_prompt: args
            .get("performancePrompt")
            .and_then(Value::as_str)
            .map(str::to_string),
    })
}

pub async fn call_tool(engine: &DraftWhisperEngine, name: &str, args: &Value) -> Value {
    match dispatch_tool(engine, name, args).await {
        Ok(val) => tool_text_result(&val),
        Err(err) => tool_error_result(err),
    }
}

async fn dispatch_tool(
    engine: &DraftWhisperEngine,
    name: &str,
    args: &Value,
) -> Result<Value, String> {
    let project = opt_str(args, "project");

    match name {
        "list_projects" => {
            let summaries = engine.list_project_summaries()?;
            Ok(json!({ "projects": summaries }))
        }
        "get_project" => {
            let proj = engine.get_project(project)?;
            Ok(json!({ "project": project, "data": proj }))
        }
        "create_project" => {
            let proj_name = opt_str(args, "name")
                .ok_or_else(|| "Missing required argument `name`".to_string())?;
            let patch = parse_config_patch(args)?;
            let projects = engine.create_project(proj_name, Some(patch)).await?;
            let data = engine.get_project(Some(proj_name))?;
            Ok(json!({
                "created": proj_name,
                "projects": projects,
                "data": data
            }))
        }
        "delete_project" => {
            let proj_name = opt_str(args, "name")
                .ok_or_else(|| "Missing required argument `name`".to_string())?;
            let projects = engine.delete_project(proj_name).await?;
            Ok(json!({
                "deleted": proj_name,
                "projects": projects
            }))
        }
        "list_api_configs" => {
            let configs = engine.list_api_configs_public()?;
            Ok(json!({ "apiConfigs": configs }))
        }
        "list_voice_resources" => {
            let designs = engine.list_voice_designs()?;
            let samples = engine.list_voice_samples()?;
            Ok(json!({
                "voiceDesigns": designs,
                "voiceSamples": samples
            }))
        }
        "configure_project" => {
            let patch = parse_config_patch(args)?;
            let updated = engine.configure_project(project, patch).await?;
            Ok(json!({ "project": project, "data": updated }))
        }
        "import_script" => {
            let replace_all = args
                .get("replaceAll")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let script = args.get("script").and_then(Value::as_str);
            let items = args.get("items");
            let updated = match (script, items) {
                (Some(_), Some(_)) => {
                    return Err("Provide either `script` or `items`, not both".into());
                }
                (Some(s), None) => engine.import_script(project, s, replace_all).await?,
                (None, Some(items_val)) => {
                    let parsed_items: Vec<ScriptLineInput> =
                        serde_json::from_value(items_val.clone())
                            .map_err(|e| format!("Invalid `items` array: {e}"))?;
                    engine
                        .import_script_items(project, &parsed_items, replace_all)
                        .await?
                }
                (None, None) => {
                    return Err("Missing required argument `script` or `items`".into());
                }
            };
            Ok(json!({
                "project": project,
                "sentenceCount": updated.sentences.len(),
                "sentences": updated.sentences
            }))
        }
        "add_sentence" => {
            let text = args
                .get("text")
                .and_then(Value::as_str)
                .ok_or_else(|| "Missing required argument `text`".to_string())?;
            let style = args.get("styleInstruction").and_then(Value::as_str);
            let index =
                match args.get("index") {
                    None | Some(Value::Null) => None,
                    Some(v) => Some(v.as_u64().ok_or_else(|| {
                        "Argument `index` must be a non-negative integer".to_string()
                    })? as usize),
                };
            let (updated, added) = engine.add_sentence(project, text, style, index).await?;
            Ok(json!({
                "project": project,
                "sentence": added,
                "sentenceCount": updated.sentences.len()
            }))
        }
        "update_sentence" => {
            let sentence_id = opt_str(args, "sentenceId")
                .ok_or_else(|| "Missing required argument `sentenceId`".to_string())?;
            let text = args.get("text").and_then(Value::as_str);
            let style = args.get("styleInstruction").and_then(Value::as_str);
            if text.is_none() && style.is_none() {
                return Err("Provide at least one of `text` or `styleInstruction`".into());
            }
            let (_, sentence) = engine
                .update_sentence(project, sentence_id, text, style)
                .await?;
            Ok(json!({ "project": project, "sentence": sentence }))
        }
        "delete_sentence" => {
            let sentence_id = opt_str(args, "sentenceId")
                .ok_or_else(|| "Missing required argument `sentenceId`".to_string())?;
            let updated = engine.delete_sentence(project, sentence_id).await?;
            Ok(json!({
                "project": project,
                "deletedSentenceId": sentence_id,
                "sentenceCount": updated.sentences.len()
            }))
        }
        "reorder_sentences" => {
            let ids: Vec<String> = args
                .get("orderedIds")
                .and_then(Value::as_array)
                .ok_or_else(|| "Missing required array `orderedIds`".to_string())?
                .iter()
                .map(|v| {
                    v.as_str()
                        .map(str::to_string)
                        .ok_or_else(|| "All items in `orderedIds` must be strings".to_string())
                })
                .collect::<Result<Vec<_>, _>>()?;
            let updated = engine.reorder_sentences(project, &ids).await?;
            Ok(json!({
                "project": project,
                "sentences": updated.sentences
            }))
        }
        "generate_audio" => {
            let sentence_ids = match args.get("sentenceIds") {
                None | Some(Value::Null) => None,
                Some(Value::Array(arr)) => Some(
                    arr.iter()
                        .map(|v| {
                            v.as_str().map(str::to_string).ok_or_else(|| {
                                "All items in `sentenceIds` must be strings".to_string()
                            })
                        })
                        .collect::<Result<Vec<_>, _>>()?,
                ),
                Some(_) => return Err("Argument `sentenceIds` must be an array of strings".into()),
            };
            let regenerate_all = args
                .get("regenerateAll")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            let output_dir = opt_str(args, "outputDir");
            let result = engine
                .generate_project_audio(project, sentence_ids, !regenerate_all)
                .await?;
            let mut val = serde_json::to_value(result)
                .map_err(|e| format!("Failed to serialize result: {e}"))?;
            if let Some(out_dir) = output_dir {
                let exported = engine.export_project_audio(project, Path::new(out_dir))?;
                if let Some(obj) = val.as_object_mut() {
                    obj.insert(
                        "export".to_string(),
                        serde_json::to_value(exported)
                            .map_err(|e| format!("Failed to serialize export: {e}"))?,
                    );
                }
            }
            Ok(val)
        }
        "retry_failed" => {
            let proj = engine.get_project(project)?;
            let failed_ids: Vec<String> = proj
                .sentences
                .into_iter()
                .filter(|s| s.status == dw_core::models::SentenceStatus::Failed)
                .map(|s| s.id)
                .collect();
            let result = engine
                .generate_project_audio(project, Some(failed_ids), false)
                .await?;
            Ok(serde_json::to_value(result)
                .map_err(|e| format!("Failed to serialize result: {e}"))?)
        }
        "export_project_audio" => {
            let output_dir = opt_str(args, "outputDir")
                .ok_or_else(|| "Missing required argument `outputDir`".to_string())?;
            let exported = engine.export_project_audio(project, Path::new(output_dir))?;
            Ok(serde_json::to_value(exported)
                .map_err(|e| format!("Failed to serialize export: {e}"))?)
        }
        "get_audio_versions" => {
            let sentence_id = opt_str(args, "sentenceId")
                .ok_or_else(|| "Missing required argument `sentenceId`".to_string())?;
            let (active, versions) = engine.get_audio_versions(project, sentence_id)?;
            Ok(json!({
                "project": project,
                "sentenceId": sentence_id,
                "activeAudioPath": active,
                "versions": versions
            }))
        }
        "switch_audio_version" => {
            let sentence_id = opt_str(args, "sentenceId")
                .ok_or_else(|| "Missing required argument `sentenceId`".to_string())?;
            let history_index = args
                .get("historyIndex")
                .and_then(Value::as_u64)
                .ok_or_else(|| "Missing required integer `historyIndex`".to_string())?
                as usize;
            let (_, sentence) = engine
                .switch_audio_version(project, sentence_id, history_index)
                .await?;
            Ok(json!({ "project": project, "sentence": sentence }))
        }
        unknown => Err(format!("Unknown tool: {unknown}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dw_core::StoragePaths;

    #[test]
    fn rejects_invalid_sentence_ids_and_negative_add_index() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "dw-mcp-tools-test-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let engine = DraftWhisperEngine::new(StoragePaths::with_dirs(
                dir.join("data"),
                Some(dir.join("audio")),
            ));

            let bad_idx = call_tool(
                &engine,
                "add_sentence",
                &json!({ "text": "Hello", "index": -1 }),
            )
            .await;
            assert_eq!(bad_idx["isError"], true);
            assert!(bad_idx["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("non-negative integer"));

            let bad_ids =
                call_tool(&engine, "generate_audio", &json!({ "sentenceIds": [123] })).await;
            assert_eq!(bad_ids["isError"], true);
            assert!(bad_ids["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("must be strings"));

            let imported = call_tool(
                &engine,
                "import_script",
                &json!({
                    "items": [
                        { "text": "Line 1", "styleInstruction": "Warm" },
                        { "text": "Line 2" }
                    ]
                }),
            )
            .await;
            assert_ne!(imported["isError"], true);
            assert!(imported["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("Warm"));

            let export_dir = dir.join("mcp-export");
            let exported = call_tool(
                &engine,
                "export_project_audio",
                &json!({ "outputDir": export_dir.to_str().unwrap() }),
            )
            .await;
            assert_ne!(exported["isError"], true);
            assert!(export_dir.join("manifest.json").is_file());

            let _ = std::fs::remove_dir_all(dir);
        });
    }
}
