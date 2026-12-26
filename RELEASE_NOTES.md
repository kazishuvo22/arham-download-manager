# Arham Download Manager v0.4.0

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.4.0

- **Mini Download Progress Popup Window**
  - Opens an independent native progress popup while downloading (toggleable via **Settings → General → Show mini download progress popup while downloading**).
  - Displays live percentage in the title bar, category icon, filename, status pill, multi-download switcher (`< 1/N >`), live speed and ETA, accent progress bar, proportional multi-segment bar, compact stats grid, **Pause / Resume**, **Cancel / Restart**, **Minimize to Tray**, and **Main Window** controls.
- **Double-Click & Context Menu Quick Access**
  - Double-clicking an unfinished download's filename in the main dashboard (or choosing **Show Progress Window** from its context menu) opens the mini progress popup directly.
  - Double-clicking a completed download opens the downloaded file.
- **Live System Tray Percentage & Background Updates**
  - Renders a dynamic 64×64 badge tray icon showing aggregate progress (`0–100%`) with an accent progress bar.
  - Updates the tray tooltip and top status menu row with live percentage, speed, and ETA, and adds a **Show Download Progress** tray menu item.
  - Runs the Windows system tray on a dedicated Win32 message-pump thread (`adm-tray`) so tray progress updates, clicks, and completion popups remain responsive even while all windows are hidden in the tray.

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.4.0-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.4.0-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.4.0-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.4.0-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.4.0-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **64/64** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
