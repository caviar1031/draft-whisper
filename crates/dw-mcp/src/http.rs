use std::sync::Arc;

use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;

use crate::server::McpServer;

pub const DEFAULT_HTTP_MCP_PORT: u16 = 19879;

pub struct HttpMcpHandle {
    pub url: String,
    pub port: u16,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for HttpMcpHandle {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Start a loopback Streamable HTTP MCP server (`http://127.0.0.1:<port>/mcp`).
///
/// Tries `DEFAULT_HTTP_MCP_PORT` first and falls back to nearby ports or an OS-assigned port
/// so multiple dev instances never collide.
pub async fn start_http_mcp_server(server: Arc<McpServer>) -> Result<HttpMcpHandle, String> {
    let listener = bind_mcp_listener().await?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("Failed to inspect HTTP MCP address: {e}"))?
        .port();
    let url = format!("http://127.0.0.1:{port}/mcp");

    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let server = Arc::clone(&server);
            tokio::spawn(async move {
                let _ = handle_http_connection(stream, server).await;
            });
        }
    });

    Ok(HttpMcpHandle { url, port, task })
}

async fn bind_mcp_listener() -> Result<TcpListener, String> {
    for port in DEFAULT_HTTP_MCP_PORT..DEFAULT_HTTP_MCP_PORT + 10 {
        if let Ok(listener) = TcpListener::bind(("127.0.0.1", port)).await {
            return Ok(listener);
        }
    }
    TcpListener::bind(("127.0.0.1", 0))
        .await
        .map_err(|e| format!("Failed to bind HTTP MCP server: {e}"))
}

async fn handle_http_connection(
    stream: tokio::net::TcpStream,
    server: Arc<McpServer>,
) -> Result<(), String> {
    let (read_half, mut write_half) = stream.into_split();
    let mut reader = BufReader::new(read_half);

    let mut request_line = String::new();
    let n = reader
        .read_line(&mut request_line)
        .await
        .map_err(|e| format!("Failed to read HTTP request line: {e}"))?;
    if n == 0 {
        return Ok(());
    }

    let mut parts = request_line.split_whitespace();
    let method = parts.next().unwrap_or_default().to_string();
    let path = parts.next().unwrap_or_default().to_string();

    let mut content_length: usize = 0;
    loop {
        let mut header_line = String::new();
        let bytes = reader
            .read_line(&mut header_line)
            .await
            .map_err(|e| format!("Failed to read HTTP header: {e}"))?;
        if bytes == 0 || header_line == "\r\n" || header_line == "\n" {
            break;
        }
        if let Some((name, value)) = header_line.split_once(':') {
            if name.trim().eq_ignore_ascii_case("content-length") {
                content_length = value.trim().parse().unwrap_or(0);
            }
        }
    }

    // Handle CORS preflight
    if method == "OPTIONS" {
        write_http_response(
            &mut write_half,
            "204 No Content",
            "text/plain",
            b"",
        )
        .await?;
        return Ok(());
    }

    if path != "/mcp" && path != "/mcp/" {
        write_http_response(
            &mut write_half,
            "404 Not Found",
            "application/json",
            br#"{"error":"Not Found. Use POST /mcp"}"#,
        )
        .await?;
        return Ok(());
    }

    if method == "GET" {
        let info = serde_json::json!({
            "name": crate::protocol::SERVER_NAME,
            "version": crate::protocol::SERVER_VERSION,
            "protocolVersion": crate::protocol::PROTOCOL_VERSION,
            "transport": "streamable-http",
            "endpoint": "/mcp"
        });
        let body = serde_json::to_vec(&info).unwrap_or_default();
        write_http_response(&mut write_half, "200 OK", "application/json", &body).await?;
        return Ok(());
    }

    if method != "POST" {
        write_http_response(
            &mut write_half,
            "405 Method Not Allowed",
            "application/json",
            br#"{"error":"Method Not Allowed"}"#,
        )
        .await?;
        return Ok(());
    }

    // Cap body at 10 MB to avoid unbounded allocation
    if content_length > 10 * 1024 * 1024 {
        write_http_response(
            &mut write_half,
            "413 Payload Too Large",
            "application/json",
            br#"{"error":"Payload too large"}"#,
        )
        .await?;
        return Ok(());
    }

    let mut body = vec![0u8; content_length];
    if content_length > 0 {
        reader
            .read_exact(&mut body)
            .await
            .map_err(|e| format!("Failed to read HTTP body: {e}"))?;
    }

    let raw = String::from_utf8_lossy(&body);
    match server.handle_message(raw.trim()).await {
        Some(response) => {
            let payload = serde_json::to_vec(&response).unwrap_or_default();
            write_http_response(&mut write_half, "200 OK", "application/json", &payload).await?;
        }
        None => {
            // Notification accepted with no response body
            write_http_response(&mut write_half, "202 Accepted", "application/json", b"").await?;
        }
    }

    Ok(())
}

async fn write_http_response(
    stream: &mut tokio::net::tcp::OwnedWriteHalf,
    status: &str,
    content_type: &str,
    body: &[u8],
) -> Result<(), String> {
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
         Access-Control-Allow-Headers: Content-Type, Accept, Mcp-Session-Id\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(header.as_bytes())
        .await
        .map_err(|e| format!("Failed to write HTTP header: {e}"))?;
    if !body.is_empty() {
        stream
            .write_all(body)
            .await
            .map_err(|e| format!("Failed to write HTTP body: {e}"))?;
    }
    let _ = stream.shutdown().await;
    Ok(())
}
