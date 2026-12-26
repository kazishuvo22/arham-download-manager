# Arham Download Manager v0.2.0

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.2.0

- **Start Download Confirmation Popup**
  - Whenever a download link is attached (from a browser extension, clipboard watcher, or CLI URL argument), a centered **Start Download** popup opens with **Start Download**, **Download Later** (saves to queue as `Paused`), and **Cancel** / **Cancel All**.
  - Preserves browser `Referer`, `Cookie`, and `User-Agent` headers, performs async preflight file probing, and automatically wakes the window from the Windows system tray.
  - Also adds **Download Later** to the manual **Add URL** dialog and a toggle in **Settings → General**.
- **Automatic Software Updater**
  - Checks GitHub Releases automatically on startup (configurable in **Settings → General**) or manually via **Settings → About → Check for Updates**.
  - Displays a **New Version Available** notice popup with release notes, **Update Now**, **Remind Me Later**, and **Skip This Version**.
  - Streams the matching OS/architecture release asset with a live progress bar, verifies its SHA-256 digest against `SHA256SUMS.txt`, and on Windows silently updates in place and relaunches cleanly.
- **Cleaner Workspace**
  - Removed the built-in 16 MiB localhost demo download from the GUI toolbar and empty state.
- **Dynamic Windows PE Metadata**
  - `adm-gui.exe` and `adm-setup.exe` now embed version metadata directly from `Cargo.toml`.

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.2.0-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.2.0-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.2.0-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.2.0-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.2.0-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated workspace verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), and **56/56** unit & integration tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
