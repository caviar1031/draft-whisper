use std::io::Read;
use std::path::{Path, PathBuf};

use dw_core::catalog::{get_available_audio_formats, resolve_capability};
use dw_core::credentials;
use dw_core::engine::BatchEvent;
use dw_core::models::{
    AudioFormat, GenerationBatchResult, GenerationPlan, Project, ProjectConfigPatch,
    ProjectExportResult, ScriptLineInput, Sentence, SentenceStatus, TtsMode,
};
use dw_core::{is_desktop_app_running, DraftWhisperEngine};
use serde_json::{json, Value};

use crate::args::{parse_args, OutputFormat, ParsedArgs};
use crate::output::{print_error, print_json, print_line};

const CLI_VERSION: &str = env!("CARGO_PKG_VERSION");
const BUNDLED_SKILL_MD: &str = include_str!("../../../skills/draft-whisper/SKILL.md");

const MAIN_HELP: &str = "\
DraftWhisper CLI — Sentence-level AI voiceover workbench

USAGE:
  draft-whisper <command> [subcommand] [options]

COMMANDS:
  status                 Show app status or saved take counts with --project <name>
  doctor                 Diagnose storage writability, API keys, and readiness
  configs list           List configured TTS providers, models, and voices (no keys)
  voices list            List voice-design presets and voice-clone samples
  projects list          List projects and active project
  projects get           Read a project's full state and audio paths
  projects create        Create a named project
  projects configure     Update a project's API config, mode, format, or voice
  projects delete        Delete a named project and its cached audio
  script import          Import plain lines or JSON items (with styleInstruction)
  sentence add           Add a sentence (with optional --style and --index)
  sentence update        Edit a sentence's --text and/or --style
  sentence delete        Delete a sentence and clean up unreferenced audio
  sentence reorder       Reorder sentences by --ids
  generate               Synthesize audio (supports --dry-run and --out-dir)
  retry                  Retry all failed sentences (supports --out-dir)
  export                 Export completed audio + manifest.json into a directory
  versions list          List active audio and up to 5 recent versions
  versions switch        Switch active audio version by --index (0-based)
  skill print            Print the bundled Agent Skill (SKILL.md)
  skill install          Install the bundled Agent Skill into agent skills dir
  mcp                    Run stdio MCP server (for MCP-only clients)

GLOBAL FLAGS:
  --json                 Output structured JSON (default when stdout is piped)
  --jsonl                Stream generate/retry events (one JSON object per line)
  --plain                Output concise human-readable text
  -h, --help             Print help
  -V, --version          Print version
";

pub struct CommandOutput {
    pub json: Value,
    pub text: String,
    pub exit_code: i32,
}

pub async fn run(engine: &DraftWhisperEngine, raw_args: &[String], format: OutputFormat) -> i32 {
    match execute(engine, raw_args).await {
        Ok(Some(out)) => {
            match format {
                OutputFormat::JsonLines => print_line(&out.json),
                OutputFormat::Json => print_json(&out.json),
                OutputFormat::Text => println!("{}", out.text),
            }
            out.exit_code
        }
        Ok(None) => 0,
        Err(err) => {
            print_error(format, &err);
            1
        }
    }
}

pub async fn execute(
    engine: &DraftWhisperEngine,
    raw_args: &[String],
) -> Result<Option<CommandOutput>, String> {
    let parsed = parse_args(raw_args)?;
    if parsed.has_flag("jsonl")?
        && raw_args
            .iter()
            .take_while(|a| *a != "--")
            .any(|a| matches!(a.as_str(), "--json" | "--plain"))
    {
        return Err("Invalid combination of --jsonl with --json or --plain".into());
    }

    if parsed.version && parsed.positionals.is_empty() {
        return Ok(Some(CommandOutput {
            json: json!({ "name": "draft-whisper", "version": CLI_VERSION }),
            text: format!("draft-whisper {CLI_VERSION}"),
            exit_code: 0,
        }));
    }

    if parsed.help || parsed.positionals.is_empty() {
        let help = help_for_topic(parsed.positionals.first().map(String::as_str));
        return Ok(Some(CommandOutput {
            json: json!({ "name": "draft-whisper", "version": CLI_VERSION, "help": help }),
            text: help.to_string(),
            exit_code: 0,
        }));
    }

    let cmd = parsed.positionals[0].as_str();
    let sub = parsed.positionals.get(1).map(String::as_str);

    match (cmd, sub) {
        ("status", None) => {
            ensure_exact_positionals(&parsed, 1)?;
            parsed.ensure_only_flags(&["project"], &[])?;
            if parsed.flag_str("project")?.is_some() {
                let name = parse_project_opt(&parsed)?;
                let project = engine.store().load_project_raw(name)?;
                let count = |status| {
                    project
                        .sentences
                        .iter()
                        .filter(|s| s.status == status)
                        .count()
                };
                let counts = json!({
                    "pending": count(SentenceStatus::Pending),
                    "queued": count(SentenceStatus::Queued),
                    "generating": count(SentenceStatus::Generating),
                    "completed": count(SentenceStatus::Completed),
                    "failed": count(SentenceStatus::Failed),
                });
                return Ok(Some(CommandOutput {
                    text: format!("{} takes: {counts}", project.sentences.len()),
                    json: json!({"project": name, "total": project.sentences.len(), "counts": counts, "updatedAt":project.updated_at}),
                    exit_code: 0,
                }));
            }
            handle_status(engine).await
        }
        ("doctor", None) => {
            ensure_exact_positionals(&parsed, 1)?;
            parsed.ensure_only_flags(&[], &[])?;
            handle_doctor(engine).await
        }
        ("configs", Some("list")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&[], &[])?;
            handle_configs_list(engine)
        }
        ("voices", Some("list")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&[], &[])?;
            handle_voices_list(engine)
        }
        ("projects", Some("list")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&[], &[])?;
            handle_projects_list(engine)
        }
        ("projects", Some("get")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&["project"], &[])?;
            let project = parse_project_opt(&parsed)?;
            let data = engine.get_project(project)?;
            Ok(Some(CommandOutput {
                text: format_project_summary(project, &data),
                json: json!({ "project": project, "data": data }),
                exit_code: 0,
            }))
        }
        ("projects", Some("create")) => {
            let name = parsed
                .positionals
                .get(2)
                .map(String::as_str)
                .ok_or_else(|| {
                    "Usage: draft-whisper projects create <name> [options]".to_string()
                })?;
            ensure_exact_positionals(&parsed, 3)?;
            parsed.ensure_only_flags(CONFIG_FLAGS, &[])?;
            let patch = parse_config_patch(&parsed)?;
            let projects = engine.create_project(name, Some(patch)).await?;
            let data = engine.get_project(Some(name))?;
            Ok(Some(CommandOutput {
                text: format!("Created project \"{name}\" (mode: {:?})", data.mode),
                json: json!({ "created": name, "projects": projects, "data": data }),
                exit_code: 0,
            }))
        }
        ("projects", Some("configure")) => {
            ensure_exact_positionals(&parsed, 2)?;
            let mut allowed = vec!["project"];
            allowed.extend_from_slice(CONFIG_FLAGS);
            parsed.ensure_only_flags(&allowed, &[])?;
            let project = parse_project_opt(&parsed)?;
            let patch = parse_config_patch(&parsed)?;
            let updated = engine.configure_project(project, patch).await?;
            Ok(Some(CommandOutput {
                text: format!(
                    "Configured {} (mode: {:?}, format: {:?})",
                    project.unwrap_or("default workspace"),
                    updated.mode,
                    updated.output_format
                ),
                json: json!({ "project": project, "data": updated }),
                exit_code: 0,
            }))
        }
        ("projects", Some("delete")) => {
            let name = parsed
                .positionals
                .get(2)
                .map(String::as_str)
                .ok_or_else(|| "Usage: draft-whisper projects delete <name>".to_string())?;
            ensure_exact_positionals(&parsed, 3)?;
            parsed.ensure_only_flags(&[], &[])?;
            let projects = engine.delete_project(name).await?;
            Ok(Some(CommandOutput {
                text: format!("Deleted project \"{name}\""),
                json: json!({ "deleted": name, "projects": projects }),
                exit_code: 0,
            }))
        }
        ("script", Some("import")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(
                &["project", "text", "file", "json-file"],
                &["stdin", "json-stdin", "replace"],
            )?;
            let project = parse_project_opt(&parsed)?;
            let replace = parsed.has_flag("replace")?;
            let updated = match read_script_import_source(&parsed)? {
                ScriptImportSource::PlainText(script) => {
                    engine.import_script(project, &script, replace).await?
                }
                ScriptImportSource::Structured(items) => {
                    engine.import_script_items(project, &items, replace).await?
                }
            };
            Ok(Some(CommandOutput {
                text: format!(
                    "Imported {} sentences into {}",
                    updated.sentences.len(),
                    project.unwrap_or("default workspace")
                ),
                json: json!({
                    "project": project,
                    "sentenceCount": updated.sentences.len(),
                    "sentences": updated.sentences,
                }),
                exit_code: 0,
            }))
        }
        ("sentence", Some("add")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&["project", "text", "style", "index"], &[])?;
            let project = parse_project_opt(&parsed)?;
            let text = parsed
                .flag_str("text")?
                .ok_or_else(|| "Missing required option --text <str>".to_string())?;
            let style = parsed.flag_str("style")?;
            let index = match parsed.flag_str("index")? {
                Some(raw) => Some(
                    raw.parse::<usize>()
                        .map_err(|_| format!("Invalid integer for --index: `{raw}`"))?,
                ),
                None => None,
            };
            let (updated, added) = engine.add_sentence(project, text, style, index).await?;
            Ok(Some(CommandOutput {
                text: format!("Added sentence {} ({})", added.id, added.text),
                json: json!({
                    "project": project,
                    "sentence": added,
                    "sentenceCount": updated.sentences.len(),
                }),
                exit_code: 0,
            }))
        }
        ("sentence", Some("update")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&["project", "id", "text", "style"], &[])?;
            let project = parse_project_opt(&parsed)?;
            let id = parsed
                .flag_str("id")?
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Missing required option --id <sentenceId>".to_string())?;
            let text = parsed.flag_str("text")?;
            let style = parsed.flag_str("style")?;
            if text.is_none() && style.is_none() {
                return Err("Provide at least one of --text or --style".into());
            }
            let (_, sentence) = engine.update_sentence(project, id, text, style).await?;
            Ok(Some(CommandOutput {
                text: format!("Updated sentence {}", sentence.id),
                json: json!({ "project": project, "sentence": sentence }),
                exit_code: 0,
            }))
        }
        ("sentence", Some("delete")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&["project", "id"], &[])?;
            let project = parse_project_opt(&parsed)?;
            let id = parsed
                .flag_str("id")?
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Missing required option --id <sentenceId>".to_string())?;
            let updated = engine.delete_sentence(project, id).await?;
            Ok(Some(CommandOutput {
                text: format!(
                    "Deleted sentence {id} ({} remaining)",
                    updated.sentences.len()
                ),
                json: json!({
                    "project": project,
                    "deletedSentenceId": id,
                    "sentenceCount": updated.sentences.len(),
                }),
                exit_code: 0,
            }))
        }
        ("sentence", Some("reorder")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&["project", "ids", "id"], &[])?;
            let project = parse_project_opt(&parsed)?;
            let mut ids = parsed.flag_values("ids")?;
            ids.extend(parsed.flag_values("id")?);
            if ids.is_empty() {
                return Err("Missing required option --ids <id1,id2,...>".into());
            }
            let updated = engine.reorder_sentences(project, &ids).await?;
            Ok(Some(CommandOutput {
                text: format!("Reordered {} sentences", updated.sentences.len()),
                json: json!({ "project": project, "sentences": updated.sentences }),
                exit_code: 0,
            }))
        }
        ("generate", None) => {
            ensure_exact_positionals(&parsed, 1)?;
            parsed.ensure_only_flags(
                &["project", "ids", "id", "out-dir"],
                &["all", "dry-run", "jsonl", "no-retry"],
            )?;
            let project = parse_project_opt(&parsed)?;
            let all = parsed.has_flag("all")?;
            let dry_run = parsed.has_flag("dry-run")?;
            let out_dir = parsed.flag_str("out-dir")?;
            let mut ids = parsed.flag_values("ids")?;
            ids.extend(parsed.flag_values("id")?);
            let sentence_ids = if ids.is_empty() { None } else { Some(ids) };
            if dry_run && parsed.has_flag("jsonl")? {
                return Err("Invalid combination of --dry-run and --jsonl".into());
            }
            if dry_run {
                let plan = engine.plan_project_generation(project, sentence_ids, !all)?;
                return Ok(Some(dry_run_output(&plan)));
            }
            run_batch(engine, &parsed, project, sentence_ids, !all, out_dir).await
        }
        ("retry", None) => {
            ensure_exact_positionals(&parsed, 1)?;
            parsed.ensure_only_flags(&["project", "out-dir"], &["jsonl", "no-retry"])?;
            let project = parse_project_opt(&parsed)?;
            let out_dir = parsed.flag_str("out-dir")?;
            let proj = engine.get_project(project)?;
            let failed_ids: Vec<String> = proj
                .sentences
                .into_iter()
                .filter(|s| s.status == SentenceStatus::Failed)
                .map(|s| s.id)
                .collect();
            run_batch(engine, &parsed, project, Some(failed_ids), false, out_dir).await
        }
        ("export", None) => {
            ensure_exact_positionals(&parsed, 1)?;
            parsed.ensure_only_flags(&["project", "dir"], &[])?;
            let project = parse_project_opt(&parsed)?;
            let dir = parsed
                .flag_str("dir")?
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Missing required option --dir <path>".to_string())?;
            let exported = engine.export_project_audio(project, Path::new(dir))?;
            Ok(Some(export_output(&exported)))
        }
        ("skill", Some("print")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&[], &[])?;
            Ok(Some(CommandOutput {
                text: BUNDLED_SKILL_MD.trim_end().to_string(),
                json: json!({
                    "name": "draft-whisper",
                    "content": BUNDLED_SKILL_MD,
                }),
                exit_code: 0,
            }))
        }
        ("skill", Some("install")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&["target", "dir"], &[])?;
            let target = parsed.flag_str("target")?;
            let dir = parsed.flag_str("dir")?;
            let installed = install_bundled_skill(target, dir)?;
            let paths: Vec<String> = installed
                .iter()
                .map(|p| p.to_string_lossy().to_string())
                .collect();
            Ok(Some(CommandOutput {
                text: format!("Installed SKILL.md to:\n  {}", paths.join("\n  ")),
                json: json!({
                    "name": "draft-whisper",
                    "installed": paths,
                }),
                exit_code: 0,
            }))
        }
        ("versions", Some("list")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&["project", "id"], &[])?;
            let project = parse_project_opt(&parsed)?;
            let id = parsed
                .flag_str("id")?
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Missing required option --id <sentenceId>".to_string())?;
            let (active, versions) = engine.get_audio_versions(project, id)?;
            Ok(Some(CommandOutput {
                text: format!(
                    "Sentence {id}: {} version(s), active: {}",
                    versions.len(),
                    active.as_deref().unwrap_or("none")
                ),
                json: json!({
                    "project": project,
                    "sentenceId": id,
                    "activeAudioPath": active,
                    "versions": versions,
                }),
                exit_code: 0,
            }))
        }
        ("versions", Some("switch")) => {
            ensure_exact_positionals(&parsed, 2)?;
            parsed.ensure_only_flags(&["project", "id", "index"], &[])?;
            let project = parse_project_opt(&parsed)?;
            let id = parsed
                .flag_str("id")?
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .ok_or_else(|| "Missing required option --id <sentenceId>".to_string())?;
            let idx_raw = parsed
                .flag_str("index")?
                .ok_or_else(|| "Missing required option --index <n>".to_string())?;
            let index = idx_raw
                .parse::<usize>()
                .map_err(|_| format!("Invalid integer for --index: `{idx_raw}`"))?;
            let (_, sentence) = engine.switch_audio_version(project, id, index).await?;
            Ok(Some(CommandOutput {
                text: format!(
                    "Switched sentence {id} to version {index}: {}",
                    sentence.audio_path.as_deref().unwrap_or("none")
                ),
                json: json!({ "project": project, "sentence": sentence }),
                exit_code: 0,
            }))
        }
        _ => Err(format!(
            "Unknown command `{}`. Run `draft-whisper --help` for usage.",
            parsed.positionals.join(" ")
        )),
    }
}

const CONFIG_FLAGS: &[&str] = &[
    "api-config",
    "mode",
    "output-format",
    "voice",
    "voice-design",
    "voice-design-prompt",
    "voice-clone",
    "voice-clone-path",
    "performance-prompt",
];

fn ensure_exact_positionals(parsed: &ParsedArgs, expected: usize) -> Result<(), String> {
    if parsed.positionals.len() > expected {
        return Err(format!(
            "Unexpected argument `{}`",
            parsed.positionals[expected]
        ));
    }
    Ok(())
}

fn parse_project_opt(parsed: &ParsedArgs) -> Result<Option<&str>, String> {
    Ok(parsed
        .flag_str("project")?
        .map(str::trim)
        .filter(|s| !s.is_empty() && *s != "_default"))
}

fn parse_config_patch(parsed: &ParsedArgs) -> Result<ProjectConfigPatch, String> {
    let nullable = |key: &str| -> Result<Option<Option<String>>, String> {
        Ok(parsed.flag_str(key)?.map(|val| {
            let trimmed = val.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(trimmed.to_string())
            }
        }))
    };

    let mode = match parsed.flag_str("mode")? {
        Some(raw) => Some(match raw.trim() {
            "basic" => TtsMode::Basic,
            "voice-design" => TtsMode::VoiceDesign,
            "voice-clone" => TtsMode::VoiceClone,
            other => {
                return Err(format!(
                    "Invalid --mode `{other}` (expected basic, voice-design, or voice-clone)"
                ))
            }
        }),
        None => None,
    };

    let output_format = match parsed.flag_str("output-format")? {
        Some(raw) => Some(match raw.trim() {
            "wav" => AudioFormat::Wav,
            "mp3" => AudioFormat::Mp3,
            other => {
                return Err(format!(
                    "Invalid --output-format `{other}` (expected wav or mp3)"
                ))
            }
        }),
        None => None,
    };

    Ok(ProjectConfigPatch {
        api_config_id: nullable("api-config")?,
        mode,
        output_format,
        voice: parsed.flag_str("voice")?.map(str::to_string),
        voice_design_preset_id: nullable("voice-design")?,
        voice_design_prompt: parsed.flag_str("voice-design-prompt")?.map(str::to_string),
        voice_clone_sample_id: nullable("voice-clone")?,
        voice_clone_path: nullable("voice-clone-path")?,
        performance_prompt: parsed.flag_str("performance-prompt")?.map(str::to_string),
    })
}

enum ScriptImportSource {
    PlainText(String),
    Structured(Vec<ScriptLineInput>),
}

fn parse_structured_script_items(raw: &str) -> Result<Vec<ScriptLineInput>, String> {
    let value: Value =
        serde_json::from_str(raw).map_err(|e| format!("Invalid JSON script payload: {e}"))?;
    let array_value = if let Some(arr) = value.as_array() {
        Value::Array(arr.clone())
    } else if let Some(arr) = value.get("sentences").and_then(Value::as_array) {
        Value::Array(arr.clone())
    } else {
        return Err(
            "JSON script payload must be an array of `{text, styleInstruction}` or `{sentences: [...]}`"
                .into(),
        );
    };
    serde_json::from_value(array_value).map_err(|e| format!("Invalid script items schema: {e}"))
}

fn read_script_import_source(parsed: &ParsedArgs) -> Result<ScriptImportSource, String> {
    let text = parsed.flag_str("text")?;
    let file = parsed.flag_str("file")?;
    let json_file = parsed.flag_str("json-file")?;
    let use_stdin = parsed.has_flag("stdin")?;
    let use_json_stdin = parsed.has_flag("json-stdin")?;
    let count = usize::from(text.is_some())
        + usize::from(file.is_some())
        + usize::from(json_file.is_some())
        + usize::from(use_stdin)
        + usize::from(use_json_stdin);
    if count != 1 {
        return Err(
            "Provide exactly one of --text <str>, --file <path>, --stdin, --json-file <path>, or --json-stdin"
                .into(),
        );
    }
    if let Some(t) = text {
        return Ok(ScriptImportSource::PlainText(t.to_string()));
    }
    if let Some(path) = file {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read script file `{path}`: {e}"))?;
        return Ok(ScriptImportSource::PlainText(content));
    }
    if let Some(path) = json_file {
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read JSON script file `{path}`: {e}"))?;
        return Ok(ScriptImportSource::Structured(
            parse_structured_script_items(&content)?,
        ));
    }
    let mut buf = String::new();
    std::io::stdin()
        .read_to_string(&mut buf)
        .map_err(|e| format!("Failed to read script from stdin: {e}"))?;
    if use_json_stdin {
        Ok(ScriptImportSource::Structured(
            parse_structured_script_items(&buf)?,
        ))
    } else {
        Ok(ScriptImportSource::PlainText(buf))
    }
}

async fn handle_doctor(engine: &DraftWhisperEngine) -> Result<Option<CommandOutput>, String> {
    let settings = engine.get_settings()?;
    let data_dir_res = engine.paths().data_dir();
    let audio_dir_res = engine.paths().ensure_audio_dir();
    let desktop_running = is_desktop_app_running(engine.store()).await;

    let mut checks = Vec::new();
    let data_dir_str = match &data_dir_res {
        Ok(dir) => {
            checks.push(json!({
                "name": "dataDir",
                "ok": true,
                "path": dir.to_string_lossy(),
            }));
            Some(dir.to_string_lossy().to_string())
        }
        Err(err) => {
            checks.push(json!({
                "name": "dataDir",
                "ok": false,
                "error": err,
            }));
            None
        }
    };
    let audio_dir_str = match &audio_dir_res {
        Ok(dir) => {
            checks.push(json!({
                "name": "audioDir",
                "ok": true,
                "path": dir.to_string_lossy(),
            }));
            Some(dir.to_string_lossy().to_string())
        }
        Err(err) => {
            checks.push(json!({
                "name": "audioDir",
                "ok": false,
                "error": err,
            }));
            None
        }
    };

    let mut config_reports = Vec::new();
    let mut has_ready_config = false;
    for cfg in &settings.api_configs {
        let has_key = credentials::load_api_key(&cfg.id)
            .ok()
            .flatten()
            .is_some_and(|k| !k.trim().is_empty());
        let mut enabled_modes = Vec::new();
        for mode in [TtsMode::Basic, TtsMode::VoiceDesign, TtsMode::VoiceClone] {
            if resolve_capability(cfg, mode).is_some()
                && !get_available_audio_formats(Some(cfg), mode).is_empty()
            {
                enabled_modes.push(mode);
            }
        }
        let base_ok = !cfg.base_url.trim().is_empty();
        let ready = base_ok && has_key && !enabled_modes.is_empty();
        if ready {
            has_ready_config = true;
        }
        config_reports.push(json!({
            "id": cfg.id,
            "name": cfg.name,
            "provider": cfg.provider,
            "isDefault": settings.default_api_config_id.as_deref() == Some(cfg.id.as_str()),
            "baseUrlConfigured": base_ok,
            "hasApiKey": has_key,
            "enabledModes": enabled_modes,
            "ready": ready,
        }));
    }
    checks.push(json!({
        "name": "apiConfigs",
        "ok": has_ready_config,
        "count": settings.api_configs.len(),
    }));

    let ok = data_dir_res.is_ok() && audio_dir_res.is_ok() && has_ready_config;
    let text = format!(
        "DraftWhisper Doctor ({}):\n  dataDir: {}\n  audioDir: {}\n  desktopAppRunning: {}\n  apiConfigsReady: {} ({} total)",
        if ok { "OK" } else { "ISSUES_FOUND" },
        data_dir_str.as_deref().unwrap_or("error"),
        audio_dir_str.as_deref().unwrap_or("error"),
        desktop_running,
        has_ready_config,
        settings.api_configs.len()
    );

    Ok(Some(CommandOutput {
        json: json!({
            "ok": ok,
            "version": CLI_VERSION,
            "dataDir": data_dir_str,
            "audioDir": audio_dir_str,
            "desktopAppRunning": desktop_running,
            "defaultApiConfigId": settings.default_api_config_id,
            "checks": checks,
            "configs": config_reports,
        }),
        text,
        exit_code: if ok { 0 } else { 1 },
    }))
}

fn install_bundled_skill(target: Option<&str>, dir: Option<&str>) -> Result<Vec<PathBuf>, String> {
    if target.is_some() && dir.is_some() {
        return Err("Provide either --target or --dir, not both".into());
    }
    let roots: Vec<PathBuf> = if let Some(custom_dir) = dir {
        let trimmed = custom_dir.trim();
        if trimmed.is_empty() {
            return Err("Option --dir cannot be empty".into());
        }
        vec![PathBuf::from(trimmed)]
    } else {
        let home = std::env::var_os("HOME")
            .or_else(|| std::env::var_os("USERPROFILE"))
            .map(PathBuf::from)
            .ok_or_else(|| "Unable to resolve user home directory".to_string())?;
        match target.unwrap_or("agents") {
            "agents" => vec![home.join(".agents").join("skills")],
            "claude" => vec![home.join(".claude").join("skills")],
            "codex" => vec![home.join(".codex").join("skills")],
            "all" => {
                let mut list = vec![home.join(".agents").join("skills")];
                for hidden in [".claude", ".codex"] {
                    let parent = home.join(hidden);
                    if parent.is_dir() {
                        list.push(parent.join("skills"));
                    }
                }
                list
            }
            other => {
                return Err(format!(
                    "Invalid --target `{other}` (expected agents, claude, codex, or all)"
                ));
            }
        }
    };

    let mut installed = Vec::with_capacity(roots.len());
    for root in roots {
        let skill_file = root.join("draft-whisper").join("SKILL.md");
        if let Some(parent) = skill_file.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create skill directory {parent:?}: {e}"))?;
        }
        std::fs::write(&skill_file, BUNDLED_SKILL_MD)
            .map_err(|e| format!("Failed to write SKILL.md to {skill_file:?}: {e}"))?;
        installed.push(skill_file);
    }
    Ok(installed)
}

async fn handle_status(engine: &DraftWhisperEngine) -> Result<Option<CommandOutput>, String> {
    let settings = engine.get_settings()?;
    let projects = engine.list_project_names()?;
    let data_dir = engine.paths().data_dir()?.to_string_lossy().to_string();
    let audio_dir = engine
        .paths()
        .ensure_audio_dir()?
        .to_string_lossy()
        .to_string();
    let desktop_running = is_desktop_app_running(engine.store()).await;

    let text = format!(
        "DraftWhisper v{CLI_VERSION}\n  dataDir: {data_dir}\n  audioDir: {audio_dir}\n  desktopAppRunning: {desktop_running}\n  activeProject: {}\n  apiConfigs: {}\n  namedProjects: {}",
        settings.project.as_deref().unwrap_or("default workspace"),
        settings.api_configs.len(),
        projects.len()
    );

    Ok(Some(CommandOutput {
        json: json!({
            "version": CLI_VERSION,
            "dataDir": data_dir,
            "audioDir": audio_dir,
            "desktopAppRunning": desktop_running,
            "activeProject": settings.project,
            "defaultApiConfigId": settings.default_api_config_id,
            "apiConfigCount": settings.api_configs.len(),
            "projectCount": projects.len(),
        }),
        text,
        exit_code: 0,
    }))
}

fn handle_configs_list(engine: &DraftWhisperEngine) -> Result<Option<CommandOutput>, String> {
    let configs = engine.list_api_configs_public()?;
    let text = if configs.is_empty() {
        "No API configurations found.".to_string()
    } else {
        configs
            .iter()
            .map(|c| {
                format!(
                    "{} ({}, {:?}, key:{}, default:{})",
                    c.name, c.id, c.provider, c.has_api_key, c.is_default
                )
            })
            .collect::<Vec<_>>()
            .join("\n")
    };
    Ok(Some(CommandOutput {
        json: json!({ "configs": configs }),
        text,
        exit_code: 0,
    }))
}

fn handle_voices_list(engine: &DraftWhisperEngine) -> Result<Option<CommandOutput>, String> {
    let designs = engine.list_voice_designs()?;
    let samples = engine.list_voice_samples()?;
    let text = format!(
        "Voice designs: {}, voice clone samples: {}",
        designs.len(),
        samples.len()
    );
    Ok(Some(CommandOutput {
        json: json!({ "voiceDesigns": designs, "voiceSamples": samples }),
        text,
        exit_code: 0,
    }))
}

fn handle_projects_list(engine: &DraftWhisperEngine) -> Result<Option<CommandOutput>, String> {
    let settings = engine.get_settings()?;
    let summaries = engine.list_project_summaries()?;
    let text = summaries
        .iter()
        .map(|s| {
            format!(
                "{}: {} sentences ({} completed, {} failed)",
                s.name.as_deref().unwrap_or("_default"),
                s.sentence_count,
                s.completed_count,
                s.failed_count
            )
        })
        .collect::<Vec<_>>()
        .join("\n");
    Ok(Some(CommandOutput {
        json: json!({ "activeProject": settings.project, "projects": summaries }),
        text,
        exit_code: 0,
    }))
}

fn format_project_summary(name: Option<&str>, project: &Project) -> String {
    let label = name.unwrap_or("_default");
    let lines: Vec<String> = project
        .sentences
        .iter()
        .map(|s: &Sentence| {
            format!(
                "  [{}] {:?}: {} -> {}",
                s.id,
                s.status,
                s.text,
                s.audio_path.as_deref().unwrap_or("-")
            )
        })
        .collect();
    if lines.is_empty() {
        format!("Project {label} (mode: {:?}, 0 sentences)", project.mode)
    } else {
        format!(
            "Project {label} (mode: {:?}, {} sentences):\n{}",
            project.mode,
            project.sentences.len(),
            lines.join("\n")
        )
    }
}

#[derive(Default)]
struct BatchReport {
    total: usize,
    completed: usize,
    failed: usize,
    errors: Vec<Value>,
}

impl BatchReport {
    fn record(
        &mut self,
        event: BatchEvent<'_>,
        project: Option<&str>,
        mut emit: impl FnMut(Value),
    ) {
        match event {
            BatchEvent::BatchStarted(total) => {
                self.total = total;
                emit(json!({"event":"batch_started", "total":total, "project":project}));
            }
            BatchEvent::Started(id) => {
                emit(json!({"event":"started", "sentenceId":id, "attempt":1}));
            }
            BatchEvent::RequestFailed {
                id,
                error,
                attempt,
                retry_delay,
            } => {
                self.errors.push(json!({
                    "sentenceId":id, "attempt":attempt, "error":error,
                    "retryDelayMs":retry_delay.map(|delay| delay.as_millis()),
                }));
                if let Some(delay) = retry_delay {
                    emit(json!({
                        "event":"retrying", "sentenceId":id, "attempt":attempt+1,
                        "delayMs":delay.as_millis(), "error":error,
                    }));
                } else {
                    emit(json!({
                        "event":"request_failed", "sentenceId":id, "attempt":attempt, "error":error,
                    }));
                }
            }
            BatchEvent::Finished(item) => {
                if item.status == SentenceStatus::Completed {
                    self.completed += 1;
                } else {
                    self.failed += 1;
                }
                let mut row = json!(item);
                row["event"] = json!(item.status);
                emit(row);
                emit(json!({
                    "event":"progress", "completed":self.completed,
                    "failed":self.failed, "total":self.total,
                }));
            }
        }
    }
}

async fn run_batch(
    engine: &DraftWhisperEngine,
    parsed: &ParsedArgs,
    project: Option<&str>,
    ids: Option<Vec<String>>,
    pending_only: bool,
    out_dir: Option<&str>,
) -> Result<Option<CommandOutput>, String> {
    let stream = parsed.has_flag("jsonl")?;
    let retry = !parsed.has_flag("no-retry")?;
    let project_name = project.map(str::to_owned);
    let report = std::sync::Arc::new(std::sync::Mutex::new(BatchReport::default()));
    let observer = report.clone();
    let result = engine
        .generate_with_progress(project, ids, pending_only, retry, move |event| {
            // Serialize worker events and their counters together even when takes finish out of order.
            observer
                .lock()
                .unwrap()
                .record(event, project_name.as_deref(), |row| {
                    if stream {
                        print_line(&row);
                    }
                });
        })
        .await?;
    let export_result = out_dir.map(|dir| engine.export_project_audio(project, Path::new(dir)));
    let exported = match &export_result {
        Some(Ok(exported)) => Some(exported),
        _ => None,
    };
    let mut output = batch_output(&result, exported);
    let mut report = report.lock().unwrap();
    if !report.errors.is_empty() {
        output.json["requestErrors"] = Value::Array(std::mem::take(&mut report.errors));
    }
    if let Some(Err(export_error)) = export_result {
        // Generation already finished and streamed. Keep requestErrors on the
        // batch payload so a later export failure cannot drop them.
        output.json["exportError"] = json!(export_error);
        output.exit_code = 1;
        output
            .text
            .push_str(&format!("\nExport failed: {export_error}"));
    }
    if stream {
        output.json["event"] = json!("batch_completed");
    }
    Ok(Some(output))
}

fn batch_output(
    result: &GenerationBatchResult,
    exported: Option<&ProjectExportResult>,
) -> CommandOutput {
    let mut json = serde_json::to_value(result).unwrap_or_else(|_| json!({}));
    let mut text = format!(
        "Generated {}/{} succeeded ({} failed)",
        result.succeeded, result.total, result.failed
    );
    if let Some(export_res) = exported {
        if let Some(obj) = json.as_object_mut() {
            if let Ok(val) = serde_json::to_value(export_res) {
                obj.insert("export".to_string(), val);
            }
        }
        text.push_str(&format!(
            "\nExported {} file(s) ({:.2}s) -> {}",
            export_res.exported_count, export_res.total_duration, export_res.output_dir
        ));
    }
    CommandOutput {
        json,
        text,
        exit_code: if result.failed > 0 { 2 } else { 0 },
    }
}

fn dry_run_output(plan: &GenerationPlan) -> CommandOutput {
    let json = serde_json::to_value(plan).unwrap_or_else(|_| json!({}));
    let text = if plan.ready {
        format!(
            "Dry run OK: {} target sentence(s), mode {:?}, format {:?}, model {}",
            plan.target_count,
            plan.mode,
            plan.audio_format,
            plan.model.as_deref().unwrap_or("-")
        )
    } else {
        format!(
            "Dry run blocked ({} target sentence(s)):\n  - {}",
            plan.target_count,
            plan.issues.join("\n  - ")
        )
    };
    CommandOutput {
        json,
        text,
        exit_code: if plan.ready { 0 } else { 1 },
    }
}

fn export_output(exported: &ProjectExportResult) -> CommandOutput {
    let json = serde_json::to_value(exported).unwrap_or_else(|_| json!({}));
    let text = format!(
        "Exported {} audio file(s) ({:.2}s total, {} skipped) -> {}\nManifest: {}",
        exported.exported_count,
        exported.total_duration,
        exported.skipped_count,
        exported.output_dir,
        exported.manifest_path
    );
    CommandOutput {
        json,
        text,
        exit_code: 0,
    }
}

fn help_for_topic(topic: Option<&str>) -> &'static str {
    match topic {
        Some("status") => "Usage:\n  draft-whisper status [--project <name>]\n\nWith --project, show the last saved take counts. Use _default for the unnamed project.",
        Some("doctor") => {
            "Usage:\n  draft-whisper doctor\n\nChecks storage directories, desktop app sync status, and configured TTS API readiness."
        }
        Some("projects") => {
            "Usage:\n  draft-whisper projects list\n  draft-whisper projects get [--project <name>]\n  draft-whisper projects create <name> [--api-config <id>] [--mode <basic|voice-design|voice-clone>] [--output-format <wav|mp3>] [--voice <id>] [--voice-design <presetId>] [--voice-design-prompt <text>] [--voice-clone <sampleId>] [--voice-clone-path <path>] [--performance-prompt <text>]\n  draft-whisper projects configure [--project <name>] [same options]\n  draft-whisper projects delete <name>"
        }
        Some("script") => {
            "Usage:\n  draft-whisper script import [--project <name>] (--text <str> | --file <path> | --stdin | --json-file <path> | --json-stdin) [--replace]"
        }
        Some("sentence") => {
            "Usage:\n  draft-whisper sentence add [--project <name>] --text <str> [--style <str>] [--index <n>]\n  draft-whisper sentence update [--project <name>] --id <id> [--text <str>] [--style <str>]\n  draft-whisper sentence delete [--project <name>] --id <id>\n  draft-whisper sentence reorder [--project <name>] --ids <id1,id2,...>"
        }
        Some("generate") => {
            "Usage:\n  draft-whisper generate [--project <name>] [--ids <id1,id2,...>] [--all] [--dry-run] [--out-dir <path>] [--jsonl] [--no-retry]\n\nTransient failures are retried up to twice and may incur additional charges. Use --no-retry for one attempt."
        }
        Some("retry") => "Usage:\n  draft-whisper retry [--project <name>] [--out-dir <path>] [--jsonl] [--no-retry]\n\nTransient failures are retried up to twice and may incur additional charges. Use --no-retry for one attempt.",
        Some("export") => {
            "Usage:\n  draft-whisper export [--project <name>] --dir <path>\n\nCopies completed audio files in script order and writes manifest.json into <path>."
        }
        Some("versions") => {
            "Usage:\n  draft-whisper versions list [--project <name>] --id <sentenceId>\n  draft-whisper versions switch [--project <name>] --id <sentenceId> --index <n>"
        }
        Some("skill") => {
            "Usage:\n  draft-whisper skill print\n  draft-whisper skill install [--target <agents|claude|codex|all>] [--dir <path>]"
        }
        Some("mcp") => {
            "Usage:\n  draft-whisper mcp\n\nStarts the stdio MCP server (JSON-RPC 2.0 over stdin/stdout) for MCP-only clients."
        }
        _ => MAIN_HELP,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use dw_core::StoragePaths;

    fn temp_engine(label: &str) -> (DraftWhisperEngine, std::path::PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "dw-cli-test-{label}-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let paths = StoragePaths::with_dirs(dir.join("data"), Some(dir.join("audio")));
        (DraftWhisperEngine::new(paths), dir)
    }

    fn argv(items: &[&str]) -> Vec<String> {
        items.iter().map(|s| (*s).to_string()).collect()
    }

    #[test]
    fn executes_full_cli_project_and_sentence_workflow() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("workflow");

            let version = execute(&engine, &argv(&["--version"]))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(version.json["version"], CLI_VERSION);

            let status = execute(&engine, &argv(&["status", "--json"]))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(status.json["version"], CLI_VERSION);
            assert_eq!(status.json["desktopAppRunning"], false);

            let created = execute(
                &engine,
                &argv(&[
                    "projects",
                    "create",
                    "Video01",
                    "--mode",
                    "voice-design",
                    "--voice-design-prompt",
                    "Warm narrator",
                ]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(created.json["created"], "Video01");
            assert_eq!(created.json["data"]["mode"], "voice-design");

            let imported = execute(
                &engine,
                &argv(&[
                    "script",
                    "import",
                    "--project",
                    "Video01",
                    "--text",
                    "第一句台词\n第二句台词",
                ]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(imported.json["sentenceCount"], 2);
            let s1 = imported.json["sentences"][0]["id"]
                .as_str()
                .unwrap()
                .to_string();
            let s2 = imported.json["sentences"][1]["id"]
                .as_str()
                .unwrap()
                .to_string();

            let added = execute(
                &engine,
                &argv(&[
                    "sentence",
                    "add",
                    "--project",
                    "Video01",
                    "--text",
                    "第三句",
                    "--style",
                    "温柔收尾",
                    "--index",
                    "1",
                ]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(added.json["sentenceCount"], 3);
            let s3 = added.json["sentence"]["id"].as_str().unwrap().to_string();

            let updated = execute(
                &engine,
                &argv(&[
                    "sentence",
                    "update",
                    "--project",
                    "Video01",
                    "--id",
                    &s1,
                    "--style",
                    "开场轻快",
                ]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(updated.json["sentence"]["styleInstruction"], "开场轻快");

            let reordered = execute(
                &engine,
                &argv(&[
                    "sentence",
                    "reorder",
                    "--project",
                    "Video01",
                    "--ids",
                    &format!("{s3},{s1},{s2}"),
                ]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(reordered.json["sentences"][0]["id"], s3);

            let deleted_sentence = execute(
                &engine,
                &argv(&["sentence", "delete", "--project", "Video01", "--id", &s2]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(deleted_sentence.json["sentenceCount"], 2);

            let list = execute(&engine, &argv(&["projects", "list"]))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(list.json["projects"].as_array().unwrap().len(), 2);

            let deleted_proj = execute(&engine, &argv(&["projects", "delete", "Video01"]))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(deleted_proj.json["deleted"], "Video01");

            let missing_err = execute(&engine, &argv(&["projects", "get", "--project", "Video01"]))
                .await
                .err()
                .expect("deleted project must error");
            assert!(missing_err.contains("does not exist"), "{missing_err}");

            let _ = std::fs::remove_dir_all(dir);
        });
    }

    #[test]
    fn reports_progress_in_completion_order() {
        use dw_core::models::GenerationSentenceResult;
        let mut report = BatchReport::default();
        let mut rows = Vec::new();
        let mut emit = |value| rows.push(value);
        report.record(BatchEvent::BatchStarted(2), None, &mut emit);
        for id in ["a", "b"] {
            report.record(BatchEvent::Started(id), None, &mut emit);
        }
        for (id, status) in [
            ("b", SentenceStatus::Completed),
            ("a", SentenceStatus::Failed),
        ] {
            let item = GenerationSentenceResult {
                sentence_id: id.to_owned(),
                status,
                audio_path: None,
                duration: (id == "b").then_some(10.72),
                error_message: None,
            };
            report.record(BatchEvent::Finished(&item), None, &mut emit);
        }
        assert_eq!(rows[3]["sentenceId"], "b");
        assert_eq!(rows[3]["duration"], 10.72);
        assert_eq!(rows[4]["failed"], 0);
        assert_eq!(rows[5]["event"], "failed");
        assert_eq!(
            rows[6],
            json!({"event":"progress","total":2,"completed":1,"failed":1})
        );
    }

    #[test]
    fn streams_empty_batches_and_reads_in_flight_counts_without_resetting_them() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (engine, dir) = temp_engine("progress");
                for command in ["generate", "retry"] {
                    let output = execute(&engine, &argv(&[command, "--jsonl", "--no-retry"]))
                        .await
                        .unwrap()
                        .unwrap();
                    assert_eq!(output.json["event"], "batch_completed");
                    assert_eq!(output.json["total"], 0);
                }
                for incompatible in ["--plain", "--json", "--dry-run"] {
                    assert!(
                        execute(&engine, &argv(&["generate", "--jsonl", incompatible]))
                            .await
                            .is_err()
                    );
                }
                execute(&engine, &argv(&["script", "import", "--text", "one\ntwo"]))
                    .await
                    .unwrap();
                engine
                    .store()
                    .update_project(None, |p| {
                        p.sentences[0].status = SentenceStatus::Generating;
                        p.sentences[1].status = SentenceStatus::Queued;
                        Ok(())
                    })
                    .unwrap();
                let status = execute(&engine, &argv(&["status", "--project", "_default"]))
                    .await
                    .unwrap()
                    .unwrap();
                assert_eq!(status.json["counts"]["generating"], 1);
                assert_eq!(status.json["counts"]["queued"], 1);
                assert_eq!(
                    engine.store().load_project_raw(None).unwrap().sentences[1].status,
                    SentenceStatus::Queued
                );
                let _ = std::fs::remove_dir_all(dir);
            });
    }

    #[test]
    fn rejects_invalid_flags_and_missing_required_options() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("errors");

            assert!(execute(&engine, &argv(&["status", "--bogus"]))
                .await
                .is_err());
            assert!(
                execute(&engine, &argv(&["sentence", "add", "--style", "hi"]))
                    .await
                    .is_err()
            );
            assert!(execute(
                &engine,
                &argv(&["projects", "create", "Demo", "--mode", "invalid"])
            )
            .await
            .is_err());

            let _ = std::fs::remove_dir_all(dir);
        });
    }

    #[test]
    fn supports_batch_json_import_dry_run_export_doctor_and_skill_commands() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("new-cli-commands");
            std::fs::create_dir_all(&dir).unwrap();

            engine.create_project("CliUpgrade", None).await.unwrap();
            let json_script_path = dir.join("script.json");
            std::fs::write(
                &json_script_path,
                serde_json::to_vec(&json!([
                    { "text": "开场第一句", "styleInstruction": "热情轻快" },
                    { "text": "第二句过渡" }
                ]))
                .unwrap(),
            )
            .unwrap();

            let imported = execute(
                &engine,
                &argv(&[
                    "script",
                    "import",
                    "--project",
                    "CliUpgrade",
                    "--json-file",
                    json_script_path.to_str().unwrap(),
                ]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(imported.json["sentenceCount"], 2);
            assert_eq!(
                imported.json["sentences"][0]["styleInstruction"],
                "热情轻快"
            );

            let dry_run = execute(
                &engine,
                &argv(&["generate", "--project", "CliUpgrade", "--dry-run"]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(dry_run.exit_code, 1);
            assert_eq!(dry_run.json["ready"], false);
            assert_eq!(dry_run.json["targetCount"], 2);

            let export_dir = dir.join("exported");
            let exported = execute(
                &engine,
                &argv(&[
                    "export",
                    "--project",
                    "CliUpgrade",
                    "--dir",
                    export_dir.to_str().unwrap(),
                ]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(exported.json["exportedCount"], 0);
            assert_eq!(exported.json["skippedCount"], 2);
            assert!(Path::new(exported.json["manifestPath"].as_str().unwrap()).is_file());

            let doctor = execute(&engine, &argv(&["doctor"])).await.unwrap().unwrap();
            assert_eq!(doctor.json["ok"], false);
            assert_eq!(doctor.exit_code, 1);

            let skill_print = execute(&engine, &argv(&["skill", "print"]))
                .await
                .unwrap()
                .unwrap();
            assert_eq!(skill_print.json["name"], "draft-whisper");
            assert!(skill_print.text.contains("DraftWhisper"));

            let skill_root = dir.join("skills-root");
            let skill_install = execute(
                &engine,
                &argv(&["skill", "install", "--dir", skill_root.to_str().unwrap()]),
            )
            .await
            .unwrap()
            .unwrap();
            assert_eq!(skill_install.exit_code, 0);
            assert!(skill_root.join("draft-whisper").join("SKILL.md").is_file());

            let _ = std::fs::remove_dir_all(dir);
        });
    }

    fn mimo_audio_body() -> String {
        serde_json::json!({"choices":[{"message":{"audio":{"data":"UklGRiYAAABXQVZFZm10IBAAAAABAAEAQB8AAIA+AAACABAAZGF0YQIAAAAAAA=="}}}]})
            .to_string()
    }

    struct FixtureServer {
        base_url: String,
        accepts: std::sync::Arc<std::sync::atomic::AtomicUsize>,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
        thread: Option<std::thread::JoinHandle<()>>,
    }

    impl FixtureServer {
        fn start(responses: Vec<(u16, String)>) -> Self {
            use std::io::{BufRead, BufReader, Read, Write};
            let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            listener.set_nonblocking(true).unwrap();
            let addr = listener.local_addr().unwrap();
            let accepts = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let accept_count = std::sync::Arc::clone(&accepts);
            let stop_flag = std::sync::Arc::clone(&stop);
            let thread = std::thread::spawn(move || {
                let mut remaining = responses.into_iter();
                while !stop_flag.load(std::sync::atomic::Ordering::SeqCst) {
                    match listener.accept() {
                        Ok((mut socket, _)) => {
                            accept_count.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                            let Some((status, body)) = remaining.next() else {
                                break;
                            };
                            let mut reader = BufReader::new(&socket);
                            let mut length = 0;
                            for line in reader.by_ref().lines() {
                                let line = line.unwrap();
                                if line.is_empty() {
                                    break;
                                }
                                if let Some(size) =
                                    line.to_lowercase().strip_prefix("content-length: ")
                                {
                                    length = size.parse().unwrap();
                                }
                            }
                            reader.read_exact(&mut vec![0; length]).unwrap();
                            write!(
                                socket,
                                "HTTP/1.1 {status} Test\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n{body}",
                                body.len()
                            )
                            .unwrap();
                        }
                        Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                            std::thread::sleep(std::time::Duration::from_millis(10));
                        }
                        Err(_) => break,
                    }
                }
            });
            Self {
                base_url: format!("http://{addr}"),
                accepts,
                stop,
                thread: Some(thread),
            }
        }
    }

    impl Drop for FixtureServer {
        fn drop(&mut self) {
            self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
            if let Some(thread) = self.thread.take() {
                let _ = thread.join();
            }
        }
    }

    async fn setup_generation_project(
        engine: &DraftWhisperEngine,
        config_id: &str,
        base_url: &str,
        script: &str,
    ) {
        engine
            .store()
            .save_settings(dw_core::models::Settings {
                concurrency: 1,
                default_api_config_id: Some(config_id.into()),
                api_configs: vec![dw_core::models::ApiConfig {
                    id: config_id.into(),
                    name: "Fixture".into(),
                    provider: dw_core::models::ProviderId::Mimo,
                    base_url: base_url.into(),
                    created_at: 1,
                    capabilities: dw_core::models::CapabilityMappings {
                        basic: dw_core::models::CapabilityMapping {
                            enabled: true,
                            model_id: "mimo-v2.5-tts".into(),
                            format_tests: Default::default(),
                        },
                        voice_design: dw_core::models::CapabilityMapping {
                            enabled: false,
                            model_id: String::new(),
                            format_tests: Default::default(),
                        },
                        voice_clone: dw_core::models::CapabilityMapping {
                            enabled: false,
                            model_id: String::new(),
                            format_tests: Default::default(),
                        },
                    },
                    voices: vec![dw_core::models::ApiVoice {
                        id: "Mia".into(),
                        name: "Mia".into(),
                    }],
                }],
                ..dw_core::models::Settings::default()
            })
            .unwrap();
        dw_core::credentials::save_api_key(config_id, "fixture-key").unwrap();
        engine.create_project("CliGen", None).await.unwrap();
        engine
            .configure_project(
                Some("CliGen"),
                ProjectConfigPatch {
                    api_config_id: Some(Some(config_id.into())),
                    mode: None,
                    output_format: None,
                    voice: Some("Mia".into()),
                    voice_design_preset_id: None,
                    voice_design_prompt: None,
                    voice_clone_sample_id: None,
                    voice_clone_path: None,
                    performance_prompt: None,
                },
            )
            .await
            .unwrap();
        engine
            .import_script(Some("CliGen"), script, false)
            .await
            .unwrap();
    }

    fn assert_redacted(text: &str) {
        for leak in [
            "fixture-key",
            "127.0.0.1",
            "http://",
            "private-secret",
            "private payload",
        ] {
            assert!(
                !text.to_ascii_lowercase().contains(leak),
                "leaked {leak:?} in {text}"
            );
        }
    }

    #[test]
    fn generate_no_retry_uses_one_attempt_and_exits_2_on_failure() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (engine, dir) = temp_engine("cli-no-retry");
                let server = FixtureServer::start(vec![(200, String::new())]);
                let config_id = format!("cfg-cli-{}", uuid_like());
                setup_generation_project(&engine, &config_id, &server.base_url, "one").await;
                let output = execute(
                    &engine,
                    &argv(&["generate", "--project", "CliGen", "--json", "--no-retry"]),
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(output.exit_code, 2);
                assert_eq!(output.json["failed"], 1);
                assert_eq!(server.accepts.load(std::sync::atomic::Ordering::SeqCst), 1);
                let errors = output.json["requestErrors"].as_array().unwrap();
                assert_eq!(errors.len(), 1);
                assert_eq!(errors[0]["attempt"], 1);
                let _ = dw_core::credentials::delete_api_key(&config_id);
                let _ = std::fs::remove_dir_all(dir);
            });
    }

    #[test]
    fn generate_partial_failure_exits_2_through_cli_engine_path() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (engine, dir) = temp_engine("cli-partial");
                let server = FixtureServer::start(vec![
                    (200, mimo_audio_body()),
                    (401, r#"{"error":"private payload"}"#.into()),
                ]);
                let config_id = format!("cfg-partial-{}", uuid_like());
                setup_generation_project(&engine, &config_id, &server.base_url, "one\ntwo").await;
                let exit = run(
                    &engine,
                    &argv(&["generate", "--project", "CliGen", "--json", "--no-retry"]),
                    crate::args::OutputFormat::Json,
                )
                .await;
                assert_eq!(exit, 2);
                let stored = engine.get_project(Some("CliGen")).unwrap();
                let completed = stored
                    .sentences
                    .iter()
                    .filter(|s| s.status == SentenceStatus::Completed)
                    .count();
                let failed = stored
                    .sentences
                    .iter()
                    .filter(|s| s.status == SentenceStatus::Failed)
                    .count();
                assert_eq!((completed, failed), (1, 1));
                let _ = dw_core::credentials::delete_api_key(&config_id);
                let _ = std::fs::remove_dir_all(dir);
            });
    }

    #[test]
    fn jsonl_export_failure_keeps_request_errors() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (engine, dir) = temp_engine("cli-export-fail");
                std::fs::create_dir_all(&dir).unwrap();
                let server =
                    FixtureServer::start(vec![(401, r#"{"error":"private payload"}"#.into())]);
                let config_id = format!("cfg-export-{}", uuid_like());
                setup_generation_project(&engine, &config_id, &server.base_url, "one").await;
                let blocked = dir.join("not-a-directory");
                std::fs::write(&blocked, b"nope").unwrap();
                let output = execute(
                    &engine,
                    &argv(&[
                        "generate",
                        "--project",
                        "CliGen",
                        "--jsonl",
                        "--no-retry",
                        "--out-dir",
                        blocked.to_str().unwrap(),
                    ]),
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(output.exit_code, 1);
                assert_eq!(output.json["event"], "batch_completed");
                assert_eq!(output.json["failed"], 1);
                assert!(!output.json["exportError"].as_str().unwrap().is_empty());
                let encoded = output.json.to_string();
                assert!(encoded.contains("requestErrors"));
                assert_redacted(&encoded);
                let _ = dw_core::credentials::delete_api_key(&config_id);
                let _ = std::fs::remove_dir_all(dir);
            });
    }

    #[test]
    fn generate_redacts_transport_urls_in_request_errors() {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(async {
                let (engine, dir) = temp_engine("cli-redact");
                let config_id = format!("cfg-redact-{}", uuid_like());
                setup_generation_project(
                    &engine,
                    &config_id,
                    "http://127.0.0.1:1/private-secret-path",
                    "one",
                )
                .await;
                let output = execute(
                    &engine,
                    &argv(&["generate", "--project", "CliGen", "--json", "--no-retry"]),
                )
                .await
                .unwrap()
                .unwrap();
                assert_eq!(output.exit_code, 2);
                let encoded = output.json.to_string();
                assert_redacted(&encoded);
                assert!(!encoded.contains("private-secret-path"));
                let _ = dw_core::credentials::delete_api_key(&config_id);
                let _ = std::fs::remove_dir_all(dir);
            });
    }

    fn uuid_like() -> String {
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
            .to_string()
    }
}
