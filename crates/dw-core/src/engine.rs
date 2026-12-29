use std::collections::HashSet;
use std::path::Path;
use std::sync::{Arc, Mutex};

use tokio::sync::Semaphore;

use crate::audio::{delete_audio_files, read_audio_duration_seconds, retain_recent_audio_versions};
use crate::catalog::{
    diff_script_items, diff_script_sentences, generate_sentence_id, get_available_audio_formats,
    parse_script_lines, resolve_audio_format, resolve_capability, resolve_performance_prompt,
    resolve_project_voice_resources, resolve_voice_for_api_config,
};
use crate::credentials;
use crate::models::{
    ApiConfig, ApiConfigPublicView, AudioVersion, ExportedSentenceEntry, GenerationBatchResult,
    GenerationPlan, GenerationSentenceResult, LegacyFrontendSnapshot, Project, ProjectConfigPatch,
    ProjectExportResult, ProjectSummary, ScriptLineInput, Sentence, SentenceStatus, Settings,
    TtsMode, TtsParams, VoiceCloneSample, VoiceDesignPreset,
};
use crate::paths::{sanitize_filename, StoragePaths};
use crate::storage::{now_millis, JsonStore};
use crate::sync::{notify_running_app, CoreEvent};
use crate::tts;

pub enum BatchEvent<'a> {
    BatchStarted(usize),
    Started(&'a str),
    RequestFailed {
        id: &'a str,
        error: &'a tts::providers::SpeechError,
        attempt: u32,
        retry_delay: Option<std::time::Duration>,
    },
    Finished(&'a GenerationSentenceResult),
}

type ActiveSentenceSet = Arc<Mutex<HashSet<(Option<String>, String)>>>;

/// Unified application engine shared by both the Tauri desktop app and the `dw` CLI / MCP server.
#[derive(Clone)]
pub struct DraftWhisperEngine {
    store: JsonStore,
    notify_external_app: bool,
    event_hook: Option<Arc<dyn Fn(CoreEvent) + Send + Sync>>,
    active_sentences: ActiveSentenceSet,
}

struct ActiveSentenceGuard {
    active_sentences: ActiveSentenceSet,
    key: (Option<String>, String),
}

impl Drop for ActiveSentenceGuard {
    fn drop(&mut self) {
        if let Ok(mut guard) = self.active_sentences.lock() {
            guard.remove(&self.key);
        }
    }
}

impl DraftWhisperEngine {
    pub fn new(paths: StoragePaths) -> Self {
        Self {
            store: JsonStore::new(paths),
            notify_external_app: false,
            event_hook: None,
            active_sentences: Arc::new(Mutex::new(HashSet::new())),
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

    pub fn count_api_config_references(&self, config_id: &str) -> Result<usize, String> {
        let mut count = 0;
        self.store.for_each_existing_project(|_, project| {
            if project.api_config_id.as_deref() == Some(config_id) {
                count += 1;
            }
            Ok(())
        })?;
        Ok(count)
    }

    pub async fn reassign_api_config_references(
        &self,
        deleted_config_id: &str,
        replacement_config_id: Option<String>,
    ) -> Result<(), String> {
        let settings = self.store.load_settings()?;
        let modified = self.store.update_each_existing_project(|project| {
            if project.api_config_id.as_deref() != Some(deleted_config_id) {
                return Ok(false);
            }
            project.api_config_id = replacement_config_id.clone();
            project.voice_configs.basic.voice = resolve_voice_for_api_config(
                project.api_config_id.as_deref(),
                &project.voice_configs.basic.voice,
                &settings.api_configs,
            );
            Ok(true)
        })?;
        for (project, revision) in modified {
            self.emit(CoreEvent::ProjectUpdated { project, revision })
                .await;
        }
        self.emit(CoreEvent::ProjectsListUpdated).await;
        Ok(())
    }

    pub async fn clear_voice_sample_references(&self, file_path: &str) -> Result<(), String> {
        let modified = self.store.update_each_existing_project(|project| {
            if project.voice_configs.voice_clone.sample_path.as_deref() != Some(file_path) {
                return Ok(false);
            }
            project.voice_configs.voice_clone.sample_path = None;
            Ok(true)
        })?;
        for (project, revision) in modified {
            self.emit(CoreEvent::ProjectUpdated { project, revision })
                .await;
        }
        self.emit(CoreEvent::ProjectsListUpdated).await;
        Ok(())
    }

    pub async fn clear_voice_resource_references(
        &self,
        kind: &str,
        resource_id: &str,
        fallback_path: Option<&str>,
    ) -> Result<(), String> {
        let modified = self.store.update_each_existing_project(|project| {
            let mut changed = false;
            if kind == "design"
                && project.voice_configs.voice_design.preset_id.as_deref() == Some(resource_id)
            {
                project.voice_configs.voice_design.preset_id = None;
                project.voice_configs.voice_design.prompt.clear();
                changed = true;
            }
            if kind == "clone"
                && (project.voice_configs.voice_clone.sample_id.as_deref() == Some(resource_id)
                    || fallback_path.is_some_and(|path| {
                        project.voice_configs.voice_clone.sample_path.as_deref() == Some(path)
                    }))
            {
                project.voice_configs.voice_clone.sample_id = None;
                project.voice_configs.voice_clone.sample_path = None;
                changed = true;
            }
            Ok(changed)
        })?;
        for (project, revision) in modified {
            self.emit(CoreEvent::ProjectUpdated { project, revision })
                .await;
        }
        self.emit(CoreEvent::ProjectsListUpdated).await;
        Ok(())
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

    pub async fn import_script_items(
        &self,
        project_name: Option<&str>,
        items: &[ScriptLineInput],
        replace_all: bool,
    ) -> Result<Project, String> {
        let updated = self.store.update_project(project_name, |project| {
            if replace_all || project.sentences.is_empty() {
                project.sentences = diff_script_items(&[], items);
            } else {
                project.sentences = diff_script_items(&project.sentences, items);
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
            sentence.audio_path = Some(version.audio_path.clone());
            sentence.status = SentenceStatus::Completed;
            sentence.error_message = None;
            sentence.duration = read_audio_duration_seconds(Path::new(&version.audio_path));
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

    pub fn plan_project_generation(
        &self,
        project_name: Option<&str>,
        sentence_ids: Option<Vec<String>>,
        only_pending_or_failed: bool,
    ) -> Result<GenerationPlan, String> {
        let project = self.get_project(project_name)?;
        let target_ids = generation_target_ids(
            &project.sentences,
            sentence_ids.as_deref(),
            only_pending_or_failed,
        )?;
        let settings = self.store.load_settings()?;
        let designs = self.store.load_voice_designs()?;
        let samples = self.store.load_voice_samples()?;

        let mut issues = Vec::new();
        let selected_id = project
            .api_config_id
            .clone()
            .or_else(|| settings.default_api_config_id.clone());

        let api_config = selected_id
            .as_deref()
            .and_then(|id| settings.api_configs.iter().find(|c| c.id == id))
            .cloned();

        let mut model = None;
        let mut has_api_key = false;
        let mut audio_format = project.output_format;
        let voice = if project.mode == TtsMode::Basic {
            Some(project.voice_configs.basic.voice.clone())
        } else {
            None
        };

        if let Some(ref config) = api_config {
            if config.base_url.trim().is_empty() {
                issues.push(format!(
                    "API configuration \"{}\" has an empty baseUrl",
                    config.name
                ));
            }
            if let Some(cap) = resolve_capability(config, project.mode) {
                model = Some(cap.model_id.clone());
            } else {
                issues.push(format!(
                    "Mode {:?} is not enabled or has no model ID in API config \"{}\"",
                    project.mode, config.name
                ));
            }
            has_api_key = credentials::load_api_key(&config.id)
                .ok()
                .flatten()
                .is_some_and(|k| !k.trim().is_empty());
            if !has_api_key {
                issues.push(format!(
                    "Missing API key in system keychain for API config \"{}\"",
                    config.name
                ));
            }
            let available_formats = get_available_audio_formats(Some(config), project.mode);
            if available_formats.is_empty() {
                issues.push(format!(
                    "No verified output format for custom configuration \"{}\"; test WAV or MP3 in Settings first",
                    config.name
                ));
            } else {
                audio_format =
                    resolve_audio_format(Some(config), project.mode, project.output_format);
            }

            let resources = resolve_project_voice_resources(&project, &designs, &samples);
            match project.mode {
                TtsMode::Basic => {
                    if project.voice_configs.basic.voice.trim().is_empty() {
                        issues.push("Voice ID is required for basic TTS".to_string());
                    }
                }
                TtsMode::VoiceDesign => {
                    if resources.voice_design_prompt.trim().is_empty() {
                        issues.push("Voice design description is required".to_string());
                    }
                }
                TtsMode::VoiceClone => match resources.voice_clone_path.as_deref().map(str::trim) {
                    Some(path) if !path.is_empty() => {
                        if self.paths().is_in_audio_dir(path).is_err() {
                            issues.push(format!(
                                "Voice clone sample is outside allowed audio directories: {path}"
                            ));
                        }
                    }
                    _ => issues
                        .push("Select a WAV or MP3 voice sample before generating".to_string()),
                },
            }
            if matches!(
                config.provider,
                crate::models::ProviderId::FishAudio | crate::models::ProviderId::Custom
            ) && project.mode != TtsMode::Basic
            {
                issues.push(format!(
                    "Provider {:?} currently supports basic TTS mode only",
                    config.provider
                ));
            }
        } else if let Some(ref missing_id) = selected_id {
            issues.push(format!("API configuration \"{missing_id}\" not found"));
        } else {
            issues.push("No API configuration selected for this project".to_string());
        }

        Ok(GenerationPlan {
            project: project_name.map(str::to_string),
            api_config_id: selected_id,
            api_config_name: api_config.as_ref().map(|c| c.name.clone()),
            provider: api_config.as_ref().map(|c| c.provider),
            mode: project.mode,
            model,
            voice,
            audio_format,
            concurrency: settings.concurrency.max(1),
            target_count: target_ids.len(),
            target_sentence_ids: target_ids,
            has_api_key,
            ready: issues.is_empty(),
            issues,
        })
    }

    pub fn export_project_audio(
        &self,
        project_name: Option<&str>,
        out_dir: &Path,
    ) -> Result<ProjectExportResult, String> {
        if out_dir.as_os_str().is_empty() {
            return Err("Export output directory cannot be empty".into());
        }
        let abs_dir = if out_dir.is_relative() {
            std::env::current_dir()
                .map_err(|e| format!("Failed to resolve current working directory: {e}"))?
                .join(out_dir)
        } else {
            out_dir.to_path_buf()
        };
        std::fs::create_dir_all(&abs_dir)
            .map_err(|e| format!("Failed to create export directory {abs_dir:?}: {e}"))?;
        let canonical_out = abs_dir.canonicalize().unwrap_or(abs_dir);

        let project = self.get_project(project_name)?;
        let mut items = Vec::new();
        let mut skipped_count = 0usize;
        let mut total_duration = 0.0f64;

        for (index, sentence) in project.sentences.iter().enumerate() {
            if sentence.status != SentenceStatus::Completed {
                skipped_count += 1;
                continue;
            }
            let Some(ref src_raw) = sentence.audio_path else {
                skipped_count += 1;
                continue;
            };
            let safe_src = self.paths().is_in_audio_dir(src_raw)?;
            if !safe_src.is_file() {
                skipped_count += 1;
                continue;
            }
            let ext = safe_src
                .extension()
                .and_then(|e| e.to_str())
                .filter(|e| !e.is_empty())
                .unwrap_or(project.output_format.extension());
            let sanitized_id = sanitize_filename(&sentence.id);
            let stem = strip_sequence_prefix(&sanitized_id);
            let file_name = format!("{:03}_{stem}.{ext}", index + 1);
            let dest_path = canonical_out.join(&file_name);
            std::fs::copy(&safe_src, &dest_path).map_err(|e| {
                format!("Failed to copy exported audio {safe_src:?} -> {dest_path:?}: {e}")
            })?;

            let duration = sentence
                .duration
                .or_else(|| read_audio_duration_seconds(&safe_src));
            if let Some(d) = duration {
                total_duration += d;
            }

            items.push(ExportedSentenceEntry {
                index,
                sentence_id: sentence.id.clone(),
                text: sentence.text.clone(),
                style_instruction: sentence.style_instruction.clone(),
                file: file_name,
                audio_path: dest_path.to_string_lossy().to_string(),
                source_audio_path: safe_src.to_string_lossy().to_string(),
                duration,
            });
        }

        let total_duration = (total_duration * 1000.0).round() / 1000.0;
        let manifest_path = canonical_out.join("manifest.json");
        let manifest_json = serde_json::json!({
            "project": project_name,
            "mode": project.mode,
            "outputFormat": project.output_format,
            "exportedCount": items.len(),
            "skippedCount": skipped_count,
            "totalDuration": total_duration,
            "items": &items,
        });
        let manifest_bytes = serde_json::to_vec_pretty(&manifest_json)
            .map_err(|e| format!("Failed to serialize export manifest: {e}"))?;
        std::fs::write(&manifest_path, manifest_bytes)
            .map_err(|e| format!("Failed to write export manifest {manifest_path:?}: {e}"))?;

        Ok(ProjectExportResult {
            project: project_name.map(str::to_string),
            output_dir: canonical_out.to_string_lossy().to_string(),
            manifest_path: manifest_path.to_string_lossy().to_string(),
            exported_count: items.len(),
            skipped_count,
            total_duration,
            items,
        })
    }

    // --- TTS Generation (Concurrent Worker Pool) ---

    pub async fn generate_project_audio(
        &self,
        project_name: Option<&str>,
        sentence_ids: Option<Vec<String>>,
        only_pending_or_failed: bool,
    ) -> Result<GenerationBatchResult, String> {
        self.generate_with_progress(
            project_name,
            sentence_ids,
            only_pending_or_failed,
            false,
            |_| {},
        )
        .await
    }

    pub async fn generate_with_progress(
        &self,
        project_name: Option<&str>,
        sentence_ids: Option<Vec<String>>,
        only_pending_or_failed: bool,
        retry: bool,
        progress: impl Fn(BatchEvent<'_>) + Send + Sync + 'static,
    ) -> Result<GenerationBatchResult, String> {
        let project = self.get_project(project_name)?;
        let target_ids = generation_target_ids(
            &project.sentences,
            sentence_ids.as_deref(),
            only_pending_or_failed,
        )?;
        if target_ids.is_empty() {
            progress(BatchEvent::BatchStarted(0));
            return Ok(GenerationBatchResult {
                project: project_name.map(str::to_string),
                total: 0,
                succeeded: 0,
                failed: 0,
                results: Vec::new(),
            });
        }

        let settings = self.store.load_settings()?;
        let designs = self.store.load_voice_designs()?;
        let samples = self.store.load_voice_samples()?;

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
        let available_formats = get_available_audio_formats(Some(&api_config), project.mode);
        if available_formats.is_empty() {
            return Err(format!(
                "No verified output format for custom configuration \"{}\"; test WAV or MP3 in Settings first",
                api_config.name
            ));
        }
        let audio_format =
            resolve_audio_format(Some(&api_config), project.mode, project.output_format);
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

        let project_key = project_name.map(str::to_string);
        let mut guards = Vec::with_capacity(target_ids.len());
        {
            let mut active = self
                .active_sentences
                .lock()
                .map_err(|_| "Failed to lock active generation tracker".to_string())?;
            for id in &target_ids {
                let key = (project_key.clone(), id.clone());
                if active.contains(&key) {
                    return Err(format!("Sentence \"{id}\" is already generating"));
                }
            }
            for id in &target_ids {
                let key = (project_key.clone(), id.clone());
                active.insert(key.clone());
                guards.push(ActiveSentenceGuard {
                    active_sentences: Arc::clone(&self.active_sentences),
                    key,
                });
            }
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
        progress(BatchEvent::BatchStarted(target_ids.len()));
        let progress = Arc::new(progress);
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

        for (id, guard) in target_ids.into_iter().zip(guards) {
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

            let observer = Arc::clone(&progress);
            let finished_id = id.clone();
            let work = async move {
                observer(BatchEvent::Started(&id));
                let _permit = permit;
                let _guard = guard;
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
                            duration: None,
                            error_message: Some("Sentence no longer exists".into()),
                        };
                    }
                };

                let _ = engine
                    .store
                    .update_project(proj_name_owned.as_deref(), |p| {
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

                match tts::generate_with_policy(
                    engine.paths(),
                    &id,
                    &sentence.text,
                    &sentence_params,
                    proj_name_owned.as_deref(),
                    retry,
                    |error, attempt, retry_delay| {
                        observer(BatchEvent::RequestFailed {
                            id: &id,
                            error,
                            attempt,
                            retry_delay,
                        })
                    },
                )
                .await
                {
                    Ok(result) => {
                        let new_version = AudioVersion {
                            audio_path: result.audio_path.clone(),
                            created_at: now_millis(),
                        };
                        let mut evicted = Vec::new();
                        let mut sentence_found = false;
                        let updated =
                            engine
                                .store
                                .update_project(proj_name_owned.as_deref(), |p| {
                                    if let Some(s) = p.sentences.iter_mut().find(|s| s.id == id) {
                                        sentence_found = true;
                                        let mut next_history = s.audio_history.clone();
                                        next_history.push(new_version.clone());
                                        let (retained, ev) =
                                            retain_recent_audio_versions(next_history);
                                        evicted = ev;
                                        s.status = SentenceStatus::Completed;
                                        s.error_message = None;
                                        s.duration = result.duration;
                                        s.audio_path = Some(result.audio_path.clone());
                                        s.audio_history = retained;
                                    }
                                    Ok(())
                                });
                        if !sentence_found {
                            let _ = delete_audio_files(
                                engine.paths(),
                                std::slice::from_ref(&result.audio_path),
                            );
                            let err = "Sentence was deleted during generation".to_string();
                            engine
                                .emit(CoreEvent::GenerationProgress {
                                    project: proj_name_owned,
                                    sentence_id: id.clone(),
                                    status: SentenceStatus::Failed,
                                    audio_path: None,
                                    error_message: Some(err.clone()),
                                })
                                .await;
                            return GenerationSentenceResult {
                                sentence_id: id,
                                status: SentenceStatus::Failed,
                                audio_path: None,
                                duration: None,
                                error_message: Some(err),
                            };
                        }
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
                            duration: result.duration,
                            error_message: None,
                        }
                    }
                    Err(error) => {
                        let updated =
                            engine
                                .store
                                .update_project(proj_name_owned.as_deref(), |p| {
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
                            duration: None,
                            error_message: Some(error),
                        }
                    }
                }
            };
            let observer = Arc::clone(&progress);
            handles.push((
                finished_id,
                tokio::spawn(async move {
                    let result = work.await;
                    observer(BatchEvent::Finished(&result));
                    result
                }),
            ));
        }

        let mut results = Vec::with_capacity(handles.len());
        let mut succeeded = 0usize;
        let mut failed = 0usize;
        for (sentence_id, handle) in handles {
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
                    let result = GenerationSentenceResult {
                        sentence_id: sentence_id.clone(),
                        status: SentenceStatus::Failed,
                        audio_path: None,
                        duration: None,
                        error_message: Some(format!("Worker panicked: {err}")),
                    };
                    let _ = self.store.update_project(project_name, |project| {
                        if let Some(sentence) =
                            project.sentences.iter_mut().find(|s| s.id == sentence_id)
                        {
                            sentence.status = SentenceStatus::Failed;
                            sentence.error_message = result.error_message.clone();
                        }
                        Ok(())
                    });
                    progress(BatchEvent::Finished(&result));
                    results.push(result);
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
        if self.store.has_legacy_migration_marker()? {
            return Ok(false);
        }
        if !snapshot.voice_designs.is_empty() && self.store.load_voice_designs()?.is_empty() {
            self.store.save_voice_designs(&snapshot.voice_designs)?;
        }
        if !snapshot.voice_samples.is_empty() && self.store.load_voice_samples()?.is_empty() {
            self.store.save_voice_samples(&snapshot.voice_samples)?;
        }
        if let Some(default_proj) = snapshot.default_project {
            if !self.store.has_project_file(None)? {
                self.store.save_project(None, default_proj)?;
            }
        }
        for (name, proj) in snapshot.named_projects {
            if crate::paths::validate_project_name(&name).is_ok() {
                self.store.migrate_project_if_missing(&name, proj)?;
            }
        }
        if let Some(settings) = snapshot.settings {
            if !self.store.has_settings_file()? {
                self.store.save_settings(settings)?;
            }
        }
        self.store.write_legacy_migration_marker()?;
        self.emit(CoreEvent::SettingsUpdated).await;
        self.emit(CoreEvent::VoiceResourcesUpdated).await;
        self.emit(CoreEvent::ProjectsListUpdated).await;
        Ok(true)
    }
}

fn strip_sequence_prefix(sanitized: &str) -> &str {
    if let Some((prefix, rest)) = sanitized.split_once('_') {
        if prefix.len() == 3 && prefix.bytes().all(|b| b.is_ascii_digit()) && !rest.is_empty() {
            return rest;
        }
    }
    sanitized
}

/// `Some(ids)` selects those validated & deduplicated sentence IDs, including when `ids` is empty.
/// `None` selects every sentence, or only pending and failed sentences.
fn generation_target_ids(
    sentences: &[Sentence],
    sentence_ids: Option<&[String]>,
    only_pending_or_failed: bool,
) -> Result<Vec<String>, String> {
    match sentence_ids {
        Some(ids) => {
            let mut seen = HashSet::new();
            let mut out = Vec::with_capacity(ids.len());
            for id in ids {
                if !sentences.iter().any(|s| s.id == *id) {
                    return Err(format!("Sentence \"{id}\" not found"));
                }
                if seen.insert(id.clone()) {
                    out.push(id.clone());
                }
            }
            Ok(out)
        }
        None => Ok(sentences
            .iter()
            .filter(|sentence| {
                !only_pending_or_failed
                    || matches!(
                        sentence.status,
                        SentenceStatus::Pending | SentenceStatus::Failed
                    )
            })
            .map(|sentence| sentence.id.clone())
            .collect()),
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

    #[test]
    fn empty_sentence_id_list_does_not_regenerate_every_sentence() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("empty-ids");
            engine.create_project("Demo", None).await.unwrap();
            engine
                .import_script(Some("Demo"), "第一句\n第二句", false)
                .await
                .unwrap();
            engine
                .store
                .update_project(Some("Demo"), |project| {
                    for sentence in &mut project.sentences {
                        sentence.status = SentenceStatus::Completed;
                        sentence.audio_path = Some(format!("/audio/{}.wav", sentence.id));
                    }
                    Ok(())
                })
                .unwrap();

            let explicit_empty = engine
                .generate_project_audio(Some("Demo"), Some(Vec::new()), false)
                .await
                .expect("an empty sentenceIds list must generate nothing");
            assert_eq!(explicit_empty.total, 0);

            let retry_failed = engine
                .generate_project_audio(Some("Demo"), Some(Vec::new()), false)
                .await
                .unwrap();
            assert_eq!(retry_failed.total, 0);

            let stored = engine.get_project(Some("Demo")).unwrap();
            assert!(stored
                .sentences
                .iter()
                .all(|sentence| sentence.status == SentenceStatus::Completed));
            assert!(stored
                .sentences
                .iter()
                .all(|sentence| sentence.audio_path.is_some()));

            let omitted = engine
                .generate_project_audio(Some("Demo"), None, false)
                .await;
            assert!(
                omitted.is_err(),
                "omitting sentenceIds still selects every sentence"
            );

            let _ = std::fs::remove_dir_all(dir);
        });
    }

    #[test]
    fn reference_cleanup_updates_projects_that_are_not_open() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("refs");
            engine.create_project("Open", None).await.unwrap();
            engine.create_project("Closed", None).await.unwrap();
            for name in ["Open", "Closed"] {
                engine
                    .store
                    .update_project(Some(name), |project| {
                        project.api_config_id = Some("cfg-old".into());
                        project.voice_configs.voice_design.preset_id = Some("design-1".into());
                        project.voice_configs.voice_design.prompt = "warm".into();
                        project.voice_configs.voice_clone.sample_id = Some("sample-1".into());
                        project.voice_configs.voice_clone.sample_path =
                            Some("/audio/sample.wav".into());
                        Ok(())
                    })
                    .unwrap();
            }

            assert_eq!(engine.count_api_config_references("cfg-old").unwrap(), 2);
            engine
                .reassign_api_config_references("cfg-old", Some("cfg-new".into()))
                .await
                .unwrap();
            assert_eq!(
                engine
                    .get_project(Some("Closed"))
                    .unwrap()
                    .api_config_id
                    .as_deref(),
                Some("cfg-new")
            );

            engine
                .clear_voice_resource_references("design", "design-1", None)
                .await
                .unwrap();
            let closed = engine.get_project(Some("Closed")).unwrap();
            assert!(closed.voice_configs.voice_design.preset_id.is_none());
            assert!(closed.voice_configs.voice_design.prompt.is_empty());

            engine
                .clear_voice_sample_references("/audio/sample.wav")
                .await
                .unwrap();
            let closed = engine.get_project(Some("Closed")).unwrap();
            assert!(closed.voice_configs.voice_clone.sample_path.is_none());
            assert_eq!(
                closed.voice_configs.voice_clone.sample_id.as_deref(),
                Some("sample-1")
            );

            engine
                .clear_voice_resource_references("clone", "sample-1", Some("/audio/sample.wav"))
                .await
                .unwrap();
            assert!(engine
                .get_project(Some("Closed"))
                .unwrap()
                .voice_configs
                .voice_clone
                .sample_id
                .is_none());

            let _ = std::fs::remove_dir_all(dir);
        });
    }

    #[test]
    fn legacy_migration_preserves_existing_audio_directories_and_rejects_unknown_sentence_ids() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("legacy-migration");
            let legacy_audio_dir = engine.paths().project_audio_dir("LegacyNamed").unwrap();
            std::fs::create_dir_all(&legacy_audio_dir).unwrap();

            let mut named_projects = std::collections::HashMap::new();
            let mut proj = Project::default();
            proj.sentences.push(Sentence {
                id: "001_ab12".into(),
                text: "保留原有台词".into(),
                style_instruction: String::new(),
                status: SentenceStatus::Completed,
                audio_path: Some(
                    legacy_audio_dir
                        .join("001_ab12_1.wav")
                        .to_string_lossy()
                        .into(),
                ),
                audio_history: vec![],
                duration: Some(1.2),
                error_message: None,
            });
            named_projects.insert("LegacyNamed".to_string(), proj);

            let snapshot = LegacyFrontendSnapshot {
                settings: Some(Settings {
                    project: Some("LegacyNamed".into()),
                    ..Settings::default()
                }),
                voice_designs: vec![],
                voice_samples: vec![],
                default_project: None,
                named_projects,
            };

            let migrated = engine
                .migrate_legacy_snapshot(snapshot.clone())
                .await
                .unwrap();
            assert!(migrated);
            let loaded = engine.get_project(Some("LegacyNamed")).unwrap();
            assert_eq!(loaded.sentences.len(), 1);
            assert_eq!(loaded.sentences[0].text, "保留原有台词");
            assert!(!engine.migrate_legacy_snapshot(snapshot).await.unwrap());

            let unknown_err = engine
                .generate_project_audio(Some("LegacyNamed"), Some(vec!["missing-id".into()]), false)
                .await
                .expect_err("unknown sentence ID must error");
            assert!(unknown_err.contains("not found"), "{unknown_err}");

            let _ = std::fs::remove_dir_all(dir);
        });
    }

    fn minimal_wav_bytes(duration_ms: u32) -> Vec<u8> {
        let byte_rate = 16_000u32;
        let data_size = byte_rate * duration_ms / 1000;
        let total_size = 36 + data_size;
        let mut bytes = Vec::with_capacity((8 + total_size) as usize);
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&total_size.to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&16_000u32.to_le_bytes());
        bytes.extend_from_slice(&byte_rate.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data_size.to_le_bytes());
        bytes.resize((8 + total_size) as usize, 0u8);
        bytes
    }

    #[test]
    fn supports_batch_import_plan_switch_duration_and_workspace_export() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("agent-upgrades");
            engine.create_project("ExportDemo", None).await.unwrap();

            let imported = engine
                .import_script_items(
                    Some("ExportDemo"),
                    &[
                        ScriptLineInput {
                            text: "第一句".into(),
                            style_instruction: Some("轻快".into()),
                        },
                        ScriptLineInput {
                            text: "第二句".into(),
                            style_instruction: None,
                        },
                    ],
                    false,
                )
                .await
                .unwrap();
            assert_eq!(imported.sentences.len(), 2);
            assert_eq!(imported.sentences[0].style_instruction, "轻快");

            // Planning before configuring an API config reports issues cleanly.
            let plan = engine
                .plan_project_generation(Some("ExportDemo"), None, true)
                .unwrap();
            assert!(!plan.ready);
            assert_eq!(plan.target_count, 2);
            assert!(!plan.issues.is_empty());

            // Simulate completed audio + switch_audio_version duration backfill + workspace export.
            let audio_dir = engine.paths().project_audio_dir("ExportDemo").unwrap();
            std::fs::create_dir_all(&audio_dir).unwrap();
            let s1_id = imported.sentences[0].id.clone();
            let wav_v0 = audio_dir.join(format!("{s1_id}_1.wav"));
            std::fs::write(&wav_v0, minimal_wav_bytes(1500)).unwrap();

            engine
                .store()
                .update_project(Some("ExportDemo"), |proj| {
                    proj.sentences[0].status = SentenceStatus::Completed;
                    proj.sentences[0].audio_path = Some(wav_v0.to_string_lossy().to_string());
                    proj.sentences[0].audio_history = vec![AudioVersion {
                        audio_path: wav_v0.to_string_lossy().to_string(),
                        created_at: 1,
                    }];
                    Ok(())
                })
                .unwrap();

            let (_, switched) = engine
                .switch_audio_version(Some("ExportDemo"), &s1_id, 0)
                .await
                .unwrap();
            assert_eq!(switched.duration, Some(1.5));

            let export_dir = dir.join("workspace-voiceover");
            let exported = engine
                .export_project_audio(Some("ExportDemo"), &export_dir)
                .unwrap();
            assert_eq!(exported.exported_count, 1);
            assert_eq!(exported.skipped_count, 1);
            assert_eq!(exported.total_duration, 1.5);
            assert!(Path::new(&exported.manifest_path).is_file());
            assert!(Path::new(&exported.items[0].audio_path).is_file());
            assert!(exported.items[0].file.starts_with("001_"));

            let _ = std::fs::remove_dir_all(dir);
        });
    }

    fn generation_settings(config_id: &str, base_url: String) -> Settings {
        Settings {
            concurrency: 1,
            default_api_config_id: Some(config_id.into()),
            api_configs: vec![ApiConfig {
                id: config_id.into(),
                name: "Fixture".into(),
                provider: crate::models::ProviderId::Mimo,
                base_url,
                created_at: 1,
                capabilities: crate::models::CapabilityMappings {
                    basic: crate::models::CapabilityMapping {
                        enabled: true,
                        model_id: "mimo-v2.5-tts".into(),
                        format_tests: Default::default(),
                    },
                    voice_design: crate::models::CapabilityMapping {
                        enabled: false,
                        model_id: String::new(),
                        format_tests: Default::default(),
                    },
                    voice_clone: crate::models::CapabilityMapping {
                        enabled: false,
                        model_id: String::new(),
                        format_tests: Default::default(),
                    },
                },
                voices: vec![crate::models::ApiVoice {
                    id: "Mia".into(),
                    name: "Mia".into(),
                }],
            }],
            ..Settings::default()
        }
    }

    #[test]
    fn worker_panic_emits_failed_finished_event() {
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let (engine, dir) = temp_engine("panic-finished");
            let config_id = format!("cfg-panic-{}", uuid::Uuid::new_v4().simple());
            engine
                .store
                .save_settings(generation_settings(
                    &config_id,
                    "http://127.0.0.1:1/unused".into(),
                ))
                .unwrap();
            credentials::save_api_key(&config_id, "fixture-key").unwrap();
            engine.create_project("PanicDemo", None).await.unwrap();
            engine
                .configure_project(
                    Some("PanicDemo"),
                    ProjectConfigPatch {
                        api_config_id: Some(Some(config_id.clone())),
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
            let project = engine
                .import_script(Some("PanicDemo"), "panic take", false)
                .await
                .unwrap();
            let sentence_id = project.sentences[0].id.clone();
            let finished = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let finished_events = std::sync::Arc::clone(&finished);
            let result = engine
                .generate_with_progress(Some("PanicDemo"), None, false, false, move |event| {
                    match event {
                        BatchEvent::Started(_) => panic!("worker boom"),
                        BatchEvent::Finished(item) => {
                            finished_events
                                .lock()
                                .unwrap()
                                .push((item.sentence_id.clone(), item.status));
                        }
                        BatchEvent::BatchStarted(_) | BatchEvent::RequestFailed { .. } => {}
                    }
                })
                .await
                .unwrap();
            assert_eq!(result.failed, 1);
            assert_eq!(result.succeeded, 0);
            assert_eq!(result.results[0].sentence_id, sentence_id);
            assert_eq!(
                finished.lock().unwrap().as_slice(),
                [(sentence_id, SentenceStatus::Failed)]
            );
            let _ = credentials::delete_api_key(&config_id);
            let _ = std::fs::remove_dir_all(dir);
        });
    }
}
