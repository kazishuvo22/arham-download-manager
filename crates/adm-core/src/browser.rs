//! Cross-platform browser detection, extension installation checks, and
//! official external extension registration helpers.

use std::path::{Path, PathBuf};

use serde_json::Value;

/// Extension display name as declared in `browser-extension/manifest.json`.
pub const EXTENSION_NAME: &str = "Arham Download Manager";
/// Default Firefox extension ID (`browser_specific_settings.gecko.id`).
pub const FIREFOX_EXTENSION_ID: &str = "arham-download-manager@arham.dev";
/// Reverse-DNS Native Messaging host identifier.
pub const HOST_NAME: &str = "com.arham.download_manager";
/// Packaged Firefox XPI filename expected inside `browser-extension/`.
pub const FIREFOX_XPI_NAME: &str = "arham-download-manager.xpi";

/// Supported desktop browsers for extension integration.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BrowserKind {
    Chrome,
    Edge,
    Brave,
    Firefox,
}

impl BrowserKind {
    pub const ALL: [Self; 4] = [Self::Chrome, Self::Edge, Self::Brave, Self::Firefox];

    pub fn label(self) -> &'static str {
        match self {
            Self::Chrome => "Google Chrome",
            Self::Edge => "Microsoft Edge",
            Self::Brave => "Brave",
            Self::Firefox => "Mozilla Firefox",
        }
    }

    pub fn short_name(self) -> &'static str {
        match self {
            Self::Chrome => "Chrome",
            Self::Edge => "Edge",
            Self::Brave => "Brave",
            Self::Firefox => "Firefox",
        }
    }

    pub fn is_chromium(self) -> bool {
        !matches!(self, Self::Firefox)
    }

    pub fn extensions_page_url(self) -> &'static str {
        match self {
            Self::Chrome => "chrome://extensions",
            Self::Edge => "edge://extensions",
            Self::Brave => "brave://extensions",
            Self::Firefox => "about:debugging#/runtime/this-firefox",
        }
    }
}

/// Detected state of a browser and the Arham Download Manager extension.
#[derive(Debug, Clone)]
pub struct BrowserStatus {
    pub browser: BrowserKind,
    pub installed: bool,
    pub extension_installed: bool,
    pub detected_extension_id: Option<String>,
    pub executable_path: Option<PathBuf>,
}

/// Scans the current user's environment for supported browsers and checks
/// whether the Arham Download Manager extension is already installed.
pub fn scan_browsers() -> Vec<BrowserStatus> {
    BrowserKind::ALL
        .into_iter()
        .map(scan_single_browser)
        .collect()
}

fn scan_single_browser(browser: BrowserKind) -> BrowserStatus {
    let exe = find_browser_executable(browser);
    let profile_root = find_browser_profile_root(browser);
    let installed = exe.is_some() || profile_root.as_ref().is_some_and(|p| p.exists());

    let (extension_installed, detected_extension_id) = if installed {
        match browser {
            BrowserKind::Firefox => {
                let found_in_profile = profile_root
                    .as_deref()
                    .and_then(detect_firefox_extension_in_profiles);
                let found_external = detect_firefox_external_xpi();
                let id = found_in_profile.or(found_external);
                (id.is_some(), id)
            }
            _ => {
                let id = profile_root
                    .as_deref()
                    .and_then(detect_chromium_extension_in_user_data);
                (id.is_some(), id)
            }
        }
    } else {
        (false, None)
    };

    BrowserStatus {
        browser,
        installed,
        extension_installed,
        detected_extension_id,
        executable_path: exe,
    }
}

/// Locates the bundled `browser-extension` directory containing `manifest.json`.
pub fn locate_extension_dir() -> Option<PathBuf> {
    let mut candidates = Vec::new();

    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join("browser-extension"));
            candidates.push(dir.join("../Resources/browser-extension"));
            if let Some(p1) = dir.parent() {
                candidates.push(p1.join("browser-extension"));
                if let Some(p2) = p1.parent() {
                    candidates.push(p2.join("browser-extension"));
                }
            }
        }
    }

    #[cfg(windows)]
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        candidates.push(
            PathBuf::from(local)
                .join("ArhamDownloadManager")
                .join("browser-extension"),
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if let Ok(home) = std::env::var("HOME") {
            candidates.push(
                PathBuf::from(home).join(".local/share/arham-download-manager/browser-extension"),
            );
        }
        candidates.push(PathBuf::from(
            "/usr/share/arham-download-manager/browser-extension",
        ));
    }

    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join("browser-extension"));
    }

    candidates
        .into_iter()
        .find(|p| p.join("manifest.json").is_file())
}

/// Inspects Chromium `User Data` profile directories (`Default`, `Profile *`)
/// for the Arham Download Manager extension and returns its 32-char ID.
pub fn detect_chromium_extension_in_user_data(user_data_dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(user_data_dir).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let name = entry.file_name();
        let name_str = name.to_string_lossy();
        if name_str != "Default" && !name_str.starts_with("Profile ") {
            continue;
        }
        for pref_file in ["Preferences", "Secure Preferences"] {
            let full = path.join(pref_file);
            if let Ok(raw) = std::fs::read_to_string(&full) {
                if let Some(ext_id) = parse_chromium_preferences_for_ext(&raw) {
                    return Some(ext_id);
                }
            }
        }
    }
    None
}

fn parse_chromium_preferences_for_ext(raw_json: &str) -> Option<String> {
    let root: Value = serde_json::from_str(raw_json).ok()?;
    let settings = root.get("extensions")?.get("settings")?.as_object()?;
    for (id, info) in settings {
        if !is_chromium_ext_id(id) {
            continue;
        }
        // State 0 indicates disabled/removed in some Chromium records; skip only
        // explicit state == 0 if location is missing.
        let state = info.get("state").and_then(Value::as_i64);
        if state == Some(0) {
            continue;
        }
        let manifest_name = info
            .get("manifest")
            .and_then(|m| m.get("name"))
            .and_then(Value::as_str);
        let path_matches = info
            .get("path")
            .and_then(Value::as_str)
            .map(|p| {
                let lower = p.replace('\\', "/").to_ascii_lowercase();
                lower.ends_with("/browser-extension") || lower == "browser-extension"
            })
            .unwrap_or(false);

        if manifest_name == Some(EXTENSION_NAME) || path_matches {
            return Some(id.clone());
        }
    }
    None
}

fn is_chromium_ext_id(candidate: &str) -> bool {
    candidate.len() == 32 && candidate.bytes().all(|b| (b'a'..=b'p').contains(&b))
}

/// Inspects Firefox `Profiles` subdirectories for `extensions.json` entries
/// matching `FIREFOX_EXTENSION_ID` or `EXTENSION_NAME`.
pub fn detect_firefox_extension_in_profiles(profiles_dir: &Path) -> Option<String> {
    let entries = std::fs::read_dir(profiles_dir).ok()?;
    for entry in entries.flatten() {
        let ext_json = entry.path().join("extensions.json");
        if let Ok(raw) = std::fs::read_to_string(&ext_json) {
            if let Some(id) = parse_firefox_extensions_json(&raw) {
                return Some(id);
            }
        }
    }
    None
}

fn parse_firefox_extensions_json(raw_json: &str) -> Option<String> {
    let root: Value = serde_json::from_str(raw_json).ok()?;
    let addons = root.get("addons")?.as_array()?;
    for addon in addons {
        let id = addon.get("id").and_then(Value::as_str);
        let name = addon
            .get("defaultLocale")
            .and_then(|l| l.get("name"))
            .and_then(Value::as_str);
        let active = addon.get("active").and_then(Value::as_bool).unwrap_or(true);
        if active && (id == Some(FIREFOX_EXTENSION_ID) || name == Some(EXTENSION_NAME)) {
            return id.map(str::to_string);
        }
    }
    None
}

fn detect_firefox_external_xpi() -> Option<String> {
    #[cfg(windows)]
    {
        if let Ok(out) = std::process::Command::new("reg")
            .args([
                "query",
                r"HKCU\Software\Mozilla\Firefox\Extensions",
                "/v",
                FIREFOX_EXTENSION_ID,
            ])
            .output()
        {
            if out.status.success() {
                let text = String::from_utf8_lossy(&out.stdout);
                if let Some(line) = text.lines().find(|l| l.contains(FIREFOX_EXTENSION_ID)) {
                    if let Some(idx) = line.find("REG_SZ") {
                        let val = line[idx + 6..].trim();
                        if !val.is_empty() && Path::new(val).exists() {
                            return Some(FIREFOX_EXTENSION_ID.to_string());
                        }
                    }
                }
            }
        }
        if let Ok(appdata) = std::env::var("APPDATA") {
            let xpi = PathBuf::from(appdata)
                .join(r"Mozilla\Extensions\{ec8030f7-c20a-464f-9b0e-13a3a9e97384}")
                .join(FIREFOX_XPI_NAME);
            if xpi.is_file() {
                return Some(FIREFOX_EXTENSION_ID.to_string());
            }
        }
    }

    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        let xpi = PathBuf::from(home)
            .join("Library/Application Support/Mozilla/Extensions/{ec8030f7-c20a-464f-9b0e-13a3a9e97384}")
            .join(FIREFOX_XPI_NAME);
        if xpi.is_file() {
            return Some(FIREFOX_EXTENSION_ID.to_string());
        }
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    if let Ok(home) = std::env::var("HOME") {
        let xpi = PathBuf::from(home)
            .join(".mozilla/extensions/{ec8030f7-c20a-464f-9b0e-13a3a9e97384}")
            .join(FIREFOX_XPI_NAME);
        if xpi.is_file() {
            return Some(FIREFOX_EXTENSION_ID.to_string());
        }
    }

    None
}

/// Registers the packaged Firefox `.xpi` for the current user when present inside `ext_dir`.
///
/// Returns `Ok(Some(xpi_path))` when registered, or `Ok(None)` if no `.xpi` file was found.
pub fn register_firefox_extension(ext_dir: &Path) -> Result<Option<PathBuf>, String> {
    let xpi_path = ext_dir.join(FIREFOX_XPI_NAME);
    if !xpi_path.is_file() {
        return Ok(None);
    }

    #[cfg(windows)]
    {
        let status = std::process::Command::new("reg")
            .args([
                "add",
                r"HKCU\Software\Mozilla\Firefox\Extensions",
                "/v",
                FIREFOX_EXTENSION_ID,
                "/t",
                "REG_SZ",
                "/d",
                &xpi_path.to_string_lossy(),
                "/f",
            ])
            .status()
            .map_err(|e| format!("reg add failed for Firefox extension: {e}"))?;
        if status.success() {
            return Ok(Some(xpi_path));
        }
        Err("reg add returned non-zero status for Firefox extension".into())
    }

    #[cfg(not(windows))]
    {
        let home =
            std::env::var("HOME").map_err(|_| "HOME environment variable not set".to_string())?;
        #[cfg(target_os = "macos")]
        let target_dir = PathBuf::from(home).join(
            "Library/Application Support/Mozilla/Extensions/{ec8030f7-c20a-464f-9b0e-13a3a9e97384}",
        );
        #[cfg(all(unix, not(target_os = "macos")))]
        let target_dir =
            PathBuf::from(home).join(".mozilla/extensions/{ec8030f7-c20a-464f-9b0e-13a3a9e97384}");

        std::fs::create_dir_all(&target_dir)
            .map_err(|e| format!("create Firefox extensions dir failed: {e}"))?;
        let dst = target_dir.join(FIREFOX_XPI_NAME);
        std::fs::copy(&xpi_path, &dst).map_err(|e| format!("copy xpi failed: {e}"))?;
        Ok(Some(dst))
    }
}

/// Registers an official store-hosted Chromium extension ID via browser external-extension rules.
pub fn register_chromium_store_extension(
    browser: BrowserKind,
    store_ext_id: &str,
) -> Result<(), String> {
    let trimmed = store_ext_id.trim();
    if !is_chromium_ext_id(trimmed) {
        return Err(format!("invalid Chromium extension ID: '{trimmed}'"));
    }
    let update_url = match browser {
        BrowserKind::Edge => "https://edge.microsoft.com/extensionwebstorebase/v1/crx",
        BrowserKind::Chrome | BrowserKind::Brave => {
            "https://clients2.google.com/service/update2/crx"
        }
        BrowserKind::Firefox => return Err("not a Chromium browser".into()),
    };

    #[cfg(windows)]
    {
        let base = match browser {
            BrowserKind::Chrome => r"HKCU\Software\Google\Chrome\Extensions",
            BrowserKind::Edge => r"HKCU\Software\Microsoft\Edge\Extensions",
            BrowserKind::Brave => r"HKCU\Software\BraveSoftware\Brave-Browser\Extensions",
            BrowserKind::Firefox => unreachable!(),
        };
        let key = format!(r"{base}\{trimmed}");
        let status = std::process::Command::new("reg")
            .args([
                "add",
                &key,
                "/v",
                "update_url",
                "/t",
                "REG_SZ",
                "/d",
                update_url,
                "/f",
            ])
            .status()
            .map_err(|e| format!("reg add failed for {}: {e}", browser.short_name()))?;
        if !status.success() {
            return Err(format!("reg add failed for {}", browser.short_name()));
        }
        Ok(())
    }

    #[cfg(not(windows))]
    {
        let home = std::env::var("HOME").map_err(|_| "HOME not set".to_string())?;
        #[cfg(target_os = "macos")]
        let dir = match browser {
            BrowserKind::Chrome => PathBuf::from(home)
                .join("Library/Application Support/Google/Chrome/External Extensions"),
            BrowserKind::Edge => PathBuf::from(home)
                .join("Library/Application Support/Microsoft Edge/External Extensions"),
            BrowserKind::Brave => PathBuf::from(home).join(
                "Library/Application Support/BraveSoftware/Brave-Browser/External Extensions",
            ),
            BrowserKind::Firefox => unreachable!(),
        };
        #[cfg(all(unix, not(target_os = "macos")))]
        let dir = match browser {
            BrowserKind::Chrome => {
                PathBuf::from(home).join(".config/google-chrome/External Extensions")
            }
            BrowserKind::Edge => {
                PathBuf::from(home).join(".config/microsoft-edge/External Extensions")
            }
            BrowserKind::Brave => {
                PathBuf::from(home).join(".config/BraveSoftware/Brave-Browser/External Extensions")
            }
            BrowserKind::Firefox => unreachable!(),
        };
        std::fs::create_dir_all(&dir).map_err(|e| format!("mkdir failed: {e}"))?;
        let json = serde_json::json!({ "external_update_url": update_url });
        let out = dir.join(format!("{trimmed}.json"));
        std::fs::write(out, json.to_string()).map_err(|e| format!("write failed: {e}"))?;
        Ok(())
    }
}

/// Removes external Firefox extension registration for the current user.
pub fn unregister_firefox_extension() {
    #[cfg(windows)]
    {
        let _ = std::process::Command::new("reg")
            .args([
                "delete",
                r"HKCU\Software\Mozilla\Firefox\Extensions",
                "/v",
                FIREFOX_EXTENSION_ID,
                "/f",
            ])
            .status();
        if let Ok(appdata) = std::env::var("APPDATA") {
            let _ = std::fs::remove_file(
                PathBuf::from(appdata)
                    .join(r"Mozilla\Extensions\{ec8030f7-c20a-464f-9b0e-13a3a9e97384}")
                    .join(FIREFOX_XPI_NAME),
            );
        }
    }

    #[cfg(target_os = "macos")]
    if let Ok(home) = std::env::var("HOME") {
        let _ = std::fs::remove_file(
            PathBuf::from(home)
                .join("Library/Application Support/Mozilla/Extensions/{ec8030f7-c20a-464f-9b0e-13a3a9e97384}")
                .join(FIREFOX_XPI_NAME),
        );
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    if let Ok(home) = std::env::var("HOME") {
        let _ = std::fs::remove_file(
            PathBuf::from(home)
                .join(".mozilla/extensions/{ec8030f7-c20a-464f-9b0e-13a3a9e97384}")
                .join(FIREFOX_XPI_NAME),
        );
    }
}

/// Opens the browser's extensions/add-ons management page directly in that browser.
pub fn open_browser_extensions_page(status: &BrowserStatus) -> Result<(), String> {
    let url = status.browser.extensions_page_url();
    if let Some(ref exe) = status.executable_path {
        std::process::Command::new(exe)
            .arg(url)
            .spawn()
            .map_err(|e| format!("failed to launch {}: {e}", status.browser.label()))?;
        return Ok(());
    }

    #[cfg(windows)]
    {
        std::process::Command::new("cmd")
            .args(["/C", "start", "", url])
            .spawn()
            .map_err(|e| format!("failed to open {url}: {e}"))?;
        Ok(())
    }

    #[cfg(target_os = "macos")]
    {
        std::process::Command::new("open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("failed to open {url}: {e}"))?;
        Ok(())
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .map_err(|e| format!("failed to open {url}: {e}"))?;
        Ok(())
    }
}

fn find_browser_profile_root(browser: BrowserKind) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if browser == BrowserKind::Firefox {
            let appdata = std::env::var("APPDATA").ok()?;
            return Some(PathBuf::from(appdata).join(r"Mozilla\Firefox\Profiles"));
        }
        let local = std::env::var("LOCALAPPDATA").ok()?;
        let rel = match browser {
            BrowserKind::Chrome => r"Google\Chrome\User Data",
            BrowserKind::Edge => r"Microsoft\Edge\User Data",
            BrowserKind::Brave => r"BraveSoftware\Brave-Browser\User Data",
            BrowserKind::Firefox => unreachable!(),
        };
        Some(PathBuf::from(local).join(rel))
    }

    #[cfg(target_os = "macos")]
    {
        let home = std::env::var("HOME").ok()?;
        let rel = match browser {
            BrowserKind::Chrome => "Library/Application Support/Google/Chrome",
            BrowserKind::Edge => "Library/Application Support/Microsoft Edge",
            BrowserKind::Brave => "Library/Application Support/BraveSoftware/Brave-Browser",
            BrowserKind::Firefox => "Library/Application Support/Firefox/Profiles",
        };
        Some(PathBuf::from(home).join(rel))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let home = std::env::var("HOME").ok()?;
        let rel = match browser {
            BrowserKind::Chrome => ".config/google-chrome",
            BrowserKind::Edge => ".config/microsoft-edge",
            BrowserKind::Brave => ".config/BraveSoftware/Brave-Browser",
            BrowserKind::Firefox => ".mozilla/firefox",
        };
        Some(PathBuf::from(home).join(rel))
    }
}

fn find_browser_executable(browser: BrowserKind) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let mut candidates = Vec::new();
        let pf = std::env::var("ProgramFiles").ok();
        let pf86 = std::env::var("ProgramFiles(x86)").ok();
        let local = std::env::var("LOCALAPPDATA").ok();

        let rel = match browser {
            BrowserKind::Chrome => r"Google\Chrome\Application\chrome.exe",
            BrowserKind::Edge => r"Microsoft\Edge\Application\msedge.exe",
            BrowserKind::Brave => r"BraveSoftware\Brave-Browser\Application\brave.exe",
            BrowserKind::Firefox => r"Mozilla Firefox\firefox.exe",
        };

        for root in [pf, pf86, local].into_iter().flatten() {
            candidates.push(PathBuf::from(root).join(rel));
        }
        candidates.into_iter().find(|p| p.is_file())
    }

    #[cfg(target_os = "macos")]
    {
        let rel = match browser {
            BrowserKind::Chrome => "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            BrowserKind::Edge => "/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
            BrowserKind::Brave => "/Applications/Brave Browser.app/Contents/MacOS/Brave Browser",
            BrowserKind::Firefox => "/Applications/Firefox.app/Contents/MacOS/firefox",
        };
        let p = PathBuf::from(rel);
        p.is_file().then_some(p)
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let bins: &[&str] = match browser {
            BrowserKind::Chrome => &["/usr/bin/google-chrome", "/usr/bin/chromium"],
            BrowserKind::Edge => &["/usr/bin/microsoft-edge"],
            BrowserKind::Brave => &["/usr/bin/brave-browser"],
            BrowserKind::Firefox => &["/usr/bin/firefox"],
        };
        bins.iter().map(PathBuf::from).find(|p| p.is_file())
    }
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
        let d = std::env::temp_dir().join(format!("adm_browser_{tag}_{nanos}"));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn detects_chromium_extension_from_preferences_json() {
        let root = temp_dir("chrome");
        let default_prof = root.join("Default");
        std::fs::create_dir_all(&default_prof).unwrap();
        let ext_id = "abcdefghijklmnopabcdefghijklmnop";
        let prefs = format!(
            r#"{{
              "extensions": {{
                "settings": {{
                  "{ext_id}": {{
                    "state": 1,
                    "path": "C:\\Users\\test\\ArhamDownloadManager\\browser-extension",
                    "manifest": {{ "name": "Arham Download Manager" }}
                  }}
                }}
              }}
            }}"#
        );
        std::fs::write(default_prof.join("Preferences"), prefs).unwrap();

        assert_eq!(
            detect_chromium_extension_in_user_data(&root).as_deref(),
            Some(ext_id)
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn detects_firefox_extension_from_extensions_json() {
        let root = temp_dir("firefox");
        let prof = root.join("abcd1234.default-release");
        std::fs::create_dir_all(&prof).unwrap();
        let json = r#"{
          "addons": [
            {
              "id": "arham-download-manager@arham.dev",
              "active": true,
              "defaultLocale": { "name": "Arham Download Manager" }
            }
          ]
        }"#;
        std::fs::write(prof.join("extensions.json"), json).unwrap();

        assert_eq!(
            detect_firefox_extension_in_profiles(&root).as_deref(),
            Some(FIREFOX_EXTENSION_ID)
        );
        let _ = std::fs::remove_dir_all(&root);
    }
}
