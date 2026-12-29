use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use reqwest::header::ACCEPT_ENCODING;
use reqwest::{Client, Proxy};
use tokio::sync::{mpsc, watch};
use tokio::task::JoinSet;

use crate::config::DownloadConfig;
use crate::error::{AdmError, Result};
use crate::hls::{download_hls, is_hls_url_or_type};
use crate::probe::{build_header_map, probe_url, ProbeResult};
use crate::scheduler::SegmentCoordinator;
use crate::state::{
    default_state_db_path, now_unix_secs, DownloadRecord, DownloadStatus, StateStore,
};
use crate::storage::{finalize, temp_part_path, PositionalWriter};
use crate::telemetry::{
    DownloadSnapshot, ProgressTracker, SegmentSnapshot, SegmentState, SpeedMeter,
};
use crate::throttle::BandwidthLimiter;
use crate::verifier::verify_sha256;
use crate::worker::{
    check_control, run_range_worker, wait_for_signal_change, ControlSignal, WorkerContext,
};

/// Cooperative handle allowing a CLI or GUI to pause, cancel, or throttle a live download.
#[derive(Debug, Clone)]
pub struct ControlHandle {
    tx: watch::Sender<ControlSignal>,
    limiter: BandwidthLimiter,
}

impl ControlHandle {
    pub fn new(initial_limit_bps: u64) -> Self {
        let (tx, _rx) = watch::channel(ControlSignal::Running);
        Self {
            tx,
            limiter: BandwidthLimiter::new(initial_limit_bps),
        }
    }

    pub fn pause(&self) {
        let _ = self.tx.send(ControlSignal::Pause);
    }

    pub fn cancel(&self) {
        let _ = self.tx.send(ControlSignal::Cancel);
    }

    pub fn set_speed_limit(&self, bps: u64) {
        self.limiter.set_limit(bps);
    }

    pub fn subscribe(&self) -> watch::Receiver<ControlSignal> {
        self.tx.subscribe()
    }

    pub fn limiter(&self) -> BandwidthLimiter {
        self.limiter.clone()
    }
}

/// Summary returned after a download finishes successfully.
#[derive(Debug, Clone)]
pub struct DownloadOutcome {
    pub download_id: String,
    pub final_path: PathBuf,
    pub total_bytes: u64,
    pub elapsed: Duration,
    pub average_bps: f64,
    pub segments_created: usize,
    pub sha256: Option<String>,
    pub used_multithread: bool,
}

/// High-level cross-platform multi-threaded download engine.
#[derive(Debug, Clone, Default)]
pub struct DownloadEngine;

impl DownloadEngine {
    pub fn new() -> Self {
        Self
    }

    /// Builds a tuned `reqwest::Client` matching `config`.
    pub fn build_client(config: &DownloadConfig) -> Result<Client> {
        let mut builder = Client::builder()
            .user_agent(&config.user_agent)
            .connect_timeout(Duration::from_secs(config.connect_timeout_secs))
            .read_timeout(Duration::from_secs(config.read_timeout_secs))
            .pool_max_idle_per_host(config.max_connections.max(4))
            .pool_idle_timeout(Duration::from_secs(90))
            .tcp_nodelay(true);

        if !config.allow_http2 {
            // Parallel HTTP/1.1 TCP sockets avoid head-of-line & single-stream congestion caps.
            builder = builder.http1_only();
        }

        if let Some(ref proxy_url) = config.proxy_url {
            let proxy = Proxy::all(proxy_url)
                .map_err(|e| AdmError::InvalidConfig(format!("invalid proxy URL: {e}")))?;
            builder = builder.proxy(proxy);
        }

        Ok(builder.build()?)
    }

    /// Starts a fresh download from `url`, writing to `output_path` (either a directory
    /// or an explicit destination file path).
    pub async fn download(
        &self,
        url: &str,
        output_path: &Path,
        config: DownloadConfig,
        progress_tx: Option<mpsc::Sender<DownloadSnapshot>>,
        control: ControlHandle,
    ) -> Result<DownloadOutcome> {
        let download_id = generate_download_id(url);
        self.download_with_id(download_id, url, output_path, config, progress_tx, control)
            .await
    }

    /// Starts a fresh download using a caller-supplied `download_id` (used by `DownloadManager`
    /// so queue items can be tracked immediately before spawning).
    pub async fn download_with_id(
        &self,
        download_id: String,
        url: &str,
        output_path: &Path,
        mut config: DownloadConfig,
        progress_tx: Option<mpsc::Sender<DownloadSnapshot>>,
        control: ControlHandle,
    ) -> Result<DownloadOutcome> {
        config.validate()?;
        let client = Self::build_client(&config)?;
        let probe = probe_url(&client, url, &config.headers).await?;

        let is_hls = is_hls_url_or_type(url, probe.content_type.as_deref())
            || is_hls_url_or_type(&probe.final_url, probe.content_type.as_deref());

        let final_path = if output_path.is_dir() {
            let mut fname = probe.filename.clone();
            if is_hls && fname.to_ascii_lowercase().ends_with(".m3u8") {
                let stem = &fname[..fname.len() - 5];
                fname = format!("{stem}.ts");
            }
            output_path.join(fname)
        } else {
            output_path.to_path_buf()
        };
        let part_path = temp_part_path(&final_path);

        let db_path = config
            .state_db_path
            .clone()
            .unwrap_or_else(default_state_db_path);
        let store = StateStore::open(&db_path)?;

        let now = now_unix_secs();
        let record = DownloadRecord {
            id: download_id.clone(),
            url: url.to_string(),
            final_url: probe.final_url.clone(),
            file_path: final_path.to_string_lossy().into_owned(),
            temp_path: part_path.to_string_lossy().into_owned(),
            total_size: if is_hls { None } else { probe.total_size },
            etag: probe.etag.clone(),
            last_modified: probe.last_modified.clone(),
            accept_ranges: probe.accept_ranges,
            status: DownloadStatus::Active,
            created_at: now,
            updated_at: now,
        };
        store.upsert_download(&record)?;

        if is_hls {
            return download_hls(
                &client,
                download_id,
                &probe.final_url,
                &final_path,
                &config,
                &store,
                progress_tx,
                control,
            )
            .await;
        }

        let can_multithread = probe.accept_ranges
            && config.max_connections > 1
            && probe
                .total_size
                .map(|s| s >= config.min_split_size.saturating_mul(2))
                .unwrap_or(false);

        if can_multithread {
            let total = probe.total_size.expect("checked Some above");
            let coordinator =
                SegmentCoordinator::new_fresh(total, config.max_connections, config.min_split_size);
            let writer = PositionalWriter::create_or_open(&part_path, Some(total), false)?;
            store.save_segments(&download_id, &coordinator.to_records())?;

            self.run_segmented(
                client,
                record,
                config,
                coordinator,
                writer,
                store,
                progress_tx,
                control,
            )
            .await
        } else {
            let writer = PositionalWriter::create_or_open(&part_path, probe.total_size, false)?;
            self.run_single_stream(client, record, config, writer, store, progress_tx, control)
                .await
        }
    }

    /// Validates that `new_url` can safely resume an existing download and updates its stored
    /// link/validators without discarding saved segments or the partial `.admpart` file.
    pub async fn validate_refreshed_link(
        &self,
        download_id: &str,
        new_url: &str,
        config: &DownloadConfig,
    ) -> Result<ProbeResult> {
        let new_url = new_url.trim();
        if !new_url.starts_with("http://") && !new_url.starts_with("https://") {
            return Err(AdmError::InvalidUrl(format!(
                "URL must start with http:// or https://: {new_url}"
            )));
        }
        let mut cfg = config.clone();
        cfg.validate()?;
        let db_path = cfg
            .state_db_path
            .clone()
            .unwrap_or_else(default_state_db_path);
        let store = StateStore::open(&db_path)?;

        let (record, segments) = store
            .get_download(download_id)?
            .ok_or_else(|| AdmError::StateNotFound(download_id.to_string()))?;

        let client = Self::build_client(&cfg)?;
        let probe = probe_url(&client, new_url, &cfg.headers).await?;

        let has_partial = !segments.is_empty() && Path::new(&record.temp_path).exists();
        if has_partial {
            if !probe.accept_ranges {
                return Err(AdmError::InvalidConfig(
                    "refreshed link does not support byte-range resume; restart from beginning instead".into(),
                ));
            }
            if let (Some(old), Some(new)) = (record.total_size, probe.total_size) {
                if old != new {
                    return Err(AdmError::RemoteFileChanged);
                }
            }
        }

        store.update_download_link(
            download_id,
            new_url,
            &probe.final_url,
            probe.etag.as_deref(),
            probe.last_modified.as_deref(),
            probe.accept_ranges,
        )?;
        Ok(probe)
    }

    /// Resumes a previously paused or interrupted download by its persisted `download_id`.
    pub async fn resume(
        &self,
        download_id: &str,
        mut config: DownloadConfig,
        progress_tx: Option<mpsc::Sender<DownloadSnapshot>>,
        control: ControlHandle,
    ) -> Result<DownloadOutcome> {
        config.validate()?;
        let db_path = config
            .state_db_path
            .clone()
            .unwrap_or_else(default_state_db_path);
        let store = StateStore::open(&db_path)?;

        let (mut record, segments) = store
            .get_download(download_id)?
            .ok_or_else(|| AdmError::StateNotFound(download_id.to_string()))?;

        let part_path = PathBuf::from(&record.temp_path);
        if !part_path.exists() {
            return Err(AdmError::Io(std::io::Error::new(
                std::io::ErrorKind::NotFound,
                format!("partial file missing: {}", part_path.display()),
            )));
        }

        let client = Self::build_client(&config)?;
        record.status = DownloadStatus::Active;
        record.updated_at = now_unix_secs();
        store.upsert_download(&record)?;

        if record.accept_ranges && !segments.is_empty() {
            let coordinator = SegmentCoordinator::from_saved(segments, config.min_split_size);
            let writer = PositionalWriter::create_or_open(&part_path, record.total_size, true)?;

            self.run_segmented(
                client,
                record,
                config,
                coordinator,
                writer,
                store,
                progress_tx,
                control,
            )
            .await
        } else {
            // Non-rangeable download restarts cleanly from byte 0.
            let writer = PositionalWriter::create_or_open(&part_path, record.total_size, false)?;
            self.run_single_stream(client, record, config, writer, store, progress_tx, control)
                .await
        }
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_segmented(
        &self,
        client: Client,
        record: DownloadRecord,
        config: DownloadConfig,
        coordinator: SegmentCoordinator,
        writer: PositionalWriter,
        store: StateStore,
        progress_tx: Option<mpsc::Sender<DownloadSnapshot>>,
        control: ControlHandle,
    ) -> Result<DownloadOutcome> {
        let start_time = Instant::now();
        let initial_bytes = coordinator.total_downloaded();
        let progress = ProgressTracker::new(initial_bytes);
        let extra_headers = build_header_map(&config.headers)?;
        let if_range = record.etag.clone().or_else(|| record.last_modified.clone());

        let worker_ctx = WorkerContext {
            client,
            url: record.final_url.clone(),
            headers: extra_headers,
            if_range,
            coordinator: coordinator.clone(),
            writer: writer.clone(),
            limiter: control.limiter(),
            progress: progress.clone(),
            write_buffer_size: config.write_buffer_size,
            max_retries: config.max_retries,
            control_rx: control.subscribe(),
        };

        // Periodic telemetry emitter & crash-safe SQLite checkpoint flusher.
        let (done_tx, mut done_rx) = watch::channel(false);
        let monitor_coord = coordinator.clone();
        let monitor_progress = progress.clone();
        let monitor_store = store.clone();
        let monitor_id = record.id.clone();
        let total_size = record.total_size;
        let monitor_handle = tokio::spawn(async move {
            let mut meter = SpeedMeter::new(initial_bytes);
            let mut tick = tokio::time::interval(Duration::from_millis(250));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            let mut flush_counter = 0u32;

            loop {
                tokio::select! {
                    biased;
                    _ = done_rx.changed() => {
                        if *done_rx.borrow() {
                            break;
                        }
                    }
                    _ = tick.tick() => {
                        let dl = monitor_progress.downloaded_bytes();
                        let speed = meter.update(dl);
                        let eta = meter.estimate_eta(dl, total_size);
                        flush_counter = flush_counter.wrapping_add(1);

                        if flush_counter % 2 == 0 {
                            let _ = monitor_store.save_segments(&monitor_id, &monitor_coord.to_records());
                        }

                        if let Some(ref tx) = progress_tx {
                            let snap = DownloadSnapshot {
                                download_id: monitor_id.clone(),
                                downloaded_bytes: dl,
                                total_bytes: total_size,
                                speed_bps: speed,
                                eta_secs: eta,
                                active_connections: monitor_progress.active_connections(),
                                segments: monitor_coord.snapshots(),
                            };
                            let _ = tx.try_send(snap);
                        }
                    }
                }
            }
        });

        let mut join_set = JoinSet::new();
        let worker_count = config.max_connections.max(1);
        for _ in 0..worker_count {
            let ctx = worker_ctx.clone();
            join_set.spawn(async move { run_range_worker(ctx).await });
        }

        let mut first_err: Option<AdmError> = None;
        while let Some(res) = join_set.join_next().await {
            match res {
                Ok(Ok(())) => {}
                Ok(Err(e)) => {
                    if first_err.is_none() {
                        first_err = Some(e);
                    }
                }
                Err(join_err) => {
                    if first_err.is_none() {
                        first_err = Some(AdmError::TaskJoin(join_err.to_string()));
                    }
                }
            }
        }

        let _ = done_tx.send(true);
        let _ = monitor_handle.await;

        let part_path = PathBuf::from(&record.temp_path);
        let final_path = PathBuf::from(&record.file_path);

        if let Some(err) = first_err {
            let _ = writer.sync_data();
            let _ = store.save_segments(&record.id, &coordinator.to_records());
            match err {
                AdmError::Paused => {
                    let _ = store.update_status(&record.id, DownloadStatus::Paused);
                }
                AdmError::Cancelled => {
                    let _ = store.update_status(&record.id, DownloadStatus::Cancelled);
                    let _ = std::fs::remove_file(&part_path);
                }
                _ => {
                    let _ = store.update_status(&record.id, DownloadStatus::Failed);
                }
            }
            return Err(err);
        }

        writer.sync_data()?;
        drop(writer);
        finalize(&part_path, &final_path)?;

        let sha256 = if let Some(ref expected) = config.expected_sha256 {
            Some(verify_sha256(&final_path, expected)?)
        } else {
            None
        };

        store.save_segments(&record.id, &coordinator.to_records())?;
        store.update_status(&record.id, DownloadStatus::Completed)?;

        let elapsed = start_time.elapsed();
        let total_bytes = coordinator.total_downloaded();
        let downloaded_this_run = total_bytes.saturating_sub(initial_bytes);
        let avg_bps = if elapsed.as_secs_f64() > 0.0 {
            downloaded_this_run as f64 / elapsed.as_secs_f64()
        } else {
            downloaded_this_run as f64
        };

        Ok(DownloadOutcome {
            download_id: record.id,
            final_path,
            total_bytes,
            elapsed,
            average_bps: avg_bps,
            segments_created: coordinator.segment_count(),
            sha256,
            used_multithread: true,
        })
    }

    #[allow(clippy::too_many_arguments)]
    async fn run_single_stream(
        &self,
        client: Client,
        record: DownloadRecord,
        config: DownloadConfig,
        writer: PositionalWriter,
        store: StateStore,
        progress_tx: Option<mpsc::Sender<DownloadSnapshot>>,
        control: ControlHandle,
    ) -> Result<DownloadOutcome> {
        let start_time = Instant::now();
        let extra_headers = build_header_map(&config.headers)?;
        let limiter = control.limiter();
        let mut control_rx = control.subscribe();
        let mut meter = SpeedMeter::new(0);
        let mut last_emit = Instant::now();

        let resp = client
            .get(&record.final_url)
            .header(ACCEPT_ENCODING, "identity")
            .headers(extra_headers)
            .send()
            .await?;

        let status = resp.status();
        if !status.is_success() {
            let _ = store.update_status(&record.id, DownloadStatus::Failed);
            return Err(AdmError::HttpStatus {
                status: status.as_u16(),
                url: record.final_url,
            });
        }

        let mut resp = resp;
        let mut buffer = Vec::with_capacity(config.write_buffer_size);
        let mut offset = 0u64;
        let total_size = record.total_size;
        let part_path = PathBuf::from(&record.temp_path);
        let final_path = PathBuf::from(&record.file_path);

        loop {
            if let Some(err) = check_control(&control_rx) {
                if !buffer.is_empty() {
                    let _ = writer.write_all_at(offset, &buffer);
                    buffer.clear();
                }
                let _ = writer.sync_data();
                match err {
                    AdmError::Paused => {
                        let _ = store.update_status(&record.id, DownloadStatus::Paused);
                    }
                    AdmError::Cancelled => {
                        let _ = store.update_status(&record.id, DownloadStatus::Cancelled);
                        let _ = std::fs::remove_file(&part_path);
                    }
                    _ => {}
                }
                return Err(err);
            }

            let next = tokio::select! {
                biased;
                _ = wait_for_signal_change(&mut control_rx) => continue,
                chunk = resp.chunk() => chunk,
            };

            match next? {
                Some(bytes) => {
                    if bytes.is_empty() {
                        continue;
                    }
                    limiter.acquire(bytes.len()).await;
                    buffer.extend_from_slice(&bytes);
                    if buffer.len() >= config.write_buffer_size {
                        writer.write_all_at(offset, &buffer)?;
                        offset += buffer.len() as u64;
                        buffer.clear();
                    }
                    if let Some(ref tx) = progress_tx {
                        if last_emit.elapsed() >= Duration::from_millis(250) {
                            last_emit = Instant::now();
                            let dl = offset + buffer.len() as u64;
                            let speed = meter.update(dl);
                            let eta = meter.estimate_eta(dl, total_size);
                            let _ = tx.try_send(DownloadSnapshot {
                                download_id: record.id.clone(),
                                downloaded_bytes: dl,
                                total_bytes: total_size,
                                speed_bps: speed,
                                eta_secs: eta,
                                active_connections: 1,
                                segments: vec![SegmentSnapshot {
                                    id: 0,
                                    start: 0,
                                    downloaded: dl,
                                    end: total_size.unwrap_or(dl).saturating_sub(1),
                                    state: SegmentState::Active,
                                }],
                            });
                        }
                    }
                }
                None => {
                    if !buffer.is_empty() {
                        writer.write_all_at(offset, &buffer)?;
                        offset += buffer.len() as u64;
                        buffer.clear();
                    }
                    break;
                }
            }
        }

        writer.sync_data()?;
        drop(writer);
        finalize(&part_path, &final_path)?;

        let sha256 = if let Some(ref expected) = config.expected_sha256 {
            Some(verify_sha256(&final_path, expected)?)
        } else {
            None
        };

        store.update_status(&record.id, DownloadStatus::Completed)?;

        let elapsed = start_time.elapsed();
        let avg_bps = if elapsed.as_secs_f64() > 0.0 {
            offset as f64 / elapsed.as_secs_f64()
        } else {
            offset as f64
        };

        Ok(DownloadOutcome {
            download_id: record.id,
            final_path,
            total_bytes: offset,
            elapsed,
            average_bps: avg_bps,
            segments_created: 1,
            sha256,
            used_multithread: false,
        })
    }
}

/// Generates a compact, readable unique download ID from `url` and wall-clock time.
pub fn generate_download_id(url: &str) -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    // Compact FNV-1a mix of URL + timestamp for readable unique IDs without extra uuid crate.
    let mut hash: u64 = 0xcbf29ce484222325;
    for b in url.bytes() {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash ^= nanos as u64;
    format!("adm-{hash:016x}")
}
