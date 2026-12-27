use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adm_core::{
    read_endpoint, DownloadConfig, DownloadManager, DownloadStatus, IpcClient, IpcEnvelope,
    IpcRequest, IpcResponse, IpcServer,
};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::net::{TcpListener, TcpStream};
use tokio::runtime::Handle;
use tokio::sync::mpsc;

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("adm_ipc_{tag}_{nanos}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

async fn start_echo_header_server(
    payload: Vec<u8>,
) -> (String, Arc<Mutex<Vec<String>>>, tokio::task::JoinHandle<()>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());
    let seen = Arc::new(Mutex::new(Vec::new()));
    let data = Arc::new(payload);
    let seen_clone = Arc::clone(&seen);

    let handle = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let d = Arc::clone(&data);
            let s = Arc::clone(&seen_clone);
            tokio::spawn(async move {
                let mut buf = Vec::with_capacity(2048);
                let mut tmp = [0u8; 512];
                loop {
                    let n = match socket.read(&mut tmp).await {
                        Ok(0) | Err(_) => return,
                        Ok(n) => n,
                    };
                    buf.extend_from_slice(&tmp[..n]);
                    if buf.windows(4).any(|w| w == b"\r\n\r\n") {
                        break;
                    }
                }
                let text = String::from_utf8_lossy(&buf).into_owned();
                s.lock().unwrap().push(text.clone());
                let is_head = text.starts_with("HEAD ");
                let resp = format!(
                    "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    d.len()
                );
                let _ = socket.write_all(resp.as_bytes()).await;
                if !is_head {
                    let _ = socket.write_all(&d).await;
                }
            });
        }
    });

    (addr, seen, handle)
}

#[tokio::test]
async fn ipc_ping_auth_and_enqueue_with_headers() {
    let dir = unique_dir("handoff");
    let db = dir.join("state.db");
    let ep_path = dir.join("ipc_endpoint.json");
    let (addr, seen_headers, srv) = start_echo_header_server(vec![0x42u8; 64 * 1024]).await;

    let mgr = DownloadManager::new(db, 2, DownloadConfig::default(), Handle::current()).unwrap();
    let (notify_tx, mut notify_rx) = mpsc::unbounded_channel();
    let server = IpcServer::start(
        mgr.clone(),
        dir.clone(),
        ep_path.clone(),
        &Handle::current(),
        Some(notify_tx),
    )
    .unwrap();

    // 1. Valid Ping.
    let pong = IpcClient::send(&ep_path, IpcRequest::Ping).await.unwrap();
    assert!(matches!(pong, IpcResponse::Pong { .. }));

    // 2. Invalid token must be rejected.
    let ep = read_endpoint(&ep_path).unwrap();
    let mut raw = TcpStream::connect(("127.0.0.1", ep.port)).await.unwrap();
    let bad_env = serde_json::to_vec(&IpcEnvelope {
        token: "000000".into(),
        request: IpcRequest::Ping,
    })
    .unwrap();
    raw.write_all(&bad_env).await.unwrap();
    raw.write_all(b"\n").await.unwrap();
    let mut reader = BufReader::new(raw);
    let mut line = String::new();
    reader.read_line(&mut line).await.unwrap();
    let bad_resp: IpcResponse = serde_json::from_str(&line).unwrap();
    assert!(matches!(bad_resp, IpcResponse::Error { .. }));

    // 3. Valid Enqueue with Referer & Cookie headers.
    let resp = IpcClient::send(
        &ep_path,
        IpcRequest::Enqueue {
            url: format!("{addr}/archive.zip"),
            filename: Some("archive.zip".into()),
            referrer: Some("https://origin.example/page".into()),
            user_agent: Some("AdmBrowserTest/1.0".into()),
            cookies: Some("sid=xyz123".into()),
            headers: vec![],
            connections: Some(2),
            output_dir: Some(dir.to_string_lossy().into_owned()),
        },
    )
    .await
    .unwrap();

    let dl_id = match resp {
        IpcResponse::Enqueued { download_id, .. } => download_id,
        other => panic!("expected Enqueued, got {other:?}"),
    };
    assert_eq!(notify_rx.recv().await.unwrap(), dl_id);

    let mut completed = false;
    for _ in 0..100 {
        if mgr.get_item(&dl_id).unwrap().status == DownloadStatus::Completed {
            completed = true;
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(completed, "IPC-enqueued download should complete");

    let recorded = seen_headers.lock().unwrap().join("\n").to_ascii_lowercase();
    assert!(recorded.contains("referer: https://origin.example/page"));
    assert!(recorded.contains("cookie: sid=xyz123"));
    assert!(recorded.contains("user-agent: admbrowsertest/1.0"));

    drop(server);
    assert!(!ep_path.exists(), "endpoint file should be removed on drop");
    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn ipc_incoming_prompt_channel_holds_download_for_confirmation() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let dir = unique_dir("incoming_confirm");
    let db = dir.join("state.db");
    let ep_path = dir.join("ipc_endpoint.json");

    let mgr = DownloadManager::new(db, 2, DownloadConfig::default(), Handle::current()).unwrap();
    let (incoming_tx, mut incoming_rx) = mpsc::unbounded_channel();
    let prompt_enabled = Arc::new(AtomicBool::new(true));
    let woke = Arc::new(AtomicBool::new(false));
    let woke_cb = Arc::clone(&woke);

    let server = IpcServer::start_with_incoming(
        mgr.clone(),
        dir.clone(),
        ep_path.clone(),
        &Handle::current(),
        None,
        Some(incoming_tx),
        Some(prompt_enabled),
        Some(Arc::new(move || {
            woke_cb.store(true, Ordering::SeqCst);
        })),
    )
    .unwrap();

    let resp = IpcClient::send(
        &ep_path,
        IpcRequest::Enqueue {
            url: "https://example.com/setup.exe".into(),
            filename: Some("setup.exe".into()),
            referrer: Some("https://origin.example/dl".into()),
            user_agent: Some("AdmBrowserTest/2.0".into()),
            cookies: Some("auth=abc".into()),
            headers: vec![],
            connections: Some(6),
            output_dir: Some(dir.to_string_lossy().into_owned()),
        },
    )
    .await
    .unwrap();

    assert!(matches!(resp, IpcResponse::Enqueued { .. }));
    assert!(woke.load(Ordering::SeqCst), "on_wake callback must fire");
    assert!(
        mgr.list_items().is_empty(),
        "download must wait for confirmation before entering manager"
    );

    let incoming = incoming_rx.recv().await.unwrap();
    assert_eq!(incoming.filename, "setup.exe");
    assert_eq!(incoming.url, "https://example.com/setup.exe");
    assert_eq!(incoming.config.max_connections, 6);
    assert_eq!(incoming.config.user_agent, "AdmBrowserTest/2.0");
    assert!(incoming
        .config
        .headers
        .iter()
        .any(|(k, v)| k == "Referer" && v == "https://origin.example/dl"));
    assert!(incoming
        .config
        .headers
        .iter()
        .any(|(k, v)| k == "Cookie" && v == "auth=abc"));

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn ipc_focus_main_wakes_and_notifies_listener() {
    use std::sync::atomic::{AtomicBool, Ordering};

    let dir = unique_dir("focus_main");
    let db = dir.join("state.db");
    let ep_path = dir.join("ipc_endpoint.json");

    let mgr = DownloadManager::new(db, 2, DownloadConfig::default(), Handle::current()).unwrap();
    let (focus_tx, mut focus_rx) = mpsc::unbounded_channel();
    let woke = Arc::new(AtomicBool::new(false));
    let woke_cb = Arc::clone(&woke);

    let server = IpcServer::start_with_focus(
        mgr,
        dir.clone(),
        ep_path.clone(),
        &Handle::current(),
        None,
        None,
        None,
        Some(focus_tx),
        Some(Arc::new(move || {
            woke_cb.store(true, Ordering::SeqCst);
        })),
    )
    .unwrap();

    let resp = IpcClient::send(&ep_path, IpcRequest::FocusMain)
        .await
        .unwrap();
    assert!(matches!(resp, IpcResponse::Focused));
    assert!(woke.load(Ordering::SeqCst), "on_wake callback must fire");
    assert!(focus_rx.try_recv().is_ok(), "focus signal must be sent");

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

#[tokio::test]
async fn ipc_rejects_oversized_frame_without_oom() {
    use tokio::io::AsyncWriteExt;
    use tokio::net::TcpStream;

    let dir = unique_dir("oversized_frame");
    let db = dir.join("state.db");
    let ep_path = dir.join("ipc_endpoint.json");

    let mgr = DownloadManager::new(db, 2, DownloadConfig::default(), Handle::current()).unwrap();
    let server =
        IpcServer::start(mgr, dir.clone(), ep_path.clone(), &Handle::current(), None).unwrap();

    // Send > 256 KiB without a newline to verify bounded frame handling.
    let mut raw_stream = TcpStream::connect(("127.0.0.1", server.port()))
        .await
        .unwrap();
    let payload = vec![b'A'; 300 * 1024];
    let _ = raw_stream.write_all(&payload).await;
    drop(raw_stream);

    // Server must remain healthy and respond to a valid authenticated Ping.
    let pong = IpcClient::send(&ep_path, IpcRequest::Ping).await.unwrap();
    assert!(matches!(pong, IpcResponse::Pong { .. }));

    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}
