use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use adm_core::{compute_sha256, ControlHandle, DownloadConfig, DownloadEngine};
use sha2::{Digest, Sha256};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

fn unique_dir(tag: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let d = std::env::temp_dir().join(format!("adm_hls_{tag}_{nanos}"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[tokio::test]
async fn downloads_master_to_media_hls_stream_with_exact_sha256() {
    let seg_count = 12usize;
    let mut segments = Vec::with_capacity(seg_count);
    let mut expected = Vec::new();
    for i in 0..seg_count {
        let data = vec![(i as u8).wrapping_mul(19).wrapping_add(5); 16 * 1024];
        expected.extend_from_slice(&data);
        segments.push(data);
    }

    let mut hasher = Sha256::new();
    hasher.update(&expected);
    let expected_sha = hasher
        .finalize()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect::<String>();

    let master_body = "\
#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=500000,RESOLUTION=640x360
low.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2000000,RESOLUTION=1280x720
hd/playlist.m3u8
"
    .to_string();

    let mut media_body = String::from("#EXTM3U\n#EXT-X-TARGETDURATION:2\n");
    for i in 0..seg_count {
        media_body.push_str(&format!("#EXTINF:2.0,\nseg_{i}.ts\n"));
    }
    media_body.push_str("#EXT-X-ENDLIST\n");

    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = format!("http://{}", listener.local_addr().unwrap());

    let srv = tokio::spawn(async move {
        loop {
            let Ok((mut socket, _)) = listener.accept().await else {
                break;
            };
            let master = master_body.clone();
            let media = media_body.clone();
            let segs = segments.clone();
            tokio::spawn(async move {
                loop {
                    let mut buf = Vec::with_capacity(1024);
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
                    let req = String::from_utf8_lossy(&buf);
                    let first = req.lines().next().unwrap_or("");
                    let mut parts = first.split_whitespace();
                    let method = parts.next().unwrap_or("");
                    let path = parts.next().unwrap_or("");

                    let (status, ctype, body): (&str, &str, Vec<u8>) = if path == "/master.m3u8" {
                        (
                            "200 OK",
                            "application/vnd.apple.mpegurl",
                            master.as_bytes().to_vec(),
                        )
                    } else if path == "/hd/playlist.m3u8" {
                        (
                            "200 OK",
                            "application/vnd.apple.mpegurl",
                            media.as_bytes().to_vec(),
                        )
                    } else if let Some(rest) = path.strip_prefix("/hd/seg_") {
                        if let Some(num) = rest.strip_suffix(".ts") {
                            if let Ok(idx) = num.parse::<usize>() {
                                if idx < segs.len() {
                                    ("200 OK", "video/mp2t", segs[idx].clone())
                                } else {
                                    ("404 Not Found", "text/plain", Vec::new())
                                }
                            } else {
                                ("404 Not Found", "text/plain", Vec::new())
                            }
                        } else {
                            ("404 Not Found", "text/plain", Vec::new())
                        }
                    } else {
                        ("404 Not Found", "text/plain", Vec::new())
                    };

                    let hdr = format!(
                        "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nConnection: keep-alive\r\n\r\n",
                        body.len()
                    );
                    if socket.write_all(hdr.as_bytes()).await.is_err() {
                        return;
                    }
                    if method != "HEAD" && socket.write_all(&body).await.is_err() {
                        return;
                    }
                }
            });
        }
    });

    let dir = unique_dir("master");
    let db = dir.join("state.db");
    let cfg = DownloadConfig {
        max_connections: 4,
        state_db_path: Some(db),
        expected_sha256: Some(expected_sha.clone()),
        ..Default::default()
    };

    let outcome = DownloadEngine::new()
        .download(
            &format!("{addr}/master.m3u8"),
            &dir,
            cfg,
            None,
            ControlHandle::new(0),
        )
        .await
        .unwrap();

    assert_eq!(outcome.final_path, dir.join("master.ts"));
    assert_eq!(outcome.total_bytes, expected.len() as u64);
    assert_eq!(outcome.segments_created, seg_count);
    assert_eq!(outcome.sha256.as_deref(), Some(expected_sha.as_str()));
    assert_eq!(compute_sha256(&outcome.final_path).unwrap(), expected_sha);

    srv.abort();
    let _ = std::fs::remove_dir_all(&dir);
}
