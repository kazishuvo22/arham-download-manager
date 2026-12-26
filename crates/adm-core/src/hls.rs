use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::Path;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use reqwest::header::ACCEPT_ENCODING;
use reqwest::Client;
use tokio::sync::mpsc;
use tokio::task::JoinSet;
use url::Url;

use crate::config::DownloadConfig;
use crate::engine::{ControlHandle, DownloadOutcome};
use crate::error::{AdmError, Result};
use crate::probe::build_header_map;
use crate::state::{DownloadStatus, StateStore};
use crate::storage::{finalize, temp_part_path};
use crate::telemetry::{DownloadSnapshot, SegmentSnapshot, SegmentState, SpeedMeter};
use crate::verifier::verify_sha256;
use crate::worker::check_control;

/// Variant entry from an HLS master playlist (`#EXT-X-STREAM-INF`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HlsVariant {
    pub bandwidth: u64,
    pub resolution: Option<String>,
    pub uri: String,
}

/// Parsed HLS media playlist containing ordered segment URLs.
#[derive(Debug, Clone, PartialEq)]
pub struct HlsMediaPlaylist {
    pub target_duration: Option<f64>,
    pub init_uri: Option<String>,
    pub segments: Vec<String>,
    pub is_encrypted: bool,
}

/// Parsed HLS playlist (either master or media).
#[derive(Debug, Clone, PartialEq)]
pub enum HlsPlaylist {
    Master(Vec<HlsVariant>),
    Media(HlsMediaPlaylist),
}

/// Returns `true` when the URL path ends with `.m3u8` or the response MIME type is HLS.
pub fn is_hls_url_or_type(url: &str, content_type: Option<&str>) -> bool {
    let path_part = url
        .split('?')
        .next()
        .unwrap_or(url)
        .split('#')
        .next()
        .unwrap_or(url)
        .to_ascii_lowercase();
    if path_part.ends_with(".m3u8") {
        return true;
    }
    if let Some(ct) = content_type {
        let lower = ct.to_ascii_lowercase();
        if lower.contains("application/vnd.apple.mpegurl")
            || lower.contains("application/x-mpegurl")
        {
            return true;
        }
    }
    false
}

/// Parses an HLS `.m3u8` master or media playlist and resolves all URIs against `base_url`.
pub fn parse_m3u8(content: &str, base_url: &str) -> Result<HlsPlaylist> {
    let base = Url::parse(base_url).map_err(|e| AdmError::InvalidUrl(e.to_string()))?;

    let mut variants: Vec<HlsVariant> = Vec::new();
    let mut pending_stream_inf: Option<(u64, Option<String>)> = None;

    let mut target_duration: Option<f64> = None;
    let mut init_uri: Option<String> = None;
    let mut segments: Vec<String> = Vec::new();
    let mut is_encrypted = false;

    for raw_line in content.lines() {
        let line = raw_line.trim();
        if line.is_empty() {
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-STREAM-INF:") {
            let bw = extract_attr(rest, "BANDWIDTH")
                .and_then(|v| v.parse::<u64>().ok())
                .unwrap_or(0);
            let res = extract_attr(rest, "RESOLUTION").map(|s| s.to_string());
            pending_stream_inf = Some((bw, res));
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-TARGETDURATION:") {
            target_duration = rest.trim().parse::<f64>().ok();
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-KEY:") {
            if let Some(method) = extract_attr(rest, "METHOD") {
                if !method.eq_ignore_ascii_case("NONE") {
                    is_encrypted = true;
                }
            }
            continue;
        }

        if let Some(rest) = line.strip_prefix("#EXT-X-MAP:") {
            if let Some(raw_uri) = extract_attr(rest, "URI") {
                let resolved = base
                    .join(raw_uri)
                    .map_err(|e| AdmError::InvalidUrl(e.to_string()))?;
                init_uri = Some(resolved.to_string());
            }
            continue;
        }

        if line.starts_with('#') {
            continue;
        }

        let resolved = base
            .join(line)
            .map_err(|e| AdmError::InvalidUrl(e.to_string()))?
            .to_string();

        if let Some((bw, res)) = pending_stream_inf.take() {
            variants.push(HlsVariant {
                bandwidth: bw,
                resolution: res,
                uri: resolved,
            });
        } else {
            segments.push(resolved);
        }
    }

    if !variants.is_empty() {
        Ok(HlsPlaylist::Master(variants))
    } else {
        Ok(HlsPlaylist::Media(HlsMediaPlaylist {
            target_duration,
            init_uri,
            segments,
            is_encrypted,
        }))
    }
}

fn extract_attr<'a>(line: &'a str, key: &str) -> Option<&'a str> {
    for part in line.split(',') {
        let part = part.trim();
        if let Some((k, v)) = part.split_once('=') {
            if k.trim().eq_ignore_ascii_case(key) {
                return Some(v.trim().trim_matches('"'));
            }
        }
    }
    None
}

/// Downloads an HLS `.m3u8` stream concurrently across up to `config.max_connections` workers,
/// assembling segments in exact sequential order into `final_path`.
#[allow(clippy::too_many_arguments)]
pub async fn download_hls(
    client: &Client,
    download_id: String,
    m3u8_url: &str,
    final_path: &Path,
    config: &DownloadConfig,
    store: &StateStore,
    progress_tx: Option<mpsc::Sender<DownloadSnapshot>>,
    control: ControlHandle,
) -> Result<DownloadOutcome> {
    let start_time = Instant::now();
    let extra_headers = build_header_map(&config.headers)?;

    let text = fetch_text(client, m3u8_url, &extra_headers).await?;
    let media = match parse_m3u8(&text, m3u8_url)? {
        HlsPlaylist::Master(mut variants) => {
            variants.sort_by_key(|a| std::cmp::Reverse(a.bandwidth));
            let best = variants.into_iter().next().ok_or_else(|| {
                AdmError::InvalidConfig("HLS master playlist contains no variants".into())
            })?;
            let media_text = fetch_text(client, &best.uri, &extra_headers).await?;
            match parse_m3u8(&media_text, &best.uri)? {
                HlsPlaylist::Media(m) => m,
                HlsPlaylist::Master(_) => {
                    return Err(AdmError::InvalidConfig(
                        "nested HLS master playlists are not supported".into(),
                    ))
                }
            }
        }
        HlsPlaylist::Media(m) => m,
    };

    if media.is_encrypted {
        return Err(AdmError::InvalidConfig(
            "encrypted HLS streams (#EXT-X-KEY) are not supported".into(),
        ));
    }

    let mut urls = Vec::with_capacity(media.segments.len() + usize::from(media.init_uri.is_some()));
    if let Some(init) = media.init_uri {
        urls.push(init);
    }
    urls.extend(media.segments);

    if urls.is_empty() {
        return Err(AdmError::InvalidConfig(
            "HLS media playlist contains no segments".into(),
        ));
    }

    let total_segments = urls.len();
    let urls = Arc::new(urls);
    let results: Arc<Mutex<Vec<Option<Vec<u8>>>>> =
        Arc::new(Mutex::new(vec![None; total_segments]));
    let next_index = Arc::new(AtomicUsize::new(0));
    let downloaded_bytes = Arc::new(AtomicU64::new(0));
    let done_segments = Arc::new(AtomicUsize::new(0));
    let active_workers = Arc::new(AtomicUsize::new(0));

    let worker_count = config.max_connections.max(1).min(total_segments);
    let mut join_set = JoinSet::new();

    for _ in 0..worker_count {
        let client = client.clone();
        let headers = extra_headers.clone();
        let urls = Arc::clone(&urls);
        let results = Arc::clone(&results);
        let next_index = Arc::clone(&next_index);
        let dl_bytes = Arc::clone(&downloaded_bytes);
        let done_segs = Arc::clone(&done_segments);
        let active = Arc::clone(&active_workers);
        let limiter = control.limiter();
        let control_rx = control.subscribe();
        let max_retries = config.max_retries;
        let tx = progress_tx.clone();
        let dl_id = download_id.clone();

        join_set.spawn(async move {
            let mut meter = SpeedMeter::new(0);
            active.fetch_add(1, Ordering::Relaxed);
            let res: Result<()> = loop {
                if let Some(sig) = check_control(&control_rx) {
                    break Err(sig);
                }
                let idx = next_index.fetch_add(1, Ordering::Relaxed);
                if idx >= urls.len() {
                    break Ok(());
                }
                let seg_url = &urls[idx];
                let mut attempt = 0usize;
                let data = loop {
                    if let Some(sig) = check_control(&control_rx) {
                        break Err(sig);
                    }
                    match fetch_bytes(&client, seg_url, &headers).await {
                        Ok(bytes) => break Ok(bytes),
                        Err(e) => {
                            attempt += 1;
                            if attempt > max_retries {
                                break Err(e);
                            }
                            let delay = Duration::from_millis((150u64 << attempt.min(4)).min(3000));
                            tokio::time::sleep(delay).await;
                        }
                    }
                }?;

                limiter.acquire(data.len()).await;
                let seg_len = data.len() as u64;
                results.lock().expect("hls results mutex poisoned")[idx] = Some(data);
                let total_dl = dl_bytes.fetch_add(seg_len, Ordering::Relaxed) + seg_len;
                let finished = done_segs.fetch_add(1, Ordering::Relaxed) + 1;

                if let Some(ref progress_tx) = tx {
                    let speed = meter.update(total_dl);
                    let _ = progress_tx.try_send(DownloadSnapshot {
                        download_id: dl_id.clone(),
                        downloaded_bytes: total_dl,
                        total_bytes: None,
                        speed_bps: speed,
                        eta_secs: None,
                        active_connections: active.load(Ordering::Relaxed),
                        segments: vec![SegmentSnapshot {
                            id: idx,
                            start: 0,
                            downloaded: finished as u64,
                            end: (urls.len().saturating_sub(1)) as u64,
                            state: if finished >= urls.len() {
                                SegmentState::Completed
                            } else {
                                SegmentState::Active
                            },
                        }],
                    });
                }
            };
            active.fetch_sub(1, Ordering::Relaxed);
            res
        });
    }

    let mut first_err: Option<AdmError> = None;
    while let Some(joined) = join_set.join_next().await {
        match joined {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                if first_err.is_none() {
                    first_err = Some(e);
                }
            }
            Err(e) => {
                if first_err.is_none() {
                    first_err = Some(AdmError::TaskJoin(e.to_string()));
                }
            }
        }
    }

    if let Some(err) = first_err {
        let status = match err {
            AdmError::Paused => DownloadStatus::Paused,
            AdmError::Cancelled => DownloadStatus::Cancelled,
            _ => DownloadStatus::Failed,
        };
        let _ = store.update_status(&download_id, status);
        return Err(err);
    }

    if let Some(parent) = final_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }
    let part_path = temp_part_path(final_path);
    let total_bytes = {
        let mut writer = BufWriter::with_capacity(256 * 1024, File::create(&part_path)?);
        let guard = results.lock().expect("hls results mutex poisoned");
        let mut written = 0u64;
        for (i, slot) in guard.iter().enumerate() {
            let bytes = slot.as_deref().ok_or_else(|| {
                AdmError::InvalidConfig(format!("missing HLS segment {i} after download"))
            })?;
            writer.write_all(bytes)?;
            written += bytes.len() as u64;
        }
        writer.flush()?;
        written
    };

    finalize(&part_path, final_path)?;

    let sha256 = if let Some(ref expected) = config.expected_sha256 {
        Some(verify_sha256(final_path, expected)?)
    } else {
        None
    };

    let _ = store.update_status(&download_id, DownloadStatus::Completed);
    let elapsed = start_time.elapsed();
    let avg_bps = if elapsed.as_secs_f64() > 0.0 {
        total_bytes as f64 / elapsed.as_secs_f64()
    } else {
        total_bytes as f64
    };

    Ok(DownloadOutcome {
        download_id,
        final_path: final_path.to_path_buf(),
        total_bytes,
        elapsed,
        average_bps: avg_bps,
        segments_created: total_segments,
        sha256,
        used_multithread: worker_count > 1,
    })
}

async fn fetch_text(
    client: &Client,
    url: &str,
    headers: &reqwest::header::HeaderMap,
) -> Result<String> {
    let resp = client
        .get(url)
        .header(ACCEPT_ENCODING, "identity")
        .headers(headers.clone())
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(AdmError::HttpStatus {
            status: status.as_u16(),
            url: url.to_string(),
        });
    }
    Ok(resp.text().await?)
}

async fn fetch_bytes(
    client: &Client,
    url: &str,
    headers: &reqwest::header::HeaderMap,
) -> Result<Vec<u8>> {
    let resp = client
        .get(url)
        .header(ACCEPT_ENCODING, "identity")
        .headers(headers.clone())
        .send()
        .await?;
    let status = resp.status();
    if !status.is_success() {
        return Err(AdmError::HttpStatus {
            status: status.as_u16(),
            url: url.to_string(),
        });
    }
    Ok(resp.bytes().await?.to_vec())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_hls_url_and_mime_type() {
        assert!(is_hls_url_or_type(
            "https://cdn.example/live/index.m3u8?t=1",
            None
        ));
        assert!(is_hls_url_or_type(
            "https://cdn.example/stream",
            Some("application/vnd.apple.mpegurl; charset=utf-8")
        ));
        assert!(!is_hls_url_or_type(
            "https://cdn.example/video.mp4",
            Some("video/mp4")
        ));
    }

    #[test]
    fn parses_master_playlist_variants_and_relative_uris() {
        let m3u8 = "\
#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=800000,RESOLUTION=640x360
low/index.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=2500000,RESOLUTION=1280x720
hd/index.m3u8
";
        match parse_m3u8(m3u8, "https://example.com/vid/master.m3u8").unwrap() {
            HlsPlaylist::Master(v) => {
                assert_eq!(v.len(), 2);
                assert_eq!(v[0].bandwidth, 800_000);
                assert_eq!(v[0].uri, "https://example.com/vid/low/index.m3u8");
                assert_eq!(v[1].resolution.as_deref(), Some("1280x720"));
                assert_eq!(v[1].uri, "https://example.com/vid/hd/index.m3u8");
            }
            _ => panic!("expected Master playlist"),
        }
    }

    #[test]
    fn parses_media_playlist_map_and_encryption_flag() {
        let m3u8 = "\
#EXTM3U
#EXT-X-TARGETDURATION:6
#EXT-X-KEY:METHOD=AES-128,URI=\"key.bin\"
#EXT-X-MAP:URI=\"init.mp4\"
#EXTINF:6.0,
seg0.ts
#EXTINF:6.0,
seg1.ts
#EXT-X-ENDLIST
";
        match parse_m3u8(m3u8, "https://example.com/vod/playlist.m3u8").unwrap() {
            HlsPlaylist::Media(m) => {
                assert!(m.is_encrypted);
                assert_eq!(m.target_duration, Some(6.0));
                assert_eq!(
                    m.init_uri.as_deref(),
                    Some("https://example.com/vod/init.mp4")
                );
                assert_eq!(
                    m.segments,
                    vec![
                        "https://example.com/vod/seg0.ts",
                        "https://example.com/vod/seg1.ts"
                    ]
                );
            }
            _ => panic!("expected Media playlist"),
        }
    }
}
