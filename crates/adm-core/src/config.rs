use std::path::PathBuf;

use crate::error::{AdmError, Result};

/// Minimum allowed number of connections per download.
pub const MIN_CONNECTIONS: usize = 1;
/// Maximum allowed number of connections per download.
pub const MAX_CONNECTIONS: usize = 32;
/// Default number of parallel segmented connections.
pub const DEFAULT_CONNECTIONS: usize = 8;
/// Default minimum chunk size required before splitting (512 KiB).
pub const DEFAULT_MIN_SPLIT_SIZE: u64 = 512 * 1024;
/// Default per-worker write buffer size (256 KiB).
pub const DEFAULT_WRITE_BUFFER_SIZE: usize = 256 * 1024;

/// Configuration options controlling download performance, retries, and limits.
#[derive(Debug, Clone)]
pub struct DownloadConfig {
    /// Maximum concurrent range workers (`1..=32`).
    pub max_connections: usize,
    /// Minimum byte size required before a segment may be split or stolen.
    pub min_split_size: u64,
    /// Per-worker RAM buffer size before flushing via positional disk write.
    pub write_buffer_size: usize,
    /// Maximum transient retry attempts per segment.
    pub max_retries: usize,
    /// TCP/TLS connect timeout in seconds.
    pub connect_timeout_secs: u64,
    /// Per-chunk read timeout in seconds.
    pub read_timeout_secs: u64,
    /// Global download speed limit in bytes/sec (`0` = unlimited).
    pub speed_limit_bps: u64,
    /// Allow HTTP/2 multiplexing. Defaults to `false` so workers open parallel
    /// HTTP/1.1 TCP sockets for maximum aggregate throughput.
    pub allow_http2: bool,
    /// User-Agent header sent with all requests.
    pub user_agent: String,
    /// Optional extra HTTP request headers (e.g., `Referer`, `Cookie`, `Authorization`).
    pub headers: Vec<(String, String)>,
    /// Optional HTTP/HTTPS/SOCKS5 proxy URL.
    pub proxy_url: Option<String>,
    /// Optional custom SQLite state DB path for crash-safe pause/resume.
    pub state_db_path: Option<PathBuf>,
    /// Optional expected lowercase/uppercase SHA-256 hex digest to verify on completion.
    pub expected_sha256: Option<String>,
}

impl Default for DownloadConfig {
    fn default() -> Self {
        Self {
            max_connections: DEFAULT_CONNECTIONS,
            min_split_size: DEFAULT_MIN_SPLIT_SIZE,
            write_buffer_size: DEFAULT_WRITE_BUFFER_SIZE,
            max_retries: 5,
            connect_timeout_secs: 15,
            read_timeout_secs: 30,
            speed_limit_bps: 0,
            allow_http2: false,
            user_agent: format!("ArhamDownloadManager/{}", crate::VERSION),
            headers: Vec::new(),
            proxy_url: None,
            state_db_path: None,
            expected_sha256: None,
        }
    }
}

impl DownloadConfig {
    /// Clamps and validates configuration values before starting a download.
    pub fn validate(&mut self) -> Result<()> {
        if self.max_connections == 0 {
            return Err(AdmError::InvalidConfig(
                "max_connections must be at least 1".into(),
            ));
        }
        self.max_connections = self.max_connections.clamp(MIN_CONNECTIONS, MAX_CONNECTIONS);

        if self.min_split_size == 0 {
            return Err(AdmError::InvalidConfig(
                "min_split_size must be greater than 0".into(),
            ));
        }
        if self.write_buffer_size == 0 {
            return Err(AdmError::InvalidConfig(
                "write_buffer_size must be greater than 0".into(),
            ));
        }
        if self.connect_timeout_secs == 0 || self.read_timeout_secs == 0 {
            return Err(AdmError::InvalidConfig(
                "timeouts must be greater than 0 seconds".into(),
            ));
        }
        if let Some(ref digest) = self.expected_sha256 {
            let trimmed = digest.trim();
            if trimmed.len() != 64 || !trimmed.bytes().all(|b| b.is_ascii_hexdigit()) {
                return Err(AdmError::InvalidConfig(
                    "expected_sha256 must be a 64-character hex string".into(),
                ));
            }
            self.expected_sha256 = Some(trimmed.to_ascii_lowercase());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_config_is_valid() {
        let mut cfg = DownloadConfig::default();
        assert!(cfg.validate().is_ok());
        assert_eq!(cfg.max_connections, 8);
        assert_eq!(cfg.min_split_size, 512 * 1024);
        assert!(!cfg.allow_http2);
    }

    #[test]
    fn validate_clamps_max_connections() {
        let mut cfg = DownloadConfig {
            max_connections: 128,
            ..Default::default()
        };
        assert!(cfg.validate().is_ok());
        assert_eq!(cfg.max_connections, MAX_CONNECTIONS);
    }

    #[test]
    fn validate_rejects_zero_connections_and_bad_sha256() {
        let mut cfg = DownloadConfig {
            max_connections: 0,
            ..Default::default()
        };
        assert!(cfg.validate().is_err());

        let mut cfg = DownloadConfig {
            expected_sha256: Some("not-a-valid-hash".into()),
            ..Default::default()
        };
        assert!(cfg.validate().is_err());

        let mut cfg = DownloadConfig {
            expected_sha256: Some("A".repeat(64)),
            ..Default::default()
        };
        assert!(cfg.validate().is_ok());
        assert_eq!(
            cfg.expected_sha256.as_deref(),
            Some("a".repeat(64).as_str())
        );
    }
}
