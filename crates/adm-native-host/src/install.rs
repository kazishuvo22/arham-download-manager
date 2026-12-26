use std::path::{Path, PathBuf};

use serde::Serialize;

/// Reverse-DNS Native Messaging host identifier shared with the browser extension.
pub const HOST_NAME: &str = "com.arham.download_manager";
/// Default Firefox extension ID (`browser_specific_settings.gecko.id`).
pub const DEFAULT_FIREFOX_EXT_ID: &str = "arham-download-manager@arham.dev";

#[derive(Serialize)]
struct ChromiumManifest<'a> {
    name: &'a str,
    description: &'a str,
    path: String,
    #[serde(rename = "type")]
    host_type: &'a str,
    allowed_origins: Vec<String>,
}

#[derive(Serialize)]
struct FirefoxManifest<'a> {
    name: &'a str,
    description: &'a str,
    path: String,
    #[serde(rename = "type")]
    host_type: &'a str,
    allowed_extensions: Vec<String>,
}

pub fn build_chromium_manifest_json(host_exe: &Path, chrome_ext_id: Option<&str>) -> String {
    let origin_id = chrome_ext_id
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or("*");
    let origins = if origin_id == "*" {
        vec!["chrome-extension://aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa/".into()]
    } else {
        vec![format!("chrome-extension://{origin_id}/")]
    };
    let manifest = ChromiumManifest {
        name: HOST_NAME,
        description: "Arham Download Manager Native Messaging Host",
        path: host_exe.to_string_lossy().into_owned(),
        host_type: "stdio",
        allowed_origins: origins,
    };
    serde_json::to_string_pretty(&manifest).expect("manifest serializes cleanly")
}

pub fn build_firefox_manifest_json(host_exe: &Path, firefox_ext_id: &str) -> String {
    let manifest = FirefoxManifest {
        name: HOST_NAME,
        description: "Arham Download Manager Native Messaging Host",
        path: host_exe.to_string_lossy().into_owned(),
        host_type: "stdio",
        allowed_extensions: vec![firefox_ext_id.to_string()],
    };
    serde_json::to_string_pretty(&manifest).expect("manifest serializes cleanly")
}

fn manifest_base_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(app_data) = std::env::var("LOCALAPPDATA") {
        return PathBuf::from(app_data)
            .join("ArhamDownloadManager")
            .join("native-host");
    }

    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join("Library")
            .join("Application Support")
            .join("ArhamDownloadManager")
            .join("native-host");
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home)
            .join(".local")
            .join("share")
            .join("arham-download-manager")
            .join("native-host");
    }

    PathBuf::from(".adm-native-host")
}

/// Writes Chromium & Firefox manifests and registers them for the current user.
pub fn install_native_host(
    host_exe: &Path,
    chrome_ext_id: Option<&str>,
    firefox_ext_id: &str,
) -> Result<Vec<String>, String> {
    let base = manifest_base_dir();
    std::fs::create_dir_all(&base).map_err(|e| format!("create dir failed: {e}"))?;

    let chromium_path = base.join(format!("{HOST_NAME}.chromium.json"));
    let firefox_path = base.join(format!("{HOST_NAME}.firefox.json"));

    std::fs::write(
        &chromium_path,
        build_chromium_manifest_json(host_exe, chrome_ext_id),
    )
    .map_err(|e| format!("write chromium manifest failed: {e}"))?;
    std::fs::write(
        &firefox_path,
        build_firefox_manifest_json(host_exe, firefox_ext_id),
    )
    .map_err(|e| format!("write firefox manifest failed: {e}"))?;

    let mut installed = Vec::new();

    #[cfg(windows)]
    {
        let keys = [
            (
                "Chrome",
                format!(r"HKCU\Software\Google\Chrome\NativeMessagingHosts\{HOST_NAME}"),
                &chromium_path,
            ),
            (
                "Edge",
                format!(r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts\{HOST_NAME}"),
                &chromium_path,
            ),
            (
                "Brave",
                format!(
                    r"HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\{HOST_NAME}"
                ),
                &chromium_path,
            ),
            (
                "Firefox",
                format!(r"HKCU\Software\Mozilla\NativeMessagingHosts\{HOST_NAME}"),
                &firefox_path,
            ),
        ];

        for (browser, key, manifest_file) in keys {
            let status = std::process::Command::new("reg")
                .args([
                    "add",
                    &key,
                    "/ve",
                    "/t",
                    "REG_SZ",
                    "/d",
                    &manifest_file.to_string_lossy(),
                    "/f",
                ])
                .status()
                .map_err(|e| format!("reg add failed for {browser}: {e}"))?;
            if status.success() {
                installed.push(format!("{browser} ({key})"));
            }
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let home = PathBuf::from(home);
            #[cfg(target_os = "macos")]
            let targets = vec![
                (
                    "Chrome",
                    home.join("Library/Application Support/Google/Chrome/NativeMessagingHosts"),
                    &chromium_path,
                ),
                (
                    "Edge",
                    home.join("Library/Application Support/Microsoft Edge/NativeMessagingHosts"),
                    &chromium_path,
                ),
                (
                    "Brave",
                    home.join(
                        "Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts",
                    ),
                    &chromium_path,
                ),
                (
                    "Firefox",
                    home.join("Library/Application Support/Mozilla/NativeMessagingHosts"),
                    &firefox_path,
                ),
            ];

            #[cfg(all(unix, not(target_os = "macos")))]
            let targets = vec![
                (
                    "Chrome",
                    home.join(".config/google-chrome/NativeMessagingHosts"),
                    &chromium_path,
                ),
                (
                    "Chromium",
                    home.join(".config/chromium/NativeMessagingHosts"),
                    &chromium_path,
                ),
                (
                    "Brave",
                    home.join(".config/BraveSoftware/Brave-Browser/NativeMessagingHosts"),
                    &chromium_path,
                ),
                (
                    "Firefox",
                    home.join(".mozilla/native-messaging-hosts"),
                    &firefox_path,
                ),
            ];

            for (browser, dir, src) in targets {
                if std::fs::create_dir_all(&dir).is_ok() {
                    let dst = dir.join(format!("{HOST_NAME}.json"));
                    if std::fs::copy(src, &dst).is_ok() {
                        installed.push(format!("{browser} ({})", dst.display()));
                    }
                }
            }
        }
    }

    Ok(installed)
}

/// Removes Native Messaging host manifests and browser registrations for the current user.
pub fn uninstall_native_host() -> Result<(), String> {
    let base = manifest_base_dir();
    let _ = std::fs::remove_file(base.join(format!("{HOST_NAME}.chromium.json")));
    let _ = std::fs::remove_file(base.join(format!("{HOST_NAME}.firefox.json")));

    #[cfg(windows)]
    {
        for key in [
            format!(r"HKCU\Software\Google\Chrome\NativeMessagingHosts\{HOST_NAME}"),
            format!(r"HKCU\Software\Microsoft\Edge\NativeMessagingHosts\{HOST_NAME}"),
            format!(r"HKCU\Software\BraveSoftware\Brave-Browser\NativeMessagingHosts\{HOST_NAME}"),
            format!(r"HKCU\Software\Mozilla\NativeMessagingHosts\{HOST_NAME}"),
        ] {
            let _ = std::process::Command::new("reg")
                .args(["delete", &key, "/f"])
                .status();
        }
    }

    #[cfg(not(windows))]
    {
        if let Ok(home) = std::env::var("HOME") {
            let home = PathBuf::from(home);
            #[cfg(target_os = "macos")]
            let dirs = [
                "Library/Application Support/Google/Chrome/NativeMessagingHosts",
                "Library/Application Support/Microsoft Edge/NativeMessagingHosts",
                "Library/Application Support/BraveSoftware/Brave-Browser/NativeMessagingHosts",
                "Library/Application Support/Mozilla/NativeMessagingHosts",
            ];
            #[cfg(all(unix, not(target_os = "macos")))]
            let dirs = [
                ".config/google-chrome/NativeMessagingHosts",
                ".config/chromium/NativeMessagingHosts",
                ".config/BraveSoftware/Brave-Browser/NativeMessagingHosts",
                ".mozilla/native-messaging-hosts",
            ];
            for rel in dirs {
                let _ = std::fs::remove_file(home.join(rel).join(format!("{HOST_NAME}.json")));
            }
        }
    }

    Ok(())
}
