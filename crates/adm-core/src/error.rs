use thiserror::Error;

/// Unified error type for Arham Download Manager core operations.
#[derive(Debug, Error)]
pub enum AdmError {
    #[error("invalid URL: {0}")]
    InvalidUrl(String),

    #[error("invalid configuration: {0}")]
    InvalidConfig(String),

    #[error("network error: {0}")]
    Network(#[from] reqwest::Error),

    #[error("unexpected HTTP status {status} for {url}")]
    HttpStatus { status: u16, url: String },

    #[error("remote file changed since download was paused (ETag or Last-Modified mismatch)")]
    RemoteFileChanged,

    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("database error: {0}")]
    Database(#[from] rusqlite::Error),

    #[error("SHA-256 checksum mismatch: expected {expected}, got {actual}")]
    ChecksumMismatch { expected: String, actual: String },

    #[error("download state not found for id: {0}")]
    StateNotFound(String),

    #[error("download paused")]
    Paused,

    #[error("download cancelled")]
    Cancelled,

    #[error("worker task join error: {0}")]
    TaskJoin(String),
}

pub type Result<T> = std::result::Result<T, AdmError>;
