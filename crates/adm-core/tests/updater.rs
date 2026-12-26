use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use adm_core::updater::{
    check_for_update_from_url, check_for_update_via_web, download_and_verify_update,
};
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

#[tokio::test]
async fn updater_web_endpoint_resolves_json_and_redirect_without_api() {
    let payload = vec![0xCDu8; 32 * 1024];
    let good_hash = sha256_hex(&payload);
    let asset_name = if cfg!(windows) {
        "ArhamDownloadManager-0.3.0-Setup.exe"
    } else if cfg!(target_os = "macos") {
        if cfg!(target_arch = "aarch64") {
            "arham-download-manager-0.3.0-macos-arm64.dmg"
        } else {
            "arham-download-manager-0.3.0-macos-x64.dmg"
        }
    } else {
        "arham-download-manager-0.3.0-linux-x64.tar.gz"
    };

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());

    let web_json = Arc::new(r#"{"tag_name":"v0.3.0"}"#.to_string());
    let sums = Arc::new(format!("{good_hash}  {asset_name}\n"));
    let notes = Arc::new("# Release v0.3.0\n\n- Fixed API 403 rate limit".to_string());
    let payload = Arc::new(payload);
    let asset_route = Arc::new(format!("/releases/download/v0.3.0/{asset_name}"));
    let redirect_asset_route = Arc::new(format!(
        "/redirect-repo/releases/download/v0.3.0/{asset_name}"
    ));
    let base_addr = Arc::new(addr.clone());

    let srv = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let web_json = Arc::clone(&web_json);
            let sums = Arc::clone(&sums);
            let notes = Arc::clone(&notes);
            let payload = Arc::clone(&payload);
            let asset_route = Arc::clone(&asset_route);
            let redirect_asset_route = Arc::clone(&redirect_asset_route);
            let base_addr = Arc::clone(&base_addr);

            tokio::spawn(async move {
                let mut buf = [0u8; 2048];
                let n = match socket.read(&mut buf).await {
                    Ok(n) if n > 0 => n,
                    _ => return,
                };
                let req = String::from_utf8_lossy(&buf[..n]);
                let mut parts = req.lines().next().unwrap_or("").split_whitespace();
                let method = parts.next().unwrap_or("GET");
                let path = parts.next().unwrap_or("/");

                if path == "/redirect-repo/releases/latest" {
                    let hdr = format!(
                        "HTTP/1.1 302 Found\r\nLocation: {base_addr}/redirect-repo/releases/tag/v0.3.0\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    );
                    let _ = socket.write_all(hdr.as_bytes()).await;
                    return;
                }

                let (status, content_type, body): (&str, &str, &[u8]) = match path {
                    "/releases/latest" => ("200 OK", "application/json", web_json.as_bytes()),
                    "/redirect-repo/releases/tag/v0.3.0" => {
                        ("200 OK", "text/html", b"<html>v0.3.0</html>")
                    }
                    "/releases/download/v0.3.0/SHA256SUMS.txt"
                    | "/redirect-repo/releases/download/v0.3.0/SHA256SUMS.txt" => {
                        ("200 OK", "text/plain", sums.as_bytes())
                    }
                    "/v0.3.0/RELEASE_NOTES.md" => ("200 OK", "text/plain", notes.as_bytes()),
                    p if p == asset_route.as_str() || p == redirect_asset_route.as_str() => {
                        ("200 OK", "application/octet-stream", payload.as_slice())
                    }
                    _ => ("404 Not Found", "text/plain", b"not found"),
                };

                let hdr = format!(
                    "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = socket.write_all(hdr.as_bytes()).await;
                if method != "HEAD" {
                    let _ = socket.write_all(body).await;
                }
            });
        }
    });

    // Mode 1: web JSON response
    let update = check_for_update_via_web(&addr, &addr, "0.2.0")
        .await
        .unwrap()
        .expect("JSON web endpoint should detect v0.3.0 > 0.2.0");
    assert_eq!(update.latest_version, "0.3.0");
    assert_eq!(update.asset_name, asset_name);
    assert_eq!(update.asset_size, 32 * 1024);
    assert!(update.release_notes.contains("Fixed API 403"));

    // Already up-to-date -> None
    assert!(check_for_update_via_web(&addr, &addr, "0.3.0")
        .await
        .unwrap()
        .is_none());

    // Download & verify SHA-256
    let dir = unique_dir("web_ok");
    let path = download_and_verify_update(&update, &dir, |_, _| {})
        .await
        .expect("web update download should verify cleanly");
    assert!(path.exists());

    // Mode 2: 302 redirect to /releases/tag/v0.3.0 with HTML body
    let redirect_base = format!("{addr}/redirect-repo");
    let update2 = check_for_update_via_web(&redirect_base, &addr, "0.2.0")
        .await
        .unwrap()
        .expect("redirect web endpoint should detect v0.3.0 > 0.2.0");
    assert_eq!(update2.latest_version, "0.3.0");
    assert_eq!(update2.asset_name, asset_name);
    assert_eq!(update2.asset_size, 32 * 1024);

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
