use dw_core::{DraftWhisperEngine, StoragePaths};
use dw_mcp::McpServer;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .expect("Failed to create Tokio runtime for draft-whisper-mcp");

    if let Err(err) = runtime.block_on(run_stdio()) {
        eprintln!("draft-whisper-mcp error: {err}");
        std::process::exit(1);
    }
}

async fn run_stdio() -> Result<(), String> {
    let paths = StoragePaths::resolve_default()?;
    let engine = DraftWhisperEngine::new(paths).with_external_app_sync(true);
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
