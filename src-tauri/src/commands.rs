use std::sync::Mutex;

use dw_core::audio;
use dw_core::credentials;
use dw_core::models::{
    LegacyFrontendSnapshot, Project, Settings, TtsParams, TtsResult, VoiceCloneSample,
    VoiceDesignPreset, VoiceSampleResult,
};
use dw_core::tts;
use dw_core::{DraftWhisperEngine, SyncServerHandle};
use serde::Serialize;
use tauri::State;

use crate::agent_install;

pub struct AppState {
    pub engine: DraftWhisperEngine,
    pub sync_handle: Mutex<Option<SyncServerHandle>>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AgentIntegrationInfo {
    pub cli_binary_path: String,
    pub cli_binary_exists: bool,
    pub installed_cli_path: String,
    pub cli_installed: bool,
    pub cli_in_path: bool,
    pub data_dir: String,
    pub skill_path: String,
    pub sync_active: bool,
    pub setup_prompt_zh: String,
    pub setup_prompt_en: String,
}

async fn run_blocking<T, F>(task: F) -> Result<T, String>
where
    T: Send + 'static,
    F: FnOnce() -> Result<T, String> + Send + 'static,
{
    tokio::task::spawn_blocking(task)
        .await
        .map_err(|e| format!("Background task failed: {e}"))?
}

fn build_agent_info(
    engine: &DraftWhisperEngine,
    sync_active: bool,
) -> Result<AgentIntegrationInfo, String> {
    let data_dir = engine.paths().data_dir()?.to_string_lossy().to_string();
    let skill_path = agent_install::ensure_local_skill_file(engine.paths())?
        .to_string_lossy()
        .to_string();

    let (cli_binary_path, cli_binary_exists) = agent_install::resolve_bundled_cli_binary();
    let installed_path = agent_install::resolve_installed_cli_path()?;
    let installed_cli_path = installed_path.to_string_lossy().to_string();
    let cli_installed =
        agent_install::is_cli_installed(&installed_path, &cli_binary_path, cli_binary_exists);
    let cli_in_path = installed_path
        .parent()
        .is_some_and(agent_install::is_dir_in_path);

    let preferred_cmd = if cli_installed && cli_in_path {
        "draft-whisper".to_string()
    } else if cli_installed {
        installed_cli_path.clone()
    } else if cli_binary_exists {
        cli_binary_path.clone()
    } else {
        "draft-whisper".to_string()
    };

    let setup_prompt_zh =
        agent_install::build_setup_prompt_zh(&preferred_cmd, &skill_path, cli_in_path);
    let setup_prompt_en =
        agent_install::build_setup_prompt_en(&preferred_cmd, &skill_path, cli_in_path);

    Ok(AgentIntegrationInfo {
        cli_binary_path,
        cli_binary_exists,
        installed_cli_path,
        cli_installed,
        cli_in_path,
        data_dir,
        skill_path,
        sync_active,
        setup_prompt_zh,
        setup_prompt_en,
    })
}

// --- TTS & Audio Commands ---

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
    tts::preview_voice_clone(state.engine.paths(), &text, &params).await
}

#[tauri::command]
pub async fn tts_read_audio(path: String, state: State<'_, AppState>) -> Result<String, String> {
    let paths = state.engine.paths().clone();
    run_blocking(move || audio::read_audio_base64(&paths, &path)).await
}

#[tauri::command]
pub async fn tts_delete_audio_files(
    paths: Vec<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    let storage_paths = state.engine.paths().clone();
    run_blocking(move || audio::delete_audio_files(&storage_paths, &paths)).await
}

#[tauri::command]
pub async fn save_voice_sample(
    source_path: String,
    sample_id: String,
    state: State<'_, AppState>,
) -> Result<VoiceSampleResult, String> {
    let paths = state.engine.paths().clone();
    run_blocking(move || audio::save_voice_sample(&paths, &source_path, &sample_id)).await
}

#[tauri::command]
pub async fn delete_voice_sample(path: String, state: State<'_, AppState>) -> Result<(), String> {
    let paths = state.engine.paths().clone();
    run_blocking(move || audio::delete_voice_sample(&paths, &path)).await
}

// --- Projects ---

#[tauri::command]
pub async fn tts_list_projects(state: State<'_, AppState>) -> Result<Vec<String>, String> {
    let engine = state.engine.clone();
    run_blocking(move || engine.list_project_names()).await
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
pub async fn save_api_key(config_id: String, api_key: String) -> Result<(), String> {
    run_blocking(move || credentials::save_api_key(&config_id, &api_key)).await
}

#[tauri::command]
pub async fn load_api_key(config_id: String) -> Result<Option<String>, String> {
    run_blocking(move || credentials::load_api_key(&config_id)).await
}

#[tauri::command]
pub async fn delete_api_key(config_id: String) -> Result<(), String> {
    run_blocking(move || credentials::delete_api_key(&config_id)).await
}

#[tauri::command]
pub async fn migrate_legacy_api_key(config_id: String) -> Result<Option<String>, String> {
    run_blocking(move || credentials::migrate_legacy_api_key(&config_id)).await
}

// --- Core JSON Storage & AI-Native CLI Integration Commands ---

#[tauri::command]
pub async fn dw_get_settings(state: State<'_, AppState>) -> Result<Settings, String> {
    let engine = state.engine.clone();
    run_blocking(move || engine.get_settings()).await
}

#[tauri::command]
pub async fn dw_save_settings(
    settings: Settings,
    state: State<'_, AppState>,
) -> Result<Settings, String> {
    state.engine.save_settings(settings).await
}

#[tauri::command]
pub async fn dw_get_project(
    project: Option<String>,
    state: State<'_, AppState>,
) -> Result<Project, String> {
    let engine = state.engine.clone();
    run_blocking(move || engine.get_project(project.as_deref())).await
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
pub async fn dw_list_voice_designs(
    state: State<'_, AppState>,
) -> Result<Vec<VoiceDesignPreset>, String> {
    let engine = state.engine.clone();
    run_blocking(move || engine.list_voice_designs()).await
}

#[tauri::command]
pub async fn dw_save_voice_designs(
    designs: Vec<VoiceDesignPreset>,
    state: State<'_, AppState>,
) -> Result<Vec<VoiceDesignPreset>, String> {
    state.engine.save_voice_designs(&designs).await
}

#[tauri::command]
pub async fn dw_list_voice_samples(
    state: State<'_, AppState>,
) -> Result<Vec<VoiceCloneSample>, String> {
    let engine = state.engine.clone();
    run_blocking(move || engine.list_voice_samples()).await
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

#[tauri::command]
pub async fn dw_count_api_config_references(
    config_id: String,
    state: State<'_, AppState>,
) -> Result<usize, String> {
    let engine = state.engine.clone();
    run_blocking(move || engine.count_api_config_references(&config_id)).await
}

#[tauri::command]
pub async fn dw_reassign_api_config_references(
    deleted_config_id: String,
    replacement_config_id: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .engine
        .reassign_api_config_references(&deleted_config_id, replacement_config_id)
        .await
}

#[tauri::command]
pub async fn dw_clear_voice_sample_references(
    file_path: String,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state.engine.clear_voice_sample_references(&file_path).await
}

#[tauri::command]
pub async fn dw_clear_voice_resource_references(
    kind: String,
    resource_id: String,
    fallback_path: Option<String>,
    state: State<'_, AppState>,
) -> Result<(), String> {
    state
        .engine
        .clear_voice_resource_references(&kind, &resource_id, fallback_path.as_deref())
        .await
}

#[tauri::command]
pub async fn dw_get_agent_info(state: State<'_, AppState>) -> Result<AgentIntegrationInfo, String> {
    let sync_active = state
        .sync_handle
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false);
    let engine = state.engine.clone();
    run_blocking(move || build_agent_info(&engine, sync_active)).await
}

#[tauri::command]
pub async fn dw_install_cli(state: State<'_, AppState>) -> Result<AgentIntegrationInfo, String> {
    let sync_active = state
        .sync_handle
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false);
    let engine = state.engine.clone();
    run_blocking(move || {
        agent_install::install_cli_binary()?;
        build_agent_info(&engine, sync_active)
    })
    .await
}

#[tauri::command]
pub async fn dw_uninstall_cli(state: State<'_, AppState>) -> Result<AgentIntegrationInfo, String> {
    let sync_active = state
        .sync_handle
        .lock()
        .map(|guard| guard.is_some())
        .unwrap_or(false);
    let engine = state.engine.clone();
    run_blocking(move || {
        agent_install::uninstall_cli_binary()?;
        build_agent_info(&engine, sync_active)
    })
    .await
}
