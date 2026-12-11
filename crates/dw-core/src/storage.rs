use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::de::DeserializeOwned;
use serde::Serialize;

use crate::audio::{collect_unreferenced_audio, delete_audio_files};
use crate::models::{
    Project, ProjectSummary, RuntimeInfo, Sentence, SentenceStatus, Settings, VoiceCloneSample,
    VoiceDesignPreset, DEFAULT_CONCURRENCY, MAX_CONCURRENCY, MIN_CONCURRENCY,
};
use crate::paths::{sanitize_filename, validate_project_name, StoragePaths};

pub fn now_millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}

pub fn normalize_concurrency(value: usize) -> usize {
    if value == 0 {
        DEFAULT_CONCURRENCY
    } else {
        value.clamp(MIN_CONCURRENCY, MAX_CONCURRENCY)
    }
}

pub fn normalize_transient_statuses(sentences: &mut [Sentence]) {
    for sentence in sentences {
        if matches!(
            sentence.status,
            SentenceStatus::Queued | SentenceStatus::Generating
        ) {
            sentence.status = if sentence.audio_path.is_some() {
                SentenceStatus::Completed
            } else {
                SentenceStatus::Pending
            };
        }
    }
}

/// Structured JSON file store with OS-level advisory file locking (`File::lock_shared`
/// / `File::lock_exclusive`) and atomic write-then-rename.
#[derive(Clone, Debug)]
pub struct JsonStore {
    paths: StoragePaths,
}

impl JsonStore {
    pub fn new(paths: StoragePaths) -> Self {
        Self { paths }
    }

    pub fn paths(&self) -> &StoragePaths {
        &self.paths
    }

    fn lock_file(&self, scope: &str) -> Result<File, String> {
        let lock_path = self
            .paths
            .locks_dir()?
            .join(format!("{}.lock", sanitize_filename(scope)));
        OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .truncate(false)
            .open(&lock_path)
            .map_err(|e| format!("Failed to open lock file {lock_path:?}: {e}"))
    }

    fn with_shared_lock<T>(&self, scope: &str, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let file = self.lock_file(scope)?;
        file.lock_shared()
            .map_err(|e| format!("Failed to acquire shared lock for {scope}: {e}"))?;
        let res = f();
        let _ = file.unlock();
        res
    }

    fn with_exclusive_lock<T>(
        &self,
        scope: &str,
        f: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
        let file = self.lock_file(scope)?;
        file.lock()
            .map_err(|e| format!("Failed to acquire exclusive lock for {scope}: {e}"))?;
        let res = f();
        let _ = file.unlock();
        res
    }

    fn read_json_unlocked<T: DeserializeOwned>(&self, path: &Path) -> Result<Option<T>, String> {
        if !path.exists() {
            return Ok(None);
        }
        let content = std::fs::read_to_string(path)
            .map_err(|e| format!("Failed to read {path:?}: {e}"))?;
        if content.trim().is_empty() {
            return Ok(None);
        }
        serde_json::from_str(&content)
            .map(Some)
            .map_err(|e| format!("Failed to parse JSON {path:?}: {e}"))
    }

    fn write_json_atomic_unlocked<T: Serialize>(&self, path: &Path, value: &T) -> Result<(), String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create parent directory {parent:?}: {e}"))?;
        }
        let json = serde_json::to_string_pretty(value)
            .map_err(|e| format!("Failed to serialize JSON for {path:?}: {e}"))?;

        let tmp_name = format!(
            ".{}.{}.{}.tmp",
            path.file_name().and_then(|n| n.to_str()).unwrap_or("data"),
            std::process::id(),
            uuid::Uuid::new_v4().simple()
        );
        let tmp_path = path.with_file_name(tmp_name);
        {
            let mut tmp = OpenOptions::new()
                .create_new(true)
                .write(true)
                .open(&tmp_path)
                .map_err(|e| format!("Failed to create temp file {tmp_path:?}: {e}"))?;
            tmp.write_all(json.as_bytes())
                .map_err(|e| format!("Failed to write temp file {tmp_path:?}: {e}"))?;
            tmp.sync_all()
                .map_err(|e| format!("Failed to sync temp file {tmp_path:?}: {e}"))?;
        }

        #[cfg(target_os = "windows")]
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }

        std::fs::rename(&tmp_path, path).map_err(|e| {
            let _ = std::fs::remove_file(&tmp_path);
            format!("Failed to atomically replace {path:?}: {e}")
        })
    }

    // --- Settings ---

    pub fn has_settings_file(&self) -> Result<bool, String> {
        Ok(self.paths.settings_file()?.exists())
    }

    pub fn load_settings(&self) -> Result<Settings, String> {
        let path = self.paths.settings_file()?;
        self.with_shared_lock("settings", || {
            let mut settings: Settings = self.read_json_unlocked(&path)?.unwrap_or_default();
            settings.concurrency = normalize_concurrency(settings.concurrency);
            Ok(settings)
        })
    }

    pub fn save_settings(&self, mut settings: Settings) -> Result<Settings, String> {
        let path = self.paths.settings_file()?;
        settings.concurrency = normalize_concurrency(settings.concurrency);
        self.with_exclusive_lock("settings", || {
            self.write_json_atomic_unlocked(&path, &settings)?;
            Ok(settings)
        })
    }

    pub fn update_settings(
        &self,
        updater: impl FnOnce(&mut Settings) -> Result<(), String>,
    ) -> Result<Settings, String> {
        let path = self.paths.settings_file()?;
        self.with_exclusive_lock("settings", || {
            let mut settings: Settings = self.read_json_unlocked(&path)?.unwrap_or_default();
            updater(&mut settings)?;
            settings.concurrency = normalize_concurrency(settings.concurrency);
            self.write_json_atomic_unlocked(&path, &settings)?;
            Ok(settings)
        })
    }

    // --- Voice Designs ---

    pub fn load_voice_designs(&self) -> Result<Vec<VoiceDesignPreset>, String> {
        let path = self.paths.voice_designs_file()?;
        self.with_shared_lock("voice-designs", || {
            Ok(self.read_json_unlocked(&path)?.unwrap_or_default())
        })
    }

    pub fn save_voice_designs(
        &self,
        designs: &[VoiceDesignPreset],
    ) -> Result<Vec<VoiceDesignPreset>, String> {
        let path = self.paths.voice_designs_file()?;
        self.with_exclusive_lock("voice-designs", || {
            self.write_json_atomic_unlocked(&path, &designs)?;
            Ok(designs.to_vec())
        })
    }

    // --- Voice Samples ---

    pub fn load_voice_samples(&self) -> Result<Vec<VoiceCloneSample>, String> {
        let path = self.paths.voice_samples_file()?;
        self.with_shared_lock("voice-samples", || {
            Ok(self.read_json_unlocked(&path)?.unwrap_or_default())
        })
    }

    pub fn save_voice_samples(
        &self,
        samples: &[VoiceCloneSample],
    ) -> Result<Vec<VoiceCloneSample>, String> {
        let path = self.paths.voice_samples_file()?;
        self.with_exclusive_lock("voice-samples", || {
            self.write_json_atomic_unlocked(&path, &samples)?;
            Ok(samples.to_vec())
        })
    }

    // --- Projects ---

    fn project_lock_scope(project: Option<&str>) -> String {
        match project {
            None => "project-_default".to_string(),
            Some(name) => format!("project-{}", sanitize_filename(name)),
        }
    }

    pub fn list_project_names(&self) -> Result<Vec<String>, String> {
        let mut names = std::collections::BTreeSet::new();

        // Include projects from data dir
        let data_root = self.paths.projects_data_root()?;
        for entry in std::fs::read_dir(&data_root)
            .map_err(|e| format!("Failed to read projects data directory: {e}"))?
        {
            let entry = entry.map_err(|e| format!("Failed to read entry: {e}"))?;
            if entry
                .file_type()
                .map_err(|e| format!("Failed to get file type: {e}"))?
                .is_dir()
            {
                if let Some(name) = entry.file_name().to_str() {
                    if name != "_default" && !name.starts_with('.') {
                        names.insert(name.to_string());
                    }
                }
            }
        }

        // Also include legacy audio-only project directories
        if let Ok(audio_root) = self.paths.projects_audio_root() {
            if let Ok(entries) = std::fs::read_dir(&audio_root) {
                for entry in entries.flatten() {
                    if entry.file_type().map(|t| t.is_dir()).unwrap_or(false) {
                        if let Some(name) = entry.file_name().to_str() {
                            if name != "_default" && !name.starts_with('.') {
                                names.insert(name.to_string());
                            }
                        }
                    }
                }
            }
        }

        Ok(names.into_iter().collect())
    }

    pub fn create_project(&self, name: &str, initial: Option<Project>) -> Result<Vec<String>, String> {
        let validated = validate_project_name(name)?.to_string();
        let meta_dir = self.paths.project_metadata_dir(&validated)?;
        let audio_dir = self.paths.project_audio_dir(&validated)?;
        let json_path = meta_dir.join("project.json");

        if json_path.exists() || audio_dir.exists() {
            return Err(format!("Project \"{validated}\" already exists"));
        }

        let scope = Self::project_lock_scope(Some(&validated));
        self.with_exclusive_lock(&scope, || {
            std::fs::create_dir_all(&meta_dir)
                .map_err(|e| format!("Failed to create project metadata directory: {e}"))?;
            std::fs::create_dir_all(&audio_dir)
                .map_err(|e| format!("Failed to create project audio directory: {e}"))?;
            let mut project = initial.unwrap_or_default();
            project.revision = 1;
            project.updated_at = now_millis();
            self.write_json_atomic_unlocked(&json_path, &project)?;
            Ok(())
        })?;

        self.list_project_names()
    }

    pub fn delete_project(&self, name: &str) -> Result<Vec<String>, String> {
        let validated = validate_project_name(name)?.to_string();
        let meta_dir = self.paths.project_metadata_dir(&validated)?;
        let audio_dir = self.paths.project_audio_dir(&validated)?;
        let scope = Self::project_lock_scope(Some(&validated));

        self.with_exclusive_lock(&scope, || {
            if meta_dir.exists() {
                std::fs::remove_dir_all(&meta_dir)
                    .map_err(|e| format!("Failed to delete project metadata directory: {e}"))?;
            }
            if audio_dir.exists() {
                std::fs::remove_dir_all(&audio_dir)
                    .map_err(|e| format!("Failed to delete project audio directory: {e}"))?;
            }
            Ok(())
        })?;

        self.list_project_names()
    }

    pub fn load_project(&self, project: Option<&str>) -> Result<Project, String> {
        let path = self.paths.project_json_file(project)?;
        let scope = Self::project_lock_scope(project);
        self.with_shared_lock(&scope, || {
            let mut record: Project = self.read_json_unlocked(&path)?.unwrap_or_default();
            normalize_transient_statuses(&mut record.sentences);
            Ok(record)
        })
    }

    /// Load a project without normalizing transient statuses (for live in-flight updates).
    pub fn load_project_raw(&self, project: Option<&str>) -> Result<Project, String> {
        let path = self.paths.project_json_file(project)?;
        let scope = Self::project_lock_scope(project);
        self.with_shared_lock(&scope, || {
            Ok(self.read_json_unlocked(&path)?.unwrap_or_default())
        })
    }

    pub fn save_project(&self, project_name: Option<&str>, mut project: Project) -> Result<Project, String> {
        let path = self.paths.project_json_file(project_name)?;
        let scope = Self::project_lock_scope(project_name);
        let removed_audio = self.with_exclusive_lock(&scope, || {
            let previous: Option<Project> = self.read_json_unlocked(&path)?;
            let unreferenced = previous
                .as_ref()
                .map(|prev| collect_unreferenced_audio(&prev.sentences, &project.sentences))
                .unwrap_or_default();
            let prev_rev = previous.map(|p| p.revision).unwrap_or(0);
            project.revision = prev_rev.max(project.revision) + 1;
            project.updated_at = now_millis();
            self.write_json_atomic_unlocked(&path, &project)?;
            Ok(unreferenced)
        })?;

        if !removed_audio.is_empty() {
            let _ = delete_audio_files(&self.paths, &removed_audio);
        }
        Ok(project)
    }

    pub fn update_project(
        &self,
        project_name: Option<&str>,
        updater: impl FnOnce(&mut Project) -> Result<(), String>,
    ) -> Result<Project, String> {
        let path = self.paths.project_json_file(project_name)?;
        let scope = Self::project_lock_scope(project_name);
        let (updated, removed_audio) = self.with_exclusive_lock(&scope, || {
            let mut project: Project = self.read_json_unlocked(&path)?.unwrap_or_default();
            let prev_sentences = project.sentences.clone();
            updater(&mut project)?;
            let unreferenced = collect_unreferenced_audio(&prev_sentences, &project.sentences);
            project.revision += 1;
            project.updated_at = now_millis();
            self.write_json_atomic_unlocked(&path, &project)?;
            Ok((project, unreferenced))
        })?;

        if !removed_audio.is_empty() {
            let _ = delete_audio_files(&self.paths, &removed_audio);
        }
        Ok(updated)
    }

    pub fn list_project_summaries(&self) -> Result<Vec<ProjectSummary>, String> {
        let mut summaries = Vec::new();

        // Always include default project summary first
        let default_proj = self.load_project(None)?;
        summaries.push(Self::summarize(None, &default_proj));

        for name in self.list_project_names()? {
            if let Ok(proj) = self.load_project(Some(&name)) {
                summaries.push(Self::summarize(Some(name), &proj));
            }
        }
        Ok(summaries)
    }

    fn summarize(name: Option<String>, project: &Project) -> ProjectSummary {
        let completed_count = project
            .sentences
            .iter()
            .filter(|s| s.status == SentenceStatus::Completed)
            .count();
        let failed_count = project
            .sentences
            .iter()
            .filter(|s| s.status == SentenceStatus::Failed)
            .count();
        ProjectSummary {
            name,
            sentence_count: project.sentences.len(),
            completed_count,
            failed_count,
            mode: project.mode,
            api_config_id: project.api_config_id.clone(),
            revision: project.revision,
            updated_at: project.updated_at,
        }
    }

    // --- Runtime info for live sync ---

    pub fn write_runtime_info(&self, info: &RuntimeInfo) -> Result<PathBuf, String> {
        let path = self.paths.runtime_file()?;
        self.with_exclusive_lock("runtime", || {
            self.write_json_atomic_unlocked(&path, info)?;
            Ok(path)
        })
    }

    pub fn read_runtime_info(&self) -> Result<Option<RuntimeInfo>, String> {
        let path = self.paths.runtime_file()?;
        self.with_shared_lock("runtime", || self.read_json_unlocked(&path))
    }

    pub fn clear_runtime_info(&self, expected_pid: u32) -> Result<(), String> {
        let path = self.paths.runtime_file()?;
        self.with_exclusive_lock("runtime", || {
            if let Some(info) = self.read_json_unlocked::<RuntimeInfo>(&path)? {
                if info.pid == expected_pid && path.exists() {
                    let _ = std::fs::remove_file(&path);
                }
            }
            Ok(())
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_store(label: &str) -> (JsonStore, PathBuf) {
        let dir = std::env::temp_dir().join(format!(
            "dw-core-test-{label}-{}",
            uuid::Uuid::new_v4().simple()
        ));
        let paths = StoragePaths::with_dirs(dir.join("data"), Some(dir.join("audio")));
        (JsonStore::new(paths), dir)
    }

    #[test]
    fn round_trips_settings_and_projects_with_revision_bumps() {
        let (store, dir) = temp_store("roundtrip");
        let settings = store
            .update_settings(|s| {
                s.concurrency = 99;
                s.project = Some("Demo".into());
                Ok(())
            })
            .unwrap();
        assert_eq!(settings.concurrency, MAX_CONCURRENCY);
        assert_eq!(store.load_settings().unwrap().project.as_deref(), Some("Demo"));

        let names = store.create_project("Demo", None).unwrap();
        assert_eq!(names, vec!["Demo"]);

        let updated = store
            .update_project(Some("Demo"), |p| {
                p.sentences.push(Sentence {
                    id: "001_hi".into(),
                    text: "Hello".into(),
                    style_instruction: String::new(),
                    status: SentenceStatus::Generating,
                    audio_path: None,
                    audio_history: vec![],
                    duration: None,
                    error_message: None,
                });
                Ok(())
            })
            .unwrap();
        assert_eq!(updated.revision, 2);

        // Reload normalizes transient generating status to pending
        let reloaded = store.load_project(Some("Demo")).unwrap();
        assert_eq!(reloaded.sentences[0].status, SentenceStatus::Pending);

        let after_delete = store.delete_project("Demo").unwrap();
        assert!(after_delete.is_empty());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn concurrent_updates_preserve_all_revisions_via_file_lock() {
        let (store, dir) = temp_store("concurrency");
        store.create_project("Shared", None).unwrap();

        let mut handles = Vec::new();
        for i in 0..8 {
            let s = store.clone();
            handles.push(std::thread::spawn(move || {
                s.update_project(Some("Shared"), |p| {
                    p.sentences.push(Sentence {
                        id: format!("s_{i}"),
                        text: format!("Line {i}"),
                        style_instruction: String::new(),
                        status: SentenceStatus::Pending,
                        audio_path: None,
                        audio_history: vec![],
                        duration: None,
                        error_message: None,
                    });
                    Ok(())
                })
                .unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }

        let final_proj = store.load_project(Some("Shared")).unwrap();
        assert_eq!(final_proj.sentences.len(), 8);
        assert_eq!(final_proj.revision, 9);

        let _ = std::fs::remove_dir_all(dir);
    }
}
