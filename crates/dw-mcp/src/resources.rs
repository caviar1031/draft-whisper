use dw_core::DraftWhisperEngine;
use serde_json::{json, Value};

pub fn list_resources(engine: &DraftWhisperEngine) -> Result<Value, String> {
    let mut resources = vec![
        json!({
            "uri": "draftwhisper://settings/api-configs",
            "name": "API Configurations",
            "description": "Configured TTS providers, models, voices, and key availability (never includes raw API keys).",
            "mimeType": "application/json"
        }),
        json!({
            "uri": "draftwhisper://voices",
            "name": "Voice Resource Library",
            "description": "Reusable voice-design presets and voice-clone reference audio samples.",
            "mimeType": "application/json"
        }),
        json!({
            "uri": "draftwhisper://projects",
            "name": "Projects Summary",
            "description": "Summary of the default workspace and all named DraftWhisper projects.",
            "mimeType": "application/json"
        }),
        json!({
            "uri": "draftwhisper://projects/_default",
            "name": "Default Project",
            "description": "Full state of the unnamed default project including sentences and audio paths.",
            "mimeType": "application/json"
        }),
    ];

    for name in engine.list_project_names()? {
        resources.push(json!({
            "uri": format!("draftwhisper://projects/{name}"),
            "name": format!("Project: {name}"),
            "description": format!("Full configuration, sentences, and generated audio paths for project \"{name}\"."),
            "mimeType": "application/json"
        }));
    }

    Ok(json!({ "resources": resources }))
}

pub fn list_resource_templates() -> Value {
    json!({
        "resourceTemplates": [
            {
                "uriTemplate": "draftwhisper://projects/{name}",
                "name": "DraftWhisper Project",
                "description": "Read a specific DraftWhisper project by name (use `_default` for the default workspace).",
                "mimeType": "application/json"
            }
        ]
    })
}

pub fn read_resource(engine: &DraftWhisperEngine, uri: &str) -> Result<Value, String> {
    let text = match uri {
        "draftwhisper://settings/api-configs" => {
            let configs = engine.list_api_configs_public()?;
            serde_json::to_string_pretty(&configs)
                .map_err(|e| format!("Failed to serialize API configs: {e}"))?
        }
        "draftwhisper://voices" => {
            let designs = engine.list_voice_designs()?;
            let samples = engine.list_voice_samples()?;
            serde_json::to_string_pretty(&json!({
                "voiceDesigns": designs,
                "voiceSamples": samples
            }))
            .map_err(|e| format!("Failed to serialize voice resources: {e}"))?
        }
        "draftwhisper://projects" => {
            let summaries = engine.list_project_summaries()?;
            serde_json::to_string_pretty(&summaries)
                .map_err(|e| format!("Failed to serialize project summaries: {e}"))?
        }
        other => {
            let Some(project_slug) = other.strip_prefix("draftwhisper://projects/") else {
                return Err(format!("Unknown resource URI: {uri}"));
            };
            let project_name = if project_slug == "_default" || project_slug.is_empty() {
                None
            } else {
                Some(project_slug)
            };
            let project = engine.get_project(project_name)?;
            serde_json::to_string_pretty(&project)
                .map_err(|e| format!("Failed to serialize project: {e}"))?
        }
    };

    Ok(json!({
        "contents": [
            {
                "uri": uri,
                "mimeType": "application/json",
                "text": text
            }
        ]
    }))
}
