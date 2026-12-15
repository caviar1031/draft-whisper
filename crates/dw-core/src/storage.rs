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

    fn with_shared_lock<T>(
        &self,
        scope: &str,
        f: impl FnOnce() -> Result<T, String>,
    ) -> Result<T, String> {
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
        let content =
            std::fs::read_to_string(path).map_err(|e| format!("Failed to read {path:?}: {e}"))?;
        if content.trim().is_empty() {
            return Ok(None);
        }
        serde_json::from_str(&content)
            .map(Some)
            .map_err(|e| format!("Failed to parse JSON {path:?}: {e}"))
    }

    fn write_json_atomic_unlocked<T: Serialize>(
        &self,
        path: &Path,
        value: &T,
    ) -> Result<(), String> {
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
        {
            use std::os::windows::ffi::OsStrExt;
            #[link(name = "kernel32")]
            extern "system" {
                fn MoveFileExW(
                    lpExistingFileName: *const u16,
                    lpNewFileName: *const u16,
                    dwFlags: u32,
                ) -> i32;
            }
            const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
            const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
            let src: Vec<u16> = tmp_path.as_os_str().encode_wide().chain(Some(0)).collect();
            let dst: Vec<u16> = path.as_os_str().encode_wide().chain(Some(0)).collect();
            // SAFETY: `src` and `dst` are null-terminated UTF-16 buffers kept alive across the call.
            let ok = unsafe {
                MoveFileExW(
                    src.as_ptr(),
                    dst.as_ptr(),
                    MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
                )
            };
            if ok == 0 {
                let err = std::io::Error::last_os_error();
                let _ = std::fs::remove_file(&tmp_path);
                return Err(format!("Failed to atomically replace {path:?}: {err}"));
            }
            Ok(())
        }

        #[cfg(not(target_os = "windows"))]
        {
            std::fs::rename(&tmp_path, path).map_err(|e| {
                let _ = std::fs::remove_file(&tmp_path);
                format!("Failed to atomically replace {path:?}: {e}")
            })
        }
    }

    // --- Legacy Migration Marker ---

    pub fn has_legacy_migration_marker(&self) -> Result<bool, String> {
        Ok(self.paths.data_dir()?.join(".legacy-migrated-v1").is_file())
    }

    pub fn write_legacy_migration_marker(&self) -> Result<(), String> {
        let marker = self.paths.data_dir()?.join(".legacy-migrated-v1");
        std::fs::write(&marker, b"1\n")
            .map_err(|e| format!("Failed to write migration marker {marker:?}: {e}"))
    }

    pub fn has_project_file(&self, project: Option<&str>) -> Result<bool, String> {
        Ok(self.paths.project_json_file(project)?.is_file())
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

    /// Path of a project file. Named projects are not created here; a missing
    /// file means the project was deleted. The default workspace may be created.
    fn project_json_path_for_write(&self, project_name: Option<&str>) -> Result<PathBuf, String> {
        match project_name {
            Some(name) => Ok(self.paths.project_metadata_dir(name)?.join("project.json")),
            None => self.paths.project_json_file(None),
        }
    }

    fn existing_project_json_targets(&self) -> Result<Vec<(Option<String>, PathBuf)>, String> {
        let root = self.paths.projects_data_root()?;
        let mut targets = Vec::new();
        let default_json = root.join("_default").join("project.json");
        if default_json.is_file() {
            targets.push((None, default_json));
        }
        for entry in std::fs::read_dir(&root)
            .map_err(|e| format!("Failed to read projects data directory: {e}"))?
        {
            let entry = entry.map_err(|e| format!("Failed to read entry: {e}"))?;
            if !entry.file_type().map(|kind| kind.is_dir()).unwrap_or(false) {
                continue;
            }
            let Some(name) = entry.file_name().to_str().map(str::to_string) else {
                continue;
            };
            if name == "_default" || name.starts_with('.') {
                continue;
            }
            let json = entry.path().join("project.json");
            if json.is_file() {
                targets.push((Some(name), json));
            }
        }
        Ok(targets)
    }

    /// Visit every project that already has `project.json` under a shared read lock.
    pub fn for_each_existing_project(
        &self,
        mut visitor: impl FnMut(Option<&str>, &Project) -> Result<(), String>,
    ) -> Result<(), String> {
        for (name, path) in self.existing_project_json_targets()? {
            let scope = Self::project_lock_scope(name.as_deref());
            self.with_shared_lock(&scope, || {
                if let Some(project) = self.read_json_unlocked::<Project>(&path)? {
                    visitor(name.as_deref(), &project)?;
                }
                Ok(())
            })?;
        }
        Ok(())
    }

    /// Apply `updater` to every project that already has `project.json`.
    /// Returning `Ok(false)` leaves that file unchanged.
    /// Returns `(project_name, new_revision)` for each modified project.
    pub fn update_each_existing_project(
        &self,
        mut updater: impl FnMut(&mut Project) -> Result<bool, String>,
    ) -> Result<Vec<(Option<String>, u64)>, String> {
        let targets = self.existing_project_json_targets()?;
        let mut modified = Vec::new();

        for (name, path) in targets {
            let scope = Self::project_lock_scope(name.as_deref());
            let outcome = self.with_exclusive_lock(&scope, || {
                let Some(mut project) = self.read_json_unlocked::<Project>(&path)? else {
                    return Ok(None);
                };
                let previous = project.sentences.clone();
                if !updater(&mut project)? {
                    return Ok(None);
                }
                let unreferenced = collect_unreferenced_audio(&previous, &project.sentences);
                project.revision += 1;
                project.updated_at = now_millis();
                self.write_json_atomic_unlocked(&path, &project)?;
                Ok(Some((project.revision, unreferenced)))
            })?;
            if let Some((revision, paths)) = outcome {
                if !paths.is_empty() {
                    let _ = delete_audio_files(&self.paths, &paths);
                }
                modified.push((name, revision));
            }
        }
        Ok(modified)
    }

    fn project_lock_scope(project: Option<&str>) -> String {
        match project {
            None => "project-_default".to_string(),
            Some(name) => format!(
                "project-{}-{:016x}",
                sanitize_filename(name),
                fnv1a_64(name.as_bytes())
            ),
        }
    }

    fn named_project_exists_unlocked(&self, name: &str) -> Result<bool, String> {
        let json_path = self.paths.project_json_file(Some(name))?;
        if json_path.is_file() {
            return Ok(true);
        }
        let audio_dir = self.paths.project_audio_dir(name)?;
        Ok(audio_dir.is_dir())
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
                    if name != "_default"
                        && !name.starts_with('.')
                        && entry.path().join("project.json").is_file()
                    {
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

    pub fn create_project(
        &self,
        name: &str,
        initial: Option<Project>,
    ) -> Result<Vec<String>, String> {
        let validated = validate_project_name(name)?.to_string();
        let meta_dir = self.paths.project_metadata_dir(&validated)?;
        let audio_dir = self.paths.project_audio_dir(&validated)?;
        let json_path = meta_dir.join("project.json");

        let scope = Self::project_lock_scope(Some(&validated));
        self.with_exclusive_lock(&scope, || {
            if json_path.exists() || audio_dir.exists() {
                return Err(format!("Project \"{validated}\" already exists"));
            }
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

    /// Migrate a legacy v0.1.3 named project onto disk without failing when its
    /// `audio/projects/<name>/` directory already exists.
    pub fn migrate_project_if_missing(
        &self,
        name: &str,
        mut project: Project,
    ) -> Result<bool, String> {
        let validated = validate_project_name(name)?.to_string();
        let meta_dir = self.paths.project_metadata_dir(&validated)?;
        let audio_dir = self.paths.project_audio_dir(&validated)?;
        let json_path = meta_dir.join("project.json");
        let scope = Self::project_lock_scope(Some(&validated));

        self.with_exclusive_lock(&scope, || {
            if json_path.is_file() {
                return Ok(false);
            }
            std::fs::create_dir_all(&meta_dir)
                .map_err(|e| format!("Failed to create project metadata directory: {e}"))?;
            std::fs::create_dir_all(&audio_dir)
                .map_err(|e| format!("Failed to create project audio directory: {e}"))?;
            project.revision = 1;
            project.updated_at = now_millis();
            self.write_json_atomic_unlocked(&json_path, &project)?;
            Ok(true)
        })
    }

    pub fn delete_project(&self, name: &str) -> Result<Vec<String>, String> {
        let validated = validate_project_name(name)?.to_string();
        let meta_dir = self.paths.project_metadata_dir(&validated)?;
        let audio_dir = self.paths.project_audio_dir(&validated)?;
        let scope = Self::project_lock_scope(Some(&validated));

        self.with_exclusive_lock(&scope, || {
            if !meta_dir.exists() && !audio_dir.exists() {
                return Err(format!("Project \"{validated}\" does not exist"));
            }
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
            if let Some(name) = project {
                let validated = validate_project_name(name)?;
                if !self.named_project_exists_unlocked(validated)? {
                    return Err(format!("Project \"{validated}\" does not exist"));
                }
            }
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
            if let Some(name) = project {
                let validated = validate_project_name(name)?;
                if !self.named_project_exists_unlocked(validated)? {
                    return Err(format!("Project \"{validated}\" does not exist"));
                }
            }
            Ok(self.read_json_unlocked(&path)?.unwrap_or_default())
        })
    }

    pub fn save_project(
        &self,
        project_name: Option<&str>,
        mut project: Project,
    ) -> Result<Project, String> {
        let path = self.project_json_path_for_write(project_name)?;
        let scope = Self::project_lock_scope(project_name);
        let removed_audio = self.with_exclusive_lock(&scope, || {
            if let Some(name) = project_name {
                let validated = validate_project_name(name)?;
                if !self.named_project_exists_unlocked(validated)? {
                    return Err(format!("Project \"{validated}\" does not exist"));
                }
            }
            let previous: Option<Project> = self.read_json_unlocked(&path)?;
            if let Some(prev) = &previous {
                if project.revision != prev.revision {
                    return Err(format!(
                        "Project revision conflict: expected {}, found {}",
                        project.revision, prev.revision
                    ));
                }
            }
            let unreferenced = previous
                .as_ref()
                .map(|prev| collect_unreferenced_audio(&prev.sentences, &project.sentences))
                .unwrap_or_default();
            let prev_rev = previous
                .as_ref()
                .map(|project| project.revision)
                .unwrap_or(0);
            project.revision = prev_rev + 1;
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
        let path = self.project_json_path_for_write(project_name)?;
        let scope = Self::project_lock_scope(project_name);
        let (updated, removed_audio) = self.with_exclusive_lock(&scope, || {
            if let Some(name) = project_name {
                let validated = validate_project_name(name)?;
                if !self.named_project_exists_unlocked(validated)? {
                    return Err(format!("Project \"{validated}\" does not exist"));
                }
            }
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
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                let perms = std::fs::Permissions::from_mode(0o600);
                let _ = std::fs::set_permissions(&path, perms);
            }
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

fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0100_0000_01b3);
    }
    hash
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::models::AudioVersion;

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
        assert_eq!(
            store.load_settings().unwrap().project.as_deref(),
            Some("Demo")
        );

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

    #[test]
    fn reading_a_missing_project_does_not_create_it_or_list_empty_folders() {
        let (store, dir) = temp_store("read-missing");
        let err = store
            .load_project(Some("Typo"))
            .expect_err("missing named project must error");
        assert!(err.contains("does not exist"), "unexpected error: {err}");

        let typo = dir.join("data").join("projects").join("Typo");
        assert!(!typo.exists(), "reading a missing project created {typo:?}");
        assert!(
            store.list_project_names().unwrap().is_empty(),
            "missing project was listed: {:?}",
            store.list_project_names().unwrap()
        );

        let shell = dir.join("data").join("projects").join("EmptyShell");
        std::fs::create_dir_all(&shell).unwrap();
        assert!(
            !store
                .list_project_names()
                .unwrap()
                .iter()
                .any(|name| name == "EmptyShell"),
            "directory without project.json was listed"
        );

        let legacy_audio = store.paths().project_audio_dir("Legacy").unwrap();
        std::fs::create_dir_all(&legacy_audio).unwrap();
        assert!(
            store
                .list_project_names()
                .unwrap()
                .iter()
                .any(|name| name == "Legacy"),
            "legacy audio-only project was dropped"
        );
        assert!(store
            .load_project(Some("Legacy"))
            .unwrap()
            .sentences
            .is_empty());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn non_ascii_project_names_have_distinct_lock_scopes_and_missing_delete_errors() {
        let (store, dir) = temp_store("lock-scopes");
        assert_ne!(
            JsonStore::project_lock_scope(Some("视频一")),
            JsonStore::project_lock_scope(Some("配音二"))
        );

        let del_err = store
            .delete_project("NoSuchProject")
            .expect_err("deleting missing project must return error");
        assert!(del_err.contains("does not exist"), "{del_err}");

        let legacy_audio = store.paths().project_audio_dir("LegacyAudio").unwrap();
        std::fs::create_dir_all(&legacy_audio).unwrap();
        let migrated = store
            .migrate_project_if_missing("LegacyAudio", Project::default())
            .unwrap();
        assert!(migrated);
        assert!(!store
            .migrate_project_if_missing("LegacyAudio", Project::default())
            .unwrap());

        let _ = std::fs::remove_dir_all(dir);
    }

    fn sentence_with_audio(id: &str, text: &str, audio_path: &str) -> Sentence {
        Sentence {
            id: id.into(),
            text: text.into(),
            style_instruction: String::new(),
            status: SentenceStatus::Completed,
            audio_path: Some(audio_path.into()),
            audio_history: vec![AudioVersion {
                audio_path: audio_path.into(),
                created_at: 10,
            }],
            duration: None,
            error_message: None,
        }
    }

    #[test]
    fn save_project_rejects_a_stale_snapshot_and_keeps_newer_audio() {
        let (store, dir) = temp_store("stale-snapshot");
        store.create_project("Demo", None).unwrap();
        let updated = store
            .update_project(Some("Demo"), |project| {
                project
                    .sentences
                    .push(sentence_with_audio("001", "Hello", "/audio/mcp.wav"));
                Ok(())
            })
            .unwrap();

        let mut stale = updated.clone();
        stale.revision = updated.revision - 1;
        stale.sentences[0].audio_path = None;
        stale.sentences[0].audio_history.clear();
        stale.sentences[0].text = "Typed before the MCP write".into();

        let error = store
            .save_project(Some("Demo"), stale)
            .expect_err("stale snapshot must not replace the stored project");
        assert!(
            error.contains("revision conflict"),
            "unexpected error: {error}"
        );

        let kept = store.load_project(Some("Demo")).unwrap();
        assert_eq!(kept.revision, updated.revision);
        assert_eq!(kept.sentences[0].text, "Hello");
        assert_eq!(
            kept.sentences[0].audio_path.as_deref(),
            Some("/audio/mcp.wav")
        );

        let mut current = kept.clone();
        current.sentences[0].text = "Edited on the current revision".into();
        let saved = store.save_project(Some("Demo"), current).unwrap();
        assert_eq!(saved.revision, kept.revision + 1);
        assert_eq!(saved.sentences[0].text, "Edited on the current revision");
        assert_eq!(
            saved.sentences[0].audio_path.as_deref(),
            Some("/audio/mcp.wav")
        );

        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn saving_a_deleted_named_project_does_not_recreate_it() {
        let (store, dir) = temp_store("deleted-project");
        store.create_project("Demo", None).unwrap();
        let saved = store
            .update_project(Some("Demo"), |project| {
                project.sentences.push(Sentence {
                    id: "001".into(),
                    text: "Keep me deleted".into(),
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
        store.delete_project("Demo").unwrap();

        let save_error = store
            .save_project(Some("Demo"), saved)
            .expect_err("saving a deleted project must not recreate it");
        assert!(
            save_error.contains("does not exist"),
            "unexpected error: {save_error}"
        );
        let update_error = store
            .update_project(Some("Demo"), |_| Ok(()))
            .expect_err("updating a deleted project must not recreate it");
        assert!(
            update_error.contains("does not exist"),
            "unexpected error: {update_error}"
        );
        assert!(store.list_project_names().unwrap().is_empty());
        assert!(!dir.join("data").join("projects").join("Demo").exists());

        let created = store.save_project(None, Project::default()).unwrap();
        assert_eq!(created.revision, 1);
        assert!(dir
            .join("data")
            .join("projects")
            .join("_default")
            .join("project.json")
            .is_file());

        let _ = std::fs::remove_dir_all(dir);
    }
}
