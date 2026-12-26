use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Component, Path, PathBuf};

use flate2::read::GzDecoder;

/// Trailer magic identifying an appended gzip-compressed installer payload.
pub const PAYLOAD_MAGIC: &[u8; 8] = b"ADMSETP1";

/// Reads `[payload][u64 LE len][ADMSETP1]` from the tail of `exe_path`.
///
/// Returns `(stub_len, compressed_payload)`.
pub fn read_sfx_payload(exe_path: &Path) -> Result<(u64, Vec<u8>), String> {
    let mut file = File::open(exe_path)
        .map_err(|e| format!("Failed to open installer {}: {e}", exe_path.display()))?;
    let total_len = file
        .metadata()
        .map_err(|e| format!("Failed to stat installer: {e}"))?
        .len();
    if total_len < 16 {
        return Err("Installer executable is too small to contain a payload trailer.".into());
    }

    file.seek(SeekFrom::End(-16))
        .map_err(|e| format!("Seek trailer failed: {e}"))?;
    let mut trailer = [0u8; 16];
    file.read_exact(&mut trailer)
        .map_err(|e| format!("Read trailer failed: {e}"))?;

    if &trailer[8..16] != PAYLOAD_MAGIC {
        return Err("No embedded installer payload found (ADMSETP1 trailer missing).".into());
    }

    let payload_len = u64::from_le_bytes(trailer[0..8].try_into().unwrap());
    let trailer_pos = total_len - 16;
    if payload_len == 0 || payload_len > trailer_pos {
        return Err("Embedded installer payload length is corrupted.".into());
    }

    let stub_len = trailer_pos - payload_len;
    file.seek(SeekFrom::Start(stub_len))
        .map_err(|e| format!("Seek payload failed: {e}"))?;

    let mut payload = vec![0u8; payload_len as usize];
    file.read_exact(&mut payload)
        .map_err(|e| format!("Read payload failed: {e}"))?;

    Ok((stub_len, payload))
}

/// Validates that a relative bundle path cannot escape `dest_dir`.
fn sanitize_relative_path(raw: &str) -> Result<PathBuf, String> {
    if raw.is_empty() || raw.contains('\0') {
        return Err("Bundle contains an empty or NUL path.".into());
    }
    let normalized = raw.replace('\\', "/");
    if normalized.starts_with('/') || normalized.contains(':') {
        return Err(format!("Bundle contains unsafe absolute path: {raw}"));
    }

    let mut out = PathBuf::new();
    for comp in Path::new(&normalized).components() {
        match comp {
            Component::Normal(part) => out.push(part),
            _ => return Err(format!("Bundle contains invalid path segment: {raw}")),
        }
    }
    if out.as_os_str().is_empty() {
        return Err(format!("Bundle contains empty relative path: {raw}"));
    }
    Ok(out)
}

/// Retries file creation briefly on sharing violations (`ERROR_SHARING_VIOLATION` / 32)
/// so freshly terminated Windows executables have time to release their file handles.
fn create_file_with_retry(target: &Path) -> std::io::Result<File> {
    let mut attempts = 0usize;
    loop {
        match File::create(target) {
            Ok(file) => return Ok(file),
            Err(err) => {
                let retryable = err.kind() == std::io::ErrorKind::PermissionDenied
                    || err.raw_os_error() == Some(32);
                if retryable && attempts < 15 {
                    attempts += 1;
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    continue;
                }
                return Err(err);
            }
        }
    }
}

/// Extracts a gzip-compressed `ADMSETP1` bundle into `dest_dir`.
///
/// Format inside gzip stream:
/// - `u32` LE entry count
/// - repeated: `u32` LE path_len, UTF-8 path bytes, `u64` LE data_len, raw file bytes.
pub fn extract_bundle(
    compressed: &[u8],
    dest_dir: &Path,
    mut on_progress: impl FnMut(&str, usize, usize),
) -> Result<u64, String> {
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create {}: {e}", dest_dir.display()))?;

    let mut dec = GzDecoder::new(compressed);
    let mut u32_buf = [0u8; 4];
    dec.read_exact(&mut u32_buf)
        .map_err(|e| format!("Failed to read entry count: {e}"))?;
    let count = u32::from_le_bytes(u32_buf) as usize;
    if count > 10_000 {
        return Err(format!("Bundle entry count exceeds limit: {count}"));
    }

    let mut total_bytes = 0u64;
    let mut u64_buf = [0u8; 8];

    for idx in 0..count {
        dec.read_exact(&mut u32_buf)
            .map_err(|e| format!("Failed to read path length at entry {idx}: {e}"))?;
        let path_len = u32::from_le_bytes(u32_buf) as usize;
        if path_len == 0 || path_len > 4096 {
            return Err(format!("Invalid path length {path_len} at entry {idx}"));
        }

        let mut path_bytes = vec![0u8; path_len];
        dec.read_exact(&mut path_bytes)
            .map_err(|e| format!("Failed to read path at entry {idx}: {e}"))?;
        let rel_str =
            String::from_utf8(path_bytes).map_err(|_| format!("Non-UTF-8 path at entry {idx}"))?;
        let rel_path = sanitize_relative_path(&rel_str)?;

        dec.read_exact(&mut u64_buf)
            .map_err(|e| format!("Failed to read data length for {rel_str}: {e}"))?;
        let data_len = u64::from_le_bytes(u64_buf);

        let target = dest_dir.join(&rel_path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)
                .map_err(|e| format!("Failed to create {}: {e}", parent.display()))?;
        }

        let mut out_file = create_file_with_retry(&target)
            .map_err(|e| format!("Failed to create {}: {e}", target.display()))?;
        let mut reader = (&mut dec).take(data_len);
        let written = std::io::copy(&mut reader, &mut out_file)
            .map_err(|e| format!("Failed to write {}: {e}", target.display()))?;
        if written != data_len {
            return Err(format!(
                "Truncated data for {rel_str}: expected {data_len}, got {written}"
            ));
        }

        total_bytes = total_bytes.saturating_add(written);
        on_progress(&rel_str, idx + 1, count);
    }

    Ok(total_bytes)
}

#[cfg(test)]
fn encode_bundle(entries: &[(&str, &[u8])]) -> Vec<u8> {
    use flate2::write::GzEncoder;
    use flate2::Compression;
    use std::io::Write;

    let mut enc = GzEncoder::new(Vec::new(), Compression::default());
    enc.write_all(&(entries.len() as u32).to_le_bytes())
        .unwrap();
    for (path, data) in entries {
        let pb = path.as_bytes();
        enc.write_all(&(pb.len() as u32).to_le_bytes()).unwrap();
        enc.write_all(pb).unwrap();
        enc.write_all(&(data.len() as u64).to_le_bytes()).unwrap();
        enc.write_all(data).unwrap();
    }
    enc.finish().unwrap()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn temp_dir(tag: &str) -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let d = std::env::temp_dir().join(format!("adm_setup_{tag}_{nanos}"));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn bundle_round_trip_and_progress() {
        let payload = encode_bundle(&[
            ("adm.exe", b"cli-bytes"),
            ("browser-extension/manifest.json", b"{\"ok\":true}"),
        ]);
        let dir = temp_dir("round_trip");
        let mut seen = Vec::new();
        let total = extract_bundle(&payload, &dir, |name, idx, cnt| {
            seen.push((name.to_string(), idx, cnt));
        })
        .unwrap();

        assert_eq!(total, 9 + 11);
        assert_eq!(seen.len(), 2);
        assert_eq!(std::fs::read(dir.join("adm.exe")).unwrap(), b"cli-bytes");
        assert_eq!(
            std::fs::read(dir.join("browser-extension").join("manifest.json")).unwrap(),
            b"{\"ok\":true}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bundle_rejects_path_traversal() {
        let payload = encode_bundle(&[("../escape.txt", b"nope")]);
        let dir = temp_dir("traversal");
        let err = extract_bundle(&payload, &dir, |_, _, _| {}).unwrap_err();
        assert!(
            err.contains("invalid path segment"),
            "unexpected err: {err}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
