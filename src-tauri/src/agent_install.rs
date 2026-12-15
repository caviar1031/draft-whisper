#[cfg(unix)]
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use dw_core::StoragePaths;

pub const BUNDLED_SKILL_MD: &str = include_str!("../../skills/draft-whisper/SKILL.md");

/// Ensure the bundled `SKILL.md` is materialized inside DraftWhisper's own data
/// directory without rewriting the file unnecessarily when contents are unchanged.
pub fn ensure_local_skill_file(paths: &StoragePaths) -> Result<PathBuf, String> {
    let skill_path = paths
        .data_dir()?
        .join("skills")
        .join("draft-whisper")
        .join("SKILL.md");
    if let Ok(existing) = std::fs::read_to_string(&skill_path) {
        if existing == BUNDLED_SKILL_MD {
            return Ok(skill_path);
        }
    }
    if let Some(parent) = skill_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create local skill directory {parent:?}: {e}"))?;
    }
    std::fs::write(&skill_path, BUNDLED_SKILL_MD)
        .map_err(|e| format!("Failed to write local skill file {skill_path:?}: {e}"))?;
    Ok(skill_path)
}

pub fn cli_binary_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "draft-whisper-cli.exe"
    } else {
        "draft-whisper-cli"
    }
}

pub fn installed_cli_name() -> &'static str {
    if cfg!(target_os = "windows") {
        "draft-whisper.exe"
    } else {
        "draft-whisper"
    }
}

pub fn resolve_bundled_cli_binary() -> (String, bool) {
    let bin_name = cli_binary_name();
    if let Some(found) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join(bin_name)))
        .filter(|candidate| candidate.is_file())
    {
        return (found.to_string_lossy().to_string(), true);
    }
    (bin_name.to_string(), false)
}

pub fn resolve_installed_cli_path() -> Result<PathBuf, String> {
    #[cfg(target_os = "windows")]
    {
        let base = std::env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os("USERPROFILE")
                    .map(PathBuf::from)
                    .map(|home| home.join("AppData").join("Local"))
            })
            .ok_or_else(|| "Unable to resolve %LOCALAPPDATA% directory".to_string())?;
        Ok(base
            .join("DraftWhisper")
            .join("bin")
            .join(installed_cli_name()))
    }
    #[cfg(not(target_os = "windows"))]
    {
        let home = std::env::var_os("HOME")
            .map(PathBuf::from)
            .ok_or_else(|| "Unable to resolve HOME directory".to_string())?;
        Ok(home.join(".local").join("bin").join(installed_cli_name()))
    }
}

#[cfg(unix)]
fn is_managed_cli_symlink(installed_path: &Path, bundled_path: &Path) -> bool {
    let Ok(target) = std::fs::read_link(installed_path) else {
        return false;
    };
    if target == bundled_path {
        return true;
    }
    let file_name = target.file_name();
    if file_name != Some(OsStr::new("draft-whisper-cli")) && file_name != Some(OsStr::new("dw")) {
        return false;
    }
    let normalized = target.to_string_lossy().to_ascii_lowercase();
    normalized.contains("draft-whisper") || normalized.contains("draftwhisper")
}

pub fn is_cli_installed(installed_path: &Path, bundled_path: &str, bundled_exists: bool) -> bool {
    #[cfg(unix)]
    {
        if !bundled_exists {
            return is_managed_cli_symlink(installed_path, Path::new(bundled_path))
                && installed_path.is_file();
        }
        if let Ok(target) = std::fs::read_link(installed_path) {
            return target == Path::new(bundled_path) && installed_path.is_file();
        }
        false
    }
    #[cfg(not(unix))]
    {
        let _ = (bundled_path, bundled_exists);
        installed_path.is_file()
    }
}

pub fn is_dir_in_path(dir: &Path) -> bool {
    let Some(path_var) = std::env::var_os("PATH") else {
        return false;
    };
    let canonical_dir = std::fs::canonicalize(dir).unwrap_or_else(|_| dir.to_path_buf());
    std::env::split_paths(&path_var).any(|entry| {
        if entry == dir {
            return true;
        }
        std::fs::canonicalize(&entry)
            .map(|c| c == canonical_dir)
            .unwrap_or(false)
    })
}

pub fn install_cli_binary_at(
    bundled_path: &Path,
    installed_path: &Path,
) -> Result<PathBuf, String> {
    let Some(parent) = installed_path.parent() else {
        return Err("Invalid CLI install path".into());
    };
    std::fs::create_dir_all(parent)
        .map_err(|e| format!("Failed to create CLI directory {parent:?}: {e}"))?;

    #[cfg(unix)]
    {
        if std::fs::symlink_metadata(installed_path).is_ok() {
            // ~/.local/bin is shared. Only replace a symlink this app installed.
            if !is_managed_cli_symlink(installed_path, bundled_path) {
                return Err(format!(
                    "Refusing to replace unmanaged file at {installed_path:?}; remove it manually if intended."
                ));
            }
            std::fs::remove_file(installed_path).map_err(|e| {
                format!("Failed to remove existing CLI entry {installed_path:?}: {e}")
            })?;
        }
        std::os::unix::fs::symlink(bundled_path, installed_path)
            .map_err(|e| format!("Failed to symlink CLI to {installed_path:?}: {e}"))?;
    }

    #[cfg(not(unix))]
    {
        std::fs::copy(bundled_path, installed_path)
            .map_err(|e| format!("Failed to install CLI to {installed_path:?}: {e}"))?;
    }

    Ok(installed_path.to_path_buf())
}

pub fn install_cli_binary() -> Result<PathBuf, String> {
    let (bundled, exists) = resolve_bundled_cli_binary();
    if !exists {
        return Err(format!(
            "Bundled `{}` binary was not found next to the application executable",
            cli_binary_name()
        ));
    }
    let bundled_path = PathBuf::from(&bundled);
    let installed_path = resolve_installed_cli_path()?;
    install_cli_binary_at(&bundled_path, &installed_path)
}

pub fn uninstall_cli_binary_at(installed_path: &Path, bundled_path: &str) -> Result<(), String> {
    let meta = match std::fs::symlink_metadata(installed_path) {
        Ok(meta) => meta,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(err) => {
            return Err(format!(
                "Failed to inspect CLI entry {installed_path:?}: {err}"
            ))
        }
    };

    #[cfg(unix)]
    {
        if !meta.file_type().is_symlink()
            || !is_managed_cli_symlink(installed_path, Path::new(bundled_path))
        {
            return Err(format!(
                "Refusing to remove unmanaged file at {installed_path:?}; remove it manually if intended."
            ));
        }
    }

    #[cfg(not(unix))]
    {
        let _ = bundled_path;
        if !meta.is_file() {
            return Err(format!(
                "Refusing to remove non-file entry at {installed_path:?}"
            ));
        }
    }

    std::fs::remove_file(installed_path)
        .map_err(|e| format!("Failed to remove CLI entry {installed_path:?}: {e}"))
}

pub fn uninstall_cli_binary() -> Result<(), String> {
    let (bundled, _) = resolve_bundled_cli_binary();
    let installed_path = resolve_installed_cli_path()?;
    uninstall_cli_binary_at(&installed_path, &bundled)
}

pub fn shell_quote_command(cmd: &str) -> String {
    if cmd.contains(' ') {
        format!("\"{cmd}\"")
    } else {
        cmd.to_string()
    }
}

pub fn build_setup_prompt_zh(command: &str, skill_path: &str, cli_in_path: bool) -> String {
    let cmd = shell_quote_command(command);
    let path_note = if cli_in_path || command == "draft-whisper" {
        ""
    } else {
        "（如尚未将 `~/.local/bin` 或 `%LOCALAPPDATA%\\DraftWhisper\\bin` 加入 PATH，可直接调用上述完整路径）"
    };
    format!(
        "请帮我将 DraftWhisper 接入你的 Agent 工作流，并安装配套 Skill：\n\
         \n\
         1. 优先使用 DraftWhisper CLI{path_note}：\n\
            - 命令：`{cmd}`（支持 `--json` 输出与 `--stdin` 管道，App 打开时会实时同步到界面，关闭时也能离线运行）\n\
            - 请先运行 `{cmd} status --json` 与 `{cmd} configs list --json` 验证连接并查看可用配音配置与音色。\n\
         \n\
         2. 配套 Agent Skill（如当前环境支持 Skills）：\n\
            - 本地 Skill 文件：`{skill_path}`\n\
            请将其安装到你的 Skills 目录（如 `~/.agents/skills/draft-whisper/SKILL.md` 或 `~/.claude/skills/draft-whisper/SKILL.md`）。\n\
         \n\
         3. 如当前客户端仅支持 MCP（例如 Claude Desktop）：\n\
            - 可在 MCP 配置中添加 stdio 服务：command 为 `{command}`，args 为 `[\"mcp\"]`。"
    )
}

pub fn build_setup_prompt_en(command: &str, skill_path: &str, cli_in_path: bool) -> String {
    let cmd = shell_quote_command(command);
    let path_note = if cli_in_path || command == "draft-whisper" {
        ""
    } else {
        " (if it is not in PATH yet, invoke the quoted full path directly)"
    };
    format!(
        "Please connect DraftWhisper to your agent workflow and install its companion Skill:\n\
         \n\
         1. Prefer the DraftWhisper CLI{path_note}:\n\
            - Command: `{cmd}` (supports `--json` output and `--stdin`; syncs live with the desktop app when open, and works offline when closed)\n\
            - Run `{cmd} status --json` and `{cmd} configs list --json` to verify setup and list available TTS configs and voices.\n\
         \n\
         2. Companion Agent Skill (if your environment supports Skills):\n\
            - Local Skill file: `{skill_path}`\n\
            Copy it into your Skills directory (e.g. `~/.agents/skills/draft-whisper/SKILL.md` or `~/.claude/skills/draft-whisper/SKILL.md`).\n\
         \n\
         3. For MCP-only clients (such as Claude Desktop):\n\
            - Add a stdio MCP server with command `{command}` and args `[\"mcp\"]`."
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(label: &str) -> PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = std::env::temp_dir().join(format!("dw-agent-install-{label}-{nanos}"));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn install_and_uninstall_cli_lifecycle_and_idempotency() {
        let dir = temp_dir("lifecycle");
        let bundled = dir.join("draft-whisper").join(cli_binary_name());
        std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        std::fs::write(&bundled, b"draft-whisper-cli-binary").unwrap();

        let installed = dir.join("bin").join(installed_cli_name());
        install_cli_binary_at(&bundled, &installed).unwrap();
        assert!(is_cli_installed(
            &installed,
            bundled.to_str().unwrap(),
            true
        ));

        uninstall_cli_binary_at(&installed, bundled.to_str().unwrap()).unwrap();
        assert!(std::fs::symlink_metadata(&installed).is_err());

        // Idempotent when already removed.
        uninstall_cli_binary_at(&installed, bundled.to_str().unwrap()).unwrap();

        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn uninstall_removes_stale_managed_symlink_and_protects_unrelated_files() {
        let dir = temp_dir("safety");
        let bin_dir = dir.join("bin");
        std::fs::create_dir_all(&bin_dir).unwrap();

        let stale_target = dir
            .join("draft-whisper-old-build")
            .join("draft-whisper-cli");
        let installed = bin_dir.join(installed_cli_name());
        std::os::unix::fs::symlink(&stale_target, &installed).unwrap();
        uninstall_cli_binary_at(&installed, "/other/current/draft-whisper-cli").unwrap();
        assert!(std::fs::symlink_metadata(&installed).is_err());

        // Regular file at ~/.local/bin/draft-whisper must not be deleted.
        std::fs::write(&installed, b"user-script").unwrap();
        assert!(!is_cli_installed(
            &installed,
            "/other/current/draft-whisper-cli",
            true
        ));
        assert!(uninstall_cli_binary_at(&installed, "/other/current/draft-whisper-cli").is_err());
        assert!(installed.is_file());
        std::fs::remove_file(&installed).unwrap();

        // Unrelated symlink must not be deleted.
        let unrelated_target = dir.join("other-tool");
        std::fs::write(&unrelated_target, b"other").unwrap();
        std::os::unix::fs::symlink(&unrelated_target, &installed).unwrap();
        assert!(uninstall_cli_binary_at(&installed, "/other/current/draft-whisper-cli").is_err());
        assert!(std::fs::symlink_metadata(&installed).is_ok());

        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(unix)]
    #[test]
    fn install_leaves_a_regular_file_in_place_and_fails() {
        let dir = temp_dir("install-unowned");
        let bundled = dir.join("DraftWhisper.app").join(cli_binary_name());
        std::fs::create_dir_all(bundled.parent().unwrap()).unwrap();
        std::fs::write(&bundled, b"draft-whisper-cli-binary").unwrap();
        let bundled_name = bundled.to_str().unwrap();

        let installed = dir.join("bin").join(installed_cli_name());
        std::fs::create_dir_all(installed.parent().unwrap()).unwrap();
        std::fs::write(&installed, b"user-script").unwrap();

        let error = install_cli_binary_at(&bundled, &installed).unwrap_err();
        let meta = std::fs::symlink_metadata(&installed).unwrap();
        assert!(
            meta.is_file(),
            "a regular file at the destination must stay"
        );
        assert!(!meta.file_type().is_symlink());
        assert_eq!(std::fs::read(&installed).unwrap(), b"user-script");
        assert!(
            error.contains("Refusing"),
            "install should fail instead of replacing the file: {error}"
        );
        std::fs::remove_file(&installed).unwrap();

        // Reinstalling over the app's own symlink still replaces it.
        install_cli_binary_at(&bundled, &installed).unwrap();
        assert_eq!(std::fs::read_link(&installed).unwrap(), bundled);
        install_cli_binary_at(&bundled, &installed).unwrap();
        assert_eq!(std::fs::read_link(&installed).unwrap(), bundled);
        assert!(is_cli_installed(&installed, bundled_name, true));
        std::fs::remove_file(&installed).unwrap();

        // An unrelated symlink is not owned by the app.
        let unrelated = dir.join("other-tool");
        std::fs::write(&unrelated, b"other").unwrap();
        std::os::unix::fs::symlink(&unrelated, &installed).unwrap();
        let unrelated_error = install_cli_binary_at(&bundled, &installed).unwrap_err();
        assert_eq!(std::fs::read_link(&installed).unwrap(), unrelated);
        assert!(unrelated_error.contains("Refusing"), "{unrelated_error}");
        std::fs::remove_file(&installed).unwrap();

        // A previous app build's symlink is still managed and can be replaced.
        let stale = dir
            .join("draft-whisper-old-build")
            .join("draft-whisper-cli");
        std::os::unix::fs::symlink(&stale, &installed).unwrap();
        install_cli_binary_at(&bundled, &installed).unwrap();
        assert_eq!(std::fs::read_link(&installed).unwrap(), bundled);

        let _ = std::fs::remove_dir_all(dir);
    }
}
