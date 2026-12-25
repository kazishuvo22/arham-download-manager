use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use tokio::sync::Mutex;

#[derive(Debug)]
struct BucketState {
    tokens: f64,
    last_refill: Instant,
}

/// Shared async token-bucket bandwidth limiter with zero-overhead unlimited fast path.
#[derive(Debug, Clone)]
pub struct BandwidthLimiter {
    limit_bps: Arc<AtomicU64>,
    state: Arc<Mutex<BucketState>>,
}

impl BandwidthLimiter {
    /// Creates a new limiter. Pass `0` for unlimited bandwidth.
    pub fn new(limit_bps: u64) -> Self {
        Self {
            limit_bps: Arc::new(AtomicU64::new(limit_bps)),
            state: Arc::new(Mutex::new(BucketState {
                tokens: limit_bps as f64,
                last_refill: Instant::now(),
            })),
        }
    }

    /// Dynamically updates the speed limit in bytes/sec (`0` = unlimited).
    pub fn set_limit(&self, bps: u64) {
        self.limit_bps.store(bps, Ordering::Relaxed);
    }

    /// Returns the current speed limit in bytes/sec (`0` = unlimited).
    pub fn limit_bps(&self) -> u64 {
        self.limit_bps.load(Ordering::Relaxed)
    }

    /// Waits until `bytes` tokens are available under the configured bandwidth cap.
    ///
    /// Returns immediately when `limit_bps == 0`.
    pub async fn acquire(&self, bytes: usize) {
        let limit = self.limit_bps.load(Ordering::Relaxed);
        if limit == 0 || bytes == 0 {
            return;
        }

        let mut remaining = bytes as f64;
        loop {
            let limit = self.limit_bps.load(Ordering::Relaxed);
            if limit == 0 || remaining <= 0.0 {
                return;
            }

            let limit_f = limit as f64;
            let burst_cap = (limit_f * 0.25).max(32.0 * 1024.0).min(limit_f);

            let sleep_for = {
                let mut state = self.state.lock().await;
                let now = Instant::now();
                let elapsed = now.duration_since(state.last_refill).as_secs_f64();
                state.last_refill = now;
                state.tokens = (state.tokens + elapsed * limit_f).min(burst_cap);

                if state.tokens >= remaining {
                    state.tokens -= remaining;
                    return;
                }

                if state.tokens > 0.0 {
                    remaining -= state.tokens;
                    state.tokens = 0.0;
                }

                let wait_bytes = remaining.min(burst_cap);
                let secs = (wait_bytes / limit_f).clamp(0.001, 0.25);
                Duration::from_secs_f64(secs)
            };

            tokio::time::sleep(sleep_for).await;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn unlimited_limiter_returns_immediately() {
        let limiter = BandwidthLimiter::new(0);
        let start = Instant::now();
        for _ in 0..50 {
            limiter.acquire(64 * 1024).await;
        }
        assert!(start.elapsed() < Duration::from_millis(50));
    }

    #[tokio::test]
    async fn capped_limiter_paces_transfer() {
        // 200 KiB/s limit; requesting 200 KiB after draining initial burst takes ~0.5s+.
        let limiter = BandwidthLimiter::new(200 * 1024);
        let start = Instant::now();
        for _ in 0..10 {
            limiter.acquire(20 * 1024).await;
        }
        assert!(start.elapsed() >= Duration::from_millis(200));
    }
}
