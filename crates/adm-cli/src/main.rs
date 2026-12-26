use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use adm_core::{
    default_state_db_path, probe_url, AdmError, ControlHandle, DownloadConfig, DownloadEngine,
    DownloadSnapshot, SegmentState, StateStore,
};
use clap::{Parser, Subcommand};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;

#[derive(Parser)]
#[command(
    name = "adm",
    version = adm_core::VERSION,
    author = "Kamruzzman Shuvo (https://github.com/kazishuvo22)",
    about = "Arham Download Manager — lightweight cross-platform multi-threaded downloader"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Download a file using dynamic multi-threaded segmentation.
    Download {
        /// HTTP or HTTPS URL to download.
        url: String,
        /// Output directory or explicit destination file path.
        #[arg(short, long, default_value = ".")]
        output: PathBuf,
        /// Number of parallel connections (1-32).
        #[arg(short, long, default_value_t = 8)]
        connections: usize,
        /// Optional global speed limit (e.g. 5M, 500K, 1048576).
        #[arg(long)]
        limit: Option<String>,
        /// Optional expected SHA-256 hex digest to verify after download.
        #[arg(long)]
        sha256: Option<String>,
        /// Extra HTTP request header in "Key: Value" format (repeatable).
        #[arg(short = 'H', long = "header")]
        headers: Vec<String>,
        /// Optional HTTP/HTTPS/SOCKS5 proxy URL.
        #[arg(long)]
        proxy: Option<String>,
        /// Custom path to SQLite resume state database.
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Resume a paused or interrupted download by its ID.
    Resume {
        /// Download ID shown when paused or via `adm list`.
        id: String,
        /// Number of parallel connections (1-32).
        #[arg(short, long, default_value_t = 8)]
        connections: usize,
        /// Optional global speed limit (e.g. 5M, 500K).
        #[arg(long)]
        limit: Option<String>,
        /// Extra HTTP request header in "Key: Value" format (repeatable).
        #[arg(short = 'H', long = "header")]
        headers: Vec<String>,
        /// Optional HTTP/HTTPS/SOCKS5 proxy URL.
        #[arg(long)]
        proxy: Option<String>,
        /// Custom path to SQLite resume state database.
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// List persisted downloads and their statuses.
    List {
        /// Custom path to SQLite resume state database.
        #[arg(long)]
        db: Option<PathBuf>,
    },
    /// Probe a URL to inspect filename, size, ETag, and Range support.
    Inspect {
        /// HTTP or HTTPS URL to inspect.
        url: String,
        /// Extra HTTP request header in "Key: Value" format (repeatable).
        #[arg(short = 'H', long = "header")]
        headers: Vec<String>,
        /// Optional HTTP/HTTPS/SOCKS5 proxy URL.
        #[arg(long)]
        proxy: Option<String>,
    },
    /// Run an in-process localhost benchmark comparing 1-thread vs N-thread throughput.
    Bench {
        /// Payload size in MiB.
        #[arg(long, default_value_t = 16)]
        size_mb: usize,
        /// Parallel connections to benchmark against 1 thread.
        #[arg(short, long, default_value_t = 8)]
        connections: usize,
        /// Optional simulated per-connection server cap in MB/s (e.g. 10).
        #[arg(long)]
        per_conn_mbps: Option<f64>,
    },
}

#[tokio::main]
async fn main() {
    if let Err(err) = run().await {
        eprintln!("Error: {err}");
        std::process::exit(1);
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();

    match cli.command {
        Commands::Download {
            url,
            output,
            connections,
            limit,
            sha256,
            headers,
            proxy,
            db,
        } => {
            let speed_limit_bps = parse_rate_opt(limit.as_deref())?;
            let config = DownloadConfig {
                max_connections: connections,
                speed_limit_bps,
                expected_sha256: sha256,
                headers: parse_headers(&headers)?,
                proxy_url: proxy,
                state_db_path: db.clone(),
                ..Default::default()
            };

            let control = ControlHandle::new(speed_limit_bps);
            spawn_ctrl_c_handler(control.clone());

            let (tx, rx) = mpsc::channel::<DownloadSnapshot>(32);
            let last_id = Arc::new(tokio::sync::Mutex::new(None::<String>));
            let renderer = tokio::spawn(render_progress(rx, Arc::clone(&last_id)));

            let result = DownloadEngine::new()
                .download(&url, &output, config, Some(tx), control)
                .await;
            let _ = renderer.await;
            println!();

            match result {
                Ok(outcome) => {
                    println!(
                        "Completed: {} ({}, {:.2} MB/s, {:.2}s, {} segments, {})",
                        outcome.final_path.display(),
                        format_bytes(outcome.total_bytes),
                        outcome.average_bps / (1024.0 * 1024.0),
                        outcome.elapsed.as_secs_f64(),
                        outcome.segments_created,
                        if outcome.used_multithread {
                            "multi-thread"
                        } else {
                            "single-stream"
                        }
                    );
                    if let Some(digest) = outcome.sha256 {
                        println!("SHA-256 verified: {digest}");
                    }
                }
                Err(AdmError::Paused) => {
                    if let Some(id) = resolve_paused_id(last_id, db.as_deref()).await {
                        println!("Paused! Resume with: adm resume {id}");
                    } else {
                        println!("Paused! Run `adm list` to find the download ID.");
                    }
                }
                Err(e) => return Err(e.into()),
            }
        }
        Commands::Resume {
            id,
            connections,
            limit,
            headers,
            proxy,
            db,
        } => {
            let speed_limit_bps = parse_rate_opt(limit.as_deref())?;
            let config = DownloadConfig {
                max_connections: connections,
                speed_limit_bps,
                headers: parse_headers(&headers)?,
                proxy_url: proxy,
                state_db_path: db,
                ..Default::default()
            };

            let control = ControlHandle::new(speed_limit_bps);
            spawn_ctrl_c_handler(control.clone());

            let (tx, rx) = mpsc::channel::<DownloadSnapshot>(32);
            let last_id = Arc::new(tokio::sync::Mutex::new(Some(id.clone())));
            let renderer = tokio::spawn(render_progress(rx, last_id));

            let result = DownloadEngine::new()
                .resume(&id, config, Some(tx), control)
                .await;
            let _ = renderer.await;
            println!();

            match result {
                Ok(outcome) => {
                    println!(
                        "Completed: {} ({}, {:.2} MB/s avg this run, {:.2}s, {} segments)",
                        outcome.final_path.display(),
                        format_bytes(outcome.total_bytes),
                        outcome.average_bps / (1024.0 * 1024.0),
                        outcome.elapsed.as_secs_f64(),
                        outcome.segments_created
                    );
                }
                Err(AdmError::Paused) => {
                    println!("Paused! Resume with: adm resume {id}");
                }
                Err(e) => return Err(e.into()),
            }
        }
        Commands::List { db } => {
            let db_path = db.unwrap_or_else(default_state_db_path);
            if !db_path.exists() {
                println!("No downloads recorded yet ({}).", db_path.display());
                return Ok(());
            }
            let store = StateStore::open(&db_path)?;
            let records = store.list_downloads()?;
            if records.is_empty() {
                println!("No downloads recorded yet.");
                return Ok(());
            }
            println!("{:<22} {:<10} {:<12} FILE", "ID", "STATUS", "SIZE");
            for r in records {
                let size_str = r
                    .total_size
                    .map(format_bytes)
                    .unwrap_or_else(|| "unknown".into());
                println!(
                    "{:<22} {:<10} {:<12} {}",
                    r.id,
                    r.status.as_str(),
                    size_str,
                    r.file_path
                );
            }
        }
        Commands::Inspect {
            url,
            headers,
            proxy,
        } => {
            let cfg = DownloadConfig {
                headers: parse_headers(&headers)?,
                proxy_url: proxy,
                ..Default::default()
            };
            let client = DownloadEngine::build_client(&cfg)?;
            let probe = probe_url(&client, &url, &cfg.headers).await?;
            println!("Final URL:      {}", probe.final_url);
            println!("Filename:       {}", probe.filename);
            println!(
                "Size:           {}",
                probe
                    .total_size
                    .map(|s| format!("{} ({} bytes)", format_bytes(s), s))
                    .unwrap_or_else(|| "unknown".into())
            );
            println!(
                "Accept-Ranges:  {}",
                if probe.accept_ranges { "bytes" } else { "no" }
            );
            if let Some(ct) = probe.content_type {
                println!("Content-Type:   {ct}");
            }
            if let Some(etag) = probe.etag {
                println!("ETag:           {etag}");
            }
            if let Some(lm) = probe.last_modified {
                println!("Last-Modified:  {lm}");
            }
        }
        Commands::Bench {
            size_mb,
            connections,
            per_conn_mbps,
        } => {
            run_benchmark(size_mb.max(1), connections.clamp(1, 32), per_conn_mbps).await?;
        }
    }

    Ok(())
}

fn spawn_ctrl_c_handler(control: ControlHandle) {
    tokio::spawn(async move {
        if tokio::signal::ctrl_c().await.is_ok() {
            control.pause();
        }
    });
}

async fn resolve_paused_id(
    last_id: Arc<tokio::sync::Mutex<Option<String>>>,
    custom_db: Option<&Path>,
) -> Option<String> {
    if let Some(id) = last_id.lock().await.clone() {
        return Some(id);
    }
    let db_path = custom_db
        .map(Path::to_path_buf)
        .unwrap_or_else(default_state_db_path);
    let store = StateStore::open(&db_path).ok()?;
    store
        .list_downloads()
        .ok()?
        .into_iter()
        .next()
        .map(|r| r.id)
}

async fn render_progress(
    mut rx: mpsc::Receiver<DownloadSnapshot>,
    last_id: Arc<tokio::sync::Mutex<Option<String>>>,
) {
    let mut stdout = io::stdout();
    while let Some(snap) = rx.recv().await {
        {
            let mut slot = last_id.lock().await;
            if slot.is_none() {
                *slot = Some(snap.download_id.clone());
            }
        }
        let bar = render_segment_bar(&snap, 28);
        let pct = snap
            .total_bytes
            .filter(|&t| t > 0)
            .map(|t| (snap.downloaded_bytes as f64 / t as f64 * 100.0).clamp(0.0, 100.0))
            .unwrap_or(0.0);
        let total_str = snap
            .total_bytes
            .map(format_bytes)
            .unwrap_or_else(|| "?".into());
        let speed_mb = snap.speed_bps / (1024.0 * 1024.0);
        let eta_str = snap
            .eta_secs
            .map(|s| format!("{s:.0}s"))
            .unwrap_or_else(|| "--".into());

        print!(
            "\r\x1b[2K[{bar}] {pct:5.1}% | {} / {total_str} | {speed_mb:6.2} MB/s | ETA {eta_str} | {} conn",
            format_bytes(snap.downloaded_bytes),
            snap.active_connections
        );
        let _ = stdout.flush();
    }
}

fn render_segment_bar(snap: &DownloadSnapshot, width: usize) -> String {
    let Some(total) = snap.total_bytes.filter(|&t| t > 0) else {
        return ".".repeat(width);
    };
    let mut cells = vec!['.'; width];
    for seg in &snap.segments {
        let start_col = ((seg.start as f64 / total as f64) * width as f64) as usize;
        let end_col =
            (((seg.end.saturating_add(1)) as f64 / total as f64) * width as f64).ceil() as usize;
        let filled_len = seg.downloaded.min(seg.total_len());
        let done_end = (((seg.start.saturating_add(filled_len)) as f64 / total as f64)
            * width as f64)
            .round() as usize;

        for (i, cell) in cells
            .iter_mut()
            .enumerate()
            .take(end_col.min(width))
            .skip(start_col.min(width))
        {
            if i < done_end || seg.state == SegmentState::Completed {
                *cell = '#';
            } else if seg.state == SegmentState::Active {
                *cell = '=';
            }
        }
    }
    cells.into_iter().collect()
}

fn parse_headers(raw: &[String]) -> Result<Vec<(String, String)>, AdmError> {
    let mut out = Vec::with_capacity(raw.len());
    for item in raw {
        let Some((k, v)) = item.split_once(':') else {
            return Err(AdmError::InvalidConfig(format!(
                "invalid header '{item}', expected 'Key: Value'"
            )));
        };
        out.push((k.trim().to_string(), v.trim().to_string()));
    }
    Ok(out)
}

fn parse_rate_opt(raw: Option<&str>) -> Result<u64, AdmError> {
    let Some(s) = raw.map(str::trim).filter(|s| !s.is_empty()) else {
        return Ok(0);
    };
    let lower = s.to_ascii_lowercase();
    let (num_str, mult) =
        if let Some(n) = lower.strip_suffix("mb").or_else(|| lower.strip_suffix('m')) {
            (n, 1024u64 * 1024)
        } else if let Some(n) = lower.strip_suffix("kb").or_else(|| lower.strip_suffix('k')) {
            (n, 1024u64)
        } else if let Some(n) = lower.strip_suffix("gb").or_else(|| lower.strip_suffix('g')) {
            (n, 1024u64 * 1024 * 1024)
        } else {
            (lower.as_str(), 1u64)
        };
    let val: f64 = num_str.trim().parse().map_err(|_| {
        AdmError::InvalidConfig(format!(
            "invalid speed limit '{s}' (examples: 5M, 500K, 1048576)"
        ))
    })?;
    if val < 0.0 {
        return Err(AdmError::InvalidConfig(
            "speed limit cannot be negative".into(),
        ));
    }
    Ok((val * mult as f64) as u64)
}

fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GiB", b / GB)
    } else if b >= MB {
        format!("{:.2} MiB", b / MB)
    } else if b >= KB {
        format!("{:.1} KiB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

async fn run_benchmark(
    size_mb: usize,
    connections: usize,
    per_conn_mbps: Option<f64>,
) -> Result<(), Box<dyn std::error::Error>> {
    let total_len = size_mb * 1024 * 1024;
    let mut payload = vec![0u8; total_len];
    let mut x = 0x51a7_c0de_f00d_beefu64;
    for b in &mut payload {
        x ^= x << 13;
        x ^= x >> 7;
        x ^= x << 17;
        *b = (x & 0xff) as u8;
    }
    let payload = Arc::new(payload);
    let listener = TcpListener::bind("127.0.0.1:0").await?;
    let url = format!("http://{}/bench.bin", listener.local_addr()?);

    let srv_payload = Arc::clone(&payload);
    let server = tokio::spawn(async move {
        loop {
            let Ok((socket, _)) = listener.accept().await else {
                break;
            };
            let data = Arc::clone(&srv_payload);
            tokio::spawn(async move {
                let _ = serve_bench_conn(socket, data, per_conn_mbps).await;
            });
        }
    });

    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = std::env::temp_dir().join(format!("adm_bench_{nanos}"));
    std::fs::create_dir_all(&dir)?;
    let db = dir.join("bench.db");

    println!("Benchmark: {size_mb} MiB payload | 1 thread vs {connections} threads");
    if let Some(cap) = per_conn_mbps {
        println!("Simulated per-connection server cap: {cap:.1} MB/s");
    } else {
        println!("Mode: uncapped localhost loopback");
    }

    let engine = DownloadEngine::new();
    let out1 = dir.join("single.bin");
    let cfg1 = DownloadConfig {
        max_connections: 1,
        state_db_path: Some(db.clone()),
        ..Default::default()
    };
    let r1 = engine
        .download(&url, &out1, cfg1, None, ControlHandle::new(0))
        .await?;
    let sha1 = adm_core::compute_sha256(&out1)?;
    let mb1 = r1.average_bps / (1024.0 * 1024.0);
    println!(
        "  1 thread : {:8.2} MB/s ({:.3}s, {} seg)",
        mb1,
        r1.elapsed.as_secs_f64(),
        r1.segments_created
    );

    let out_n = dir.join("multi.bin");
    let cfg_n = DownloadConfig {
        max_connections: connections,
        min_split_size: 256 * 1024,
        state_db_path: Some(db),
        expected_sha256: Some(sha1.clone()),
        ..Default::default()
    };
    let rn = engine
        .download(&url, &out_n, cfg_n, None, ControlHandle::new(0))
        .await?;
    let mb_n = rn.average_bps / (1024.0 * 1024.0);
    println!(
        "  {connections} threads: {:8.2} MB/s ({:.3}s, {} seg) | speedup: {:.2}x | SHA-256 verified",
        mb_n,
        rn.elapsed.as_secs_f64(),
        rn.segments_created,
        if mb1 > 0.0 { mb_n / mb1 } else { 1.0 }
    );

    server.abort();
    let _ = std::fs::remove_dir_all(&dir);
    Ok(())
}

async fn serve_bench_conn(
    mut stream: TcpStream,
    payload: Arc<Vec<u8>>,
    per_conn_mbps: Option<f64>,
) -> io::Result<()> {
    let total = payload.len();
    loop {
        let mut req_buf = Vec::with_capacity(1024);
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
        }

        let req = String::from_utf8_lossy(&req_buf);
        let mut lines = req.lines();
        let method = lines
            .next()
            .and_then(|l| l.split_whitespace().next())
            .unwrap_or("");

        if method == "HEAD" {
            let resp = format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {total}\r\nAccept-Ranges: bytes\r\nETag: \"bench\"\r\nConnection: keep-alive\r\n\r\n"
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

        let (start, end, partial) = if let Some(ref rh) = range_hdr {
            if let Some(spec) = rh.strip_prefix("bytes=") {
                if let Some((s, e)) = spec.split_once('-') {
                    let s = s.trim().parse::<usize>().unwrap_or(0);
                    let e = e
                        .trim()
                        .parse::<usize>()
                        .unwrap_or(total.saturating_sub(1))
                        .min(total.saturating_sub(1));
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

        let slice = &payload[start..=end];
        let hdr = if partial {
            format!(
                "HTTP/1.1 206 Partial Content\r\nContent-Length: {}\r\nContent-Range: bytes {start}-{end}/{total}\r\nAccept-Ranges: bytes\r\nETag: \"bench\"\r\nConnection: keep-alive\r\n\r\n",
                slice.len()
            )
        } else {
            format!(
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nAccept-Ranges: bytes\r\nETag: \"bench\"\r\nConnection: keep-alive\r\n\r\n",
                slice.len()
            )
        };
        stream.write_all(hdr.as_bytes()).await?;

        let chunk_sz = 128 * 1024;
        let per_chunk_delay = per_conn_mbps
            .filter(|&m| m > 0.0)
            .map(|mbps| Duration::from_secs_f64((chunk_sz as f64) / (mbps * 1024.0 * 1024.0)));

        for chunk in slice.chunks(chunk_sz) {
            if let Some(delay) = per_chunk_delay {
                tokio::time::sleep(delay).await;
            }
            if stream.write_all(chunk).await.is_err() {
                return Ok(());
            }
        }
    }
}
