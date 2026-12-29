use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adm_core::{DownloadConfig, DownloadManager, DownloadStatus, FileCategory};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;

async fn start_range_server(
    payload: Vec<u8>,
    chunk_delay_ms: u64,
) -> (String, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let data = Arc::new(payload);

    let handle = tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                break;
            };
            let d = Arc::clone(&data);
            tokio::spawn(async move {
                let _ = serve(socket, d, chunk_delay_ms).await;
            });
        }
    });

    (addr, handle)
}

async fn serve(
    mut stream: TcpStream,
    data: Arc<Vec<u8>>,
    chunk_delay_ms: u64,
) -> std::io::Result<()> {
    let total = data.len();
    loop {
        let mut buf = Vec::with_capacity(1024);
        let mut tmp = [0u8; 512];
        loop {
            let n = match tokio::time::timeout(Duration::from_secs(5), stream.read(&mut tmp)).await
            {
                Ok(Ok(0)) | Err(_) => return Ok(()),
                Ok(Ok(n)) => n,
                Ok(Err(e)) => return Err(e),
            };
            buf.extend_from_slice(&tmp[..n]);
            if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let text = String::from_utf8_lossy(&buf);
        let mut lines = text.lines();
        let method = lines
            .next()
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or("");
        if method == "HEAD" {
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nETag: \"q1\"\r\nConnection: keep-alive\r\n\r\n"
            );
            stream.write_all(resp.as_bytes()).await?;
            continue;
        }
        let mut range = None;
        for line in lines {
            if let Some((k, v)) = line.split_once(':') {
                if k.trim().eq_ignore_ascii_case("range") {
                    range = Some(v.trim().to_string());
                }
            }
        }
        let (s, e, partial) =
            if let Some(spec) = range.as_deref().and_then(|r| r.strip_prefix("bytes=")) {
                let (a, b) = spec.split_once('-').unwrap_or(("0", ""));
                let s = a.trim().parse::<usize>().unwrap_or(0);
                let e = b
                    .trim()
                    .parse::<usize>()
                    .unwrap_or(total.saturating_sub(1))
                    .min(total.saturating_sub(1));
                (s, e, true)
            } else {
                (0, total.saturating_sub(1), false)
            };
        let slice = &data[s..=e];
        let hdr = if partial {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {s}-{e}/{total}\r\nAccept-Ranges: bytes\r\nETag: \"q1\"\r\nConnection: keep-alive\r\n\r\n",
                slice.len()
            )
        } else {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"q1\"\r\nConnection: keep-alive\r\n\r\n",
                slice.len()
            )
        };
        stream.write_all(hdr.as_bytes()).await?;
        for chunk in slice.chunks(32 * 1024) {
            if chunk_delay_ms > 0 {
                tokio::time::sleep(Duration::from_millis(chunk_delay_ms)).await;
            }
            if stream.write_all(chunk).await.is_err() {
                return Ok(());
            }
        }
    }
}

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("adm_queue_{tag}_{nanos}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[tokio::test]
async fn queue_manager_respects_concurrency_and_completes_batch() {
    let payload = vec![0x5Au8; 1024 * 1024];
    let (addr, srv) = start_range_server(payload, 0).await;
    let dir = unique_dir("batch");
    let db = dir.join("queue.db");

    let cfg = DownloadConfig {
        max_connections: 4,
        min_split_size: 128 * 1024,
        ..Default::default()
    };

    let mgr = DownloadManager::new(db, 2, cfg, Handle::current()).unwrap();
    let urls = vec![
        format!("{addr}/one.zip"),
        format!("{addr}/two.pdf"),
        format!("{addr}/three.mp4"),
        format!("{addr}/four.exe"),
    ];
    let ids: Vec<String> = mgr
        .enqueue_batch(urls, dir.clone(), None)
        .into_iter()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(ids.len(), 4);

    // Wait up to 10s for all 4 downloads to finish.
    let mut all_done = false;
    for _ in 0..200 {
        let items = mgr.list_items();
        if items.iter().all(|i| i.status == DownloadStatus::Completed) {
            all_done = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(all_done, "expected all 4 queued downloads to complete");

    assert_eq!(
        mgr.get_item(&ids[0]).unwrap().category,
        FileCategory::Compressed
    );
    assert_eq!(
        mgr.get_item(&ids[1]).unwrap().category,
        FileCategory::Documents
    );
    assert_eq!(mgr.get_item(&ids[2]).unwrap().category, FileCategory::Video);
    assert_eq!(
        mgr.get_item(&ids[3]).unwrap().category,
        FileCategory::Programs
    );
    for name in ["one.zip", "two.pdf", "three.mp4", "four.exe"] {
        assert_eq!(
            std::fs::metadata(dir.join(name)).unwrap().len(),
            1024 * 1024
        );
    }

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queue_manager_pause_and_resume() {
    let payload = vec![0x33u8; 1024 * 1024];
    let (addr, srv) = start_range_server(payload, 35).await;
    let dir = unique_dir("pr");
    let db = dir.join("queue.db");

    let cfg = DownloadConfig {
        max_connections: 2,
        min_split_size: 128 * 1024,
        write_buffer_size: 32 * 1024,
        ..Default::default()
    };

    let mgr = DownloadManager::new(db, 2, cfg, Handle::current()).unwrap();
    let id = mgr
        .enqueue(format!("{addr}/slow.bin"), dir.clone(), None)
        .unwrap();

    for _ in 0..500 {
        if mgr.get_item(&id).is_some_and(|i| i.downloaded_bytes > 0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
    mgr.pause(&id);

    let mut paused = false;
    for _ in 0..80 {
        if mgr.get_item(&id).unwrap().status == DownloadStatus::Paused {
            paused = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(paused, "expected download to reach Paused");

    mgr.resume(&id).unwrap();

    let mut completed = false;
    for _ in 0..200 {
        if mgr.get_item(&id).unwrap().status == DownloadStatus::Completed {
            completed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(completed, "expected resumed download to complete");
    assert_eq!(
        std::fs::metadata(dir.join("slow.bin")).unwrap().len(),
        1024 * 1024
    );

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queue_manager_enforces_max_concurrent_3_and_queues_rest() {
    let payload = vec![0x42u8; 512 * 1024];
    let (addr, srv) = start_range_server(payload, 25).await;
    let dir = unique_dir("conc3");
    let db = dir.join("queue.db");

    let cfg = DownloadConfig {
        max_connections: 2,
        min_split_size: 128 * 1024,
        write_buffer_size: 32 * 1024,
        ..Default::default()
    };

    let mgr = DownloadManager::new(db, 3, cfg, Handle::current()).unwrap();
    let urls: Vec<String> = (1..=5).map(|i| format!("{addr}/file_{i}.bin")).collect();
    let ids: Vec<String> = mgr
        .enqueue_batch(urls, dir.clone(), None)
        .into_iter()
        .map(|r| r.unwrap())
        .collect();
    assert_eq!(ids.len(), 5);

    let mut max_observed = 0usize;
    let mut all_done = false;
    for _ in 0..300 {
        let active = mgr.active_count();
        max_observed = max_observed.max(active);
        assert!(
            active <= 3,
            "expected at most 3 concurrent downloads, saw {active}"
        );
        if mgr
            .list_items()
            .iter()
            .all(|i| i.status == DownloadStatus::Completed)
        {
            all_done = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(all_done, "expected all 5 downloads to complete");
    assert_eq!(max_observed, 3, "expected queue to saturate concurrency=3");
    for i in 1..=5 {
        assert_eq!(
            std::fs::metadata(dir.join(format!("file_{i}.bin")))
                .unwrap()
                .len(),
            512 * 1024
        );
    }

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queue_manager_restart_completed_and_batch_respects_concurrency() {
    let payload = vec![0x7Eu8; 256 * 1024];
    let (addr, srv) = start_range_server(payload, 20).await;
    let dir = unique_dir("restart_batch");
    let db = dir.join("queue.db");

    let cfg = DownloadConfig {
        max_connections: 2,
        min_split_size: 64 * 1024,
        write_buffer_size: 32 * 1024,
        ..Default::default()
    };

    let mgr = DownloadManager::new(db, 3, cfg, Handle::current()).unwrap();
    let urls: Vec<String> = (1..=4).map(|i| format!("{addr}/r_{i}.bin")).collect();
    let ids: Vec<String> = mgr
        .enqueue_batch(urls, dir.clone(), None)
        .into_iter()
        .map(|r| r.unwrap())
        .collect();

    // Wait for initial completion.
    for _ in 0..300 {
        if mgr
            .list_items()
            .iter()
            .all(|i| i.status == DownloadStatus::Completed)
        {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(mgr
        .list_items()
        .iter()
        .all(|i| i.status == DownloadStatus::Completed));

    // Restart all 4 completed downloads at once; concurrency must remain <= 3.
    mgr.restart_many(&ids);
    let mut saw_active = false;
    let mut all_done = false;
    for _ in 0..300 {
        let active = mgr.active_count();
        assert!(
            active <= 3,
            "expected at most 3 concurrent restarts, saw {active}"
        );
        if active > 0 {
            saw_active = true;
        }
        if mgr
            .list_items()
            .iter()
            .all(|i| i.status == DownloadStatus::Completed)
        {
            all_done = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(saw_active, "expected restart_many to re-run downloads");
    assert!(all_done, "expected all 4 restarted downloads to complete");
    for i in 1..=4 {
        assert_eq!(
            std::fs::metadata(dir.join(format!("r_{i}.bin")))
                .unwrap()
                .len(),
            256 * 1024
        );
    }

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queue_manager_enqueue_paused_saves_without_starting_and_resumes_later() {
    let payload = vec![0x77u8; 256 * 1024];
    let (addr, srv) = start_range_server(payload, 0).await;
    let dir = unique_dir("paused_later");
    let db = dir.join("queue.db");

    let mgr = DownloadManager::new(db, 3, DownloadConfig::default(), Handle::current()).unwrap();
    let id = mgr
        .enqueue_paused(format!("{addr}/later.bin"), dir.clone(), None)
        .unwrap();

    tokio::time::sleep(Duration::from_millis(80)).await;
    let item = mgr.get_item(&id).unwrap();
    assert_eq!(item.status, DownloadStatus::Paused);
    assert_eq!(item.downloaded_bytes, 0);
    assert_eq!(mgr.active_count(), 0);

    mgr.resume(&id).unwrap();
    let mut completed = false;
    for _ in 0..100 {
        if mgr.get_item(&id).unwrap().status == DownloadStatus::Completed {
            completed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(completed, "expected download later item to complete");
    assert_eq!(
        std::fs::metadata(dir.join("later.bin")).unwrap().len(),
        256 * 1024
    );

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queue_manager_detects_completed_and_paused_duplicates_in_same_dir() {
    use adm_core::DuplicateMatch;

    let payload = vec![0x61u8; 256 * 1024];
    let (addr, srv) = start_range_server(payload, 0).await;
    let dir = unique_dir("dup_detect");
    let db = dir.join("queue.db");
    let mgr = DownloadManager::new(db, 2, DownloadConfig::default(), Handle::current()).unwrap();

    // 1. Paused duplicate detected as Resumable (even with percent-encoded filename hint).
    let paused_id = mgr
        .enqueue_paused_with_filename(
            format!("{addr}/my%20file.bin"),
            dir.clone(),
            Some("my%20file.bin".into()),
            None,
        )
        .unwrap();
    let dup = mgr
        .find_duplicate(&format!("{addr}/my%20file.bin"), &dir, Some("my file.bin"))
        .expect("should detect paused duplicate");
    match dup {
        DuplicateMatch::Resumable {
            existing_id,
            filename,
            ..
        } => {
            assert_eq!(existing_id, paused_id);
            assert_eq!(filename, "my file.bin");
        }
        other => panic!("expected Resumable, got {other:?}"),
    }

    // 2. Resume to completion; same destination now reports AlreadyCompleted.
    mgr.try_resume_existing(&paused_id, None).unwrap();
    let mut done = false;
    for _ in 0..100 {
        if mgr.get_item(&paused_id).unwrap().status == DownloadStatus::Completed {
            done = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(done, "expected download to complete");

    let dup_done = mgr
        .find_duplicate(&format!("{addr}/other.bin"), &dir, Some("my%20file.bin"))
        .expect("should detect completed duplicate");
    match dup_done {
        DuplicateMatch::AlreadyCompleted {
            existing_id,
            filename,
            file_size,
            ..
        } => {
            assert_eq!(existing_id.as_deref(), Some(paused_id.as_str()));
            assert_eq!(filename, "my file.bin");
            assert_eq!(file_size, 256 * 1024);
        }
        other => panic!("expected AlreadyCompleted, got {other:?}"),
    }

    // 3. Unmanaged file already existing on disk also triggers AlreadyCompleted.
    std::fs::write(dir.join("existing.zip"), vec![1u8; 1024]).unwrap();
    let dup_disk = mgr
        .find_duplicate(&format!("{addr}/existing.zip"), &dir, None)
        .expect("should detect existing file on disk");
    match dup_disk {
        DuplicateMatch::AlreadyCompleted {
            existing_id,
            file_size,
            ..
        } => {
            assert!(existing_id.is_none());
            assert_eq!(file_size, 1024);
        }
        other => panic!("expected AlreadyCompleted for disk file, got {other:?}"),
    }

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queue_manager_resume_expired_link_emits_failure_then_refresh_link_completes() {
    use adm_core::compute_sha256;
    use std::sync::atomic::{AtomicBool, Ordering};

    let payload: Vec<u8> = (0..(1024 * 1024)).map(|i| (i % 251) as u8).collect();
    let expected_sha = {
        let dir_tmp = unique_dir("sha_exp");
        let p = dir_tmp.join("f.bin");
        std::fs::write(&p, &payload).unwrap();
        let h = compute_sha256(&p).unwrap();
        let _ = std::fs::remove_dir_all(&dir_tmp);
        h
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let expire_old = Arc::new(AtomicBool::new(false));
    let data = Arc::new(payload);
    let expire_flag = Arc::clone(&expire_old);

    let srv = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let d = Arc::clone(&data);
            let exp = Arc::clone(&expire_flag);
            tokio::spawn(async move {
                let total = d.len();
                loop {
                    let mut buf = Vec::with_capacity(1024);
                    let mut tmp = [0u8; 512];
                    loop {
                        let n = match tokio::time::timeout(
                            Duration::from_secs(5),
                            stream.read(&mut tmp),
                        )
                        .await
                        {
                            Ok(Ok(0)) | Err(_) => return,
                            Ok(Ok(n)) => n,
                            Ok(Err(_)) => return,
                        };
                        buf.extend_from_slice(&tmp[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&buf);
                    let mut lines = text.lines();
                    let first = lines.next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let path = parts.next().unwrap_or("/");

                    if path == "/old.bin" && exp.load(Ordering::SeqCst) {
                        let _ = stream
                            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                        return;
                    }

                    if method == "HEAD" {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\nConnection: keep-alive\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                        continue;
                    }

                    let mut range = None;
                    for line in lines {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.trim().eq_ignore_ascii_case("range") {
                                range = Some(v.trim().to_string());
                            }
                        }
                    }
                    let (s, e, partial) = if let Some(spec) =
                        range.as_deref().and_then(|r| r.strip_prefix("bytes="))
                    {
                        let (a, b) = spec.split_once('-').unwrap_or(("0", ""));
                        let s = a.trim().parse::<usize>().unwrap_or(0);
                        let e = b
                            .trim()
                            .parse::<usize>()
                            .unwrap_or(total.saturating_sub(1))
                            .min(total.saturating_sub(1));
                        (s, e, true)
                    } else {
                        (0, total.saturating_sub(1), false)
                    };
                    let slice = &d[s..=e];
                    let hdr = if partial {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {s}-{e}/{total}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\nConnection: keep-alive\r\n\r\n",
                            slice.len()
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"v1\"\r\nConnection: keep-alive\r\n\r\n",
                            slice.len()
                        )
                    };
                    if stream.write_all(hdr.as_bytes()).await.is_err() {
                        return;
                    }
                    let delay_ms = if path == "/old.bin" { 60 } else { 0 };
                    for chunk in slice.chunks(32 * 1024) {
                        if delay_ms > 0 {
                            tokio::time::sleep(Duration::from_millis(delay_ms)).await;
                        }
                        if stream.write_all(chunk).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });

    let dir = unique_dir("refresh_link");
    let db = dir.join("queue.db");
    let cfg = DownloadConfig {
        max_connections: 2,
        min_split_size: 64 * 1024,
        write_buffer_size: 32 * 1024,
        max_retries: 0,
        ..Default::default()
    };
    let mgr = DownloadManager::new(db, 2, cfg, Handle::current()).unwrap();
    let id = mgr
        .enqueue(format!("{addr}/old.bin"), dir.clone(), None)
        .unwrap();

    for _ in 0..200 {
        if mgr.get_item(&id).is_some_and(|i| i.downloaded_bytes > 0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    mgr.pause(&id);
    for _ in 0..80 {
        if mgr.get_item(&id).unwrap().status == DownloadStatus::Paused {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(mgr.get_item(&id).unwrap().status, DownloadStatus::Paused);

    // Expire old link and attempt resume -> must emit ResumeFailureEvent.
    expire_old.store(true, Ordering::SeqCst);
    mgr.try_resume_existing(&id, None).unwrap();
    let mut failures = Vec::new();
    for _ in 0..100 {
        failures = mgr.drain_resume_failures();
        if !failures.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert_eq!(failures.len(), 1);
    assert_eq!(failures[0].download_id, id);

    // Refresh link to /new.bin and resume -> must complete with exact SHA-256.
    mgr.apply_refreshed_link(&id, format!("{addr}/new.bin"), None)
        .await
        .unwrap();

    let mut completed = false;
    for _ in 0..200 {
        if mgr.get_item(&id).unwrap().status == DownloadStatus::Completed {
            completed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(completed, "expected refreshed download to complete");
    let got_sha = compute_sha256(&dir.join("old.bin")).unwrap();
    assert_eq!(got_sha, expected_sha);

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn queue_manager_duplicate_with_fresh_link_auto_refreshes_paused_download() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let payload = vec![0x99u8; 256 * 1024];
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let expire_old = Arc::new(AtomicBool::new(false));
    let data = Arc::new(payload);
    let expire_flag = Arc::clone(&expire_old);

    let srv = tokio::spawn(async move {
        loop {
            let Ok((mut stream, _)) = listener.accept().await else {
                break;
            };
            let d = Arc::clone(&data);
            let exp = Arc::clone(&expire_flag);
            tokio::spawn(async move {
                let total = d.len();
                loop {
                    let mut buf = Vec::with_capacity(1024);
                    let mut tmp = [0u8; 512];
                    loop {
                        let n = match tokio::time::timeout(
                            Duration::from_secs(5),
                            stream.read(&mut tmp),
                        )
                        .await
                        {
                            Ok(Ok(0)) | Err(_) => return,
                            Ok(Ok(n)) => n,
                            Ok(Err(_)) => return,
                        };
                        buf.extend_from_slice(&tmp[..n]);
                        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                            break;
                        }
                    }
                    let text = String::from_utf8_lossy(&buf);
                    let mut lines = text.lines();
                    let first = lines.next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let path = parts.next().unwrap_or("/");

                    if path == "/expired.bin" && exp.load(Ordering::SeqCst) {
                        let _ = stream
                            .write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                            .await;
                        return;
                    }

                    if method == "HEAD" {
                        let resp = format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nETag: \"a1\"\r\nConnection: keep-alive\r\n\r\n"
                        );
                        let _ = stream.write_all(resp.as_bytes()).await;
                        continue;
                    }
                    let mut range = None;
                    for line in lines {
                        if let Some((k, v)) = line.split_once(':') {
                            if k.trim().eq_ignore_ascii_case("range") {
                                range = Some(v.trim().to_string());
                            }
                        }
                    }
                    let (s, e, partial) = if let Some(spec) =
                        range.as_deref().and_then(|r| r.strip_prefix("bytes="))
                    {
                        let (a, b) = spec.split_once('-').unwrap_or(("0", ""));
                        let s = a.trim().parse::<usize>().unwrap_or(0);
                        let e = b
                            .trim()
                            .parse::<usize>()
                            .unwrap_or(total.saturating_sub(1))
                            .min(total.saturating_sub(1));
                        (s, e, true)
                    } else {
                        (0, total.saturating_sub(1), false)
                    };
                    let slice = &d[s..=e];
                    let hdr = if partial {
                        format!(
                            "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {s}-{e}/{total}\r\nAccept-Ranges: bytes\r\nETag: \"a1\"\r\nConnection: keep-alive\r\n\r\n",
                            slice.len()
                        )
                    } else {
                        format!(
                            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"a1\"\r\nConnection: keep-alive\r\n\r\n",
                            slice.len()
                        )
                    };
                    if stream.write_all(hdr.as_bytes()).await.is_err() {
                        return;
                    }
                    for chunk in slice.chunks(32 * 1024) {
                        tokio::time::sleep(Duration::from_millis(20)).await;
                        if stream.write_all(chunk).await.is_err() {
                            return;
                        }
                    }
                }
            });
        }
    });

    let dir = unique_dir("auto_refresh");
    let db = dir.join("queue.db");
    let cfg = DownloadConfig {
        max_connections: 2,
        min_split_size: 64 * 1024,
        write_buffer_size: 32 * 1024,
        max_retries: 0,
        ..Default::default()
    };
    let mgr = DownloadManager::new(db, 2, cfg.clone(), Handle::current()).unwrap();
    let id = mgr
        .enqueue(format!("{addr}/expired.bin"), dir.clone(), None)
        .unwrap();

    for _ in 0..200 {
        if mgr.get_item(&id).is_some_and(|i| i.downloaded_bytes > 0) {
            break;
        }
        tokio::time::sleep(Duration::from_millis(15)).await;
    }
    mgr.pause(&id);
    for _ in 0..80 {
        if mgr.get_item(&id).unwrap().status == DownloadStatus::Paused {
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }

    expire_old.store(true, Ordering::SeqCst);
    // Duplicate passes a fresh candidate URL -> should auto-refresh and finish without failure popup.
    mgr.try_resume_existing(&id, Some((format!("{addr}/fresh.bin"), cfg)))
        .unwrap();

    let mut completed = false;
    for _ in 0..200 {
        if mgr.get_item(&id).unwrap().status == DownloadStatus::Completed {
            completed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(25)).await;
    }
    assert!(
        completed,
        "expected duplicate with fresh link to auto-refresh and complete"
    );
    assert!(mgr.drain_resume_failures().is_empty());

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
