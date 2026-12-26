use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use adm_core::updater::{check_for_update_from_url, download_and_verify_update};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("adm_updater_{tag}_{nanos}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    h.finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>()
}

#[tokio::test]
async fn updater_checks_downloads_verifies_and_rejects_bad_checksum() {
    let payload = vec![0xABu8; 64 * 1024];
    let good_hash = sha256_hex(&payload);
    let asset_name = if cfg!(windows) {
        "ArhamDownloadManager-0.2.0-Setup.exe"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "arham-download-manager-0.2.0-macos-arm64.dmg"
        } else {
            "arham-download-manager-0.2.0-macos-x64.dmg"
        }
    } else {
        "arham-download-manager-0.2.0-linux-x64.tar.gz"
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());

    let release_json = serde_json::json!({
        "tag_name": "v0.2.0",
        "name": "Arham Download Manager v0.2.0",
        "body": "- Faster transfers\n- Auto updater",
        "html_url": format!("{addr}/releases/v0.2.0"),
        "draft": false,
        "prerelease": false,
        "assets": [
            {
                "name": asset_name,
                "browser_download_url": format!("{addr}/asset"),
                "size": payload.len()
            },
            {
                "name": "SHA256SUMS.txt",
                "browser_download_url": format!("{addr}/sums"),
                "size": 120
            }
        ]
    })
    .to_string();
    let good_sums = format!("{good_hash}  {asset_name}\n");
    let bad_sums = format!("{}  {asset_name}\n", "0".repeat(64));

    let payload = Arc::new(payload);
    let release_json = Arc::new(release_json);
    let good_sums = Arc::new(good_sums);
    let bad_sums = Arc::new(bad_sums);

    let srv = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let payload = Arc::clone(&payload);
            let release_json = Arc::clone(&release_json);
            let good_sums = Arc::clone(&good_sums);
            let bad_sums = Arc::clone(&bad_sums);
            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = match socket.read(&mut buf).await {
                    Ok(n) if n > 0 => n,
                    _ => return,
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let path = req
                    .lines()
                    .next()
                    .and_then(|l| l.split_whitespace().nth(1))
                    .unwrap_or("/");
                let (content_type, body): (&str, &[u8]) = match path {
                    "/latest" => ("application/json", release_json.as_bytes()),
                    "/sums" => ("text/plain", good_sums.as_bytes()),
                    "/bad-sums" => ("text/plain", bad_sums.as_bytes()),
                    "/asset" => ("application/octet-stream", payload.as_slice()),
                    _ => ("text/plain", b"not found"),
                };
                let status = if path == "/" {
                    "404 Not Found"
                } else {
                    "200 OK"
                };
                let header = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(header.as_bytes()).await;
                let _ = socket.write_all(body).await;
            });
        }
    });

    let update = check_for_update_from_url(&format!("{addr}/latest"), "0.1.0")
        .await
        .unwrap()
        .expect("should detect v0.2.0 > 0.1.0");
    assert_eq!(update.latest_version, "0.2.0");
    assert_eq!(update.asset_name, asset_name);

    // Already on latest version -> None.
    assert!(
        check_for_update_from_url(&format!("{addr}/latest"), "0.2.0")
            .await
            .unwrap()
            .is_none()
    );

    let dir = unique_dir("ok");
    let last_bytes = Arc::new(AtomicU64::new(0));
    let last_cb = Arc::clone(&last_bytes);
    let path = download_and_verify_update(&update, &dir, move |done, _total| {
        last_cb.store(done, Ordering::SeqCst);
    })
    .await
    .expect("valid checksum download should succeed");
    assert!(path.exists());
    assert_eq!(last_bytes.load(Ordering::SeqCst), 64 * 1024);

    // Corrupted checksum must fail and remove temporary file.
    let mut bad_update = update.clone();
    bad_update.checksums_url = Some(format!("{addr}/bad-sums"));
    let err = download_and_verify_update(&bad_update, &dir, |_, _| {})
        .await
        .expect_err("mismatched checksum must fail");
    assert!(err.contains("SHA-256"));

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
