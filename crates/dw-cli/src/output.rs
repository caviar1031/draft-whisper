use serde::Serialize;
use serde_json::json;

use crate::args::OutputFormat;

pub fn classify_error(message: &str) -> (&'static str, Option<&'static str>) {
    let lower = message.to_ascii_lowercase();
    if lower.contains("already generating") {
        return (
            "GENERATION_CONFLICT",
            Some("Wait for the active generation task on this sentence to finish before retrying."),
        );
    }
    if lower.contains("missing api key") {
        return (
            "MISSING_API_KEY",
            Some("Open DraftWhisper Settings and save an API key for the active configuration."),
        );
    }
    if lower.contains("no api configuration")
        || (lower.contains("api configuration") && lower.contains("not found"))
    {
        return (
            "MISSING_API_CONFIG",
            Some("Run `draft-whisper configs list --json` and pass `--api-config <id>` via `projects configure`."),
        );
    }
    if lower.contains("not enabled") || lower.contains("has no model id") {
        return (
            "CAPABILITY_UNAVAILABLE",
            Some("Enable the selected TTS mode and set a valid model ID in DraftWhisper Settings."),
        );
    }
    if lower.contains("no verified output format") {
        return (
            "UNVERIFIED_AUDIO_FORMAT",
            Some("Test WAV or MP3 output for this custom configuration in DraftWhisper Settings first."),
        );
    }
    if lower.contains("voice clone")
        || lower.contains("voice sample")
        || lower.contains("outside allowed audio directories")
    {
        return (
            "VOICE_CLONE_INVALID",
            Some("Run `draft-whisper voices list --json` and configure a valid WAV/MP3 clone sample."),
        );
    }
    if lower.contains("sentence") && lower.contains("not found") {
        return (
            "SENTENCE_NOT_FOUND",
            Some("Run `draft-whisper projects get --json` to inspect current sentence IDs."),
        );
    }
    if lower.contains("does not exist")
        || (lower.contains("project") && lower.contains("not found"))
    {
        return (
            "PROJECT_NOT_FOUND",
            Some("Run `draft-whisper projects list --json` or `draft-whisper projects create <name>`."),
        );
    }
    if lower.starts_with("unknown ")
        || lower.starts_with("missing required")
        || lower.starts_with("unexpected argument")
        || lower.starts_with("provide ")
        || lower.starts_with("invalid ")
        || lower.starts_with("option --")
        || lower.starts_with("flag --")
        || lower.starts_with("usage:")
    {
        return (
            "INVALID_ARGUMENTS",
            Some("Run `draft-whisper --help` or `draft-whisper <command> --help` for usage."),
        );
    }
    ("INTERNAL_ERROR", None)
}

pub fn print_json<T: Serialize>(value: &T) {
    match serde_json::to_string_pretty(value) {
        Ok(json_text) => println!("{json_text}"),
        Err(err) => {
            eprintln!("error: failed to serialize JSON output: {err}");
        }
    }
}

pub fn print_line(value: &serde_json::Value) {
    use std::io::Write;
    let mut out = std::io::stdout().lock();
    // A detached reader must not panic a generation worker.
    let _ = writeln!(out, "{value}").and_then(|_| out.flush());
}

pub fn print_error(format: OutputFormat, message: &str) {
    let (code, hint) = classify_error(message);
    match format {
        OutputFormat::JsonLines => {
            print_line(&json!({"event":"error","code":code,"error":message,"hint":hint}))
        }
        OutputFormat::Json => {
            if let Some(hint_text) = hint {
                print_json(&json!({
                    "ok": false,
                    "code": code,
                    "error": message,
                    "hint": hint_text,
                }));
            } else {
                print_json(&json!({
                    "ok": false,
                    "code": code,
                    "error": message,
                }));
            }
        }
        OutputFormat::Text => {
            eprintln!("error [{code}]: {message}");
            if let Some(hint_text) = hint {
                eprintln!("hint: {hint_text}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classifies_common_errors_with_actionable_codes() {
        assert_eq!(
            classify_error("Missing API key in system keychain for API config \"MiMo\"").0,
            "MISSING_API_KEY"
        );
        assert_eq!(
            classify_error("Sentence \"001_abc\" not found").0,
            "SENTENCE_NOT_FOUND"
        );
        assert_eq!(
            classify_error("Unknown option --bogus").0,
            "INVALID_ARGUMENTS"
        );
        assert_eq!(classify_error("Something unexpected").0, "INTERNAL_ERROR");
    }
}
