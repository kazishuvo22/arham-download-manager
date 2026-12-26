use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(750);

const DOWNLOAD_EXTENSIONS: &[&str] = &[
    ".zip",
    ".7z",
    ".rar",
    ".tar",
    ".gz",
    ".bz2",
    ".xz",
    ".zst",
    ".iso",
    ".exe",
    ".msi",
    ".dmg",
    ".pkg",
    ".deb",
    ".rpm",
    ".appimage",
    ".apk",
    ".pdf",
    ".mp4",
    ".mkv",
    ".webm",
    ".mov",
    ".mp3",
    ".flac",
    ".wav",
    ".bin",
];

/// Opt-in clipboard URL watcher that surfaces newly copied downloadable HTTP/HTTPS links.
pub struct ClipboardWatcher {
    pub enabled: bool,
    last_seen: String,
    last_poll: Instant,
}

impl ClipboardWatcher {
    pub fn new(enabled: bool) -> Self {
        Self {
            enabled,
            last_seen: String::new(),
            last_poll: Instant::now() - POLL_INTERVAL,
        }
    }

    /// Polls the system clipboard at most once every 750 ms when enabled.
    ///
    /// Returns `Some(url)` when a new downloadable HTTP/HTTPS URL is detected.
    pub fn poll(&mut self) -> Option<String> {
        if !self.enabled || self.last_poll.elapsed() < POLL_INTERVAL {
            return None;
        }
        self.last_poll = Instant::now();

        let mut clipboard = arboard::Clipboard::new().ok()?;
        let text = clipboard.get_text().ok()?;
        let trimmed = text.trim();

        if trimmed.is_empty() || trimmed == self.last_seen {
            return None;
        }
        self.last_seen = trimmed.to_string();

        if is_downloadable_url(trimmed) {
            Some(trimmed.to_string())
        } else {
            None
        }
    }
}

fn is_downloadable_url(candidate: &str) -> bool {
    if !candidate.starts_with("http://") && !candidate.starts_with("https://") {
        return false;
    }
    if candidate.contains(char::is_whitespace) {
        return false;
    }
    let path_part = candidate
        .split('?')
        .next()
        .unwrap_or(candidate)
        .split('#')
        .next()
        .unwrap_or(candidate)
        .to_ascii_lowercase();
    DOWNLOAD_EXTENSIONS
        .iter()
        .any(|ext| path_part.ends_with(ext))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_downloadable_urls_only() {
        assert!(is_downloadable_url("https://example.com/archive.zip"));
        assert!(is_downloadable_url(
            "http://example.com/app.AppImage?token=123"
        ));
        assert!(is_downloadable_url(
            "https://cdn.example.com/video.MP4#t=10"
        ));
        assert!(!is_downloadable_url("https://example.com/index.html"));
        assert!(!is_downloadable_url("ftp://example.com/file.zip"));
        assert!(!is_downloadable_url("not a url .zip"));
    }
}
