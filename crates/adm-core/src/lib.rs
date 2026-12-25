//! Arham Download Manager core engine library.

pub mod config;
pub mod error;
pub mod probe;
pub mod state;
pub mod storage;
pub mod telemetry;
pub mod throttle;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use config::DownloadConfig;
pub use error::{AdmError, Result};
pub use probe::{probe_url, ProbeResult};
pub use state::{default_state_db_path, DownloadRecord, DownloadStatus, SegmentRecord, StateStore};
pub use storage::{finalize, temp_part_path, PositionalWriter};
pub use telemetry::{DownloadSnapshot, ProgressTracker, SegmentSnapshot, SegmentState, SpeedMeter};
pub use throttle::BandwidthLimiter;
