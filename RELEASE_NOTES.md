# Arham Download Manager v0.3.0

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.3.0

- **Safer Installer & Uninstaller (`adm-setup`)**
  - Detects running Arham Download Manager services (`adm-gui.exe`, `adm-native-host.exe`, `adm.exe`) before installing or uninstalling.
  - Prompts clearly with **Yes, Stop & Continue**, **No, Stop Setup**, and **Back** so existing services are closed only with your approval, eliminating `os error 32` file-lock failures.
  - Also adds sharing-violation retry during extraction, silent process cleanup for automatic updates, and `CREATE_NO_WINDOW` to prevent background console window flashes.
- **Microsoft Edge Add-ons Packaging & Publish API v1.1**
  - Added `python packaging/extension/package-extension.py --target edge` with manifest validation and automatic stripping of Firefox-only `browser_specific_settings` for Chromium/Edge archives.
  - Added a modular, zero-dependency Edge Publish API v1.1 uploader (`packaging/extension/publish/edge.py`), `.env.example`, and standalone guide (`docs/publishing/edge.md`).
- **Privacy Policy, Screenshots & Store Assets**
  - Added `PRIVACY.md` for the browser extension and desktop application.
  - Added desktop screenshot gallery in `README.md` (`assets/screenshots/`) and deterministic Microsoft Edge Add-ons Store promotional/screenshot assets (`assets/store/edge/`).

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.3.0-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.3.0-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.3.0-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.3.0-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.3.0-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **58/58** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
