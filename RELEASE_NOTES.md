# Arham Download Manager v0.5.4

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.5.4

- **Popups Always Appear in Front of Your Current Window (`adm-gui`)**
  - Fixed mini download progress popups and after-download completion boxes (plus sibling Start Download and Duplicate / Refresh Link popups) spawning behind the window you are actively working in on Windows.
  - Popups open with a brief one-shot `AlwaysOnTop` hold (~300ms) so the OS reliably surfaces them above your foreground app, then automatically return to normal window level so they never permanently stay in your way.
  - Improved Win32 restore/raise behavior in the tray controller (`HWND_TOPMOST` -> `HWND_NOTOPMOST` lift with `AttachThreadInput` fallback) and removed frame-0 synthetic Alt focus calls on Windows background auto-popups.

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.5.4-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.5.4-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.5.4-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.5.4-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.5.4-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **107/107** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
