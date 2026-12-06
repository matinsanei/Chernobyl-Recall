use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::Duration;
use tracing::{info, warn};

/// Minimal, zero-dependency Agones Sidecar HTTP SDK client (port 9358 by default).
/// Activated only when `AGONES_SDK_HTTP_PORT` is set in the environment.
pub async fn post_sdk(port: u16, path: &str) -> Result<(), String> {
    let addr = format!("127.0.0.1:{port}");
    let mut stream = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("Agones SDK connect {addr}{path}: {e}"))?;

    let req = format!(
        "POST {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{{}}"
    );
    stream
        .write_all(req.as_bytes())
        .await
        .map_err(|e| format!("Agones SDK write {path}: {e}"))?;

    let mut buf = [0u8; 128];
    let _ = stream.read(&mut buf).await;
    Ok(())
}

pub fn spawn_agones_lifecycle(port: u16) {
    tokio::spawn(async move {
        // Retry /ready briefly while sidecar starts
        for attempt in 1..=10 {
            match post_sdk(port, "/ready").await {
                Ok(()) => {
                    info!("[AGONES] Marked GameServer Ready on sidecar port {port}");
                    break;
                }
                Err(e) => {
                    if attempt == 10 {
                        warn!("[AGONES] Failed to mark Ready after 10 attempts: {e}");
                    }
                    tokio::time::sleep(Duration::from_millis(500)).await;
                }
            }
        }

        let mut interval = tokio::time::interval(Duration::from_secs(2));
        loop {
            interval.tick().await;
            if let Err(e) = post_sdk(port, "/health").await {
                warn!("[AGONES] Health ping failed: {e}");
            }
        }
    });
}
