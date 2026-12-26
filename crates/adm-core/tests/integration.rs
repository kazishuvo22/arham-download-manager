use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use adm_core::{
    compute_sha256, temp_part_path, AdmError, ControlHandle, DownloadConfig, DownloadEngine,
    StateStore,
};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::task::JoinHandle;

#[derive(Clone)]
struct ServerBehavior {
    support_ranges: bool,
    block_head: bool,
    slow_first_range: bool,
    chunk_delay_ms: u64,
    chunk_size: usize,
    drop_first_n_streams: usize,
    content_disposition: Option<String>,
}

impl Default for ServerBehavior {
    fn default() -> Self {
        Self {
            support_ranges: true,
            block_head: false,
            slow_first_range: false,
            chunk_delay_ms: 0,
            chunk_size: 64 * 1024,
            drop_first_n_streams: 0,
            content_disposition: None,
        }
    }
}

struct ServerState {
    payload: Mutex<Vec<u8>>,
    etag: Mutex<String>,
    behavior: ServerBehavior,
    bytes_sent: AtomicU64,
    get_requests: AtomicUsize,
    range_requests: AtomicUsize,
    dropped_streams: AtomicUsize,
}

struct TestServer {
    addr: String,
    state: Arc<ServerState>,
    handle: JoinHandle<()>,
}

impl TestServer {
    async fn start(payload: Vec<u8>, etag: &str, behavior: ServerBehavior) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = format!("http://{}", listener.local_addr().unwrap());
        let state = Arc::new(ServerState {
            payload: Mutex::new(payload),
            etag: Mutex::new(etag.to_string()),
            behavior,
            bytes_sent: AtomicU64::new(0),
            get_requests: AtomicUsize::new(0),
            range_requests: AtomicUsize::new(0),
            dropped_streams: AtomicUsize::new(0),
        });

        let srv_state = Arc::clone(&state);
        let handle = tokio::spawn(async move {
            loop {
                let Ok((socket, _)) = listener.accept().await else {
                    break;
                };
                let st = Arc::clone(&srv_state);
                tokio::spawn(async move {
                    let _ = handle_connection(socket, st).await;
                });
            }
        });

        Self {
            addr,
            state,
            handle,
        }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{}", self.addr, path)
    }

    fn set_payload_and_etag(&self, payload: Vec<u8>, etag: &str) {
        *self.state.payload.lock().unwrap() = payload;
        *self.state.etag.lock().unwrap() = etag.to_string();
    }
}

impl Drop for TestServer {
    fn drop(&mut self) {
        self.handle.abort();
    }
}

async fn handle_connection(mut stream: TcpStream, state: Arc<ServerState>) -> std::io::Result<()> {
    // Support HTTP/1.1 keep-alive across multiple sequential requests on the same socket.
    loop {
        let mut req_buf = Vec::with_capacity(2048);
        let mut tmp = [0u8; 1024];
        loop {
            let n = match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut tmp)).await
            {
                Ok(Ok(0)) | Err(_) => return Ok(()),
                Ok(Ok(n)) => n,
                Ok(Err(e)) => return Err(e),
            };
            req_buf.extend_from_slice(&tmp[..n]);
            if req_buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
            if req_buf.len() > 16 * 1024 {
                return Ok(());
            }
        }

        let req_text = String::from_utf8_lossy(&req_buf);
        let mut lines = req_text.lines();
        let Some(request_line) = lines.next() else {
            return Ok(());
        };
        let method = request_line.split_whitespace().next().unwrap_or("");

        let mut headers = HashMap::new();
        for line in lines {
            if line.is_empty() {
                break;
            }
            if let Some((k, v)) = line.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }

        let payload = state.payload.lock().unwrap().clone();
        let total = payload.len();
        let etag = state.etag.lock().unwrap().clone();
        let cd_header = state
            .behavior
            .content_disposition
            .as_deref()
            .map(|v| format!("Content-Disposition: {v}\r\n"))
            .unwrap_or_default();

        if method == "HEAD" {
            if state.behavior.block_head {
                let resp = "HTTP/1.1 405 Method Not Allowed\r\nContent-Length: 0\r\nConnection: keep-alive\r\n\r\n";
                stream.write_all(resp.as_bytes()).await?;
                continue;
            }
            let ranges = if state.behavior.support_ranges {
                "Accept-Ranges: bytes\r\n"
            } else {
                ""
            };
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nETag: {etag}\r\n{ranges}{cd_header}Connection: keep-alive\r\n\r\n"
            );
            stream.write_all(resp.as_bytes()).await?;
            continue;
        }

        let req_num = state.get_requests.fetch_add(1, Ordering::Relaxed);
        let range_hdr = headers.get("range").cloned();
        let if_range = headers.get("if-range").cloned();

        let if_range_mismatch = if_range.as_deref().map(|ir| ir != etag).unwrap_or(false);

        let (start, end, is_partial) = if state.behavior.support_ranges && !if_range_mismatch {
            if let Some(ref rh) = range_hdr {
                if let Some((s, e)) = parse_range_header(rh, total) {
                    state.range_requests.fetch_add(1, Ordering::Relaxed);
                    (s, e, true)
                } else {
                    (0, total.saturating_sub(1), false)
                }
            } else {
                (0, total.saturating_sub(1), false)
            }
        } else {
            (0, total.saturating_sub(1), false)
        };

        let slice = if total == 0 {
            &[][..]
        } else {
            &payload[start..=end]
        };

        let header = if is_partial {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{total}\r\nAccept-Ranges: bytes\r\nETag: {etag}\r\n{cd_header}Connection: keep-alive\r\n\r\n",
                slice.len()
            )
        } else {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nETag: {etag}\r\n{cd_header}Connection: keep-alive\r\n\r\n",
                slice.len()
            )
        };

        stream.write_all(header.as_bytes()).await?;

        let should_drop = slice.len() > 16 * 1024
            && state.dropped_streams.load(Ordering::Relaxed) < state.behavior.drop_first_n_streams
            && state.dropped_streams.fetch_add(1, Ordering::Relaxed)
                < state.behavior.drop_first_n_streams;

        let is_slow_first = state.behavior.slow_first_range && req_num == 0 && slice.len() > 1;
        let chunk_sz = if is_slow_first {
            16 * 1024
        } else {
            state.behavior.chunk_size.max(1024)
        };

        let mut sent_in_req = 0usize;
        for chunk in slice.chunks(chunk_sz) {
            if is_slow_first {
                tokio::time::sleep(Duration::from_millis(80)).await;
            } else if state.behavior.chunk_delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(state.behavior.chunk_delay_ms)).await;
            }

            if stream.write_all(chunk).await.is_err() {
                return Ok(());
            }
            sent_in_req += chunk.len();
            state
                .bytes_sent
                .fetch_add(chunk.len() as u64, Ordering::Relaxed);

            if should_drop && sent_in_req >= slice.len() / 3 {
                // Abruptly drop TCP socket mid-segment to test partial flush + retry.
                return Ok(());
            }
        }
    }
}

fn parse_range_header(val: &str, total: usize) -> Option<(usize, usize)> {
    let val = val.trim();
    let spec = val.strip_prefix("bytes=")?;
    let (s, e) = spec.split_once('-')?;
    let start: usize = s.trim().parse().ok()?;
    let end: usize = if e.trim().is_empty() {
        total.checked_sub(1)?
    } else {
        e.trim().parse::<usize>().ok()?.min(total.checked_sub(1)?)
    };
    if start <= end && end < total {
        Some((start, end))
    } else {
        None
    }
}

fn deterministic_payload(len: usize, seed: u8) -> (Vec<u8>, String) {
    let mut data = vec![0u8; len];
    let mut x = 0x1234_5678_9abc_def0u64 ^ (seed as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15);
    for b in &mut data {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xff) as u8;
    }
    let mut hasher = Sha256::new();
    hasher.update(&data);
    let hex = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();
    (data, hex)
}

fn unique_test_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("adm_integ_{tag}_{nanos}"));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[tokio::test]
async fn test_multithread_segmented_download_sha256() {
    let (payload, expected_sha) = deterministic_payload(4 * 1024 * 1024, 1);
    let srv = TestServer::start(payload, "\"v1\"", ServerBehavior::default()).await;
    let dir = unique_test_dir("mt_sha");
    let out = dir.join("file.bin");
    let db = dir.join("state.db");

    let cfg = DownloadConfig {
        max_connections: 8,
        min_split_size: 256 * 1024,
        state_db_path: Some(db),
        expected_sha256: Some(expected_sha.clone()),
        ..Default::default()
    };

    let outcome = DownloadEngine::new()
        .download(
            &srv.url("/file.bin"),
            &out,
            cfg,
            None,
            ControlHandle::new(0),
        )
        .await
        .unwrap();

    assert!(outcome.used_multithread);
    assert_eq!(outcome.total_bytes, 4 * 1024 * 1024);
    assert_eq!(outcome.sha256.as_deref(), Some(expected_sha.as_str()));
    assert!(out.exists());
    assert!(!temp_part_path(&out).exists());
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_dynamic_work_stealing_slow_worker() {
    let (payload, expected_sha) = deterministic_payload(4 * 1024 * 1024, 2);
    let srv = TestServer::start(
        payload,
        "\"v2\"",
        ServerBehavior {
            slow_first_range: true,
            ..Default::default()
        },
    )
    .await;
    let dir = unique_test_dir("steal");
    let out = dir.join("steal.bin");
    let db = dir.join("state.db");

    let cfg = DownloadConfig {
        max_connections: 4,
        min_split_size: 256 * 1024,
        state_db_path: Some(db),
        expected_sha256: Some(expected_sha.clone()),
        ..Default::default()
    };

    let outcome = DownloadEngine::new()
        .download(
            &srv.url("/steal.bin"),
            &out,
            cfg,
            None,
            ControlHandle::new(0),
        )
        .await
        .unwrap();

    assert!(outcome.used_multithread);
    assert!(
        outcome.segments_created > 4,
        "expected dynamic work-stealing to split slow segment (got {} segments)",
        outcome.segments_created
    );
    assert_eq!(outcome.sha256.as_deref(), Some(expected_sha.as_str()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_pause_and_resume_integrity() {
    let total = 2 * 1024 * 1024usize;
    let (payload, expected_sha) = deterministic_payload(total, 3);
    let srv = TestServer::start(
        payload,
        "\"v3\"",
        ServerBehavior {
            chunk_delay_ms: 40,
            chunk_size: 32 * 1024,
            ..Default::default()
        },
    )
    .await;
    let dir = unique_test_dir("pause_resume");
    let out = dir.join("paused.bin");
    let db = dir.join("state.db");

    let cfg = DownloadConfig {
        max_connections: 4,
        min_split_size: 256 * 1024,
        write_buffer_size: 32 * 1024,
        state_db_path: Some(db.clone()),
        expected_sha256: Some(expected_sha.clone()),
        ..Default::default()
    };

    let control = ControlHandle::new(0);
    let ctrl_pause = control.clone();
    let state_watch = Arc::clone(&srv.state);
    tokio::spawn(async move {
        for _ in 0..500 {
            if state_watch.bytes_sent.load(Ordering::Relaxed) >= 64 * 1024 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        ctrl_pause.pause();
    });

    let err = DownloadEngine::new()
        .download(&srv.url("/paused.bin"), &out, cfg.clone(), None, control)
        .await
        .unwrap_err();
    assert!(matches!(err, AdmError::Paused));

    let store = StateStore::open(&db).unwrap();
    let list = store.list_downloads().unwrap();
    assert_eq!(list.len(), 1);
    let dl_id = list[0].id.clone();

    let sent_before_resume = srv.state.bytes_sent.load(Ordering::Relaxed);
    assert!(sent_before_resume > 0 && sent_before_resume < total as u64);

    let outcome = DownloadEngine::new()
        .resume(&dl_id, cfg, None, ControlHandle::new(0))
        .await
        .unwrap();

    assert_eq!(outcome.total_bytes, total as u64);
    assert_eq!(outcome.sha256.as_deref(), Some(expected_sha.as_str()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_etag_change_detected_on_resume() {
    let total = 2 * 1024 * 1024usize;
    let (payload, _) = deterministic_payload(total, 4);
    let srv = TestServer::start(
        payload,
        "\"etag-old\"",
        ServerBehavior {
            chunk_delay_ms: 40,
            chunk_size: 32 * 1024,
            ..Default::default()
        },
    )
    .await;
    let dir = unique_test_dir("etag_change");
    let out = dir.join("etag.bin");
    let db = dir.join("state.db");

    let cfg = DownloadConfig {
        max_connections: 4,
        min_split_size: 256 * 1024,
        write_buffer_size: 32 * 1024,
        state_db_path: Some(db.clone()),
        ..Default::default()
    };

    let control = ControlHandle::new(0);
    let ctrl_pause = control.clone();
    let state_watch = Arc::clone(&srv.state);
    tokio::spawn(async move {
        for _ in 0..500 {
            if state_watch.bytes_sent.load(Ordering::Relaxed) >= 64 * 1024 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        ctrl_pause.pause();
    });

    let err = DownloadEngine::new()
        .download(&srv.url("/etag.bin"), &out, cfg.clone(), None, control)
        .await
        .unwrap_err();
    assert!(matches!(err, AdmError::Paused));

    let dl_id = StateStore::open(&db).unwrap().list_downloads().unwrap()[0]
        .id
        .clone();

    // Mutate remote file and ETag while paused.
    let (new_payload, _) = deterministic_payload(total, 99);
    srv.set_payload_and_etag(new_payload, "\"etag-new\"");

    let resume_err = DownloadEngine::new()
        .resume(&dl_id, cfg, None, ControlHandle::new(0))
        .await
        .unwrap_err();
    assert!(
        matches!(resume_err, AdmError::RemoteFileChanged),
        "expected RemoteFileChanged, got {resume_err:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_single_stream_fallback_without_ranges() {
    let (payload, expected_sha) = deterministic_payload(1024 * 1024, 5);
    let srv = TestServer::start(
        payload,
        "\"v5\"",
        ServerBehavior {
            support_ranges: false,
            ..Default::default()
        },
    )
    .await;
    let dir = unique_test_dir("single");
    let out = dir.join("single.bin");
    let db = dir.join("state.db");

    let cfg = DownloadConfig {
        max_connections: 8,
        state_db_path: Some(db),
        expected_sha256: Some(expected_sha.clone()),
        ..Default::default()
    };

    let outcome = DownloadEngine::new()
        .download(
            &srv.url("/single.bin"),
            &out,
            cfg,
            None,
            ControlHandle::new(0),
        )
        .await
        .unwrap();

    assert!(!outcome.used_multithread);
    assert_eq!(outcome.sha256.as_deref(), Some(expected_sha.as_str()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_transient_disconnect_and_retry() {
    let (payload, expected_sha) = deterministic_payload(2 * 1024 * 1024, 6);
    let srv = TestServer::start(
        payload,
        "\"v6\"",
        ServerBehavior {
            drop_first_n_streams: 2,
            chunk_size: 32 * 1024,
            ..Default::default()
        },
    )
    .await;
    let dir = unique_test_dir("retry");
    let out = dir.join("retry.bin");
    let db = dir.join("state.db");

    let cfg = DownloadConfig {
        max_connections: 4,
        min_split_size: 256 * 1024,
        write_buffer_size: 32 * 1024,
        max_retries: 5,
        state_db_path: Some(db),
        expected_sha256: Some(expected_sha.clone()),
        ..Default::default()
    };

    let outcome = DownloadEngine::new()
        .download(
            &srv.url("/retry.bin"),
            &out,
            cfg,
            None,
            ControlHandle::new(0),
        )
        .await
        .unwrap();

    assert_eq!(outcome.sha256.as_deref(), Some(expected_sha.as_str()));
    assert_eq!(compute_sha256(&out).unwrap(), expected_sha);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_head_blocked_fallback_and_content_disposition() {
    let (payload, expected_sha) = deterministic_payload(1024 * 1024, 7);
    let srv = TestServer::start(
        payload,
        "\"v7\"",
        ServerBehavior {
            block_head: true,
            content_disposition: Some(r#"attachment; filename="report.tar.gz""#.into()),
            ..Default::default()
        },
    )
    .await;
    let dir = unique_test_dir("head_blocked");
    let db = dir.join("state.db");

    let cfg = DownloadConfig {
        max_connections: 4,
        min_split_size: 256 * 1024,
        state_db_path: Some(db),
        expected_sha256: Some(expected_sha.clone()),
        ..Default::default()
    };

    let outcome = DownloadEngine::new()
        .download(
            &srv.url("/download?id=42"),
            &dir,
            cfg,
            None,
            ControlHandle::new(0),
        )
        .await
        .unwrap();

    assert_eq!(outcome.final_path, dir.join("report.tar.gz"));
    assert_eq!(outcome.sha256.as_deref(), Some(expected_sha.as_str()));
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn test_speed_limiter() {
    let (payload, expected_sha) = deterministic_payload(1024 * 1024, 8);
    let srv = TestServer::start(payload, "\"v8\"", ServerBehavior::default()).await;
    let dir = unique_test_dir("throttle");
    let out = dir.join("throttled.bin");
    let db = dir.join("state.db");

    let limit_bps = 512 * 1024u64;
    let cfg = DownloadConfig {
        max_connections: 4,
        min_split_size: 128 * 1024,
        speed_limit_bps: limit_bps,
        state_db_path: Some(db),
        expected_sha256: Some(expected_sha.clone()),
        ..Default::default()
    };

    let start = Instant::now();
    let outcome = DownloadEngine::new()
        .download(
            &srv.url("/throttled.bin"),
            &out,
            cfg,
            None,
            ControlHandle::new(limit_bps),
        )
        .await
        .unwrap();
    let elapsed = start.elapsed();

    assert_eq!(outcome.sha256.as_deref(), Some(expected_sha.as_str()));
    assert!(
        elapsed >= Duration::from_millis(1_100),
        "expected throttled transfer >= 1.1s, got {elapsed:?}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}
