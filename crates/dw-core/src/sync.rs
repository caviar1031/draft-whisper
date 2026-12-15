use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};

use crate::models::{RuntimeInfo, SentenceStatus};
use crate::storage::{now_millis, JsonStore};

#[derive(Clone, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(tag = "type", rename_all = "kebab-case")]
pub enum CoreEvent {
    ProjectUpdated {
        project: Option<String>,
        revision: u64,
    },
    ProjectsListUpdated,
    SettingsUpdated,
    VoiceResourcesUpdated,
    GenerationProgress {
        project: Option<String>,
        sentence_id: String,
        status: SentenceStatus,
        audio_path: Option<String>,
        error_message: Option<String>,
    },
}

#[derive(Debug, Deserialize, Serialize)]
struct SyncEnvelope {
    token: String,
    event: CoreEvent,
}

/// Best-effort notification from an external process (e.g. `dw-mcp`) to a
/// currently running DraftWhisper desktop app so its UI refreshes immediately.
///
/// Silently succeeds if no desktop app is running or the endpoint is stale.
pub async fn notify_running_app(store: &JsonStore, event: &CoreEvent) {
    let Ok(Some(runtime)) = store.read_runtime_info() else {
        return;
    };
    if runtime.pid == std::process::id() {
        return;
    }
    let envelope = SyncEnvelope {
        token: runtime.token,
        event: event.clone(),
    };
    let Ok(mut line) = serde_json::to_string(&envelope) else {
        return;
    };
    line.push('\n');

    if let Ok(Ok(mut stream)) = tokio::time::timeout(
        std::time::Duration::from_millis(400),
        TcpStream::connect(&runtime.endpoint),
    )
    .await
    {
        let _ = stream.write_all(line.as_bytes()).await;
        let _ = stream.shutdown().await;
    }
}

/// Check whether a DraftWhisper desktop app is currently reachable via `runtime.json`.
pub async fn is_desktop_app_running(store: &JsonStore) -> bool {
    let Ok(Some(runtime)) = store.read_runtime_info() else {
        return false;
    };
    if runtime.pid == std::process::id() {
        return false;
    }
    tokio::time::timeout(
        Duration::from_millis(150),
        TcpStream::connect(&runtime.endpoint),
    )
    .await
    .is_ok_and(|res| res.is_ok())
}

/// Guard that cleans up `runtime.json` and stops the sync listener when the desktop app exits.
pub struct SyncServerHandle {
    store: JsonStore,
    pid: u32,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for SyncServerHandle {
    fn drop(&mut self) {
        self.task.abort();
        let _ = self.store.clear_runtime_info(self.pid);
    }
}

/// Start a loopback TCP live-sync listener (`127.0.0.1:0`) inside the desktop app.
///
/// Incoming authenticated `CoreEvent` JSON lines from `dw` CLI / `dw mcp` are forwarded to `on_event`.
pub async fn start_sync_server<F>(store: JsonStore, on_event: F) -> Result<SyncServerHandle, String>
where
    F: Fn(CoreEvent) + Send + Sync + 'static,
{
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .map_err(|e| format!("Failed to bind local sync listener: {e}"))?;
    let endpoint = listener
        .local_addr()
        .map_err(|e| format!("Failed to get local sync addr: {e}"))?
        .to_string();

    let pid = std::process::id();
    let token = uuid::Uuid::new_v4().simple().to_string();
    store.write_runtime_info(&RuntimeInfo {
        pid,
        endpoint,
        token: token.clone(),
        started_at: now_millis(),
    })?;

    let handler = Arc::new(on_event);
    let expected_token = Arc::new(token);
    let task = tokio::spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let handler = Arc::clone(&handler);
            let expected_token = Arc::clone(&expected_token);
            tokio::spawn(async move {
                let mut reader = BufReader::new(stream);
                let mut line = String::new();
                loop {
                    line.clear();
                    let read_result = tokio::time::timeout(
                        Duration::from_secs(2),
                        (&mut reader).take(65_536).read_line(&mut line),
                    )
                    .await;
                    let Ok(Ok(bytes)) = read_result else {
                        break;
                    };
                    if bytes == 0 {
                        break;
                    }
                    if let Ok(envelope) = serde_json::from_str::<SyncEnvelope>(line.trim()) {
                        if envelope.token == *expected_token {
                            handler(envelope.event);
                        }
                    }
                }
            });
        }
    });

    Ok(SyncServerHandle { store, pid, task })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::paths::StoragePaths;
    use std::sync::Mutex;

    #[test]
    fn delivers_core_events_over_local_sync_channel() {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let dir = std::env::temp_dir()
                .join(format!("dw-sync-test-{}", uuid::Uuid::new_v4().simple()));
            let paths = StoragePaths::with_dirs(dir.join("data"), Some(dir.join("audio")));
            let store = JsonStore::new(paths);

            let received: Arc<Mutex<Vec<CoreEvent>>> = Arc::new(Mutex::new(Vec::new()));
            let received_clone = Arc::clone(&received);

            let handle = start_sync_server(store.clone(), move |event| {
                received_clone.lock().unwrap().push(event);
            })
            .await
            .unwrap();

            // Simulate an external process (different PID) notifying the running app.
            let mut info = store.read_runtime_info().unwrap().unwrap();
            info.pid = info.pid.wrapping_add(1);
            store.write_runtime_info(&info).unwrap();

            let expected = CoreEvent::ProjectUpdated {
                project: Some("Demo".into()),
                revision: 7,
            };
            notify_running_app(&store, &expected).await;

            for _ in 0..25 {
                if !received.lock().unwrap().is_empty() {
                    break;
                }
                tokio::time::sleep(std::time::Duration::from_millis(20)).await;
            }

            assert_eq!(received.lock().unwrap().as_slice(), &[expected]);

            drop(handle);
            let _ = std::fs::remove_dir_all(dir);
        });
    }
}
