use std::path::Path;

/// Formats a byte count into human-readable units.
pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    const GB: f64 = 1024.0 * 1024.0 * 1024.0;
    let b = bytes as f64;
    if b >= GB {
        format!("{:.2} GiB", b / GB)
    } else if b >= MB {
        format!("{:.2} MiB", b / MB)
    } else if b >= KB {
        format!("{:.1} KiB", b / KB)
    } else {
        format!("{bytes} B")
    }
}

/// Formats throughput in bytes/sec.
pub fn format_speed(bps: f64) -> String {
    if bps <= 1.0 {
        return "--".to_string();
    }
    const KB: f64 = 1024.0;
    const MB: f64 = 1024.0 * 1024.0;
    if bps >= MB {
        format!("{:.2} MB/s", bps / MB)
    } else if bps >= KB {
        format!("{:.1} KB/s", bps / KB)
    } else {
        format!("{bps:.0} B/s")
    }
}

/// Formats an estimated time remaining in seconds.
pub fn format_eta(secs: Option<f64>) -> String {
    let Some(s) = secs.filter(|v| v.is_finite() && *v >= 0.0) else {
        return "--".to_string();
    };
    let total = s.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let sec = total % 60;
    if h > 0 {
        format!("{h}h {m:02}m")
    } else if m > 0 {
        format!("{m}m {sec:02}s")
    } else {
        format!("{sec}s")
    }
}

/// Parses a human-readable speed limit string (`5M`, `500K`, `1048576`, `0`).
pub fn parse_rate(raw: &str) -> Result<u64, String> {
    let s = raw.trim();
    if s.is_empty() || s == "0" {
        return Ok(0);
    }
    let lower = s.to_ascii_lowercase();
    let (num_str, mult) =
        if let Some(n) = lower.strip_suffix("mb").or_else(|| lower.strip_suffix('m')) {
            (n, 1024u64 * 1024)
        } else if let Some(n) = lower.strip_suffix("kb").or_else(|| lower.strip_suffix('k')) {
            (n, 1024u64)
        } else if let Some(n) = lower.strip_suffix("gb").or_else(|| lower.strip_suffix('g')) {
            (n, 1024u64 * 1024 * 1024)
        } else {
            (lower.as_str(), 1u64)
        };
    let val: f64 = num_str
        .trim()
        .parse()
        .map_err(|_| format!("Invalid speed '{s}' (examples: 0, 500K, 5M)"))?;
    if val < 0.0 {
        return Err("Speed limit cannot be negative".into());
    }
    Ok((val * mult as f64) as u64)
}

/// Opens a downloaded file with the OS default associated application.
pub fn open_file(path: &Path) {
    if !path.exists() {
        return;
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let _ = std::process::Command::new("cmd")
            .args(["/C", "start", ""])
            .arg(path)
            .creation_flags(CREATE_NO_WINDOW)
            .spawn();
    }
    #[cfg(target_os = "macos")]
    {
        let _ = std::process::Command::new("open").arg(path).spawn();
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let _ = std::process::Command::new("xdg-open").arg(path).spawn();
    }
}

/// Opens the containing folder and highlights the file when supported by the OS.
pub fn open_containing_folder(path: &Path) {
    #[cfg(windows)]
    {
        if path.exists() {
            let _ = std::process::Command::new("explorer")
                .arg(format!("/select,{}", path.display()))
                .spawn();
        } else if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("explorer").arg(parent).spawn();
        }
    }
    #[cfg(target_os = "macos")]
    {
        if path.exists() {
            let _ = std::process::Command::new("open")
                .args(["-R", &path.to_string_lossy()])
                .spawn();
        } else if let Some(parent) = path.parent() {
            let _ = std::process::Command::new("open").arg(parent).spawn();
        }
    }
    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let target = if path.is_dir() {
            path
        } else {
            path.parent().unwrap_or(path)
        };
        let _ = std::process::Command::new("xdg-open").arg(target).spawn();
    }
}
