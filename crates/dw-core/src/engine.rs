use std::sync::Arc;

use tokio::sync::Semaphore;

use crate::audio::{delete_audio_files, retain_recent_audio_versions};
use crate::catalog::{
    diff_script_sentences, generate_sentence_id, parse_script_lines, resolve_audio_format,
    resolve_capability, resolve_performance_prompt, resolve_project_voice_resources,
    resolve_voice_for_api_config,
};
use crate::credentials;
use crate::models::{
    ApiConfig, ApiConfigPublicView, AudioVersion, GenerationBatchResult, GenerationSentenceResult,
    LegacyFrontendSnapshot, Project, ProjectConfigPatch, ProjectSummary, Sentence, SentenceStatus,
    Settings, TtsMode, TtsParams, VoiceCloneSample, VoiceDesignPreset,
};
use crate::paths::StoragePaths;
use crate::storage::{now_millis, JsonStore};
use crate::sync::{notify_running_app, CoreEvent};
use crate::tts;

/// Unified application engine shared by both the Tauri desktop app and the MCP server.
#[derive(Clone)]
pub struct DraftWhisperEngine {
    store: JsonStore,
    notify_external_app: bool,
    event_hook: Option<Arc<dyn Fn(CoreEvent) + Send + Sync>>,
}

impl DraftWhisperEngine {
    pub fn new(paths: StoragePaths) -> Self {
        Self {
            store: JsonStore::new(paths),
            notify_external_app: false,
            event_hook: None,
        }
    }

    /// Enable notifying a running desktop app via local sync socket (used by `dw-mcp`).
    pub fn with_external_app_sync(mut self, enabled: bool) -> Self {
        self.notify_external_app = enabled;
        self
    }

    /// Attach an in-process event callback (used by `src-tauri` to emit Tauri events).
    pub fn with_event_hook<F>(mut self, hook: F) -> Self
    where
        F: Fn(CoreEvent) + Send + Sync + 'static,
    {
        self.event_hook = Some(Arc::new(hook));
        self
    }

    pub fn store(&self) -> &JsonStore {
        &self.store
    }

    pub fn paths(&self) -> &StoragePaths {
        self.store.paths()
    }

    async fn emit(&self, event: CoreEvent) {
        if let Some(ref hook) = self.event_hook {
            hook(event.clone());
        }
        if self.notify_external_app {
            notify_running_app(&self.store, &event).await;
        }
    }

    // --- Settings & API Configs ---

    pub fn get_settings(&self) -> Result<Settings, String> {
        self.store.load_settings()
    }

    pub async fn save_settings(&self, settings: Settings) -> Result<Settings, String> {
        let saved = self.store.save_settings(settings)?;
        self.emit(CoreEvent::SettingsUpdated).await;
        Ok(saved)
    }

    pub fn list_api_configs_public(&self) -> Result<Vec<ApiConfigPublicView>, String> {
        let settings = self.store.load_settings()?;
        let default_id = settings.default_api_config_id.as_deref();
        let mut views = Vec::with_capacity(settings.api_configs.len());
        for config in settings.api_configs {
            let has_api_key = credentials::load_api_key(&config.id)
                .ok()
                .flatten()
                .map(|k| !k.trim().is_empty())
                .unwrap_or(false);
            let is_default = default_id == Some(config.id.as_str());
            views.push(ApiConfigPublicView {
                id: config.id,
                name: config.name,
                provider: config.provider,
                base_url: config.base_url,
                created_at: config.created_at,
                capabilities: config.capabilities,
                voices: config.voices,
                has_api_key,
                is_default,
            });
        }
        Ok(views)
    }

    // --- Voice Resources ---

    pub fn list_voice_designs(&self) -> Result<Vec<VoiceDesignPreset>, String> {
        self.store.load_voice_designs()
    }

    pub async fn save_voice_designs(
        &self,
        designs: &[VoiceDesignPreset],
    ) -> Result<Vec<VoiceDesignPreset>, String> {
        let saved = self.store.save_voice_designs(designs)?;
        self.emit(CoreEvent::VoiceResourcesUpdated).await;
        Ok(saved)
    }

    pub fn list_voice_samples(&self) -> Result<Vec<VoiceCloneSample>, String> {
        self.store.load_voice_samples()
    }

    pub async fn save_voice_samples(
        &self,
        samples: &[VoiceCloneSample],
    ) -> Result<Vec<VoiceCloneSample>, String> {
        let saved = self.store.save_voice_samples(samples)?;
        self.emit(CoreEvent::VoiceResourcesUpdated).await;
        Ok(saved)
    }

    // --- Projects ---

    pub fn list_project_names(&self) -> Result<Vec<String>, String> {
        self.store.list_project_names()
    }

    pub fn list_project_summaries(&self) -> Result<Vec<ProjectSummary>, String> {
        self.store.list_project_summaries()
    }

    pub fn get_project(&self, project: Option<&str>) -> Result<Project, String> {
        let mut proj = self.store.load_project(project)?;
        let settings = self.store.load_settings()?;
        if proj.api_config_id.is_none() {
            proj.api_config_id = settings.default_api_config_id.clone();
            proj.voice_configs.basic.voice = resolve_voice_for_api_config(
                proj.api_config_id.as_deref(),
                &proj.voice_configs.basic.voice,
                &settings.api_configs,
            );
        }
        Ok(proj)
    }

    pub async fn create_project(
        &self,
        name: &str,
        patch: Option<ProjectConfigPatch>,
    ) -> Result<Vec<String>, String> {
        let settings = self.store.load_settings()?;
        let mut initial = Project {
            api_config_id: settings.default_api_config_id.clone(),
            ..Project::default()
        };
        initial.voice_configs.basic.voice = resolve_voice_for_api_config(
            initial.api_config_id.as_deref(),
            &initial.voice_configs.basic.voice,
            &settings.api_configs,
        );
        if let Some(patch) = patch {
            apply_project_config_patch(&mut initial, &patch, &settings.api_configs)?;
        }
        let names = self.store.create_project(name, Some(initial))?;
        self.emit(CoreEvent::ProjectsListUpdated).await;
        Ok(names)
    }

    pub async fn delete_project(&self, name: &str) -> Result<Vec<String>, String> {
        let names = self.store.delete_project(name)?;
        self.emit(CoreEvent::ProjectsListUpdated).await;
        Ok(names)
    }

    pub async fn save_project(
        &self,
        project_name: Option<&str>,
        project: Project,
    ) -> Result<Project, String> {
        let saved = self.store.save_project(project_name, project)?;
        self.emit(CoreEvent::ProjectUpdated {
            project: project_name.map(str::to_string),
            revision: saved.revision,
        })
        .await;
        Ok(saved)
    }

    pub async fn configure_project(
        &self,
        project_name: Option<&str>,
        patch: ProjectConfigPatch,
    ) -> Result<Project, String> {
        let settings = self.store.load_settings()?;
        let updated = self.store.update_project(project_name, |project| {
            apply_project_config_patch(project, &patch, &settings.api_configs)
        })?;
        self.emit(CoreEvent::ProjectUpdated {
            project: project_name.map(str::to_string),
            revision: updated.revision,
        })
        .await;
        Ok(updated)
    }

    // --- Script & Sentence Mutations ---

    pub async fn import_script(
        &self,
        project_name: Option<&str>,
        script: &str,
        replace_all: bool,
    ) -> Result<Project, String> {
        let lines = parse_script_lines(script);
        let updated = self.store.update_project(project_name, |project| {
            if replace_all || project.sentences.is_empty() {
                project.sentences = lines
                    .iter()
                    .enumerate()
                    .map(|(i, text)| Sentence {
                        id: generate_sentence_id(i, text),
                        text: text.clone(),
                        style_instruction: String::new(),
                        status: SentenceStatus::Pending,
                        audio_path: None,
                        audio_history: Vec::new(),
                        duration: None,
                        error_message: None,
                    })
                    .collect();
            } else {
                project.sentences = diff_script_sentences(&project.sentences, &lines);
            }
            Ok(())
        })?;
        self.emit(CoreEvent::ProjectUpdated {
            project: project_name.map(str::to_string),
            revision: updated.revision,
        })
        .await;
        Ok(updated)
    }

    pub async fn add_sentence(
        &self,
        project_name: Option<&str>,
        text: &str,
        style_instruction: Option<&str>,
        index: Option<usize>,
    ) -> Result<(Project, Sentence), String> {
        let trimmed = text.trim();
        if trimmed.is_empty() {
            return Err("Sentence text cannot be empty".into());
        }
        let mut created_sentence: Option<Sentence> = None;
        let updated = self.store.update_project(project_name, |project| {
            let insert_at = index
                .map(|idx| idx.min(project.sentences.len()))
                .unwrap_or(project.sentences.len());
            let sentence = Sentence {
                id: generate_sentence_id(insert_at, trimmed),
                text: trimmed.to_string(),
                style_instruction: style_instruction.unwrap_or_default().trim().to_string(),
                status: SentenceStatus::Pending,
                audio_path: None,
                audio_history: Vec::new(),
                duration: None,
                error_message: None,
            };
            created_sentence = Some(sentence.clone());
            project.sentences.insert(insert_at, sentence);
            Ok(())
        })?;
        self.emit(CoreEvent::ProjectUpdated {
            project: project_name.map(str::to_string),
            revision: updated.revision,
        })
        .await;
        Ok((updated, created_sentence.unwrap()))
    }

    pub async fn update_sentence(
        &self,
        project_name: Option<&str>,
        sentence_id: &str,
        text: Option<&str>,
        style_instruction: Option<&str>,
    ) -> Result<(Project, Sentence), String> {
        let mut updated_sentence: Option<Sentence> = None;
        let updated = self.store.update_project(project_name, |project| {
            let Some(sentence) = project.sentences.iter_mut().find(|s| s.id == sentence_id) else {
                return Err(format!("Sentence \"{sentence_id}\" not found"));
            };
            let mut changed = false;
            if let Some(new_text) = text {
                let trimmed = new_text.trim();
                if trimmed.is_empty() {
                    return Err("Sentence text cannot be empty".into());
                }
                if sentence.text != trimmed {
                    sentence.text = trimmed.to_string();
                    changed = true;
                }
            }
            if let Some(new_style) = style_instruction {
                let trimmed = new_style.trim();
                if sentence.style_instruction != trimmed {
                    sentence.style_instruction = trimmed.to_string();
                    changed = true;
                }
            }
            if changed {
                sentence.status = SentenceStatus::Pending;
                sentence.error_message = None;
                sentence.duration = None;
            }
            updated_sentence = Some(sentence.clone());
            Ok(())
        })?;
        self.emit(CoreEvent::ProjectUpdated {
            project: project_name.map(str::to_string),
            revision: updated.revision,
        })
        .await;
        Ok((updated, updated_sentence.unwrap()))
    }

    pub async fn delete_sentence(
        &self,
        project_name: Option<&str>,
        sentence_id: &str,
    ) -> Result<Project, String> {
        let updated = self.store.update_project(project_name, |project| {
            let before = project.sentences.len();
            project.sentences.retain(|s| s.id != sentence_id);
            if project.sentences.len() == before {
                return Err(format!("Sentence \"{sentence_id}\" not found"));
            }
            Ok(())
        })?;
        self.emit(CoreEvent::ProjectUpdated {
            project: project_name.map(str::to_string),
            revision: updated.revision,
        })
        .await;
        Ok(updated)
    }

    pub async fn reorder_sentences(
        &self,
        project_name: Option<&str>,
        ordered_ids: &[String],
    ) -> Result<Project, String> {
        let updated = self.store.update_project(project_name, |project| {
            if ordered_ids.len() != project.sentences.len() {
                return Err(format!(
                    "orderedIds length ({}) does not match sentence count ({})",
                    ordered_ids.len(),
                    project.sentences.len()
                ));
            }
            let mut by_id: std::collections::HashMap<String, Sentence> = project
                .sentences
                .drain(..)
                .map(|s| (s.id.clone(), s))
                .collect();
            let mut reordered = Vec::with_capacity(ordered_ids.len());
            for id in ordered_ids {
                let Some(sentence) = by_id.remove(id) else {
                    return Err(format!("Unknown or duplicate sentence ID \"{id}\""));
                };
                reordered.push(sentence);
            }
            project.sentences = reordered;
            Ok(())
        })?;
        self.emit(CoreEvent::ProjectUpdated {
            project: project_name.map(str::to_string),
            revision: updated.revision,
        })
        .await;
        Ok(updated)
    }

    pub fn get_audio_versions(
        &self,
        project_name: Option<&str>,
        sentence_id: &str,
    ) -> Result<(Option<String>, Vec<AudioVersion>), String> {
        let project = self.store.load_project(project_name)?;
        let sentence = project
            .sentences
            .iter()
            .find(|s| s.id == sentence_id)
            .ok_or_else(|| format!("Sentence \"{sentence_id}\" not found"))?;
        Ok((sentence.audio_path.clone(), sentence.audio_history.clone()))
    }

    pub async fn switch_audio_version(
        &self,
        project_name: Option<&str>,
        sentence_id: &str,
        history_index: usize,
    ) -> Result<(Project, Sentence), String> {
        let mut switched: Option<Sentence> = None;
        let updated = self.store.update_project(project_name, |project| {
            let Some(sentence) = project.sentences.iter_mut().find(|s| s.id == sentence_id) else {
                return Err(format!("Sentence \"{sentence_id}\" not found"));
            };
            let Some(version) = sentence.audio_history.get(history_index).cloned() else {
                return Err(format!(
                    "Audio version index {history_index} out of range (count: {})",
                    sentence.audio_history.len()
                ));
            };
            sentence.audio_path = Some(version.audio_path);
            sentence.status = SentenceStatus::Completed;
            sentence.error_message = None;
            sentence.duration = None;
            switched = Some(sentence.clone());
            Ok(())
        })?;
        self.emit(CoreEvent::ProjectUpdated {
            project: project_name.map(str::to_string),
            revision: updated.revision,
        })
        .await;
        Ok((updated, switched.unwrap()))
    }

    // --- TTS Generation (Concurrent Worker Pool) ---

    pub async fn generate_project_audio(
        &self,
        project_name: Option<&str>,
        sentence_ids: Option<Vec<String>>,
        only_pending_or_failed: bool,
    ) -> Result<GenerationBatchResult, String> {
        let settings = self.store.load_settings()?;
        let designs = self.store.load_voice_designs()?;
        let samples = self.store.load_voice_samples()?;
        let project = self.get_project(project_name)?;

        let api_config_id = project
            .api_config_id
            .as_deref()
            .or(settings.default_api_config_id.as_deref())
            .ok_or_else(|| "No API configuration selected for this project".to_string())?;
        let api_config = settings
            .api_configs
            .iter()
            .find(|c| c.id == api_config_id)
            .ok_or_else(|| format!("API configuration \"{api_config_id}\" not found"))?
            .clone();
        let capability = resolve_capability(&api_config, project.mode)
            .ok_or_else(|| {
                format!(
                    "Mode {:?} is not enabled or has no model ID in API config \"{}\"",
                    project.mode, api_config.name
                )
            })?
            .clone();
        let api_key = credentials::load_api_key(&api_config.id)?
            .filter(|k| !k.trim().is_empty())
            .ok_or_else(|| {
                format!(
                    "Missing API key in system keychain for API config \"{}\"",
                    api_config.name
                )
            })?;

        let resources = resolve_project_voice_resources(&project, &designs, &samples);
        let project_perf_prompt = match project.mode {
            TtsMode::Basic => project.voice_configs.basic.performance_prompt.clone(),
            TtsMode::VoiceClone => project.voice_configs.voice_clone.performance_prompt.clone(),
            TtsMode::VoiceDesign => String::new(),
        };
        let audio_format = resolve_audio_format(Some(&api_config), project.mode, project.output_format);
        let base_params = TtsParams {
            provider: api_config.provider,
            base_url: api_config.base_url.clone(),
            api_key,
            model: capability.model_id,
            mode: project.mode,
            voice: if project.mode == TtsMode::Basic {
                project.voice_configs.basic.voice.clone()
            } else {
                String::new()
            },
            voice_design_prompt: resources.voice_design_prompt,
            voice_clone_path: resources.voice_clone_path,
            performance_prompt: project_perf_prompt,
            audio_format,
        };
        tts::validate_tts_params(&base_params)?;

        let target_ids: Vec<String> = match sentence_ids {
            Some(ids) if !ids.is_empty() => ids,
            _ => project
                .sentences
                .iter()
                .filter(|s| {
                    !only_pending_or_failed
                        || matches!(s.status, SentenceStatus::Pending | SentenceStatus::Failed)
                })
                .map(|s| s.id.clone())
                .collect(),
        };

        if target_ids.is_empty() {
            return Ok(GenerationBatchResult {
                project: project_name.map(str::to_string),
                total: 0,
                succeeded: 0,
                failed: 0,
                results: Vec::new(),
            });
        }

        // Mark targets as queued
        let _ = self.store.update_project(project_name, |p| {
            for id in &target_ids {
                if let Some(s) = p.sentences.iter_mut().find(|s| &s.id == id) {
                    s.status = SentenceStatus::Queued;
                    s.error_message = None;
                }
            }
            Ok(())
        })?;
        for id in &target_ids {
            self.emit(CoreEvent::GenerationProgress {
                project: project_name.map(str::to_string),
                sentence_id: id.clone(),
                status: SentenceStatus::Queued,
                audio_path: None,
                error_message: None,
            })
            .await;
        }

        let semaphore = Arc::new(Semaphore::new(settings.concurrency.max(1)));
        let mut handles = Vec::with_capacity(target_ids.len());

        for id in target_ids {
            let permit = semaphore
                .clone()
                .acquire_owned()
                .await
                .map_err(|e| format!("Failed to acquire generation slot: {e}"))?;
            let engine = self.clone();
            let proj_name_owned = project_name.map(str::to_string);
            let params_clone = base_params.clone();
            let provider = api_config.provider;
            let mode = project.mode;

            handles.push(tokio::spawn(async move {
                let _permit = permit;
                let sentence = match engine
                    .store
                    .load_project_raw(proj_name_owned.as_deref())
                    .ok()
                    .and_then(|p| p.sentences.into_iter().find(|s| s.id == id))
                {
                    Some(s) => s,
                    None => {
                        return GenerationSentenceResult {
                            sentence_id: id,
                            status: SentenceStatus::Failed,
                            audio_path: None,
                            error_message: Some("Sentence no longer exists".into()),
                        };
                    }
                };

                let _ = engine.store.update_project(proj_name_owned.as_deref(), |p| {
                    if let Some(s) = p.sentences.iter_mut().find(|s| s.id == id) {
                        s.status = SentenceStatus::Generating;
                    }
                    Ok(())
                });
                engine
                    .emit(CoreEvent::GenerationProgress {
                        project: proj_name_owned.clone(),
                        sentence_id: id.clone(),
                        status: SentenceStatus::Generating,
                        audio_path: None,
                        error_message: None,
                    })
                    .await;

                let mut sentence_params = params_clone;
                sentence_params.performance_prompt = resolve_performance_prompt(
                    provider,
                    mode,
                    &sentence.style_instruction,
                    &sentence_params.performance_prompt,
                );

                match tts::generate_sentence_audio(
                    engine.paths(),
                    &id,
                    &sentence.text,
                    &sentence_params,
                    proj_name_owned.as_deref(),
                )
                .await
                {
                    Ok(result) => {
                        let new_version = AudioVersion {
                            audio_path: result.audio_path.clone(),
                            created_at: now_millis(),
                        };
                        let mut evicted = Vec::new();
                        let updated = engine.store.update_project(proj_name_owned.as_deref(), |p| {
                            if let Some(s) = p.sentences.iter_mut().find(|s| s.id == id) {
                                let mut next_history = s.audio_history.clone();
                                next_history.push(new_version.clone());
                                let (retained, ev) = retain_recent_audio_versions(next_history);
                                evicted = ev;
                                s.status = SentenceStatus::Completed;
                                s.error_message = None;
                                s.audio_path = Some(result.audio_path.clone());
                                s.audio_history = retained;
                            }
                            Ok(())
                        });
                        if !evicted.is_empty() {
                            let _ = delete_audio_files(engine.paths(), &evicted);
                        }
                        if let Ok(proj) = updated {
                            engine
                                .emit(CoreEvent::ProjectUpdated {
                                    project: proj_name_owned.clone(),
                                    revision: proj.revision,
                                })
                                .await;
                        }
                        engine
                            .emit(CoreEvent::GenerationProgress {
                                project: proj_name_owned,
                                sentence_id: id.clone(),
                                status: SentenceStatus::Completed,
                                audio_path: Some(result.audio_path.clone()),
                                error_message: None,
                            })
                            .await;
                        GenerationSentenceResult {
                            sentence_id: id,
                            status: SentenceStatus::Completed,
                            audio_path: Some(result.audio_path),
                            error_message: None,
                        }
                    }
                    Err(error) => {
                        let updated = engine.store.update_project(proj_name_owned.as_deref(), |p| {
                            if let Some(s) = p.sentences.iter_mut().find(|s| s.id == id) {
                                s.status = SentenceStatus::Failed;
                                s.error_message = Some(error.clone());
                            }
                            Ok(())
                        });
                        if let Ok(proj) = updated {
                            engine
                                .emit(CoreEvent::ProjectUpdated {
                                    project: proj_name_owned.clone(),
                                    revision: proj.revision,
                                })
                                .await;
                        }
                        engine
                            .emit(CoreEvent::GenerationProgress {
                                project: proj_name_owned,
                                sentence_id: id.clone(),
                                status: SentenceStatus::Failed,
                                audio_path: None,
                                error_message: Some(error.clone()),
                            })
                            .await;
                        GenerationSentenceResult {
                            sentence_id: id,
                            status: SentenceStatus::Failed,
                            audio_path: None,
                            error_message: Some(error),
                        }
                    }
                }
            }));
        }

        let mut results = Vec::with_capacity(handles.len());
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        for handle in handles {
            match handle.await {
                Ok(res) => {
                    if res.status == SentenceStatus::Completed {
                        succeeded += 1;
                    } else {
                        failed += 1;
                    }
                    results.push(res);
                }
                Err(err) => {
                    failed += 1;
                    results.push(GenerationSentenceResult {
                        sentence_id: String::new(),
                        status: SentenceStatus::Failed,
                        audio_path: None,
                        error_message: Some(format!("Worker panicked: {err}")),
                    });
                }
            }
        }

        Ok(GenerationBatchResult {
            project: project_name.map(str::to_string),
            total: results.len(),
            succeeded,
            failed,
            results,
        })
    }

    // --- One-time Legacy Frontend localStorage Migration ---

    pub async fn migrate_legacy_snapshot(
        &self,
        snapshot: LegacyFrontendSnapshot,
    ) -> Result<bool, String> {
        if self.store.has_settings_file()? {
            return Ok(false);
        }
        if let Some(settings) = snapshot.settings {
            self.store.save_settings(settings)?;
        }
        if !snapshot.voice_designs.is_empty() {
            self.store.save_voice_designs(&snapshot.voice_designs)?;
        }
        if !snapshot.voice_samples.is_empty() {
            self.store.save_voice_samples(&snapshot.voice_samples)?;
        }
        if let Some(default_proj) = snapshot.default_project {
            self.store.save_project(None, default_proj)?;
        }
        for (name, proj) in snapshot.named_projects {
            if crate::paths::validate_project_name(&name).is_ok() {
                self.store.save_project(Some(&name), proj)?;
            }
        }
        self.emit(CoreEvent::SettingsUpdated).await;
        self.emit(CoreEvent::ProjectsListUpdated).await;
        Ok(true)
    }
}

fn apply_project_config_patch(
    project: &mut Project,
    patch: &ProjectConfigPatch,
    api_configs: &[ApiConfig],
) -> Result<(), String> {
    if let Some(ref api_config_id_opt) = patch.api_config_id {
        if let Some(ref id) = api_config_id_opt {
            if !api_configs.iter().any(|c| &c.id == id) {
                return Err(format!("API configuration \"{id}\" does not exist"));
            }
        }
        project.api_config_id = api_config_id_opt.clone();
        project.voice_configs.basic.voice = resolve_voice_for_api_config(
            project.api_config_id.as_deref(),
            &project.voice_configs.basic.voice,
            api_configs,
        );
    }

    if let Some(mode) = patch.mode {
        project.mode = mode;
    }

    let selected_config = project
        .api_config_id
        .as_deref()
        .and_then(|id| api_configs.iter().find(|c| c.id == id));

    if let Some(format) = patch.output_format {
        project.output_format = resolve_audio_format(selected_config, project.mode, format);
    } else if patch.api_config_id.is_some() || patch.mode.is_some() {
        project.output_format =
            resolve_audio_format(selected_config, project.mode, project.output_format);
    }

    if let Some(ref voice) = patch.voice {
        project.voice_configs.basic.voice = voice.clone();
    }
    if let Some(ref preset_id) = patch.voice_design_preset_id {
        project.voice_configs.voice_design.preset_id = preset_id.clone();
    }
    if let Some(ref prompt) = patch.voice_design_prompt {
        project.voice_configs.voice_design.prompt = prompt.clone();
    }
    if let Some(ref sample_id) = patch.voice_clone_sample_id {
        project.voice_configs.voice_clone.sample_id = sample_id.clone();
    }
    if let Some(ref sample_path) = patch.voice_clone_path {
        project.voice_configs.voice_clone.sample_path = sample_path.clone();
    }
    if let Some(ref perf) = patch.performance_prompt {
        match project.mode {
            TtsMode::Basic => project.voice_configs.basic.performance_prompt = perf.clone(),
            TtsMode::VoiceClone => {
                project.voice_configs.voice_clone.performance_prompt = perf.clone()
            }
            TtsMode::VoiceDesign => {}
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn temp_engine(label: &str) -> (DraftWhisperEngine, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "dw-engine-test-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let paths = StoragePaths::with_dirs(dir.join("data"), Some(dir.join("audio")));
        (DraftWhisperEngine::new(paths), dir)
    }

    #[test]
    fn supports_full_project_and_sentence_lifecycle() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("lifecycle");

            let names = engine.create_project("Episode1", None).await.unwrap();
            assert_eq!(names, vec!["Episode1"]);

            let proj = engine
                .import_script(Some("Episode1"), "第一句台词\n第二句台词", false)
                .await
                .unwrap();
            assert_eq!(proj.sentences.len(), 2);

            let first_id = proj.sentences[0].id.clone();
            let (_, updated) = engine
                .update_sentence(Some("Episode1"), &first_id, None, Some("开场热情一点"))
                .await
                .unwrap();
            assert_eq!(updated.style_instruction, "开场热情一点");

            let (proj_after_add, added) = engine
                .add_sentence(Some("Episode1"), "第三句结尾", Some("温柔收尾"), None)
                .await
                .unwrap();
            assert_eq!(proj_after_add.sentences.len(), 3);

            let second_id = proj.sentences[1].id.clone();
            let reordered = engine
                .reorder_sentences(
                    Some("Episode1"),
                    &[added.id.clone(), first_id.clone(), second_id.clone()],
                )
                .await
                .unwrap();
            assert_eq!(reordered.sentences[0].id, added.id);

            let after_del = engine
                .delete_sentence(Some("Episode1"), &second_id)
                .await
                .unwrap();
            assert_eq!(after_del.sentences.len(), 2);

            let _ = std::fs::remove_dir_all(dir);
        });
    }
}
