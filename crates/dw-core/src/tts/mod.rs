pub mod providers;

use std::time::{SystemTime, UNIX_EPOCH};

use crate::audio::{audio_duration_seconds, build_voice_clone_data_uri};
use crate::models::{ProviderId, TtsMode, TtsParams, TtsResult};
use crate::paths::{sanitize_filename, StoragePaths};
use crate::tts::providers::request_speech;

fn load_voice_clone_audio(
    paths: &StoragePaths,
    params: &TtsParams,
) -> Result<Option<String>, String> {
    if params.mode != TtsMode::VoiceClone {
        return Ok(None);
    }
    let Some(ref path) = params.voice_clone_path else {
        return Ok(None);
    };
    if path.is_empty() {
        return Ok(None);
    }
    let safe_path = paths.is_in_audio_dir(path)?;
    Ok(Some(build_voice_clone_data_uri(&safe_path)?))
}

pub fn validate_tts_params(params: &TtsParams) -> Result<(), String> {
    if params.model.trim().is_empty() {
        return Err("Model ID is required".into());
    }
    if params.mode == TtsMode::VoiceDesign && params.voice_design_prompt.trim().is_empty() {
        return Err("Voice design description is required".into());
    }
    if params.mode == TtsMode::VoiceClone
        && params
            .voice_clone_path
            .as_deref()
            .unwrap_or_default()
            .trim()
            .is_empty()
    {
        return Err("Select a WAV or MP3 voice sample before generating".into());
    }
    if matches!(params.provider, ProviderId::FishAudio | ProviderId::Custom)
        && params.mode != TtsMode::Basic
    {
        return Err("This provider currently supports basic TTS configurations only".into());
    }
    if params.mode == TtsMode::Basic && params.voice.trim().is_empty() {
        return Err("Voice ID is required for basic TTS".into());
    }
    Ok(())
}

pub async fn generate_sentence_audio(
    paths: &StoragePaths,
    sentence_id: &str,
    text: &str,
    params: &TtsParams,
    project: Option<&str>,
) -> Result<TtsResult, String> {
    generate_with_policy(
        paths,
        sentence_id,
        text,
        params,
        project,
        false,
        |_, _, _| {},
    )
    .await
}

pub(crate) async fn generate_with_policy(
    paths: &StoragePaths,
    sentence_id: &str,
    text: &str,
    params: &TtsParams,
    project: Option<&str>,
    retry: bool,
    on_error: impl Fn(&providers::SpeechError, u32, Option<std::time::Duration>),
) -> Result<TtsResult, String> {
    if text.trim().is_empty() {
        return Err("Text is empty".into());
    }
    if params.base_url.trim().is_empty() || params.api_key.trim().is_empty() {
        return Err("Missing baseUrl or apiKey — configure them in Settings".into());
    }
    validate_tts_params(params)?;

    let audio_dir = match project.map(str::trim).filter(|p| !p.is_empty()) {
        Some(proj) => {
            let dir = paths.project_audio_dir(proj)?;
            std::fs::create_dir_all(&dir)
                .map_err(|e| format!("Failed to create project directory: {e}"))?;
            dir
        }
        None => paths.ensure_audio_dir()?,
    };

    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let file_name = format!(
        "{}_{}.{}",
        sanitize_filename(sentence_id),
        timestamp,
        params.audio_format.extension()
    );
    let file_path = audio_dir.join(&file_name);

    let voice_audio_data_uri = load_voice_clone_audio(paths, params)?;
    let bytes = providers::request_with_retries(
        params,
        text,
        voice_audio_data_uri.as_deref(),
        retry,
        on_error,
    )
    .await?;

    std::fs::write(&file_path, &bytes)
        .map_err(|e| format!("Failed to write audio file: {file_path:?} -> {e}"))?;

    let duration = audio_duration_seconds(params.audio_format.as_str(), &bytes);
    Ok(TtsResult {
        audio_path: file_path.to_string_lossy().to_string(),
        duration,
    })
}

pub async fn test_tts(paths: &StoragePaths, params: &TtsParams) -> Result<(), String> {
    if params.base_url.trim().is_empty() || params.api_key.trim().is_empty() {
        return Err("Missing baseUrl or apiKey".into());
    }
    validate_tts_params(params)?;
    let voice_audio_data_uri = load_voice_clone_audio(paths, params)?;
    let _bytes = request_speech(params, "test", voice_audio_data_uri.as_deref()).await?;
    Ok(())
}

pub async fn preview_voice_clone(
    paths: &StoragePaths,
    text: &str,
    params: &TtsParams,
) -> Result<TtsResult, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Preview text is empty".into());
    }
    if params.mode != TtsMode::VoiceClone {
        return Err("Voice clone preview requires voice-clone mode".into());
    }
    if params.base_url.trim().is_empty() || params.api_key.trim().is_empty() {
        return Err("Missing baseUrl or apiKey — configure them in Settings".into());
    }
    validate_tts_params(params)?;
    let voice_audio_data_uri = load_voice_clone_audio(paths, params)?;
    let bytes = request_speech(params, text, voice_audio_data_uri.as_deref()).await?;
    write_preview_file(paths, "clone_preview", params, &bytes)
}

pub async fn preview_voice(
    paths: &StoragePaths,
    text: &str,
    params: &TtsParams,
) -> Result<TtsResult, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("Preview text is empty".into());
    }
    if params.mode == TtsMode::VoiceClone {
        return Err("Use the voice clone preview command for voice-clone mode".into());
    }
    if params.base_url.trim().is_empty() || params.api_key.trim().is_empty() {
        return Err("Missing baseUrl or apiKey — configure them in Settings".into());
    }
    validate_tts_params(params)?;
    let bytes = request_speech(params, text, None).await?;
    write_preview_file(paths, "voice_preview", params, &bytes)
}

fn write_preview_file(
    paths: &StoragePaths,
    prefix: &str,
    params: &TtsParams,
    bytes: &[u8],
) -> Result<TtsResult, String> {
    let preview_dir = paths.voice_previews_dir()?;
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    let file_name = format!("{prefix}_{timestamp}.{}", params.audio_format.extension());
    let file_path = preview_dir.join(&file_name);
    std::fs::write(&file_path, bytes)
        .map_err(|e| format!("Failed to write preview audio file: {file_path:?} -> {e}"))?;
    let duration = audio_duration_seconds(params.audio_format.as_str(), bytes);
    Ok(TtsResult {
        audio_path: file_path.to_string_lossy().to_string(),
        duration,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::{AudioFormat, ProviderId};

    fn params(mode: TtsMode) -> TtsParams {
        TtsParams {
            provider: ProviderId::Mimo,
            base_url: "https://example.test/v1".into(),
            api_key: "test-key".into(),
            model: "mimo-v2.5-tts".into(),
            mode,
            voice: "冰糖".into(),
            voice_design_prompt: "warm".into(),
            voice_clone_path: Some("/tmp/not-a-real-sample.wav".into()),
            performance_prompt: String::new(),
            audio_format: AudioFormat::Wav,
        }
    }

    fn paths() -> StoragePaths {
        StoragePaths::with_dirs(std::env::temp_dir().join("dw-preview-mode-test"), None)
    }

    #[test]
    fn preview_commands_reject_the_wrong_mode_before_synthesis() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let voice_err = preview_voice(&paths(), "  hello  ", &params(TtsMode::VoiceClone))
                .await
                .expect_err("basic/design preview must reject voice-clone mode");
            assert!(
                voice_err.contains("voice clone preview"),
                "lost mode check: {voice_err}"
            );

            let clone_err = preview_voice_clone(&paths(), " hello ", &params(TtsMode::Basic))
                .await
                .expect_err("clone preview must reject other modes");
            assert!(
                clone_err.contains("voice-clone mode"),
                "lost mode check: {clone_err}"
            );

            let blank = preview_voice(&paths(), "   ", &params(TtsMode::Basic))
                .await
                .expect_err("blank preview text must be rejected");
            assert!(blank.contains("empty"), "{blank}");
        });
    }
}
