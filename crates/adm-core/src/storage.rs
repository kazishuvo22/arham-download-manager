use std::fs::{File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::error::Result;

/// Zero-merge positional file writer shared safely across concurrent download workers.
///
/// Uses OS positional writes (`seek_write` on Windows, `write_at` on Unix) so multiple
/// threads can write non-overlapping byte ranges directly into the final pre-allocated
/// `.admpart` file without a shared seek cursor or a post-download merge pass.
#[derive(Debug, Clone)]
pub struct PositionalWriter {
    file: Arc<File>,
}

impl PositionalWriter {
    /// Opens or creates the `.admpart` file.
    ///
    /// When `resume` is `false`, any existing file is truncated and pre-allocated to
    /// `total_size` if known.
    pub fn create_or_open(temp_path: &Path, total_size: Option<u64>, resume: bool) -> Result<Self> {
        if let Some(parent) = temp_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }

        let mut opts = OpenOptions::new();
        opts.read(true).write(true).create(true);
        if !resume {
            opts.truncate(true);
        }

        let file = opts.open(temp_path)?;

        if !resume {
            if let Some(size) = total_size {
                if size > 0 {
                    file.set_len(size)?;
                }
            }
        }

        Ok(Self {
            file: Arc::new(file),
        })
    }

    /// Writes the entire slice at the exact byte `offset`, looping on short writes.
    pub fn write_all_at(&self, mut offset: u64, mut buf: &[u8]) -> Result<()> {
        while !buf.is_empty() {
            let written = write_at_raw(&self.file, offset, buf)?;
            if written == 0 {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::WriteZero,
                    "positional write returned 0 bytes",
                )
                .into());
            }
            offset += written as u64;
            buf = &buf[written..];
        }
        Ok(())
    }

    /// Flushes OS file data buffers to durable storage.
    pub fn sync_data(&self) -> Result<()> {
        self.file.sync_data()?;
        Ok(())
    }
}

#[cfg(windows)]
fn write_at_raw(file: &File, offset: u64, buf: &[u8]) -> std::io::Result<usize> {
    use std::os::windows::fs::FileExt;
    file.seek_write(buf, offset)
}

#[cfg(unix)]
fn write_at_raw(file: &File, offset: u64, buf: &[u8]) -> std::io::Result<usize> {
    use std::os::unix::fs::FileExt;
    file.write_at(buf, offset)
}

/// Returns the temporary partial download path (`<final_path>.admpart`).
pub fn temp_part_path(final_path: &Path) -> PathBuf {
    let mut os = final_path.as_os_str().to_os_string();
    os.push(".admpart");
    PathBuf::from(os)
}

/// Atomically moves `temp_path` to `final_path` after all segments finish.
///
/// On Windows, `std::fs::rename` fails if the destination exists, so we remove an
/// existing file first before renaming.
pub fn finalize(temp_path: &Path, final_path: &Path) -> Result<()> {
    if let Some(parent) = final_path.parent() {
        if !parent.as_os_str().is_empty() {
            std::fs::create_dir_all(parent)?;
        }
    }

    #[cfg(windows)]
    if final_path.exists() {
        std::fs::remove_file(final_path)?;
    }

    std::fs::rename(temp_path, final_path)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn unique_test_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        std::env::temp_dir().join(format!("adm_storage_test_{tag}_{nanos}"))
    }

    #[tokio::test]
    async fn concurrent_out_of_order_positional_writes_match_exact_bytes() {
        let dir = unique_test_dir("concurrent");
        let final_path = dir.join("output.bin");
        let part_path = temp_part_path(&final_path);

        let chunk_size = 64 * 1024usize;
        let chunks = 8usize;
        let total_size = (chunk_size * chunks) as u64;

        let writer = PositionalWriter::create_or_open(&part_path, Some(total_size), false).unwrap();

        let mut handles = Vec::new();
        for idx in (0..chunks).rev() {
            let w = writer.clone();
            handles.push(tokio::task::spawn_blocking(move || {
                let payload = vec![(idx as u8).wrapping_mul(31).wrapping_add(7); chunk_size];
                w.write_all_at((idx * chunk_size) as u64, &payload).unwrap();
            }));
        }

        for h in handles {
            h.await.unwrap();
        }
        writer.sync_data().unwrap();
        drop(writer);

        finalize(&part_path, &final_path).unwrap();
        let data = std::fs::read(&final_path).unwrap();
        assert_eq!(data.len(), total_size as usize);
        for idx in 0..chunks {
            let expected = (idx as u8).wrapping_mul(31).wrapping_add(7);
            let slice = &data[idx * chunk_size..(idx + 1) * chunk_size];
            assert!(slice.iter().all(|&b| b == expected));
        }

        let _ = std::fs::remove_dir_all(&dir);
    }
}
