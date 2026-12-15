use dw_core::DraftWhisperEngine;
use serde_json::{json, Value};

fn percent_encode_segment(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for byte in input.bytes() {
        let unreserved = byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~');
        if unreserved {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

fn percent_decode_segment(input: &str) -> Result<String, String> {
    let bytes = input.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' {
            if i + 2 >= bytes.len() {
                return Err(format!("Invalid percent-encoding in URI segment: {input}"));
            }
            let hex = std::str::from_utf8(&bytes[i + 1..i + 3])
                .map_err(|_| format!("Invalid percent-encoding in URI segment: {input}"))?;
            let val = u8::from_str_radix(hex, 16)
                .map_err(|_| format!("Invalid percent-encoding in URI segment: {input}"))?;
            out.push(val);
            i += 3;
        } else {
            out.push(bytes[i]);
            i += 1;
        }
    }
    String::from_utf8(out).map_err(|_| format!("Invalid UTF-8 in URI segment: {input}"))
}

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
        let encoded = percent_encode_segment(&name);
        resources.push(json!({
            "uri": format!("draftwhisper://projects/{encoded}"),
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
            let decoded = percent_decode_segment(project_slug)?;
            let project_name = if decoded == "_default" || decoded.is_empty() {
                None
            } else {
                Some(decoded.as_str())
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
