use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;

use sha2::{Digest, Sha256};

use crate::error::{AdmError, Result};

const HASH_BUF_SIZE: usize = 1024 * 1024; // 1 MiB streaming buffer

/// Computes the lowercase hex SHA-256 digest of a file using streaming I/O.
pub fn compute_sha256(path: &Path) -> Result<String> {
    let file = File::open(path)?;
    let mut reader = BufReader::with_capacity(HASH_BUF_SIZE, file);
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; HASH_BUF_SIZE];

    loop {
        let n = reader.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }

    let digest = hasher.finalize();
    Ok(to_hex(&digest))
}

/// Verifies a file's SHA-256 digest against `expected_hex` (case-insensitive).
pub fn verify_sha256(path: &Path, expected_hex: &str) -> Result<String> {
    let expected = expected_hex.trim().to_ascii_lowercase();
    let actual = compute_sha256(path)?;
    if actual != expected {
        return Err(AdmError::ChecksumMismatch { expected, actual });
    }
    Ok(actual)
}

fn to_hex(bytes: &[u8]) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &b in bytes {
        out.push(HEX[(b >> 4) as usize] as char);
        out.push(HEX[(b & 0x0f) as usize] as char);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    #[test]
    fn computes_and_verifies_known_sha256() {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let path = std::env::temp_dir().join(format!("adm_sha256_test_{nanos}.bin"));
        std::fs::write(&path, b"hello arham").unwrap();

        let digest = compute_sha256(&path).unwrap();
        assert_eq!(digest.len(), 64);
        assert!(verify_sha256(&path, &digest.to_ascii_uppercase()).is_ok());
        assert!(matches!(
            verify_sha256(&path, &"0".repeat(64)),
            Err(AdmError::ChecksumMismatch { .. })
        ));

        let _ = std::fs::remove_file(&path);
    }
}
