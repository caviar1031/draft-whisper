use crate::models::{
    ApiConfig, AudioFormat, CapabilityMapping, Project, ProviderId, ScriptLineInput, Sentence,
    TtsMode, VoiceCloneSample, VoiceDesignPreset,
};

pub fn resolve_capability(config: &ApiConfig, mode: TtsMode) -> Option<&CapabilityMapping> {
    let cap = config.capabilities.get(mode);
    if cap.enabled && !cap.model_id.trim().is_empty() {
        Some(cap)
    } else {
        None
    }
}

pub fn default_audio_format(provider: ProviderId) -> AudioFormat {
    match provider {
        ProviderId::Custom => AudioFormat::Mp3,
        ProviderId::Mimo | ProviderId::FishAudio => AudioFormat::Wav,
    }
}

pub fn get_available_audio_formats(config: Option<&ApiConfig>, mode: TtsMode) -> Vec<AudioFormat> {
    let Some(config) = config else {
        return vec![AudioFormat::Wav];
    };
    match config.provider {
        ProviderId::Mimo | ProviderId::FishAudio => vec![AudioFormat::Wav],
        ProviderId::Custom => {
            let cap = config.capabilities.get(mode);
            let mut formats = Vec::new();
            let model_id = cap.model_id.trim();
            let base_url = config.base_url.trim();
            for fmt in [AudioFormat::Wav, AudioFormat::Mp3] {
                if let Some(result) = cap.format_tests.get(&fmt) {
                    if result.supported
                        && result.model_id.trim() == model_id
                        && result.base_url.trim() == base_url
                    {
                        formats.push(fmt);
                    }
                }
            }
            formats
        }
    }
}

pub fn resolve_audio_format(
    config: Option<&ApiConfig>,
    mode: TtsMode,
    preferred: AudioFormat,
) -> AudioFormat {
    let available = get_available_audio_formats(config, mode);
    if available.contains(&preferred) {
        preferred
    } else if let Some(first) = available.first().copied() {
        first
    } else {
        config
            .map(|c| default_audio_format(c.provider))
            .unwrap_or(AudioFormat::Wav)
    }
}

pub fn resolve_voice_for_api_config(
    api_config_id: Option<&str>,
    current_voice: &str,
    api_configs: &[ApiConfig],
) -> String {
    let Some(config_id) = api_config_id else {
        return current_voice.to_string();
    };
    let Some(config) = api_configs.iter().find(|c| c.id == config_id) else {
        return current_voice.to_string();
    };
    if !current_voice.trim().is_empty() && config.voices.iter().any(|v| v.id == current_voice) {
        return current_voice.to_string();
    }
    config
        .voices
        .first()
        .map(|v| v.id.clone())
        .unwrap_or_default()
}

pub struct ResolvedVoiceResources {
    pub voice_design_prompt: String,
    pub voice_clone_path: Option<String>,
}

pub fn resolve_project_voice_resources(
    project: &Project,
    designs: &[VoiceDesignPreset],
    samples: &[VoiceCloneSample],
) -> ResolvedVoiceResources {
    let voice_design_prompt = project
        .voice_configs
        .voice_design
        .preset_id
        .as_deref()
        .and_then(|id| designs.iter().find(|d| d.id == id))
        .map(|d| d.prompt.clone())
        .unwrap_or_else(|| project.voice_configs.voice_design.prompt.clone());

    let voice_clone_path = project
        .voice_configs
        .voice_clone
        .sample_id
        .as_deref()
        .and_then(|id| samples.iter().find(|s| s.id == id))
        .map(|s| s.file_path.clone())
        .or_else(|| project.voice_configs.voice_clone.sample_path.clone());

    ResolvedVoiceResources {
        voice_design_prompt,
        voice_clone_path,
    }
}

pub fn resolve_performance_prompt(
    provider: ProviderId,
    mode: TtsMode,
    style_instruction: &str,
    project_performance_prompt: &str,
) -> String {
    if provider == ProviderId::Mimo && mode == TtsMode::Basic {
        let trimmed_style = style_instruction.trim();
        if !trimmed_style.is_empty() {
            return trimmed_style.to_string();
        }
    }
    project_performance_prompt.trim().to_string()
}

/// Generate a filesystem-safe readable sentence ID matching the frontend rule:
/// `{3-digit-seq}_{ascii-summary}_{4-char-shortId}` (summary omitted if empty).
pub fn generate_sentence_id(index: usize, text: &str) -> String {
    let seq = format!("{:03}", index + 1);
    let raw: String = text
        .chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .take(20)
        .collect();
    let summary = if let Some(first) = raw.chars().next() {
        let mut s = first.to_ascii_uppercase().to_string();
        s.push_str(&raw[first.len_utf8()..]);
        s
    } else {
        String::new()
    };
    let uuid_str = uuid::Uuid::new_v4().simple().to_string();
    let short_id = &uuid_str[..4];
    if summary.is_empty() {
        format!("{seq}_{short_id}")
    } else {
        format!("{seq}_{summary}_{short_id}")
    }
}

/// Parse a script strictly by non-empty trimmed lines (matching `parseScriptLines`).
pub fn parse_script_lines(script: &str) -> Vec<String> {
    script
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Diff structured script items (with optional per-sentence `style_instruction`)
/// against existing sentences by position, preserving audio when both text and style match.
pub fn diff_script_items(existing: &[Sentence], items: &[ScriptLineInput]) -> Vec<Sentence> {
    items
        .iter()
        .filter_map(|item| {
            let trimmed = item.text.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some((
                    trimmed.to_string(),
                    item.style_instruction
                        .as_deref()
                        .unwrap_or_default()
                        .trim()
                        .to_string(),
                ))
            }
        })
        .enumerate()
        .map(|(i, (text, style_instruction))| {
            if let Some(old) = existing.get(i) {
                if old.text == text && old.style_instruction == style_instruction {
                    return old.clone();
                }
                return Sentence {
                    text,
                    style_instruction,
                    status: crate::models::SentenceStatus::Pending,
                    error_message: None,
                    duration: None,
                    ..old.clone()
                };
            }
            Sentence {
                id: generate_sentence_id(i, &text),
                text,
                style_instruction,
                status: crate::models::SentenceStatus::Pending,
                audio_path: None,
                audio_history: Vec::new(),
                duration: None,
                error_message: None,
            }
        })
        .collect()
}

/// Diff new lines against existing sentences by position, preserving unchanged
/// sentences and their audio history (matching desktop ScriptEditor save behavior).
pub fn diff_script_sentences(existing: &[Sentence], lines: &[String]) -> Vec<Sentence> {
    lines
        .iter()
        .enumerate()
        .map(|(i, text)| {
            if let Some(old) = existing.get(i) {
                if old.text == *text {
                    return old.clone();
                }
                return Sentence {
                    text: text.clone(),
                    status: crate::models::SentenceStatus::Pending,
                    error_message: None,
                    duration: None,
                    ..old.clone()
                };
            }
            Sentence {
                id: generate_sentence_id(i, text),
                text: text.clone(),
                style_instruction: String::new(),
                status: crate::models::SentenceStatus::Pending,
                audio_path: None,
                audio_history: Vec::new(),
                duration: None,
                error_message: None,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::SentenceStatus;

    #[test]
    fn parses_script_lines_and_preserves_unchanged_sentences() {
        let lines = parse_script_lines("\n  第一句 \n\n 第二句  \n");
        assert_eq!(lines, vec!["第一句", "第二句"]);

        let existing = vec![
            Sentence {
                id: "001_a1b2".into(),
                text: "第一句".into(),
                style_instruction: "开心".into(),
                status: SentenceStatus::Completed,
                audio_path: Some("/tmp/1.wav".into()),
                audio_history: vec![],
                duration: Some(1.5),
                error_message: None,
            },
            Sentence {
                id: "002_c3d4".into(),
                text: "旧第二句".into(),
                style_instruction: String::new(),
                status: SentenceStatus::Completed,
                audio_path: Some("/tmp/2.wav".into()),
                audio_history: vec![],
                duration: Some(2.0),
                error_message: None,
            },
        ];

        let diffed = diff_script_sentences(&existing, &lines);
        assert_eq!(diffed.len(), 2);
        assert_eq!(diffed[0].status, SentenceStatus::Completed);
        assert_eq!(diffed[0].audio_path.as_deref(), Some("/tmp/1.wav"));
        assert_eq!(diffed[1].id, "002_c3d4");
        assert_eq!(diffed[1].text, "第二句");
        assert_eq!(diffed[1].status, SentenceStatus::Pending);
    }

    #[test]
    fn prefers_sentence_style_instruction_for_mimo_basic() {
        assert_eq!(
            resolve_performance_prompt(ProviderId::Mimo, TtsMode::Basic, "激昂", "平缓"),
            "激昂"
        );
        assert_eq!(
            resolve_performance_prompt(ProviderId::Mimo, TtsMode::Basic, "  ", "平缓"),
            "平缓"
        );
        assert_eq!(
            resolve_performance_prompt(ProviderId::FishAudio, TtsMode::Basic, "激昂", "平缓"),
            "平缓"
        );
    }

    #[test]
    fn custom_audio_formats_require_matching_model_and_base_url() {
        use crate::models::{AudioFormatTestResult, CapabilityMapping, CapabilityMappings};
        use std::collections::HashMap;

        let mut format_tests = HashMap::new();
        format_tests.insert(
            AudioFormat::Mp3,
            AudioFormatTestResult {
                supported: true,
                tested_at: 1,
                model_id: "tts-1".into(),
                base_url: "https://example.test/v1/audio/speech".into(),
                error: None,
            },
        );
        let config = ApiConfig {
            id: "custom-1".into(),
            name: "Custom".into(),
            provider: ProviderId::Custom,
            base_url: "https://example.test/v1/audio/speech".into(),
            created_at: 1,
            capabilities: CapabilityMappings {
                basic: CapabilityMapping {
                    enabled: true,
                    model_id: "tts-1".into(),
                    format_tests,
                },
                voice_design: CapabilityMapping {
                    enabled: false,
                    model_id: String::new(),
                    format_tests: HashMap::new(),
                },
                voice_clone: CapabilityMapping {
                    enabled: false,
                    model_id: String::new(),
                    format_tests: HashMap::new(),
                },
            },
            voices: vec![],
        };

        assert_eq!(
            get_available_audio_formats(Some(&config), TtsMode::Basic),
            vec![AudioFormat::Mp3]
        );
        assert_eq!(
            resolve_audio_format(Some(&config), TtsMode::Basic, AudioFormat::Wav),
            AudioFormat::Mp3
        );

        let mut stale_model = config.clone();
        stale_model.capabilities.basic.model_id = "tts-2".into();
        assert!(get_available_audio_formats(Some(&stale_model), TtsMode::Basic).is_empty());
        assert_eq!(default_audio_format(ProviderId::Custom), AudioFormat::Mp3);
    }

    #[test]
    fn diff_script_items_preserves_audio_only_when_text_and_style_match() {
        use crate::models::SentenceStatus;

        let existing = vec![
            Sentence {
                id: "001_a".into(),
                text: "第一句".into(),
                style_instruction: "开心".into(),
                status: SentenceStatus::Completed,
                audio_path: Some("/tmp/1.wav".into()),
                audio_history: vec![],
                duration: Some(1.5),
                error_message: None,
            },
            Sentence {
                id: "002_b".into(),
                text: "第二句".into(),
                style_instruction: "平稳".into(),
                status: SentenceStatus::Completed,
                audio_path: Some("/tmp/2.wav".into()),
                audio_history: vec![],
                duration: Some(2.0),
                error_message: None,
            },
        ];

        let items = vec![
            ScriptLineInput {
                text: "第一句".into(),
                style_instruction: Some("开心".into()),
            },
            ScriptLineInput {
                text: "第二句".into(),
                style_instruction: Some("热情".into()),
            },
            ScriptLineInput {
                text: "   ".into(),
                style_instruction: None,
            },
            ScriptLineInput {
                text: "第三句".into(),
                style_instruction: Some("收尾".into()),
            },
        ];

        let diffed = diff_script_items(&existing, &items);
        assert_eq!(diffed.len(), 3);
        assert_eq!(diffed[0].status, SentenceStatus::Completed);
        assert_eq!(diffed[0].duration, Some(1.5));
        assert_eq!(diffed[1].id, "002_b");
        assert_eq!(diffed[1].style_instruction, "热情");
        assert_eq!(diffed[1].status, SentenceStatus::Pending);
        assert_eq!(diffed[2].text, "第三句");
        assert_eq!(diffed[2].style_instruction, "收尾");
    }
}
