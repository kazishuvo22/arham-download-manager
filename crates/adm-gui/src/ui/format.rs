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

#[cfg(any(windows, test))]
fn normalize_windows_path_str(raw: &str) -> String {
    let stripped = if let Some(unc) = raw.strip_prefix(r"\\?\UNC\") {
        format!(r"\\{unc}")
    } else if let Some(rest) = raw.strip_prefix(r"\\?\") {
        rest.to_string()
    } else {
        raw.to_string()
    };
    stripped.replace('/', r"\")
}

#[cfg(any(windows, test))]
fn format_explorer_select_raw_arg(clean_path: &str) -> String {
    format!("/select,\"{}\"", clean_path.replace('"', ""))
}

#[cfg(windows)]
fn resolve_windows_explorer_path(path: &Path) -> String {
    let resolved = if path.exists() {
        std::fs::canonicalize(path).unwrap_or_else(|_| {
            if path.is_relative() {
                std::env::current_dir()
                    .map(|cwd| cwd.join(path))
                    .unwrap_or_else(|_| path.to_path_buf())
            } else {
                path.to_path_buf()
            }
        })
    } else if path.is_relative() {
        std::env::current_dir()
            .map(|cwd| cwd.join(path))
            .unwrap_or_else(|_| path.to_path_buf())
    } else {
        path.to_path_buf()
    };
    normalize_windows_path_str(&resolved.to_string_lossy())
}

#[cfg(windows)]
fn reveal_file_in_windows_explorer(clean_path: String) {
    std::thread::spawn(move || {
        use std::ffi::c_void;
        use std::os::windows::process::CommandExt;

        const COINIT_APARTMENTTHREADED: u32 = 0x2;

        #[link(name = "ole32")]
        extern "system" {
            fn CoInitializeEx(pv_reserved: *const c_void, dw_co_init: u32) -> i32;
            fn CoUninitialize();
        }

        #[link(name = "shell32")]
        extern "system" {
            fn ILCreateFromPathW(psz_path: *const u16) -> *mut c_void;
            fn ILFree(pidl: *mut c_void);
            fn SHOpenFolderAndSelectItems(
                pidl_folder: *const c_void,
                cidl: u32,
                apidl: *const *const c_void,
                dw_flags: u32,
            ) -> i32;
        }

        let wide: Vec<u16> = clean_path.encode_utf16().chain(Some(0)).collect();
        let mut selected = false;

        // Safety: `wide` is null-terminated UTF-16 valid for the call duration, and any non-null
        // PIDL returned by `ILCreateFromPathW` is released with `ILFree`.
        unsafe {
            let co_hr = CoInitializeEx(std::ptr::null(), COINIT_APARTMENTTHREADED);
            let should_uninit = co_hr >= 0;

            let pidl = ILCreateFromPathW(wide.as_ptr());
            if !pidl.is_null() {
                let hr = SHOpenFolderAndSelectItems(pidl, 0, std::ptr::null(), 0);
                ILFree(pidl);
                selected = hr >= 0;
            }

            if should_uninit {
                CoUninitialize();
            }
        }

        if !selected {
            let _ = std::process::Command::new("explorer.exe")
                .raw_arg(format_explorer_select_raw_arg(&clean_path))
                .spawn();
        }
    });
}

/// Opens the containing folder and highlights the file when supported by the OS.
pub fn open_containing_folder(path: &Path) {
    #[cfg(windows)]
    {
        if path.is_dir() {
            let clean_dir = resolve_windows_explorer_path(path);
            let _ = std::process::Command::new("explorer.exe")
                .arg(&clean_dir)
                .spawn();
        } else if path.exists() {
            let clean_path = resolve_windows_explorer_path(path);
            reveal_file_in_windows_explorer(clean_path);
        } else if let Some(parent) = path.parent() {
            if parent.exists() {
                let clean_parent = resolve_windows_explorer_path(parent);
                let _ = std::process::Command::new("explorer.exe")
                    .arg(&clean_parent)
                    .spawn();
            }
        }
    }
    #[cfg(target_os = "macos")]
    {
        if path.is_dir() {
            let _ = std::process::Command::new("open").arg(path).spawn();
        } else if path.exists() {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_windows_path_strips_verbatim_and_converts_slashes() {
        assert_eq!(
            normalize_windows_path_str(r"\\?\C:\Users\Test User\Downloads/movie file.mkv"),
            r"C:\Users\Test User\Downloads\movie file.mkv"
        );
        assert_eq!(
            normalize_windows_path_str(r"\\?\UNC\server\share/dir/file.zip"),
            r"\\server\share\dir\file.zip"
        );
        assert_eq!(
            normalize_windows_path_str(r"D:/Files/Archive 1.tar.gz"),
            r"D:\Files\Archive 1.tar.gz"
        );
    }

    #[test]
    fn explorer_select_raw_arg_quotes_only_path() {
        assert_eq!(
            format_explorer_select_raw_arg(r"C:\Users\Test User\Downloads\My File (1).mkv"),
            r#"/select,"C:\Users\Test User\Downloads\My File (1).mkv""#
        );
        assert_eq!(
            format_explorer_select_raw_arg(r#"C:\Dir\"Quoted".zip"#),
            r#"/select,"C:\Dir\Quoted.zip""#
        );
    }
}
