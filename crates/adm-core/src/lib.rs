//! Arham Download Manager core engine library.

pub mod config;
pub mod error;
pub mod probe;
pub mod telemetry;

pub const VERSION: &str = env!("CARGO_PKG_VERSION");

pub use config::DownloadConfig;
pub use error::{AdmError, Result};
pub use probe::{probe_url, ProbeResult};
pub use telemetry::{DownloadSnapshot, ProgressTracker, SegmentSnapshot, SegmentState, SpeedMeter};
