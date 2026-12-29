use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use tokio::runtime::Handle;
use tokio::sync::mpsc;

use crate::category::FileCategory;
use crate::config::DownloadConfig;
use crate::engine::{generate_download_id, ControlHandle, DownloadEngine};
use crate::error::{AdmError, Result};
use crate::probe::{clean_filename, extract_filename};
use crate::state::{now_unix_secs, DownloadRecord, DownloadStatus, StateStore};
use crate::telemetry::{DownloadSnapshot, SegmentSnapshot};

const MAX_SPEED_HISTORY: usize = 60;

/// Result of checking whether an incoming download duplicates an existing entry or local file.
#[derive(Debug, Clone)]
pub enum DuplicateMatch {
    AlreadyCompleted {
        existing_id: Option<String>,
        filename: String,
        file_path: PathBuf,
        file_size: u64,
    },
    AlreadyActive {
        existing_id: String,
        filename: String,
    },
    Resumable {
        existing_id: String,
        filename: String,
        file_path: PathBuf,
        status: DownloadStatus,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        existing_url: String,
    },
}

/// Emitted when resuming a queued/paused/failed download cannot continue from saved state.
#[derive(Debug, Clone)]
pub struct ResumeFailureEvent {
    pub download_id: String,
    pub filename: String,
    pub file_path: PathBuf,
    pub current_url: String,
    pub candidate_url: Option<String>,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub reason: String,
}

/// Queued confirmation prompt when a duplicate targets a file already completed on disk.
#[derive(Debug, Clone)]
pub struct CompletedDuplicatePrompt {
    pub existing_id: Option<String>,
    pub filename: String,
    pub file_path: PathBuf,
    pub file_size: u64,
    pub new_url: String,
    pub output_dir: PathBuf,
    pub new_config: DownloadConfig,
}

/// Cloneable UI-friendly snapshot of a managed download item.
#[derive(Debug, Clone)]
pub struct ManagedDownload {
    pub id: String,
    pub url: String,
    pub filename: String,
    pub file_path: PathBuf,
    pub category: FileCategory,
    pub status: DownloadStatus,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: f64,
    pub eta_secs: Option<f64>,
    pub active_connections: usize,
    pub segments: Vec<SegmentSnapshot>,
    pub speed_history: Vec<f64>,
    pub error_message: Option<String>,
    pub created_at: i64,
}

impl ManagedDownload {
    pub fn progress_ratio(&self) -> f64 {
        if self.status == DownloadStatus::Completed {
            return 1.0;
        }
        let Some(total) = self.total_bytes.filter(|&t| t > 0) else {
            return 0.0;
        };
        (self.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0)
    }
}

struct PendingLaunch {
    id: String,
    url: String,
    output_path: PathBuf,
    config: DownloadConfig,
    is_resume: bool,
    was_resume_attempt: bool,
    candidate_refresh: Option<(String, DownloadConfig)>,
    control: ControlHandle,
}

struct ManagerInner {
    items: HashMap<String, ManagedDownload>,
    order: Vec<String>,
    configs: HashMap<String, DownloadConfig>,
    output_paths: HashMap<String, PathBuf>,
    active_handles: HashMap<String, ControlHandle>,
    pending_restarts: HashSet<String>,
    resume_attempt_ids: HashSet<String>,
    candidate_refresh: HashMap<String, (String, DownloadConfig)>,
    resume_failures: Vec<ResumeFailureEvent>,
    completed_duplicate_prompts: Vec<CompletedDuplicatePrompt>,
    per_item_limits: HashMap<String, u64>,
    max_concurrent: usize,
    global_speed_limit_bps: u64,
    default_config: DownloadConfig,
    store: StateStore,
    db_path: PathBuf,
}

/// Thread-safe multi-download queue and category manager shared by GUI/CLI/host.
#[derive(Clone)]
pub struct DownloadManager {
    inner: Arc<Mutex<ManagerInner>>,
    rt: Handle,
}

impl DownloadManager {
    /// Initializes a manager backed by `db_path` using the given Tokio runtime `handle`.
    ///
    /// Any previously persisted `Active` records (e.g., from an unclean shutdown) are
    /// downgraded to `Paused` so users can safely resume them.
    pub fn new(
        db_path: PathBuf,
        max_concurrent: usize,
        default_config: DownloadConfig,
        handle: Handle,
    ) -> Result<Self> {
        let store = StateStore::open(&db_path)?;
        let records = store.list_downloads()?;

        let mut items = HashMap::new();
        let mut order = Vec::new();
        let mut output_paths = HashMap::new();
        let mut configs = HashMap::new();

        for rec in records {
            let status = if rec.status == DownloadStatus::Active {
                let _ = store.update_status(&rec.id, DownloadStatus::Paused);
                DownloadStatus::Paused
            } else {
                rec.status
            };

            let loaded_segs = store
                .get_download(&rec.id)
                .ok()
                .flatten()
                .map(|(_, segs)| segs)
                .unwrap_or_default();

            let downloaded: u64 = if status == DownloadStatus::Completed {
                rec.total_size
                    .unwrap_or_else(|| loaded_segs.iter().map(|s| s.downloaded_bytes).sum())
            } else {
                loaded_segs.iter().map(|s| s.downloaded_bytes).sum()
            };

            let seg_snaps: Vec<SegmentSnapshot> = loaded_segs
                .into_iter()
                .map(|s| SegmentSnapshot {
                    id: s.segment_id,
                    start: s.start_byte,
                    downloaded: s.downloaded_bytes,
                    end: s.end_byte,
                    state: s.status,
                })
                .collect();

            let file_path = PathBuf::from(&rec.file_path);
            let filename = file_path
                .file_name()
                .and_then(|n| n.to_str())
                .map(|s| s.to_string())
                .unwrap_or_else(|| extract_filename(None, &rec.url));
            let category = FileCategory::from_filename(&filename);

            output_paths.insert(rec.id.clone(), file_path.clone());
            let mut item_cfg = default_config.clone();
            item_cfg.state_db_path = Some(db_path.clone());
            configs.insert(rec.id.clone(), item_cfg);

            order.push(rec.id.clone());
            items.insert(
                rec.id.clone(),
                ManagedDownload {
                    id: rec.id,
                    url: rec.url,
                    filename,
                    file_path,
                    category,
                    status,
                    downloaded_bytes: downloaded,
                    total_bytes: rec.total_size,
                    speed_bps: 0.0,
                    eta_secs: None,
                    active_connections: 0,
                    segments: seg_snaps,
                    speed_history: Vec::new(),
                    error_message: None,
                    created_at: rec.created_at,
                },
            );
        }

        let mut cfg = default_config;
        cfg.state_db_path = Some(db_path.clone());
        let global_limit = cfg.speed_limit_bps;

        Ok(Self {
            inner: Arc::new(Mutex::new(ManagerInner {
                items,
                order,
                configs,
                output_paths,
                active_handles: HashMap::new(),
                pending_restarts: HashSet::new(),
                resume_attempt_ids: HashSet::new(),
                candidate_refresh: HashMap::new(),
                resume_failures: Vec::new(),
                completed_duplicate_prompts: Vec::new(),
                per_item_limits: HashMap::new(),
                max_concurrent: max_concurrent.clamp(1, 8),
                global_speed_limit_bps: global_limit,
                default_config: cfg,
                store,
                db_path,
            })),
            rt: handle,
        })
    }

    /// Enqueues a single URL into the manager and dispatches immediately if capacity allows.
    pub fn enqueue(
        &self,
        url: String,
        output_dir: PathBuf,
        config_override: Option<DownloadConfig>,
    ) -> Result<String> {
        self.enqueue_with_mode(url, output_dir, None, config_override, true)
    }

    /// Saves a single URL in the download list as `Paused` without starting it immediately.
    pub fn enqueue_paused(
        &self,
        url: String,
        output_dir: PathBuf,
        config_override: Option<DownloadConfig>,
    ) -> Result<String> {
        self.enqueue_with_mode(url, output_dir, None, config_override, false)
    }

    /// Enqueues a single URL with an optional filename hint (cleaned before saving).
    pub fn enqueue_with_filename(
        &self,
        url: String,
        output_dir: PathBuf,
        filename_hint: Option<String>,
        config_override: Option<DownloadConfig>,
    ) -> Result<String> {
        self.enqueue_with_mode(url, output_dir, filename_hint, config_override, true)
    }

    /// Saves a single URL as `Paused` with an optional filename hint (cleaned before saving).
    pub fn enqueue_paused_with_filename(
        &self,
        url: String,
        output_dir: PathBuf,
        filename_hint: Option<String>,
        config_override: Option<DownloadConfig>,
    ) -> Result<String> {
        self.enqueue_with_mode(url, output_dir, filename_hint, config_override, false)
    }

    fn enqueue_with_mode(
        &self,
        url: String,
        output_dir: PathBuf,
        filename_hint: Option<String>,
        config_override: Option<DownloadConfig>,
        start_immediately: bool,
    ) -> Result<String> {
        let url = url.trim().to_string();
        if !url.starts_with("http://") && !url.starts_with("https://") {
            return Err(AdmError::InvalidUrl(format!(
                "URL must start with http:// or https://: {url}"
            )));
        }

        let id = generate_download_id(&url);
        let filename = filename_hint
            .as_deref()
            .map(clean_filename)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| extract_filename(None, &url));
        let category = FileCategory::from_filename(&filename);
        let now = now_unix_secs();
        let initial_status = if start_immediately {
            DownloadStatus::Pending
        } else {
            DownloadStatus::Paused
        };

        {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            let mut cfg = config_override.unwrap_or_else(|| inner.default_config.clone());
            cfg.state_db_path = Some(inner.db_path.clone());
            cfg.validate()?;

            if cfg.speed_limit_bps > 0 {
                inner
                    .per_item_limits
                    .insert(id.clone(), cfg.speed_limit_bps);
            }

            let temp_path = output_dir.join(format!("{filename}.admpart"));
            let file_path = output_dir.join(&filename);
            let record = DownloadRecord {
                id: id.clone(),
                url: url.clone(),
                final_url: url.clone(),
                file_path: file_path.to_string_lossy().into_owned(),
                temp_path: temp_path.to_string_lossy().into_owned(),
                total_size: None,
                etag: None,
                last_modified: None,
                accept_ranges: false,
                status: initial_status,
                created_at: now,
                updated_at: now,
            };
            inner.store.upsert_download(&record)?;

            inner.order.insert(0, id.clone());
            inner.output_paths.insert(id.clone(), output_dir);
            inner.configs.insert(id.clone(), cfg);
            inner.items.insert(
                id.clone(),
                ManagedDownload {
                    id: id.clone(),
                    url,
                    filename,
                    file_path,
                    category,
                    status: initial_status,
                    downloaded_bytes: 0,
                    total_bytes: None,
                    speed_bps: 0.0,
                    eta_secs: None,
                    active_connections: 0,
                    segments: Vec::new(),
                    speed_history: Vec::new(),
                    error_message: None,
                    created_at: now,
                },
            );
        }

        if start_immediately {
            self.dispatch_pending();
        }
        Ok(id)
    }

    /// Enqueues a batch of URLs into the queue.
    pub fn enqueue_batch(
        &self,
        urls: Vec<String>,
        output_dir: PathBuf,
        config_override: Option<DownloadConfig>,
    ) -> Vec<Result<String>> {
        urls.into_iter()
            .map(|u| self.enqueue(u, output_dir.clone(), config_override.clone()))
            .collect()
    }

    /// Requests a graceful pause for an active download, or keeps a pending download paused.
    pub fn pause(&self, id: &str) {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        if let Some(handle) = inner.active_handles.get(id) {
            handle.pause();
        } else if let Some(item) = inner.items.get_mut(id) {
            if item.status == DownloadStatus::Pending {
                item.status = DownloadStatus::Paused;
                item.speed_bps = 0.0;
                item.active_connections = 0;
                let _ = inner.store.update_status(id, DownloadStatus::Paused);
            }
        }
    }

    /// Cancels a download and cleans up its partial file.
    pub fn cancel(&self, id: &str) {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        if let Some(handle) = inner.active_handles.get(id) {
            handle.cancel();
        } else if let Some(item) = inner.items.get_mut(id) {
            if matches!(
                item.status,
                DownloadStatus::Pending | DownloadStatus::Paused | DownloadStatus::Failed
            ) {
                item.status = DownloadStatus::Cancelled;
                item.speed_bps = 0.0;
                item.active_connections = 0;
                let _ = inner.store.update_status(id, DownloadStatus::Cancelled);
            }
        }
    }

    /// Checks if `url` / `filename_hint` in `output_dir` matches an existing download or file.
    pub fn find_duplicate(
        &self,
        url: &str,
        output_dir: &Path,
        filename_hint: Option<&str>,
    ) -> Option<DuplicateMatch> {
        let trimmed_url = url.trim();
        let clean_name = filename_hint
            .map(clean_filename)
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| extract_filename(None, trimmed_url));
        let target_path = output_dir.join(&clean_name);

        let inner = self.inner.lock().expect("download manager mutex poisoned");
        for id in &inner.order {
            let Some(item) = inner.items.get(id) else {
                continue;
            };
            let same_path = same_destination_path(&item.file_path, &target_path);
            let same_dir_and_url = item
                .file_path
                .parent()
                .is_some_and(|p| same_destination_path(p, output_dir))
                && item.url.trim() == trimmed_url;
            if !same_path && !same_dir_and_url {
                continue;
            }

            match item.status {
                DownloadStatus::Active => {
                    return Some(DuplicateMatch::AlreadyActive {
                        existing_id: item.id.clone(),
                        filename: item.filename.clone(),
                    });
                }
                DownloadStatus::Completed => {
                    let disk_path = if item.file_path.is_file() {
                        Some(&item.file_path)
                    } else if target_path.is_file() {
                        Some(&target_path)
                    } else {
                        None
                    };
                    if let Some(p) = disk_path {
                        let file_size = std::fs::metadata(p)
                            .map(|m| m.len())
                            .unwrap_or_else(|_| item.total_bytes.unwrap_or(item.downloaded_bytes));
                        return Some(DuplicateMatch::AlreadyCompleted {
                            existing_id: Some(item.id.clone()),
                            filename: item.filename.clone(),
                            file_path: p.to_path_buf(),
                            file_size,
                        });
                    }
                    // Completed item's file was removed from disk; allow fresh download.
                    continue;
                }
                DownloadStatus::Pending
                | DownloadStatus::Paused
                | DownloadStatus::Failed
                | DownloadStatus::Cancelled => {
                    return Some(DuplicateMatch::Resumable {
                        existing_id: item.id.clone(),
                        filename: item.filename.clone(),
                        file_path: item.file_path.clone(),
                        status: item.status,
                        downloaded_bytes: item.downloaded_bytes,
                        total_bytes: item.total_bytes,
                        existing_url: item.url.clone(),
                    });
                }
            }
        }

        if target_path.is_file() {
            let file_size = std::fs::metadata(&target_path)
                .map(|m| m.len())
                .unwrap_or(0);
            return Some(DuplicateMatch::AlreadyCompleted {
                existing_id: None,
                filename: clean_name,
                file_path: target_path,
                file_size,
            });
        }

        None
    }

    /// Attempts to resume an existing queued/paused/failed download.
    ///
    /// When `candidate` supplies a newer URL/config, downloads with no partial data switch to it
    /// immediately; downloads with saved segments try resuming from the existing link first and
    /// fall back to validating/refreshing with `candidate` automatically if needed.
    pub fn try_resume_existing(
        &self,
        id: &str,
        candidate: Option<(String, DownloadConfig)>,
    ) -> Result<()> {
        {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            if !inner.items.contains_key(id) {
                return Err(AdmError::StateNotFound(id.to_string()));
            }
            let current_status = inner.items.get(id).map(|i| i.status).unwrap();
            if current_status == DownloadStatus::Active {
                return Ok(());
            }

            let has_partial = inner
                .store
                .get_download(id)
                .ok()
                .flatten()
                .map(|(rec, segs)| !segs.is_empty() && Path::new(&rec.temp_path).exists())
                .unwrap_or(false);

            if let Some((new_url, mut new_cfg)) = candidate {
                let new_url = new_url.trim().to_string();
                let current_url = inner
                    .items
                    .get(id)
                    .map(|i| i.url.clone())
                    .unwrap_or_default();
                new_cfg.state_db_path = Some(inner.db_path.clone());
                if !new_url.is_empty() && new_url != current_url {
                    if !has_partial {
                        let _ = inner
                            .store
                            .update_download_link(id, &new_url, &new_url, None, None, false);
                        if let Some(item) = inner.items.get_mut(id) {
                            item.url = new_url;
                        }
                        inner.configs.insert(id.to_string(), new_cfg);
                        inner.candidate_refresh.remove(id);
                    } else {
                        inner
                            .candidate_refresh
                            .insert(id.to_string(), (new_url, new_cfg));
                    }
                }
            }

            inner.resume_attempt_ids.insert(id.to_string());
            if let Some(item) = inner.items.get_mut(id) {
                item.status = DownloadStatus::Pending;
                item.error_message = None;
            }
            let _ = inner.store.update_status(id, DownloadStatus::Pending);
        }
        self.dispatch_pending();
        Ok(())
    }

    /// Validates a refreshed URL against the paused download's saved metadata/size, updates the
    /// stored link without discarding saved segments, and queues it to resume.
    pub async fn apply_refreshed_link(
        &self,
        id: &str,
        new_url: String,
        config_override: Option<DownloadConfig>,
    ) -> Result<()> {
        let new_url = new_url.trim().to_string();
        let cfg = {
            let inner = self.inner.lock().expect("download manager mutex poisoned");
            if !inner.items.contains_key(id) {
                return Err(AdmError::StateNotFound(id.to_string()));
            }
            let mut merged = inner
                .configs
                .get(id)
                .cloned()
                .unwrap_or_else(|| inner.default_config.clone());
            merged.state_db_path = Some(inner.db_path.clone());
            if let Some(ovr) = config_override {
                if !ovr.headers.is_empty() {
                    merged.headers = ovr.headers;
                }
                if !ovr.user_agent.trim().is_empty() {
                    merged.user_agent = ovr.user_agent;
                }
            }
            merged
        };

        DownloadEngine::new()
            .validate_refreshed_link(id, &new_url, &cfg)
            .await?;

        {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            if let Some(item) = inner.items.get_mut(id) {
                item.url = new_url;
                item.status = DownloadStatus::Pending;
                item.error_message = None;
            }
            inner.configs.insert(id.to_string(), cfg);
            inner.candidate_refresh.remove(id);
            inner.resume_attempt_ids.insert(id.to_string());
            let _ = inner.store.update_status(id, DownloadStatus::Pending);
        }
        self.dispatch_pending();
        Ok(())
    }

    /// Restarts an existing download from byte 0, optionally updating its URL and config first.
    pub fn restart_with_url(
        &self,
        id: &str,
        new_url: Option<String>,
        new_config: Option<DownloadConfig>,
    ) -> Result<()> {
        let should_dispatch = {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            if !inner.items.contains_key(id) {
                return Err(AdmError::StateNotFound(id.to_string()));
            }
            if let Some(url) = new_url
                .map(|u| u.trim().to_string())
                .filter(|u| !u.is_empty())
            {
                let _ = inner
                    .store
                    .update_download_link(id, &url, &url, None, None, false);
                if let Some(item) = inner.items.get_mut(id) {
                    item.url = url;
                }
            }
            if let Some(mut cfg) = new_config {
                cfg.state_db_path = Some(inner.db_path.clone());
                inner.configs.insert(id.to_string(), cfg);
            }
            inner.candidate_refresh.remove(id);
            inner.resume_attempt_ids.remove(id);

            if let Some(handle) = inner.active_handles.get(id).cloned() {
                inner.pending_restarts.insert(id.to_string());
                handle.cancel();
                false
            } else {
                reset_item_for_restart(&mut inner, id)?;
                true
            }
        };
        if should_dispatch {
            self.dispatch_pending();
        }
        Ok(())
    }

    pub fn drain_resume_failures(&self) -> Vec<ResumeFailureEvent> {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        std::mem::take(&mut inner.resume_failures)
    }

    pub fn push_completed_duplicate_prompt(&self, prompt: CompletedDuplicatePrompt) {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        inner.completed_duplicate_prompts.push(prompt);
    }

    pub fn drain_completed_duplicate_prompts(&self) -> Vec<CompletedDuplicatePrompt> {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        std::mem::take(&mut inner.completed_duplicate_prompts)
    }

    /// Marks a paused/failed/cancelled download as queued and dispatches when capacity allows.
    pub fn resume(&self, id: &str) -> Result<()> {
        {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            let item = inner
                .items
                .get_mut(id)
                .ok_or_else(|| AdmError::StateNotFound(id.to_string()))?;
            if matches!(
                item.status,
                DownloadStatus::Active | DownloadStatus::Completed
            ) {
                return Ok(());
            }
            item.status = DownloadStatus::Pending;
            item.error_message = None;
            inner.resume_attempt_ids.insert(id.to_string());
            let _ = inner.store.update_status(id, DownloadStatus::Pending);
        }
        self.dispatch_pending();
        Ok(())
    }

    /// Restarts a download from byte 0 (even if already `Completed`).
    /// Active downloads are cancelled first and automatically re-queued on teardown.
    pub fn restart(&self, id: &str) -> Result<()> {
        let should_dispatch = {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            if !inner.items.contains_key(id) {
                return Err(AdmError::StateNotFound(id.to_string()));
            }
            if let Some(handle) = inner.active_handles.get(id).cloned() {
                inner.pending_restarts.insert(id.to_string());
                handle.cancel();
                false
            } else {
                reset_item_for_restart(&mut inner, id)?;
                true
            }
        };
        if should_dispatch {
            self.dispatch_pending();
        }
        Ok(())
    }

    /// Pauses multiple downloads (active or pending).
    pub fn pause_many(&self, ids: &[String]) {
        {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            for id in ids {
                if let Some(handle) = inner.active_handles.get(id).cloned() {
                    inner.pending_restarts.remove(id);
                    handle.pause();
                } else if let Some(item) = inner.items.get_mut(id) {
                    if item.status == DownloadStatus::Pending {
                        item.status = DownloadStatus::Paused;
                        item.speed_bps = 0.0;
                        item.active_connections = 0;
                        let _ = inner.store.update_status(id, DownloadStatus::Paused);
                    }
                }
            }
        }
        self.dispatch_pending();
    }

    /// Cancels multiple downloads cleanly.
    pub fn cancel_many(&self, ids: &[String]) {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        for id in ids {
            inner.pending_restarts.remove(id);
            if let Some(handle) = inner.active_handles.get(id) {
                handle.cancel();
            } else if let Some(item) = inner.items.get_mut(id) {
                if matches!(
                    item.status,
                    DownloadStatus::Pending | DownloadStatus::Paused | DownloadStatus::Failed
                ) {
                    item.status = DownloadStatus::Cancelled;
                    item.speed_bps = 0.0;
                    item.active_connections = 0;
                    let _ = inner.store.update_status(id, DownloadStatus::Cancelled);
                }
            }
        }
    }

    /// Marks all eligible (`Paused`, `Failed`, `Cancelled`) IDs as queued and dispatches once,
    /// strictly respecting `max_concurrent`.
    pub fn resume_many(&self, ids: &[String]) {
        let mut changed = false;
        {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            for id in ids {
                if let Some(item) = inner.items.get_mut(id) {
                    if !matches!(
                        item.status,
                        DownloadStatus::Active
                            | DownloadStatus::Completed
                            | DownloadStatus::Pending
                    ) {
                        item.status = DownloadStatus::Pending;
                        item.error_message = None;
                        let _ = inner.store.update_status(id, DownloadStatus::Pending);
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.dispatch_pending();
        }
    }

    /// Restarts multiple downloads from byte 0, dispatching once so at most `max_concurrent`
    /// start immediately and the rest wait in the queue.
    pub fn restart_many(&self, ids: &[String]) {
        let mut should_dispatch = false;
        {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            for id in ids {
                if !inner.items.contains_key(id) {
                    continue;
                }
                if let Some(handle) = inner.active_handles.get(id).cloned() {
                    inner.pending_restarts.insert(id.clone());
                    handle.cancel();
                } else if reset_item_for_restart(&mut inner, id).is_ok() {
                    should_dispatch = true;
                }
            }
        }
        if should_dispatch {
            self.dispatch_pending();
        }
    }

    /// Pauses every active or pending download.
    pub fn pause_all(&self) {
        let ids: Vec<String> = {
            let inner = self.inner.lock().expect("download manager mutex poisoned");
            inner
                .items
                .values()
                .filter(|i| matches!(i.status, DownloadStatus::Active | DownloadStatus::Pending))
                .map(|i| i.id.clone())
                .collect()
        };
        for id in ids {
            self.pause(&id);
        }
    }

    /// Resumes every paused or failed download.
    pub fn resume_all(&self) {
        let ids: Vec<String> = {
            let inner = self.inner.lock().expect("download manager mutex poisoned");
            inner
                .items
                .values()
                .filter(|i| matches!(i.status, DownloadStatus::Paused | DownloadStatus::Failed))
                .map(|i| i.id.clone())
                .collect()
        };
        for id in ids {
            let _ = self.resume(&id);
        }
    }

    /// Removes a download from the list and state database, optionally deleting the local file.
    pub fn remove(&self, id: &str, delete_file: bool) -> Result<()> {
        let file_to_delete = {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            if let Some(handle) = inner.active_handles.remove(id) {
                handle.cancel();
            }
            let item = inner.items.remove(id);
            inner.order.retain(|x| x != id);
            inner.configs.remove(id);
            inner.output_paths.remove(id);
            inner.per_item_limits.remove(id);
            let _ = inner.store.delete_download(id);
            item.map(|i| i.file_path)
        };

        if delete_file {
            if let Some(path) = file_to_delete {
                let _ = std::fs::remove_file(&path);
                let part = crate::storage::temp_part_path(&path);
                let _ = std::fs::remove_file(part);
            }
        }
        self.dispatch_pending();
        Ok(())
    }

    /// Sets maximum concurrent active downloads (`1..=8`) and dispatches pending items.
    pub fn set_max_concurrent(&self, n: usize) {
        {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            inner.max_concurrent = n.clamp(1, 8);
        }
        self.dispatch_pending();
    }

    pub fn max_concurrent(&self) -> usize {
        self.inner
            .lock()
            .expect("download manager mutex poisoned")
            .max_concurrent
    }

    pub fn set_default_connections(&self, n: usize) {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        inner.default_config.max_connections = n.clamp(1, 32);
    }

    pub fn default_connections(&self) -> usize {
        self.inner
            .lock()
            .expect("download manager mutex poisoned")
            .default_config
            .max_connections
    }

    /// Updates global speed limit in bytes/sec (`0` = unlimited) on all active handles.
    pub fn set_global_speed_limit(&self, bps: u64) {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        inner.global_speed_limit_bps = bps;
        inner.default_config.speed_limit_bps = bps;

        let active_ids: Vec<String> = inner.active_handles.keys().cloned().collect();
        for id in active_ids {
            let effective = effective_limit(bps, inner.per_item_limits.get(&id).copied());
            if let Some(h) = inner.active_handles.get(&id) {
                h.set_speed_limit(effective);
            }
        }
    }

    pub fn global_speed_limit(&self) -> u64 {
        self.inner
            .lock()
            .expect("download manager mutex poisoned")
            .global_speed_limit_bps
    }

    /// Live-updates per-download speed limit (`0` = fall back to global limit).
    pub fn set_download_speed_limit(&self, id: &str, bps: u64) {
        let mut inner = self.inner.lock().expect("download manager mutex poisoned");
        if bps == 0 {
            inner.per_item_limits.remove(id);
        } else {
            inner.per_item_limits.insert(id.to_string(), bps);
        }
        let effective = effective_limit(inner.global_speed_limit_bps, (bps > 0).then_some(bps));
        if let Some(h) = inner.active_handles.get(id) {
            h.set_speed_limit(effective);
        }
    }

    pub fn list_items(&self) -> Vec<ManagedDownload> {
        let inner = self.inner.lock().expect("download manager mutex poisoned");
        inner
            .order
            .iter()
            .filter_map(|id| inner.items.get(id).cloned())
            .collect()
    }

    pub fn get_item(&self, id: &str) -> Option<ManagedDownload> {
        self.inner
            .lock()
            .expect("download manager mutex poisoned")
            .items
            .get(id)
            .cloned()
    }

    pub fn aggregate_speed_bps(&self) -> f64 {
        let inner = self.inner.lock().expect("download manager mutex poisoned");
        inner
            .items
            .values()
            .filter(|i| i.status == DownloadStatus::Active)
            .map(|i| i.speed_bps)
            .sum()
    }

    pub fn active_count(&self) -> usize {
        self.inner
            .lock()
            .expect("download manager mutex poisoned")
            .active_handles
            .len()
    }

    /// Dispatches pending downloads up to `max_concurrent` without holding the mutex across awaits.
    fn dispatch_pending(&self) {
        let launches = {
            let mut inner = self.inner.lock().expect("download manager mutex poisoned");
            let mut to_launch = Vec::new();
            let pending_ids: Vec<String> = inner
                .order
                .iter()
                .rev()
                .filter(|id| {
                    inner
                        .items
                        .get(*id)
                        .map(|i| i.status == DownloadStatus::Pending)
                        .unwrap_or(false)
                        && !inner.active_handles.contains_key(*id)
                })
                .cloned()
                .collect();

            for id in pending_ids {
                if inner.active_handles.len() >= inner.max_concurrent {
                    break;
                }
                let Some(url) = inner.items.get(&id).map(|i| i.url.clone()) else {
                    continue;
                };
                let output_path = inner
                    .output_paths
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| PathBuf::from("."));
                let mut config = inner
                    .configs
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| inner.default_config.clone());
                config.state_db_path = Some(inner.db_path.clone());

                let item_limit = inner.per_item_limits.get(&id).copied();
                let limit_bps = effective_limit(inner.global_speed_limit_bps, item_limit);
                let control = ControlHandle::new(limit_bps);

                let is_resume = inner
                    .store
                    .get_download(&id)
                    .ok()
                    .flatten()
                    .map(|(rec, segs)| {
                        !segs.is_empty() && std::path::Path::new(&rec.temp_path).exists()
                    })
                    .unwrap_or(false);
                let was_resume_attempt = inner.resume_attempt_ids.remove(&id);
                let candidate_refresh = inner.candidate_refresh.remove(&id);

                if let Some(item) = inner.items.get_mut(&id) {
                    item.status = DownloadStatus::Active;
                    item.error_message = None;
                }
                inner.active_handles.insert(id.clone(), control.clone());

                to_launch.push(PendingLaunch {
                    id,
                    url,
                    output_path,
                    config,
                    is_resume,
                    was_resume_attempt,
                    candidate_refresh,
                    control,
                });
            }
            to_launch
        };

        for launch in launches {
            let mgr = self.clone();
            let (tx, mut rx) = mpsc::channel::<DownloadSnapshot>(32);

            let mgr_progress = mgr.clone();
            let progress_id = launch.id.clone();
            self.rt.spawn(async move {
                while let Some(snap) = rx.recv().await {
                    let mut inner = mgr_progress
                        .inner
                        .lock()
                        .expect("download manager mutex poisoned");
                    if let Some(item) = inner.items.get_mut(&progress_id) {
                        let need_name_sync = item.total_bytes.is_none();
                        item.downloaded_bytes = snap.downloaded_bytes;
                        item.total_bytes = snap.total_bytes;
                        item.speed_bps = snap.speed_bps;
                        item.eta_secs = snap.eta_secs;
                        item.active_connections = snap.active_connections;
                        item.segments = snap.segments;
                        if item.speed_history.len() >= MAX_SPEED_HISTORY {
                            item.speed_history.remove(0);
                        }
                        item.speed_history.push(snap.speed_bps);
                        if need_name_sync {
                            if let Ok(Some((rec, _))) = inner.store.get_download(&progress_id) {
                                let fp = PathBuf::from(&rec.file_path);
                                if let Some(name) = fp.file_name().and_then(|n| n.to_str()) {
                                    let cleaned = clean_filename(name);
                                    if !cleaned.is_empty() {
                                        if let Some(item) = inner.items.get_mut(&progress_id) {
                                            item.file_path = fp;
                                            item.filename = cleaned;
                                            item.category =
                                                FileCategory::from_filename(&item.filename);
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            });

            self.rt.spawn(async move {
                let engine = DownloadEngine::new();
                let candidate_url = launch.candidate_refresh.as_ref().map(|(u, _)| u.clone());
                let mut result = if launch.is_resume {
                    engine
                        .resume(
                            &launch.id,
                            launch.config.clone(),
                            Some(tx.clone()),
                            launch.control.clone(),
                        )
                        .await
                } else {
                    engine
                        .download_with_id(
                            launch.id.clone(),
                            &launch.url,
                            &launch.output_path,
                            launch.config.clone(),
                            Some(tx.clone()),
                            launch.control.clone(),
                        )
                        .await
                };

                // If resuming with the old URL failed and a duplicate handed us a fresh URL,
                // validate and seamlessly retry resume with that candidate URL once.
                if launch.is_resume {
                    if let (Err(ref err), Some((cand_url, cand_cfg))) =
                        (&result, launch.candidate_refresh)
                    {
                        if !matches!(err, AdmError::Paused | AdmError::Cancelled) {
                            match engine
                                .validate_refreshed_link(&launch.id, &cand_url, &cand_cfg)
                                .await
                            {
                                Ok(_) => {
                                    {
                                        let mut inner = mgr
                                            .inner
                                            .lock()
                                            .expect("download manager mutex poisoned");
                                        if let Some(item) = inner.items.get_mut(&launch.id) {
                                            item.url = cand_url;
                                        }
                                        inner.configs.insert(launch.id.clone(), cand_cfg.clone());
                                    }
                                    result = engine
                                        .resume(&launch.id, cand_cfg, Some(tx), launch.control)
                                        .await;
                                }
                                Err(refresh_err) => {
                                    result = Err(refresh_err);
                                }
                            }
                        }
                    }
                }

                {
                    let mut inner = mgr.inner.lock().expect("download manager mutex poisoned");
                    inner.active_handles.remove(&launch.id);
                    let restart_queued = inner.pending_restarts.remove(&launch.id);
                    if restart_queued {
                        let _ = reset_item_for_restart(&mut inner, &launch.id);
                    } else if let Some(item) = inner.items.get_mut(&launch.id) {
                        item.speed_bps = 0.0;
                        item.eta_secs = None;
                        item.active_connections = 0;

                        match result {
                            Ok(outcome) => {
                                item.status = DownloadStatus::Completed;
                                item.downloaded_bytes = outcome.total_bytes;
                                item.total_bytes = Some(outcome.total_bytes);
                                item.file_path = outcome.final_path.clone();
                                if let Some(name) =
                                    outcome.final_path.file_name().and_then(|n| n.to_str())
                                {
                                    item.filename = name.to_string();
                                    item.category = FileCategory::from_filename(&item.filename);
                                }
                                item.error_message = None;
                                for seg in &mut item.segments {
                                    seg.state = crate::telemetry::SegmentState::Completed;
                                    seg.downloaded = seg.total_len();
                                }
                            }
                            Err(AdmError::Paused) => {
                                item.status = DownloadStatus::Paused;
                            }
                            Err(AdmError::Cancelled) => {
                                item.status = DownloadStatus::Cancelled;
                            }
                            Err(err) => {
                                let msg = err.to_string();
                                item.status = DownloadStatus::Failed;
                                item.error_message = Some(msg.clone());
                                if launch.is_resume || launch.was_resume_attempt {
                                    let event = ResumeFailureEvent {
                                        download_id: item.id.clone(),
                                        filename: item.filename.clone(),
                                        file_path: item.file_path.clone(),
                                        current_url: item.url.clone(),
                                        candidate_url,
                                        downloaded_bytes: item.downloaded_bytes,
                                        total_bytes: item.total_bytes,
                                        reason: msg,
                                    };
                                    inner.resume_failures.push(event);
                                }
                            }
                        }
                    }
                }

                mgr.dispatch_pending();
            });
        }
    }
}

fn reset_item_for_restart(inner: &mut ManagerInner, id: &str) -> Result<()> {
    let file_path = inner
        .items
        .get(id)
        .map(|i| i.file_path.clone())
        .ok_or_else(|| AdmError::StateNotFound(id.to_string()))?;

    let _ = std::fs::remove_file(&file_path);
    let part = crate::storage::temp_part_path(&file_path);
    let _ = std::fs::remove_file(part);

    let _ = inner.store.save_segments(id, &[]);
    let _ = inner.store.update_status(id, DownloadStatus::Pending);

    if let Some(item) = inner.items.get_mut(id) {
        item.status = DownloadStatus::Pending;
        item.downloaded_bytes = 0;
        item.speed_bps = 0.0;
        item.eta_secs = None;
        item.active_connections = 0;
        item.segments.clear();
        item.speed_history.clear();
        item.error_message = None;
    }
    Ok(())
}

fn effective_limit(global_bps: u64, per_item_bps: Option<u64>) -> u64 {
    match (global_bps, per_item_bps) {
        (0, Some(p)) => p,
        (g, None) => g,
        (g, Some(0)) => g,
        (g, Some(p)) => g.min(p),
    }
}

fn same_destination_path(a: &Path, b: &Path) -> bool {
    let norm = |p: &Path| {
        let s = p.to_string_lossy().replace('\\', "/");
        let s = s.strip_prefix("//?/").unwrap_or(&s);
        let s = s.trim_end_matches('/');
        if cfg!(any(windows, target_os = "macos")) {
            s.to_ascii_lowercase()
        } else {
            s.to_string()
        }
    };
    norm(a) == norm(b)
}
