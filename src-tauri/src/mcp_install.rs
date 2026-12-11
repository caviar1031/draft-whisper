use std::path::PathBuf;

use dw_core::StoragePaths;

pub const BUNDLED_SKILL_MD: &str = include_str!("../../skills/draft-whisper/SKILL.md");

/// Ensure the bundled `SKILL.md` is materialized inside DraftWhisper's own data
/// directory so an Agent can read or copy it when following the setup prompt.
pub fn ensure_local_skill_file(paths: &StoragePaths) -> Result<PathBuf, String> {
    let skill_path = paths
        .data_dir()?
        .join("skills")
        .join("draft-whisper")
        .join("SKILL.md");
    if let Some(parent) = skill_path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|e| format!("Failed to create local skill directory {parent:?}: {e}"))?;
    }
    std::fs::write(&skill_path, BUNDLED_SKILL_MD)
        .map_err(|e| format!("Failed to write local skill file {skill_path:?}: {e}"))?;
    Ok(skill_path)
}

pub fn build_setup_prompt_zh(
    http_url: &str,
    binary_path: Option<&str>,
    skill_path: &str,
) -> String {
    let stdio_line = match binary_path {
        Some(bin) => format!("\n   - 可选离线 stdio 命令（App 未打开时也可用）：`{bin}`"),
        None => String::new(),
    };
    format!(
        "请帮我将 DraftWhisper 接入你的 MCP 工具，并安装配套的 Agent Skill：\n\
         \n\
         1. MCP 服务配置（名称：`draft-whisper`）：\n\
            - Streamable HTTP URL：`{http_url}`{stdio_line}\n\
            请根据你当前所处的环境（Claude Code / Codex / Cursor / Antigravity / Claude Desktop 等），将上述 MCP 添加到你的配置中，并保留我现有的其他配置。\n\
         \n\
         2. 配套 Agent Skill（如当前环境支持 Skills）：\n\
            - 本地 Skill 文件：`{skill_path}`\n\
            请将其安装到你的 Skills 目录（如 `~/.agents/skills/draft-whisper/SKILL.md` 或 `~/.claude/skills/draft-whisper/SKILL.md`）。\n\
         \n\
         3. 配置完成后，请调用 DraftWhisper 的 `list_api_configs` 工具验证连接是否正常，并告诉我当前可用的配音配置与音色。"
    )
}

pub fn build_setup_prompt_en(
    http_url: &str,
    binary_path: Option<&str>,
    skill_path: &str,
) -> String {
    let stdio_line = match binary_path {
        Some(bin) => format!("\n   - Optional offline stdio command (works even when the app is closed): `{bin}`"),
        None => String::new(),
    };
    format!(
        "Please connect DraftWhisper to your MCP tools and install its companion Agent Skill:\n\
         \n\
         1. MCP Server (name: `draft-whisper`):\n\
            - Streamable HTTP URL: `{http_url}`{stdio_line}\n\
            Add this MCP server to your client configuration (Claude Code / Codex / Cursor / Antigravity / Claude Desktop, etc.) while preserving all existing entries.\n\
         \n\
         2. Companion Agent Skill (if your environment supports Skills):\n\
            - Local Skill file: `{skill_path}`\n\
            Copy it into your Skills directory (e.g. `~/.agents/skills/draft-whisper/SKILL.md` or `~/.claude/skills/draft-whisper/SKILL.md`).\n\
         \n\
         3. Once configured, call DraftWhisper's `list_api_configs` tool to verify the connection and report the available TTS configurations and voices."
    )
}
