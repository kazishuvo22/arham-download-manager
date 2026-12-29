//! Arham Download Manager core engine library.

pub mod autostart;
pub mod browser;
pub mod category;
pub mod config;
pub mod engine;
pub mod error;
pub mod hls;
pub mod ipc;
pub mod probe;
pub mod queue;
pub mod scheduler;
pub mod state;
pub mod storage;
pub mod telemetry;
pub mod throttle;
pub mod updater;
pub mod verifier;
pub mod worker;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use autostart::{is_autostart_enabled, set_autostart, AUTOSTART_ARG};
pub use category::FileCategory;
pub use config::DownloadConfig;
pub use engine::{generate_download_id, ControlHandle, DownloadEngine, DownloadOutcome};
pub use error::{AdmError, Result};
pub use ipc::{
    default_ipc_endpoint_path, read_endpoint, IncomingDownload, IpcClient, IpcEndpoint,
    IpcEnvelope, IpcRequest, IpcResponse, IpcServer,
};
pub use probe::{clean_filename, probe_url, ProbeResult};
pub use queue::{
    CompletedDuplicatePrompt, DownloadManager, DuplicateMatch, ManagedDownload, ResumeFailureEvent,
};
pub use scheduler::SegmentCoordinator;
pub use state::{default_state_db_path, DownloadRecord, DownloadStatus, SegmentRecord, StateStore};
pub use storage::{finalize, temp_part_path, PositionalWriter};
pub use telemetry::{DownloadSnapshot, ProgressTracker, SegmentSnapshot, SegmentState, SpeedMeter};
pub use throttle::BandwidthLimiter;
pub use updater::{
    apply_downloaded_update, check_for_update, download_and_verify_update, is_newer_version,
    ApplyOutcome, ReleaseUpdate, RELEASES_PAGE_URL,
};
pub use verifier::{compute_sha256, verify_sha256};
