pub mod protocol;
pub mod resources;
pub mod server;
pub mod tools;

use dw_core::DraftWhisperEngine;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub use server::McpServer;

/// Run the stdio MCP server loop (`draft-whisper mcp`) reading JSON-RPC lines from stdin
/// and writing JSON-RPC responses to stdout.
pub async fn run_stdio(engine: DraftWhisperEngine) -> Result<(), String> {
    let server = McpServer::new(engine);
    let stdin = tokio::io::stdin();
    let mut stdout = tokio::io::stdout();
    let mut reader = BufReader::new(stdin);
    let mut line = String::new();

    loop {
        line.clear();
        let bytes = reader
            .read_line(&mut line)
            .await
            .map_err(|e| format!("Failed to read stdin: {e}"))?;
        if bytes == 0 {
            break;
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        if let Some(response) = server.handle_message(trimmed).await {
            let mut out = serde_json::to_string(&response)
                .map_err(|e| format!("Failed to serialize response: {e}"))?;
            out.push('\n');
            stdout
                .write_all(out.as_bytes())
                .await
                .map_err(|e| format!("Failed to write stdout: {e}"))?;
            stdout
                .flush()
                .await
                .map_err(|e| format!("Failed to flush stdout: {e}"))?;
        }
    }

    Ok(())
}
