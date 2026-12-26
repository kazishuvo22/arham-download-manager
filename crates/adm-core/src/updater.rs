//! Lightweight GitHub Releases update checker, downloader, SHA-256 verifier, and installer handoff.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::Deserialize;

use crate::verifier::verify_sha256;

pub const GITHUB_REPO: &str = "kazishuvo22/arham-download-manager";
pub const LATEST_RELEASE_API: &str =
    "https://api.github.com/repos/kazishuvo22/arham-download-manager/releases/latest";
pub const RELEASES_PAGE_URL: &str =
    "https://github.com/kazishuvo22/arham-download-manager/releases/latest";

const REQUEST_TIMEOUT: Duration = Duration::from_secs(12);
const DOWNLOAD_TIMEOUT: Duration = Duration::from_secs(300);

/// Metadata describing a newer release available for the current platform.
#[derive(Debug, Clone)]
pub struct ReleaseUpdate {
    pub current_version: String,
    pub latest_version: String,
    pub tag_name: String,
    pub release_name: String,
    pub release_notes: String,
    pub html_url: String,
    pub asset_name: String,
    pub asset_url: String,
    pub asset_size: u64,
    pub checksums_url: Option<String>,
}

/// Result of applying a downloaded update package.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplyOutcome {
    /// An external silent updater or in-place binary replacement was started; exit now to finish.
    RestartRequired,
    /// An installer package or archive was opened with the OS handler for user completion.
    OpenedInstaller(PathBuf),
}

#[derive(Debug, Deserialize)]
struct GithubRelease {
    tag_name: String,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    body: Option<String>,
    #[serde(default)]
    html_url: Option<String>,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
    #[serde(default)]
    assets: Vec<GithubAsset>,
}

#[derive(Debug, Clone, Deserialize)]
struct GithubAsset {
    name: String,
    browser_download_url: String,
    #[serde(default)]
    size: u64,
}

/// Parses a semantic version string (`v0.2.0`, `0.2.0-beta.1`, etc.).
/// Returns `(major, minor, patch, is_prerelease)`.
pub fn parse_semver(raw: &str) -> Option<(u64, u64, u64, bool)> {
    let trimmed = raw
        .trim()
        .strip_prefix('v')
        .or_else(|| raw.trim().strip_prefix('V'))
        .unwrap_or_else(|| raw.trim());
    let (core, has_pre) = match trimmed.split_once('-') {
        Some((c, _)) => (c, true),
        None => (trimmed, false),
    };
    let core = core.split_once('+').map(|(c, _)| c).unwrap_or(core);
    let mut parts = core.split('.');
    let major = parts.next()?.parse::<u64>().ok()?;
    let minor = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    let patch = parts.next().unwrap_or("0").parse::<u64>().ok()?;
    Some((major, minor, patch, has_pre))
}

/// Returns `true` if `latest` represents a strictly newer version than `current`.
pub fn is_newer_version(current: &str, latest: &str) -> bool {
    let (Some((cm, cn, cp, cpre)), Some((lm, ln, lp, lpre))) =
        (parse_semver(current), parse_semver(latest))
    else {
        return false;
    };
    match (lm, ln, lp).cmp(&(cm, cn, cp)) {
        std::cmp::Ordering::Greater => true,
        std::cmp::Ordering::Less => false,
        std::cmp::Ordering::Equal => cpre && !lpre,
    }
}

/// Extracts the 64-character hex SHA-256 digest matching `asset_name` from `SHA256SUMS.txt`.
pub fn parse_sha256_for_asset(checksums_text: &str, asset_name: &str) -> Option<String> {
    let target = asset_name.trim().to_ascii_lowercase();
    for line in checksums_text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let mut parts = line.splitn(2, char::is_whitespace);
        let hash = parts.next()?.trim();
        let file_part = parts
            .next()?
            .trim()
            .trim_start_matches('*')
            .trim_start_matches("./");
        let file_leaf = file_part.rsplit(['/', '\\']).next().unwrap_or(file_part);
        if hash.len() == 64
            && hash.bytes().all(|b| b.is_ascii_hexdigit())
            && file_leaf.to_ascii_lowercase() == target
        {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

fn select_platform_asset<'a>(
    assets: &'a [GithubAsset],
    os: &str,
    arch: &str,
) -> Option<&'a GithubAsset> {
    match os {
        "windows" => assets
            .iter()
            .find(|a| a.name.ends_with("-Setup.exe"))
            .or_else(|| assets.iter().find(|a| a.name.ends_with("-windows-x64.zip"))),
        "macos" => {
            let needle = if arch == "aarch64" {
                "macos-arm64"
            } else {
                "macos-x64"
            };
            assets
                .iter()
                .find(|a| a.name.contains(needle) && a.name.ends_with(".dmg"))
                .or_else(|| {
                    assets
                        .iter()
                        .find(|a| a.name.contains(needle) && a.name.ends_with(".tar.gz"))
                })
        }
        "linux" => assets
            .iter()
            .find(|a| a.name.ends_with("-linux-x64.tar.gz"))
            .or_else(|| assets.iter().find(|a| a.name.ends_with(".deb"))),
        _ => None,
    }
}

/// Checks GitHub Releases for a newer version matching the current OS and architecture.
pub async fn check_for_update() -> Result<Option<ReleaseUpdate>, String> {
    check_for_update_from_url(LATEST_RELEASE_API, crate::VERSION).await
}

/// Checks a GitHub Releases-compatible JSON endpoint for a version newer than `current_version`.
pub async fn check_for_update_from_url(
    api_url: &str,
    current_version: &str,
) -> Result<Option<ReleaseUpdate>, String> {
    let client = reqwest::Client::builder()
        .timeout(REQUEST_TIMEOUT)
        .user_agent(format!("ArhamDownloadManager/{current_version}"))
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    let resp = client
        .get(api_url)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .map_err(|e| format!("Failed to reach update server: {e}"))?;

    if !resp.status().is_success() {
        return Err(format!("Update server returned HTTP {}", resp.status()));
    }

    let bytes = resp
        .bytes()
        .await
        .map_err(|e| format!("Failed to read update metadata: {e}"))?;
    let release: GithubRelease = serde_json::from_slice(&bytes)
        .map_err(|e| format!("Failed to parse release metadata: {e}"))?;

    if release.draft || release.prerelease {
        return Ok(None);
    }

    if !is_newer_version(current_version, &release.tag_name) {
        return Ok(None);
    }

    let Some(asset) = select_platform_asset(
        &release.assets,
        std::env::consts::OS,
        std::env::consts::ARCH,
    ) else {
        return Ok(None);
    };

    let checksums_url = release
        .assets
        .iter()
        .find(|a| a.name.eq_ignore_ascii_case("SHA256SUMS.txt"))
        .map(|a| a.browser_download_url.clone());

    let latest_version = release
        .tag_name
        .trim()
        .strip_prefix('v')
        .or_else(|| release.tag_name.trim().strip_prefix('V'))
        .unwrap_or(release.tag_name.trim())
        .to_string();

    Ok(Some(ReleaseUpdate {
        current_version: current_version.to_string(),
        latest_version: latest_version.clone(),
        tag_name: release.tag_name,
        release_name: release
            .name
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| format!("Arham Download Manager v{latest_version}")),
        release_notes: release.body.unwrap_or_default(),
        html_url: release
            .html_url
            .filter(|s| !s.trim().is_empty())
            .unwrap_or_else(|| RELEASES_PAGE_URL.to_string()),
        asset_name: asset.name.clone(),
        asset_url: asset.browser_download_url.clone(),
        asset_size: asset.size,
        checksums_url,
    }))
}

/// Streams the update artifact to `dest_dir` and verifies SHA-256 when `SHA256SUMS.txt` is present.
pub async fn download_and_verify_update<F>(
    update: &ReleaseUpdate,
    dest_dir: &Path,
    mut on_progress: F,
) -> Result<PathBuf, String>
where
    F: FnMut(u64, u64) + Send,
{
    std::fs::create_dir_all(dest_dir)
        .map_err(|e| format!("Failed to create update directory: {e}"))?;

    let client = reqwest::Client::builder()
        .timeout(DOWNLOAD_TIMEOUT)
        .user_agent(format!("ArhamDownloadManager/{}", update.current_version))
        .build()
        .map_err(|e| format!("Failed to initialize HTTP client: {e}"))?;

    let expected_sha256 = if let Some(ref sums_url) = update.checksums_url {
        match client.get(sums_url).send().await {
            Ok(resp) if resp.status().is_success() => resp
                .bytes()
                .await
                .ok()
                .and_then(|b| std::str::from_utf8(&b).ok().map(ToString::to_string))
                .and_then(|txt| parse_sha256_for_asset(&txt, &update.asset_name)),
            _ => None,
        }
    } else {
        None
    };

    let mut resp = client
        .get(&update.asset_url)
        .send()
        .await
        .map_err(|e| format!("Failed to download update: {e}"))?;
    if !resp.status().is_success() {
        return Err(format!("Download failed with HTTP {}", resp.status()));
    }

    let total = resp.content_length().unwrap_or(update.asset_size);
    let dest_path = dest_dir.join(&update.asset_name);
    let tmp_path = dest_dir.join(format!("{}.part", update.asset_name));

    let mut file = std::fs::File::create(&tmp_path)
        .map_err(|e| format!("Failed to create temporary update file: {e}"))?;
    let mut downloaded = 0u64;
    on_progress(0, total);

    while let Some(chunk) = resp
        .chunk()
        .await
        .map_err(|e| format!("Interrupted while downloading update: {e}"))?
    {
        file.write_all(&chunk)
            .map_err(|e| format!("Failed to write update data: {e}"))?;
        downloaded = downloaded.saturating_add(chunk.len() as u64);
        on_progress(downloaded, total.max(downloaded));
    }
    file.flush()
        .map_err(|e| format!("Failed to flush update file: {e}"))?;
    drop(file);

    if let Some(ref expected) = expected_sha256 {
        if let Err(e) = verify_sha256(&tmp_path, expected) {
            let _ = std::fs::remove_file(&tmp_path);
            return Err(format!(
                "Downloaded update failed SHA-256 integrity verification: {e}"
            ));
        }
    }

    if dest_path.exists() {
        let _ = std::fs::remove_file(&dest_path);
    }
    std::fs::rename(&tmp_path, &dest_path)
        .map_err(|e| format!("Failed to finalize update file: {e}"))?;

    Ok(dest_path)
}

/// Applies or launches a verified update package for the current operating system.
pub fn apply_downloaded_update(
    downloaded_path: &Path,
    current_exe: &Path,
) -> Result<ApplyOutcome, String> {
    let ext = downloaded_path
        .extension()
        .and_then(|s| s.to_str())
        .map(|s| s.to_ascii_lowercase())
        .unwrap_or_default();

    #[cfg(windows)]
    {
        let _ = current_exe;
        if ext == "exe" {
            let install_dir = current_exe
                .parent()
                .map(Path::to_path_buf)
                .unwrap_or_else(|| PathBuf::from("."));
            let pid = std::process::id().to_string();
            std::process::Command::new(downloaded_path)
                .args([
                    "--silent",
                    "--dir",
                    &install_dir.to_string_lossy(),
                    "--wait-pid",
                    &pid,
                    "--relaunch",
                ])
                .spawn()
                .map_err(|e| format!("Failed to start updater installer: {e}"))?;
            return Ok(ApplyOutcome::RestartRequired);
        }
        std::process::Command::new("cmd")
            .args(["/C", "start", "", &downloaded_path.to_string_lossy()])
            .spawn()
            .map_err(|e| format!("Failed to open update package: {e}"))?;
        Ok(ApplyOutcome::OpenedInstaller(downloaded_path.to_path_buf()))
    }

    #[cfg(target_os = "macos")]
    {
        let _ = (current_exe, ext);
        std::process::Command::new("open")
            .arg(downloaded_path)
            .spawn()
            .map_err(|e| format!("Failed to open macOS update package: {e}"))?;
        Ok(ApplyOutcome::OpenedInstaller(downloaded_path.to_path_buf()))
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        if downloaded_path
            .file_name()
            .and_then(|s| s.to_str())
            .is_some_and(|n| n.ends_with(".tar.gz"))
        {
            if let Some(install_dir) = current_exe.parent() {
                let stage =
                    std::env::temp_dir().join(format!("adm-update-stage-{}", std::process::id()));
                let _ = std::fs::remove_dir_all(&stage);
                std::fs::create_dir_all(&stage)
                    .map_err(|e| format!("Failed to create staging directory: {e}"))?;
                let status = std::process::Command::new("tar")
                    .args([
                        "-xzf",
                        &downloaded_path.to_string_lossy(),
                        "-C",
                        &stage.to_string_lossy(),
                    ])
                    .status()
                    .map_err(|e| format!("Failed to extract update archive: {e}"))?;
                if status.success() {
                    let candidate_dir = find_extracted_bin_dir(&stage).unwrap_or(stage.clone());
                    let mut replaced_gui = false;
                    for bin in ["adm-gui", "adm", "adm-native-host"] {
                        let src = candidate_dir.join(bin);
                        let dst = install_dir.join(bin);
                        if src.exists() && std::fs::copy(&src, &dst).is_ok() && bin == "adm-gui" {
                            replaced_gui = true;
                        }
                    }
                    let _ = std::fs::remove_dir_all(&stage);
                    if replaced_gui {
                        let _ = std::process::Command::new(install_dir.join("adm-gui")).spawn();
                        return Ok(ApplyOutcome::RestartRequired);
                    }
                }
            }
        }
        let _ = ext;
        std::process::Command::new("xdg-open")
            .arg(downloaded_path)
            .spawn()
            .map_err(|e| format!("Failed to open update package: {e}"))?;
        Ok(ApplyOutcome::OpenedInstaller(downloaded_path.to_path_buf()))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn find_extracted_bin_dir(stage: &Path) -> Option<PathBuf> {
    if stage.join("adm-gui").exists() {
        return Some(stage.to_path_buf());
    }
    let entries = std::fs::read_dir(stage).ok()?;
    for entry in entries.flatten() {
        let path = entry.path();
        if path.is_dir() && path.join("adm-gui").exists() {
            return Some(path);
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn semver_comparison_handles_prefixes_and_prereleases() {
        assert!(is_newer_version("0.1.0", "0.2.0"));
        assert!(is_newer_version("0.1.0", "v0.1.1"));
        assert!(is_newer_version("0.1.0", "V1.0.0"));
        assert!(is_newer_version("1.0.0-beta.1", "1.0.0"));
        assert!(!is_newer_version("0.1.0", "0.1.0"));
        assert!(!is_newer_version("0.2.0", "v0.1.9"));
        assert!(!is_newer_version("1.0.0", "1.0.0-rc.1"));
        assert!(!is_newer_version("0.1.0", "not-a-version"));
    }

    #[test]
    fn parses_sha256sums_for_matching_asset() {
        let digest_a = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";
        let digest_b = "fedcba9876543210fedcba9876543210fedcba9876543210fedcba9876543210";
        let txt = format!(
            "# release checksums\n{digest_a}  ArhamDownloadManager-0.2.0-Setup.exe\n{digest_b} *./arham-download-manager-0.2.0-linux-x64.tar.gz\n"
        );
        assert_eq!(
            parse_sha256_for_asset(&txt, "ArhamDownloadManager-0.2.0-Setup.exe").as_deref(),
            Some(digest_a)
        );
        assert_eq!(
            parse_sha256_for_asset(&txt, "arham-download-manager-0.2.0-linux-x64.tar.gz")
                .as_deref(),
            Some(digest_b)
        );
        assert_eq!(parse_sha256_for_asset(&txt, "missing.exe"), None);
    }

    #[test]
    fn selects_expected_asset_per_platform() {
        let assets = vec![
            GithubAsset {
                name: "arham-download-manager-0.2.0-windows-x64.zip".into(),
                browser_download_url: "https://example.com/win.zip".into(),
                size: 10,
            },
            GithubAsset {
                name: "ArhamDownloadManager-0.2.0-Setup.exe".into(),
                browser_download_url: "https://example.com/setup.exe".into(),
                size: 20,
            },
            GithubAsset {
                name: "arham-download-manager-0.2.0-macos-arm64.dmg".into(),
                browser_download_url: "https://example.com/mac-arm64.dmg".into(),
                size: 30,
            },
            GithubAsset {
                name: "arham-download-manager-0.2.0-linux-x64.tar.gz".into(),
                browser_download_url: "https://example.com/linux.tar.gz".into(),
                size: 40,
            },
            GithubAsset {
                name: "arham-download-manager-0.2.0-linux-x64.deb".into(),
                browser_download_url: "https://example.com/linux.deb".into(),
                size: 50,
            },
        ];

        assert_eq!(
            select_platform_asset(&assets, "windows", "x86_64")
                .unwrap()
                .name,
            "ArhamDownloadManager-0.2.0-Setup.exe"
        );
        assert_eq!(
            select_platform_asset(&assets, "macos", "aarch64")
                .unwrap()
                .name,
            "arham-download-manager-0.2.0-macos-arm64.dmg"
        );
        assert_eq!(
            select_platform_asset(&assets, "linux", "x86_64")
                .unwrap()
                .name,
            "arham-download-manager-0.2.0-linux-x64.tar.gz"
        );
    }
}
