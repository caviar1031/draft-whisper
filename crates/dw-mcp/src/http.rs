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
                let _ = handle_http_connection(stream, server, port).await;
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

struct RequestHeaders {
    content_length: usize,
    host: Option<String>,
    origin: Option<String>,
    malformed: bool,
}

enum LocalRequest {
    Allowed { cors_origin: Option<String> },
    Forbidden,
}

/// DNS-rebinding guard for the loopback Streamable HTTP server.
///
/// The MCP spec requires rejecting a present, invalid `Origin` with 403.
/// Requests with no `Origin` stay allowed so non-browser clients keep working.
/// `Host` must be this server's loopback address, which is what a rebound
/// browser forges to the attacker's name.
fn authorize_local_request(headers: &RequestHeaders, port: u16) -> LocalRequest {
    if headers.malformed || !host_matches_bound_server(headers.host.as_deref(), port) {
        return LocalRequest::Forbidden;
    }
    match headers.origin.as_deref() {
        None => LocalRequest::Allowed { cors_origin: None },
        Some(origin) if origin_is_loopback(origin) => LocalRequest::Allowed {
            cors_origin: Some(origin.to_string()),
        },
        Some(_) => LocalRequest::Forbidden,
    }
}

fn host_matches_bound_server(host: Option<&str>, port: u16) -> bool {
    let Some(host) = host.map(str::trim).filter(|value| !value.is_empty()) else {
        return false;
    };
    let Some((name, Some(port_raw))) = split_host_port(host) else {
        return false;
    };
    parse_port(port_raw) == Some(port) && is_loopback_hostname(name)
}

fn origin_is_loopback(origin: &str) -> bool {
    let origin = origin.trim();
    if origin.is_empty()
        || origin.eq_ignore_ascii_case("null")
        || origin.bytes().any(|byte| byte == b'\r' || byte == b'\n')
    {
        return false;
    }
    let Some(rest) = strip_http_scheme(origin) else {
        return false;
    };
    if rest.contains(['/', '?', '#', '@', '\\']) {
        return false;
    }
    let Some((name, port)) = split_host_port(rest) else {
        return false;
    };
    if !is_loopback_hostname(name) {
        return false;
    }
    match port {
        Some(raw) => parse_port(raw).is_some(),
        None => true,
    }
}

fn strip_http_scheme(origin: &str) -> Option<&str> {
    for scheme in ["https://", "http://"] {
        if origin.len() >= scheme.len()
            && origin.as_bytes()[..scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
        {
            return origin.get(scheme.len()..);
        }
    }
    None
}

fn split_host_port(value: &str) -> Option<(&str, Option<&str>)> {
    if value.is_empty()
        || value
            .bytes()
            .any(|byte| byte.is_ascii_whitespace() || byte.is_ascii_control())
    {
        return None;
    }
    if let Some(rest) = value.strip_prefix('[') {
        let end = rest.find(']')?;
        if end == 0 {
            return None;
        }
        let name = &rest[..end];
        let after = &rest[end + 1..];
        if after.is_empty() {
            return Some((name, None));
        }
        let port = after.strip_prefix(':')?;
        if port.is_empty() || port.contains(':') {
            return None;
        }
        return Some((name, Some(port)));
    }
    match value.split_once(':') {
        Some((name, port)) => {
            if name.is_empty() || port.is_empty() || port.contains(':') {
                return None;
            }
            Some((name, Some(port)))
        }
        None => Some((value, None)),
    }
}

fn is_loopback_hostname(name: &str) -> bool {
    name.eq_ignore_ascii_case("localhost")
        || name == "127.0.0.1"
        || name.eq_ignore_ascii_case("::1")
}

fn parse_port(raw: &str) -> Option<u16> {
    if raw.is_empty() || raw.len() > 5 || !raw.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    if raw.len() > 1 && raw.starts_with('0') {
        return None;
    }
    raw.parse().ok()
}

fn record_header(headers: &mut RequestHeaders, name: &str, value: &str) {
    let value = value.trim();
    if name.eq_ignore_ascii_case("content-length") {
        headers.content_length = value.parse().unwrap_or(0);
    } else if name.eq_ignore_ascii_case("host") {
        if headers.host.is_some() {
            headers.malformed = true;
        }
        headers.host = Some(value.to_string());
    } else if name.eq_ignore_ascii_case("origin") {
        if headers.origin.is_some() {
            headers.malformed = true;
        }
        headers.origin = Some(value.to_string());
    }
}

async fn handle_http_connection(
    stream: tokio::net::TcpStream,
    server: Arc<McpServer>,
    port: u16,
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

    let mut headers = RequestHeaders {
        content_length: 0,
        host: None,
        origin: None,
        malformed: false,
    };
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
            record_header(&mut headers, name.trim(), value);
        }
    }

    let cors_origin = match authorize_local_request(&headers, port) {
        LocalRequest::Forbidden => {
            write_http_response(
                &mut write_half,
                "403 Forbidden",
                "application/json",
                br#"{"error":"Forbidden"}"#,
                None,
            )
            .await?;
            return Ok(());
        }
        LocalRequest::Allowed { cors_origin } => cors_origin,
    };
    let content_length = headers.content_length;

    // Handle CORS preflight
    if method == "OPTIONS" {
        write_http_response(
            &mut write_half,
            "204 No Content",
            "text/plain",
            b"",
            cors_origin.as_deref(),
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
            cors_origin.as_deref(),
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
        write_http_response(
            &mut write_half,
            "200 OK",
            "application/json",
            &body,
            cors_origin.as_deref(),
        )
        .await?;
        return Ok(());
    }

    if method != "POST" {
        write_http_response(
            &mut write_half,
            "405 Method Not Allowed",
            "application/json",
            br#"{"error":"Method Not Allowed"}"#,
            cors_origin.as_deref(),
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
            cors_origin.as_deref(),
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
            write_http_response(
                &mut write_half,
                "200 OK",
                "application/json",
                &payload,
                cors_origin.as_deref(),
            )
            .await?;
        }
        None => {
            // Notification accepted with no response body
            write_http_response(
                &mut write_half,
                "202 Accepted",
                "application/json",
                b"",
                cors_origin.as_deref(),
            )
            .await?;
        }
    }

    Ok(())
}

async fn write_http_response(
    stream: &mut tokio::net::tcp::OwnedWriteHalf,
    status: &str,
    content_type: &str,
    body: &[u8],
    cors_origin: Option<&str>,
) -> Result<(), String> {
    let cors = match cors_origin {
        Some(origin) => format!(
            "Access-Control-Allow-Origin: {origin}\r\n\
             Vary: Origin\r\n\
             Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n\
             Access-Control-Allow-Headers: Content-Type, Accept, Mcp-Session-Id\r\n"
        ),
        None => String::new(),
    };
    let header = format!(
        "HTTP/1.1 {status}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         {cors}\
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

#[cfg(test)]
mod tests {
    use super::*;
    use dw_core::{DraftWhisperEngine, StoragePaths};
    use std::time::Duration;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpStream;

    fn runtime() -> tokio::runtime::Runtime {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
    }

    async fn send_raw(port: u16, request: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        stream.write_all(request.as_bytes()).await.unwrap();
        let _ = stream.shutdown().await;
        let mut buf = Vec::new();
        let _ = tokio::time::timeout(Duration::from_secs(2), stream.read_to_end(&mut buf)).await;
        String::from_utf8_lossy(&buf).into_owned()
    }

    fn http_request(
        port: u16,
        host: &str,
        origin: Option<&str>,
        content_type: &str,
        body: &str,
    ) -> String {
        let host = match host {
            "BOUND" => format!("127.0.0.1:{port}"),
            "LOCAL" => format!("localhost:{port}"),
            other => other.to_string(),
        };
        let origin_header = origin
            .map(|value| format!("Origin: {value}\r\n"))
            .unwrap_or_default();
        format!(
            "POST /mcp HTTP/1.1\r\n\
             Host: {host}\r\n\
             {origin_header}\
             Content-Type: {content_type}\r\n\
             Accept: application/json, text/event-stream\r\n\
             Content-Length: {}\r\n\
             Connection: close\r\n\
             \r\n\
             {body}",
            body.len()
        )
    }

    #[test]
    fn loopback_origin_and_host_rules_reject_lookalikes() {
        assert!(super::origin_is_loopback("http://127.0.0.1"));
        assert!(super::origin_is_loopback("http://localhost:6274"));
        assert!(super::origin_is_loopback("https://[::1]:19879"));
        assert!(super::origin_is_loopback("HTTP://LocalHost"));
        assert!(!super::origin_is_loopback("https://evil.example"));
        assert!(!super::origin_is_loopback("null"));
        assert!(!super::origin_is_loopback("http://127.0.0.1.evil.example"));
        assert!(!super::origin_is_loopback("http://localhost.evil.example"));
        assert!(!super::origin_is_loopback("http://127.0.0.1:19879/mcp"));
        assert!(!super::origin_is_loopback("http://user@127.0.0.1"));

        assert!(super::host_matches_bound_server(
            Some("127.0.0.1:19879"),
            19879
        ));
        assert!(super::host_matches_bound_server(
            Some("localhost:19879"),
            19879
        ));
        assert!(super::host_matches_bound_server(Some("[::1]:19879"), 19879));
        assert!(super::host_matches_bound_server(
            Some("LOCALHOST:19879"),
            19879
        ));
        assert!(!super::host_matches_bound_server(
            Some("evil.example"),
            19879
        ));
        assert!(!super::host_matches_bound_server(
            Some("evil.example:19879"),
            19879
        ));
        assert!(!super::host_matches_bound_server(
            Some("127.0.0.1:80"),
            19879
        ));
        assert!(!super::host_matches_bound_server(Some("127.0.0.1"), 19879));
        assert!(!super::host_matches_bound_server(
            Some("127.0.0.1.evil.example:19879"),
            19879
        ));
        assert!(!super::host_matches_bound_server(None, 19879));
    }

    #[test]
    fn rejects_foreign_origin_and_host_without_mutating_projects() {
        let rt = runtime();
        rt.block_on(async {
            let dir = std::env::temp_dir().join(format!(
                "dw-http-origin-{}",
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let paths = StoragePaths::with_dirs(dir.join("data"), Some(dir.join("audio")));
            let server = Arc::new(McpServer::new(DraftWhisperEngine::new(paths)));
            let handle = start_http_mcp_server(server).await.expect("server starts");
            let port = handle.port;
            let create = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"create_project","arguments":{"name":"EvilProject"}}}"#;

            let probe = http_request(
                port,
                "evil.example",
                Some("https://evil.example"),
                "text/plain",
                create,
            );
            let rejected = send_raw(port, &probe).await;
            assert!(
                rejected.starts_with("HTTP/1.1 403"),
                "foreign Origin and Host must be rejected, got {rejected}"
            );
            let rejected_lower = rejected.to_ascii_lowercase();
            assert!(
                !rejected_lower.contains("access-control-allow-origin: *"),
                "responses must not allow every browser origin: {rejected}"
            );

            let rebound = http_request(
                port,
                &format!("evil.example:{port}"),
                None,
                "application/json",
                create,
            );
            let rebound_response = send_raw(port, &rebound).await;
            assert!(
                rebound_response.starts_with("HTTP/1.1 403"),
                "unexpected Host must be rejected, got {rebound_response}"
            );

            let null_origin = http_request(
                port,
                "BOUND",
                Some("null"),
                "application/json",
                create,
            );
            let null_response = send_raw(port, &null_origin).await;
            assert!(
                null_response.starts_with("HTTP/1.1 403"),
                "Origin null must be rejected, got {null_response}"
            );

            let init = r#"{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}"#;
            let allowed = send_raw(
                port,
                &http_request(port, "BOUND", None, "application/json", init),
            )
            .await;
            assert!(
                allowed.starts_with("HTTP/1.1 200"),
                "a client with no Origin must keep working, got {allowed}"
            );
            assert!(allowed.contains("draft-whisper"));
            assert!(!allowed.to_ascii_lowercase().contains("access-control-allow-origin: *"));

            let list = r#"{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"list_projects","arguments":{}}}"#;
            let localhost = send_raw(
                port,
                &http_request(
                    port,
                    "LOCAL",
                    Some("http://localhost:6274"),
                    "application/json",
                    list,
                ),
            )
            .await;
            assert!(
                localhost.starts_with("HTTP/1.1 200"),
                "a localhost Origin must keep working, got {localhost}"
            );
            assert!(
                localhost.contains("Access-Control-Allow-Origin: http://localhost:6274"),
                "an allowed browser origin should be reflected, got {localhost}"
            );
            assert!(
                !localhost.contains("EvilProject"),
                "rejected browser requests must not create a project, got {localhost}"
            );

            let _ = std::fs::remove_dir_all(&dir);
        });
    }
}
