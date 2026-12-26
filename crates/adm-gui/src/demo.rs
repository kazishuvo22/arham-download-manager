use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adm_core::{DownloadConfig, DownloadManager};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;

const DEMO_SIZE_BYTES: usize = 16 * 1024 * 1024; // 16 MiB
const PER_CONN_CAP_MBPS: f64 = 4.0; // Paced so users can watch live 8-thread segmentation & graph.

/// Starts a one-shot in-process localhost HTTP/1.1 range server and enqueues
/// a 16 MiB multi-threaded demo download so users can immediately inspect
/// live segments, work-stealing, pause/resume, and the speed graph.
pub fn start_demo_download(
    rt: &Handle,
    manager: &DownloadManager,
    dest_dir: &Path,
) -> Result<String, String> {
    let listener = rt
        .block_on(TcpListener::bind("127.0.0.1:0"))
        .map_err(|e| format!("Failed to bind local demo server: {e}"))?;
    let addr = listener
        .local_addr()
        .map_err(|e| format!("Failed to read demo server address: {e}"))?;

    let stamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let url = format!("http://{addr}/arham-demo-16mb-{stamp}.bin");

    let mut payload = vec![0u8; DEMO_SIZE_BYTES];
    let mut x = 0x9e37_79b9_7f4a_7c15u64;
    for b in &mut payload {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xff) as u8;
    }
    let payload = Arc::new(payload);

    rt.spawn(async move {
        // Keep server alive for up to 3 minutes (enough for interactive pause/resume testing).
        let deadline = tokio::time::Instant::now() + Duration::from_secs(180);
        loop {
            let remaining = deadline.saturating_duration_since(tokio::time::Instant::now());
            if remaining.is_zero() {
                break;
            }
            let accepted = tokio::time::timeout(remaining, listener.accept()).await;
            let Ok(Ok((socket, _))) = accepted else {
                break;
            };
            let data = Arc::clone(&payload);
            tokio::spawn(async move {
                let _ = serve_demo_conn(socket, data).await;
            });
        }
    });

    let cfg = DownloadConfig {
        max_connections: 8,
        min_split_size: 256 * 1024,
        ..Default::default()
    };
    manager
        .enqueue(url, dest_dir.to_path_buf(), Some(cfg))
        .map_err(|e| e.to_string())
}

async fn serve_demo_conn(mut stream: TcpStream, payload: Arc<Vec<u8>>) -> io::Result<()> {
    let total = payload.len();
    loop {
        let mut req_buf = Vec::with_capacity(1024);
        let mut tmp = [0u8; 512];
        loop {
            let n = match tokio::time::timeout(Duration::from_secs(10), stream.read(&mut tmp)).await
            {
                Ok(Ok(0)) | Err(_) => return Ok(()),
                Ok(Ok(n)) => n,
                Ok(Err(e)) => return Err(e),
            };
            req_buf.extend_from_slice(&tmp[..n]);
            if req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }

        let req = String::from_utf8_lossy(&req_buf);
        let mut lines = req.lines();
        let method = lines
            .next()
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or("");

        if method == "HEAD" {
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nETag: \"demo16m\"\r\nConnection: keep-alive\r\n\r\n"
            );
            stream.write_all(resp.as_bytes()).await?;
            continue;
        }

        let mut range_hdr = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("range") {
                    range_hdr = Some(v.trim().to_string());
                }
            }
        }

        let (start, end, partial) =
            if let Some(spec) = range_hdr.as_deref().and_then(|r| r.strip_prefix("bytes=")) {
                let (s, e) = spec.split_once('-').unwrap_or(("0", ""));
                let s = s.trim().parse::<usize>().unwrap_or(0);
                let e = e
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(total.saturating_sub(1))
                    .min(total.saturating_sub(1));
                (s, e, true)
            } else {
                (0, total.saturating_sub(1), false)
            };

        let slice = &payload[start..=end];
        let hdr = if partial {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{total}\r\nAccept-Ranges: bytes\r\nETag: \"demo16m\"\r\nConnection: keep-alive\r\n\r\n",
                slice.len()
            )
        } else {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"demo16m\"\r\nConnection: keep-alive\r\n\r\n",
                slice.len()
            )
        };
        stream.write_all(hdr.as_bytes()).await?;

        let chunk_sz = 64 * 1024;
        let delay =
            Duration::from_secs_f64((chunk_sz as f64) / (PER_CONN_CAP_MBPS * 1024.0 * 1024.0));
        for chunk in slice.chunks(chunk_sz) {
            tokio::time::sleep(delay).await;
            if stream.write_all(chunk).await.is_err() {
                return Ok(());
            }
        }
    }
}
