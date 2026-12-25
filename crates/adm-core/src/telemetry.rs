use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};

/// Execution state of an individual download segment.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum SegmentState {
    Pending = 0,
    Active = 1,
    Completed = 2,
    Retrying = 3,
    Paused = 4,
    Failed = 5,
}

impl SegmentState {
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => Self::Active,
            2 => Self::Completed,
            3 => Self::Retrying,
            4 => Self::Paused,
            5 => Self::Failed,
            _ => Self::Pending,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Completed => "completed",
            Self::Retrying => "retrying",
            Self::Paused => "paused",
            Self::Failed => "failed",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "active" => Self::Active,
            "completed" => Self::Completed,
            "retrying" => Self::Retrying,
            "paused" => Self::Paused,
            "failed" => Self::Failed,
            _ => Self::Pending,
        }
    }
}

/// Point-in-time snapshot of a single byte-range segment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentSnapshot {
    pub id: usize,
    pub start: u64,
    pub downloaded: u64,
    pub end: u64,
    pub state: SegmentState,
}

impl SegmentSnapshot {
    pub fn total_len(&self) -> u64 {
        self.end.saturating_sub(self.start).saturating_add(1)
    }

    pub fn progress_ratio(&self) -> f64 {
        let len = self.total_len();
        if len == 0 {
            return 1.0;
        }
        (self.downloaded as f64 / len as f64).clamp(0.0, 1.0)
    }
}

/// Point-in-time telemetry snapshot emitted to CLI or GUI observers.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadSnapshot {
    pub download_id: String,
    pub downloaded_bytes: u64,
    pub total_bytes: Option<u64>,
    pub speed_bps: f64,
    pub eta_secs: Option<f64>,
    pub active_connections: usize,
    pub segments: Vec<SegmentSnapshot>,
}

/// Exponential moving average (EMA) throughput and ETA estimator.
#[derive(Debug, Clone)]
pub struct SpeedMeter {
    alpha: f64,
    last_bytes: u64,
    last_instant: Instant,
    smoothed_bps: f64,
    initialized: bool,
}

impl SpeedMeter {
    pub fn new(initial_bytes: u64) -> Self {
        Self {
            alpha: 0.25,
            last_bytes: initial_bytes,
            last_instant: Instant::now(),
            smoothed_bps: 0.0,
            initialized: false,
        }
    }

    /// Updates the EMA using an explicit elapsed duration (useful for deterministic tests).
    pub fn update_with_elapsed(&mut self, current_bytes: u64, elapsed_secs: f64) -> f64 {
        if elapsed_secs <= 0.0 {
            return self.smoothed_bps;
        }
        let delta = current_bytes.saturating_sub(self.last_bytes) as f64;
        let instant_bps = delta / elapsed_secs;
        self.last_bytes = current_bytes;
        if !self.initialized {
            self.smoothed_bps = instant_bps;
            self.initialized = true;
        } else {
            self.smoothed_bps = self.alpha * instant_bps + (1.0 - self.alpha) * self.smoothed_bps;
        }
        self.smoothed_bps
    }

    /// Updates the EMA using wall-clock time since the previous sample.
    pub fn update(&mut self, current_bytes: u64) -> f64 {
        let now = Instant::now();
        let elapsed = now.duration_since(self.last_instant).as_secs_f64();
        self.last_instant = now;
        self.update_with_elapsed(current_bytes, elapsed)
    }

    pub fn speed_bps(&self) -> f64 {
        self.smoothed_bps
    }

    pub fn estimate_eta(&self, downloaded: u64, total: Option<u64>) -> Option<f64> {
        let total = total?;
        if self.smoothed_bps <= 1.0 {
            return None;
        }
        let remaining = total.saturating_sub(downloaded) as f64;
        Some(remaining / self.smoothed_bps)
    }
}

/// Lock-free atomic progress counters shared across hot worker loops.
#[derive(Debug, Clone)]
pub struct ProgressTracker {
    downloaded_bytes: Arc<AtomicU64>,
    active_connections: Arc<AtomicUsize>,
}

impl ProgressTracker {
    pub fn new(initial_bytes: u64) -> Self {
        Self {
            downloaded_bytes: Arc::new(AtomicU64::new(initial_bytes)),
            active_connections: Arc::new(AtomicUsize::new(0)),
        }
    }

    #[inline]
    pub fn add_bytes(&self, count: u64) {
        self.downloaded_bytes.fetch_add(count, Ordering::Relaxed);
    }

    #[inline]
    pub fn downloaded_bytes(&self) -> u64 {
        self.downloaded_bytes.load(Ordering::Relaxed)
    }

    #[inline]
    pub fn inc_active(&self) {
        self.active_connections.fetch_add(1, Ordering::Relaxed);
    }

    #[inline]
    pub fn dec_active(&self) {
        self.active_connections.fetch_sub(1, Ordering::Relaxed);
    }

    #[inline]
    pub fn active_connections(&self) -> usize {
        self.active_connections.load(Ordering::Relaxed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn speed_meter_ema_and_eta() {
        let mut meter = SpeedMeter::new(0);
        let s1 = meter.update_with_elapsed(1_000, 1.0);
        assert!((s1 - 1_000.0).abs() < f64::EPSILON);

        let s2 = meter.update_with_elapsed(3_000, 1.0);
        // EMA: 0.25 * 2000 + 0.75 * 1000 = 1250
        assert!((s2 - 1_250.0).abs() < 1e-6);

        let eta = meter.estimate_eta(3_000, Some(8_000)).unwrap();
        assert!((eta - 4.0).abs() < 1e-6);
        assert!(meter.estimate_eta(3_000, None).is_none());
    }

    #[test]
    fn progress_tracker_is_lock_free() {
        let tracker = ProgressTracker::new(100);
        tracker.add_bytes(250);
        tracker.inc_active();
        tracker.inc_active();
        tracker.dec_active();
        assert_eq!(tracker.downloaded_bytes(), 350);
        assert_eq!(tracker.active_connections(), 1);
    }
}
