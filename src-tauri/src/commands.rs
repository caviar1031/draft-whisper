use std::sync::Mutex;

use dw_core::audio;
use dw_core::credentials;
use dw_core::models::{
    LegacyFrontendSnapshot, Project, Settings, TtsParams, TtsResult, VoiceCloneSample,
    VoiceDesignPreset, VoiceSampleResult,
};
use dw_core::tts;
use dw_core::{DraftWhisperEngine, SyncServerHandle};
use dw_mcp::HttpMcpHandle;
use serde::Serialize;
use tauri::State;

use crate::mcp_install;

pub struct AppState {
    pub engine: DraftWhisperEngine,
    pub sync_handle: Mutex<Option<SyncServerHandle>>,
    pub http_mcp_handle: Mutex<Option<HttpMcpHandle>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct McpConnectionInfo {
    pub http_url: Option<String>,
    pub binary_path: String,
    pub binary_exists: bool,
    pub data_dir: String,
    pub skill_path: String,
    pub sync_active: bool,
    pub setup_prompt_zh: String,
    pub setup_prompt_en: String,
}

// --- Legacy-compatible TTS & Audio Commands ---

#[tauri::command]
pub async fn tts_generate(
    sentence_id: String,
    text: String,
    params: TtsParams,
    project: Option<String>,
    state: State<'_, AppState>,
) -> Result<TtsResult, String> {
    tts::generate_sentence_audio(
        state.engine.paths(),
        &sentence_id,
        &text,
        &params,
        project.as_deref(),
    )
    .await
}

#[tauri::command]
pub async fn tts_test(params: TtsParams, state: State<'_, AppState>) -> Result<(), String> {
    tts::test_tts(state.engine.paths(), &params).await
}

#[tauri::command]
pub async fn tts_preview_voice(
    text: String,
    params: TtsParams,
    state: State<'_, AppState>,
) -> Result<TtsResult, String> {
    tts::preview_voice(state.engine.paths(), &text, &params).await
}

#[tauri::command]
pub async fn tts_preview_voice_clone(
    text: String,
    params: TtsParams,
    state: State<'_, AppState>,
) -> Result<TtsResult, String> {
    tts::preview_voice(state.engine.paths(), &text, &params).await
}

#[tauri::command]
pub fn tts_read_audio(path: String, state: State<'_, AppState>) -> Result<String, String> {
    audio::read_audio_base64(state.engine.paths(), &path)
}

#[tauri::command]
pub fn tts_delete_audio_files(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    audio::delete_audio_files(state.engine.paths(), &paths)
}

#[tauri::command]
pub fn save_voice_sample(
    source_path: String,
    sample_id: String,
    state: State<'_, AppState>,
) -> Result<VoiceSampleResult, String> {
    audio::save_voice_sample(state.engine.paths(), &source_path, &sample_id)
}

#[tauri::command]
pub fn delete_voice_sample(path: String, state: State<'_, AppState>) -> Result<(), String> {
    audio::delete_voice_sample(state.engine.paths(), &path)
}

// --- Projects ---

#[tauri::command]
pub fn tts_list_projects(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    state.engine.list_project_names()
}

#[tauri::command]
pub async fn tts_create_project(
    name: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    state.engine.create_project(&name, None).await
}

#[tauri::command]
pub async fn tts_delete_project(
    name: String,
    state: State<'_, AppState>,
) -> Result<Vec<String>, String> {
    state.engine.delete_project(&name).await
}

// --- Credentials ---

#[tauri::command]
pub fn save_api_key(config_id: String, api_key: String) -> Result<(), String> {
    credentials::save_api_key(&config_id, &api_key)
}

#[tauri::command]
pub fn load_api_key(config_id: String) -> Result<Option<String>, String> {
    credentials::load_api_key(&config_id)
}

#[tauri::command]
pub fn delete_api_key(config_id: String) -> Result<(), String> {
    credentials::delete_api_key(&config_id)
}

#[tauri::command]
pub fn migrate_legacy_api_key(config_id: String) -> Result<Option<String>, String> {
    credentials::migrate_legacy_api_key(&config_id)
}

// --- Core JSON Storage & MCP Info Commands ---

#[tauri::command]
pub fn dw_get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    state.engine.get_settings()
}

#[tauri::command]
pub async fn dw_save_settings(
    settings: Settings,
    state: State<'_, AppState>,
) -> Result<Settings, String> {
    state.engine.save_settings(settings).await
}

#[tauri::command]
pub fn dw_get_project(
    project: Option<String>,
    state: State<'_, AppState>,
) -> Result<Project, String> {
    state.engine.get_project(project.as_deref())
}

#[tauri::command]
pub async fn dw_save_project(
    project_name: Option<String>,
    project: Project,
    state: State<'_, AppState>,
) -> Result<Project, String> {
    state
        .engine
        .save_project(project_name.as_deref(), project)
        .await
}

#[tauri::command]
pub fn dw_list_voice_designs(
    state: State<'_, AppState>,
) -> Result<Vec<VoiceDesignPreset>, String> {
    state.engine.list_voice_designs()
}

#[tauri::command]
pub async fn dw_save_voice_designs(
    designs: Vec<VoiceDesignPreset>,
    state: State<'_, AppState>,
) -> Result<Vec<VoiceDesignPreset>, String> {
    state.engine.save_voice_designs(&designs).await
}

#[tauri::command]
pub fn dw_list_voice_samples(state: State<'_, AppState>) -> Result<Vec<VoiceCloneSample>, String> {
    state.engine.list_voice_samples()
}

#[tauri::command]
pub async fn dw_save_voice_samples(
    samples: Vec<VoiceCloneSample>,
    state: State<'_, AppState>,
) -> Result<Vec<VoiceCloneSample>, String> {
    state.engine.save_voice_samples(&samples).await
}

#[tauri::command]
pub async fn dw_migrate_legacy_storage(
    snapshot: LegacyFrontendSnapshot,
    state: State<'_, AppState>,
) -> Result<bool, String> {
    state.engine.migrate_legacy_snapshot(snapshot).await
}

fn resolve_mcp_binary() -> (String, bool) {
    let bin_name = if cfg!(target_os = "windows") {
        "draft-whisper-mcp.exe"
    } else {
        "draft-whisper-mcp"
    };
    if let Some(found) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(bin_name)))
        .filter(|candidate| candidate.exists())
    {
        return (found.to_string_lossy().to_string(), true);
    }
    (bin_name.to_string(), false)
}

#[tauri::command]
pub fn dw_get_mcp_info(state: State<'_, AppState>) -> Result<McpConnectionInfo, String> {
    let data_dir = state
        .engine
        .paths()
        .data_dir()?
        .to_string_lossy()
        .to_string();
    let skill_path = mcp_install::ensure_local_skill_file(state.engine.paths())?
        .to_string_lossy()
        .to_string();
    let sync_active = state
        .sync_handle
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false);
    let http_url = state
        .http_mcp_handle
        .lock()
        .ok()
        .and_then(|guard| guard.as_ref().map(|h| h.url.clone()));

    let (binary_path, binary_exists) = resolve_mcp_binary();
    let effective_url = http_url
        .clone()
        .unwrap_or_else(|| format!("http://127.0.0.1:{}/mcp", dw_mcp::DEFAULT_HTTP_MCP_PORT));
    let bin_opt = binary_exists.then_some(binary_path.as_str());

    let setup_prompt_zh = mcp_install::build_setup_prompt_zh(&effective_url, bin_opt, &skill_path);
    let setup_prompt_en = mcp_install::build_setup_prompt_en(&effective_url, bin_opt, &skill_path);

    Ok(McpConnectionInfo {
        http_url,
        binary_path,
        binary_exists,
        data_dir,
        skill_path,
        sync_active,
        setup_prompt_zh,
        setup_prompt_en,
    })
}
