use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};

use crate::error::Result;
use crate::telemetry::SegmentState;

/// Lifecycle status of a persisted download.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum DownloadStatus {
    Pending,
    Active,
    Paused,
    Completed,
    Failed,
    Cancelled,
}

impl DownloadStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Active => "active",
            Self::Paused => "paused",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }

    pub fn from_db_str(s: &str) -> Self {
        match s {
            "active" => Self::Active,
            "paused" => Self::Paused,
            "completed" => Self::Completed,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            _ => Self::Pending,
        }
    }
}

/// Persisted metadata record for a single download task.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DownloadRecord {
    pub id: String,
    pub url: String,
    pub final_url: String,
    pub file_path: String,
    pub temp_path: String,
    pub total_size: Option<u64>,
    pub etag: Option<String>,
    pub last_modified: Option<String>,
    pub accept_ranges: bool,
    pub status: DownloadStatus,
    pub created_at: i64,
    pub updated_at: i64,
}

/// Persisted byte-range progress for a single segment.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SegmentRecord {
    pub segment_id: usize,
    pub start_byte: u64,
    pub downloaded_bytes: u64,
    pub end_byte: u64,
    pub status: SegmentState,
}

/// Crash-safe SQLite (WAL mode) state store for download metadata and segment progress.
#[derive(Debug, Clone)]
pub struct StateStore {
    conn: Arc<Mutex<Connection>>,
}

impl StateStore {
    /// Opens or creates a SQLite state database at `path` with WAL journaling enabled.
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.init_schema()?;
        Ok(store)
    }

    /// Opens an isolated in-memory SQLite store (useful for unit tests).
    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        store.init_schema()?;
        Ok(store)
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA synchronous = NORMAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS downloads (
                id            TEXT PRIMARY KEY,
                url           TEXT NOT NULL,
                final_url     TEXT NOT NULL,
                file_path     TEXT NOT NULL,
                temp_path     TEXT NOT NULL,
                total_size    INTEGER,
                etag          TEXT,
                last_modified TEXT,
                accept_ranges INTEGER NOT NULL,
                status        TEXT NOT NULL,
                created_at    INTEGER NOT NULL,
                updated_at    INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS segments (
                download_id      TEXT NOT NULL,
                segment_id       INTEGER NOT NULL,
                start_byte       INTEGER NOT NULL,
                downloaded_bytes INTEGER NOT NULL,
                end_byte         INTEGER NOT NULL,
                status           TEXT NOT NULL,
                PRIMARY KEY (download_id, segment_id),
                FOREIGN KEY (download_id) REFERENCES downloads(id) ON DELETE CASCADE
            );
            ",
        )?;
        Ok(())
    }

    /// Inserts or updates a download metadata record.
    pub fn upsert_download(&self, record: &DownloadRecord) -> Result<()> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "
            INSERT INTO downloads (
                id, url, final_url, file_path, temp_path, total_size,
                etag, last_modified, accept_ranges, status, created_at, updated_at
            ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
            ON CONFLICT(id) DO UPDATE SET
                url           = excluded.url,
                final_url     = excluded.final_url,
                file_path     = excluded.file_path,
                temp_path     = excluded.temp_path,
                total_size    = excluded.total_size,
                etag          = excluded.etag,
                last_modified = excluded.last_modified,
                accept_ranges = excluded.accept_ranges,
                status        = excluded.status,
                updated_at    = excluded.updated_at
            ",
            params![
                record.id,
                record.url,
                record.final_url,
                record.file_path,
                record.temp_path,
                record.total_size.map(|v| v as i64),
                record.etag,
                record.last_modified,
                if record.accept_ranges { 1i64 } else { 0i64 },
                record.status.as_str(),
                record.created_at,
                record.updated_at,
            ],
        )?;
        Ok(())
    }

    /// Updates only the status and `updated_at` timestamp for a download.
    pub fn update_status(&self, id: &str, status: DownloadStatus) -> Result<()> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "UPDATE downloads SET status = ?1, updated_at = ?2 WHERE id = ?3",
            params![status.as_str(), now_unix_secs(), id],
        )?;
        Ok(())
    }

    /// Updates a download's URL and validators without touching its saved segments or paths.
    pub fn update_download_link(
        &self,
        id: &str,
        url: &str,
        final_url: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
        accept_ranges: bool,
    ) -> Result<()> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute(
            "UPDATE downloads
             SET url = ?1, final_url = ?2, etag = ?3, last_modified = ?4,
                 accept_ranges = ?5, updated_at = ?6
             WHERE id = ?7",
            params![
                url,
                final_url,
                etag,
                last_modified,
                if accept_ranges { 1i64 } else { 0i64 },
                now_unix_secs(),
                id,
            ],
        )?;
        Ok(())
    }

    /// Atomically replaces all saved segment records for `download_id`.
    pub fn save_segments(&self, download_id: &str, segments: &[SegmentRecord]) -> Result<()> {
        let mut conn = self.conn.lock().expect("state db mutex poisoned");
        let tx = conn.transaction()?;
        tx.execute(
            "DELETE FROM segments WHERE download_id = ?1",
            params![download_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT INTO segments (download_id, segment_id, start_byte, downloaded_bytes, end_byte, status)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            )?;
            for seg in segments {
                stmt.execute(params![
                    download_id,
                    seg.segment_id as i64,
                    seg.start_byte as i64,
                    seg.downloaded_bytes as i64,
                    seg.end_byte as i64,
                    seg.status.as_str(),
                ])?;
            }
        }
        tx.execute(
            "UPDATE downloads SET updated_at = ?1 WHERE id = ?2",
            params![now_unix_secs(), download_id],
        )?;
        tx.commit()?;
        Ok(())
    }

    /// Loads a download record and all of its ordered segments.
    pub fn get_download(&self, id: &str) -> Result<Option<(DownloadRecord, Vec<SegmentRecord>)>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let record = conn
            .query_row(
                "SELECT id, url, final_url, file_path, temp_path, total_size,
                        etag, last_modified, accept_ranges, status, created_at, updated_at
                 FROM downloads WHERE id = ?1",
                params![id],
                row_to_download_record,
            )
            .optional()?;

        let Some(record) = record else {
            return Ok(None);
        };

        let mut stmt = conn.prepare(
            "SELECT segment_id, start_byte, downloaded_bytes, end_byte, status
             FROM segments WHERE download_id = ?1 ORDER BY segment_id ASC",
        )?;
        let rows = stmt.query_map(params![id], |row| {
            let status_str: String = row.get(4)?;
            Ok(SegmentRecord {
                segment_id: row.get::<_, i64>(0)? as usize,
                start_byte: row.get::<_, i64>(1)? as u64,
                downloaded_bytes: row.get::<_, i64>(2)? as u64,
                end_byte: row.get::<_, i64>(3)? as u64,
                status: SegmentState::from_db_str(&status_str),
            })
        })?;

        let mut segments = Vec::new();
        for seg in rows {
            segments.push(seg?);
        }

        Ok(Some((record, segments)))
    }

    /// Lists all persisted downloads ordered most-recently-updated first.
    pub fn list_downloads(&self) -> Result<Vec<DownloadRecord>> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        let mut stmt = conn.prepare(
            "SELECT id, url, final_url, file_path, temp_path, total_size,
                    etag, last_modified, accept_ranges, status, created_at, updated_at
             FROM downloads ORDER BY updated_at DESC, created_at DESC",
        )?;
        let rows = stmt.query_map([], row_to_download_record)?;
        let mut list = Vec::new();
        for rec in rows {
            list.push(rec?);
        }
        Ok(list)
    }

    /// Deletes a download record and cascades to its segments.
    pub fn delete_download(&self, id: &str) -> Result<()> {
        let conn = self.conn.lock().expect("state db mutex poisoned");
        conn.execute("DELETE FROM downloads WHERE id = ?1", params![id])?;
        Ok(())
    }
}

fn row_to_download_record(row: &rusqlite::Row<'_>) -> rusqlite::Result<DownloadRecord> {
    let total_size: Option<i64> = row.get(5)?;
    let accept_ranges: i64 = row.get(8)?;
    let status_str: String = row.get(9)?;
    Ok(DownloadRecord {
        id: row.get(0)?,
        url: row.get(1)?,
        final_url: row.get(2)?,
        file_path: row.get(3)?,
        temp_path: row.get(4)?,
        total_size: total_size.map(|v| v as u64),
        etag: row.get(6)?,
        last_modified: row.get(7)?,
        accept_ranges: accept_ranges != 0,
        status: DownloadStatus::from_db_str(&status_str),
        created_at: row.get(10)?,
        updated_at: row.get(11)?,
    })
}

/// Returns the current Unix timestamp in seconds.
pub fn now_unix_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

/// Returns the OS-appropriate default path for the SQLite state database.
pub fn default_state_db_path() -> PathBuf {
    #[cfg(windows)]
    if let Ok(app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(app_data)
            .join("ArhamDownloadManager")
            .join("state.db");
    }

    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("ArhamDownloadManager")
            .join("state.db");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(xdg) = std::env::var("XDG_DATA_HOME") {
            return PathBuf::from(xdg)
                .join("arham-download-manager")
                .join("state.db");
        }
        if let Ok(home) = std::env::var("HOME") {
            return PathBuf::from(home)
                .join(".local")
                .join("share")
                .join("arham-download-manager")
                .join("state.db");
        }
    }

    PathBuf::from(".adm_state.db")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unique_db_path(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("adm_state_test_{tag}_{nanos}.db"))
    }

    #[test]
    fn persists_and_reloads_download_and_segments_across_reopen() {
        let db_path = unique_db_path("reopen");
        let rec = DownloadRecord {
            id: "dl-123".into(),
            url: "https://example.com/file.iso".into(),
            final_url: "https://cdn.example.com/file.iso".into(),
            file_path: "file.iso".into(),
            temp_path: "file.iso.admpart".into(),
            total_size: Some(4_194_304),
            etag: Some("\"abc123\"".into()),
            last_modified: Some("Wed, 21 Oct 2015 07:28:00 GMT".into()),
            accept_ranges: true,
            status: DownloadStatus::Paused,
            created_at: 100,
            updated_at: 101,
        };
        let segs = vec![
            SegmentRecord {
                segment_id: 0,
                start_byte: 0,
                downloaded_bytes: 512_000,
                end_byte: 2_097_151,
                status: SegmentState::Paused,
            },
            SegmentRecord {
                segment_id: 1,
                start_byte: 2_097_152,
                downloaded_bytes: 2_097_152,
                end_byte: 4_194_303,
                status: SegmentState::Completed,
            },
        ];

        {
            let store = StateStore::open(&db_path).unwrap();
            store.upsert_download(&rec).unwrap();
            store.save_segments(&rec.id, &segs).unwrap();
        }

        {
            let store = StateStore::open(&db_path).unwrap();
            let (loaded, loaded_segs) = store.get_download(&rec.id).unwrap().unwrap();
            assert_eq!(loaded.id, rec.id);
            assert_eq!(loaded.total_size, rec.total_size);
            assert_eq!(loaded.etag, rec.etag);
            assert_eq!(loaded.status, DownloadStatus::Paused);
            assert_eq!(loaded_segs, segs);

            store
                .update_status(&rec.id, DownloadStatus::Completed)
                .unwrap();
            let listed = store.list_downloads().unwrap();
            assert_eq!(listed.len(), 1);
            assert_eq!(listed[0].status, DownloadStatus::Completed);

            store.delete_download(&rec.id).unwrap();
            assert!(store.get_download(&rec.id).unwrap().is_none());
        }

        let _ = std::fs::remove_file(&db_path);
        let _ = std::fs::remove_file(db_path.with_extension("db-wal"));
        let _ = std::fs::remove_file(db_path.with_extension("db-shm"));
    }
}
