use std::path::{Path, PathBuf};

pub const APP_IDENTIFIER: &str = "com.github.caviar1031.draftwhisper";

/// Legacy Bundle Identifiers retained in the read/delete allowlist so audio files
/// created by older app versions remain accessible.
const LEGACY_APP_IDENTIFIERS: &[&str] = &["com.draftwhisper.app", "top.caviarlab.draftwhisper"];

/// Platform- and Tauri-independent storage path resolver shared by the desktop
/// app and the standalone MCP server.
#[derive(Clone, Debug)]
pub struct StoragePaths {
    data_dir: PathBuf,
    audio_dir_override: Option<PathBuf>,
    cache_dir_override: Option<PathBuf>,
}

impl StoragePaths {
    /// Resolve default storage paths aligned with Tauri's `app_data_dir` and `app_cache_dir`.
    /// Environment variables `DRAFT_WHISPER_DATA_DIR` and `DRAFT_WHISPER_AUDIO_DIR` take precedence.
    pub fn resolve_default() -> Result<Self, String> {
        let data_dir = if let Ok(custom) = std::env::var("DRAFT_WHISPER_DATA_DIR") {
            let trimmed = custom.trim();
            if !trimmed.is_empty() {
                PathBuf::from(trimmed)
            } else {
                default_app_data_dir()?
            }
        } else {
            default_app_data_dir()?
        };

        let audio_dir_override = std::env::var("DRAFT_WHISPER_AUDIO_DIR")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);

        let cache_dir_override = default_app_cache_dir().ok();

        Ok(Self {
            data_dir,
            audio_dir_override,
            cache_dir_override,
        })
    }

    /// Construct explicit paths (used by Tauri setup or unit/integration tests).
    pub fn with_dirs(data_dir: PathBuf, audio_dir: Option<PathBuf>) -> Self {
        Self {
            data_dir,
            audio_dir_override: audio_dir,
            cache_dir_override: None,
        }
    }

    /// Construct paths from Tauri's resolved `app_data_dir` and `app_cache_dir`.
    pub fn from_tauri_dirs(data_dir: PathBuf, cache_dir: Option<PathBuf>) -> Self {
        let env_data = std::env::var("DRAFT_WHISPER_DATA_DIR")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        let env_audio = std::env::var("DRAFT_WHISPER_AUDIO_DIR")
            .ok()
            .map(|v| v.trim().to_string())
            .filter(|v| !v.is_empty())
            .map(PathBuf::from);
        Self {
            data_dir: env_data.unwrap_or(data_dir),
            audio_dir_override: env_audio,
            cache_dir_override: cache_dir,
        }
    }

    pub fn data_dir(&self) -> Result<PathBuf, String> {
        if let Err(error) = std::fs::create_dir_all(&self.data_dir) {
            return Err(format!(
                "Failed to create data directory {:?}: {error}",
                self.data_dir
            ));
        }
        Ok(self.data_dir.clone())
    }

    pub fn locks_dir(&self) -> Result<PathBuf, String> {
        let dir = self.data_dir()?.join(".locks");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create locks directory: {e}"))?;
        Ok(dir)
    }

    pub fn settings_file(&self) -> Result<PathBuf, String> {
        Ok(self.data_dir()?.join("settings.json"))
    }

    pub fn voice_designs_file(&self) -> Result<PathBuf, String> {
        Ok(self.data_dir()?.join("voice-designs.json"))
    }

    pub fn voice_samples_file(&self) -> Result<PathBuf, String> {
        Ok(self.data_dir()?.join("voice-samples.json"))
    }

    pub fn runtime_file(&self) -> Result<PathBuf, String> {
        Ok(self.data_dir()?.join("runtime.json"))
    }

    pub fn projects_data_root(&self) -> Result<PathBuf, String> {
        let dir = self.data_dir()?.join("projects");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create projects data directory: {e}"))?;
        Ok(dir)
    }

    pub fn project_json_file(&self, project: Option<&str>) -> Result<PathBuf, String> {
        let root = self.projects_data_root()?;
        let dir = match project {
            None => root.join("_default"),
            Some(name) => {
                let validated = validate_project_name(name)?;
                root.join(validated)
            }
        };
        Ok(dir.join("project.json"))
    }

    pub fn project_metadata_dir(&self, name: &str) -> Result<PathBuf, String> {
        let validated = validate_project_name(name)?;
        Ok(self.projects_data_root()?.join(validated))
    }

    /// Return a writable audio directory using the 3-tier fallback:
    /// explicit override -> `app_cache_dir/audio` -> `app_data_dir/audio` -> `./.cache/audio`.
    pub fn ensure_audio_dir(&self) -> Result<PathBuf, String> {
        if let Some(ref explicit) = self.audio_dir_override {
            std::fs::create_dir_all(explicit)
                .map_err(|e| format!("Failed to create audio directory {explicit:?}: {e}"))?;
            return Ok(explicit.clone());
        }

        let mut candidates = Vec::new();
        if let Some(ref cache_dir) = self.cache_dir_override {
            candidates.push(cache_dir.join("audio"));
        }
        candidates.push(self.data_dir.join("audio"));

        for dir in &candidates {
            if let Err(e) = std::fs::create_dir_all(dir) {
                log::warn!("Failed to create audio directory {dir:?}: {e}");
                continue;
            }
            let probe = dir.join("._wprobe");
            match std::fs::write(&probe, b"") {
                Ok(()) => {
                    let _ = std::fs::remove_file(&probe);
                    return Ok(dir.clone());
                }
                Err(e) => {
                    log::warn!("Failed to write audio directory probe {dir:?}: {e}");
                    let _ = std::fs::remove_file(&probe);
                }
            }
        }

        let local = std::env::current_dir()
            .map_err(|e| format!("Failed to get cwd: {e}"))?
            .join(".cache")
            .join("audio");
        if let Err(e) = std::fs::create_dir_all(&local) {
            return Err(format!(
                "All directories unwritable, local fallback also failed: {local:?} -> {e}"
            ));
        }
        let probe = local.join("._wprobe");
        std::fs::write(&probe, b"").map_err(|e| {
            format!("All directories unwritable, local fallback probe failed: {local:?} -> {e}")
        })?;
        let _ = std::fs::remove_file(&probe);
        Ok(local)
    }

    pub fn allowed_audio_dirs(&self) -> Result<Vec<PathBuf>, String> {
        let current = self.ensure_audio_dir()?;
        let mut dirs = vec![current];

        if let Some(ref explicit) = self.audio_dir_override {
            if explicit.is_dir() && !dirs.iter().any(|dir| dir == explicit) {
                dirs.push(explicit.clone());
            }
        }
        if let Some(ref cache_dir) = self.cache_dir_override {
            let candidate = cache_dir.join("audio");
            if candidate.is_dir() && !dirs.iter().any(|dir| dir == &candidate) {
                dirs.push(candidate);
            }
        }
        let data_audio = self.data_dir.join("audio");
        if data_audio.is_dir() && !dirs.iter().any(|dir| dir == &data_audio) {
            dirs.push(data_audio);
        }
        if let Ok(cwd) = std::env::current_dir() {
            let local_audio = cwd.join(".cache").join("audio");
            if local_audio.is_dir() && !dirs.iter().any(|dir| dir == &local_audio) {
                dirs.push(local_audio);
            }
        }

        for base in [self.cache_dir_override.as_ref(), Some(&self.data_dir)]
            .into_iter()
            .flatten()
        {
            let Some(parent) = base.parent() else {
                continue;
            };
            for identifier in LEGACY_APP_IDENTIFIERS {
                let legacy = parent.join(identifier).join("audio");
                if legacy.is_dir() && !dirs.iter().any(|dir| dir == &legacy) {
                    dirs.push(legacy);
                }
            }
        }

        Ok(dirs)
    }

    pub fn is_in_audio_dir(&self, path: &str) -> Result<PathBuf, String> {
        let audio_dirs = self.allowed_audio_dirs()?;
        let canonical_dirs = audio_dirs
            .iter()
            .map(|dir| {
                dir.canonicalize()
                    .map_err(|e| format!("Failed to canonicalize audio dir: {e}"))
            })
            .collect::<Result<Vec<_>, _>>()?;

        let target = Path::new(path);
        let canonical_path = if target.exists() {
            target
                .canonicalize()
                .map_err(|e| format!("Failed to resolve path: {e}"))?
        } else {
            let parent = target.parent().unwrap_or(target);
            let canonical_parent = parent
                .canonicalize()
                .map_err(|e| format!("Parent directory not found or unresolvable: {e}"))?;
            canonical_parent.join(target.file_name().unwrap_or_default())
        };

        if !is_path_in_allowed_dirs(&canonical_path, &canonical_dirs) {
            let allowed = canonical_dirs
                .iter()
                .map(|dir| dir.display().to_string())
                .collect::<Vec<_>>()
                .join(", ");
            return Err(format!(
                "Path is outside audio directories: {} (allowed: {})",
                path, allowed
            ));
        }
        Ok(canonical_path)
    }

    pub fn projects_audio_root(&self) -> Result<PathBuf, String> {
        let root = self.ensure_audio_dir()?.join("projects");
        std::fs::create_dir_all(&root)
            .map_err(|e| format!("Failed to create projects audio root: {e}"))?;
        Ok(root)
    }

    pub fn project_audio_dir(&self, name: &str) -> Result<PathBuf, String> {
        let validated = validate_project_name(name)?;
        Ok(self.projects_audio_root()?.join(validated))
    }

    pub fn voice_previews_dir(&self) -> Result<PathBuf, String> {
        let dir = self.ensure_audio_dir()?.join("voice-previews");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create voice previews directory: {e}"))?;
        Ok(dir)
    }

    pub fn voice_samples_dir(&self) -> Result<PathBuf, String> {
        let dir = self.ensure_audio_dir()?.join("voice-samples");
        std::fs::create_dir_all(&dir)
            .map_err(|e| format!("Failed to create voice samples directory: {e}"))?;
        Ok(dir)
    }
}

fn default_app_data_dir() -> Result<PathBuf, String> {
    let base =
        dirs::data_dir().ok_or_else(|| "Unable to resolve system data directory".to_string())?;
    Ok(base.join(APP_IDENTIFIER))
}

fn default_app_cache_dir() -> Result<PathBuf, String> {
    let base =
        dirs::cache_dir().ok_or_else(|| "Unable to resolve system cache directory".to_string())?;
    Ok(base.join(APP_IDENTIFIER))
}

pub fn is_path_in_allowed_dirs(path: &Path, dirs: &[PathBuf]) -> bool {
    dirs.iter().any(|dir| path.starts_with(dir))
}

pub fn sanitize_filename(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '-' || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

pub fn validate_project_name(name: &str) -> Result<&str, String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err("Project name cannot be empty".into());
    }
    if trimmed == "."
        || trimmed == ".."
        || trimmed == "_default"
        || trimmed.starts_with('.')
        || trimmed.contains('/')
        || trimmed.contains('\\')
    {
        return Err(
            "Project name cannot contain /, \\, start with ., or use reserved name _default".into(),
        );
    }

    #[cfg(target_os = "windows")]
    validate_windows_project_name(trimmed)?;

    Ok(trimmed)
}

#[cfg(target_os = "windows")]
fn validate_windows_project_name(name: &str) -> Result<(), String> {
    if name.ends_with('.')
        || name.chars().any(|character| {
            character <= '\u{1f}' || matches!(character, '<' | '>' | ':' | '"' | '|' | '?' | '*')
        })
    {
        return Err("Project name contains characters that are not allowed on Windows".into());
    }

    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let is_reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || stem
            .strip_prefix("COM")
            .or_else(|| stem.strip_prefix("LPT"))
            .is_some_and(|number| {
                matches!(number, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            });
    if is_reserved {
        return Err("Project name is reserved by Windows".into());
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_project_names() {
        for invalid in [
            "",
            " ",
            ".hidden",
            "..",
            "../escape",
            "nested/name",
            "nested\\name",
            "_default",
        ] {
            assert!(
                validate_project_name(invalid).is_err(),
                "accepted {invalid:?}"
            );
        }
        assert_eq!(
            validate_project_name(" Demo Project ").unwrap(),
            "Demo Project"
        );
    }

    #[test]
    fn sanitizes_generated_file_names() {
        assert_eq!(sanitize_filename("001_你好/A"), "001____A");
        assert_eq!(sanitize_filename("safe-Name_42"), "safe-Name_42");
    }

    #[test]
    fn accepts_current_and_legacy_audio_dirs_only() {
        let current = PathBuf::from("/tmp/draft-whisper/current/audio");
        let legacy = PathBuf::from("/tmp/draft-whisper/legacy/audio");
        let allowed = vec![current.clone(), legacy.clone()];

        assert!(is_path_in_allowed_dirs(
            &current.join("projects/demo/audio.wav"),
            &allowed
        ));
        assert!(is_path_in_allowed_dirs(
            &legacy.join("projects/demo/audio.wav"),
            &allowed
        ));
        assert!(!is_path_in_allowed_dirs(
            &PathBuf::from("/tmp/draft-whisper/other/audio.wav"),
            &allowed
        ));
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn rejects_windows_reserved_project_names() {
        for invalid in [
            "bad:name",
            "bad*name",
            "bad?name",
            "bad\"name",
            "bad<name",
            "bad>name",
            "bad|name",
            "trailing.",
            "CON",
            "con.txt",
            "NUL",
            "COM1",
            "lpt9.project",
        ] {
            assert!(
                validate_project_name(invalid).is_err(),
                "accepted {invalid:?}"
            );
        }
        assert_eq!(
            validate_project_name("Windows Project").unwrap(),
            "Windows Project"
        );
    }
}
