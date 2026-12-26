# Arham Download Manager v0.4.0

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.4.0

- **Independent Mini Download Progress Window per Download**
  - Opens each active or unfinished download in its own independent native borderless progress window (`show_viewport_deferred`, toggleable via **Settings → General → Show mini download progress popup while downloading**).
  - Features a custom draggable title bar (**Minimize to Tray** right beside minimize and close), pinned bottom footer (**Pause / Cancel** or **Resume / Restart** and **Main Window**), live percentage/speed/ETA, accent progress bar, proportional multi-segment bar, compact stats grid, and a live scrollable **`SEGMENTS (N)`** table (`#`, `Range`, `Done`, `State`).
  - Multiple simultaneous downloads open as separate staggered windows side-by-side without overriding each other.
- **Separate Live Download Progress System Tray Icon**
  - Keeps the standard **Main tray icon** (`Arham Download Manager`) separate from a dedicated **Download Progress tray icon** that appears only while at least 1 download is actively downloading and disappears when idle, paused, or completed.
  - Renders a dynamic 64×64 badge tray icon showing aggregate progress (`0–100%`) with live tooltip; left-clicking opens the active mini window directly when 1 download is active, or shows a live list of active downloads (`pct% — filename`) with **Show All**, **Show Main Window**, and **Pause All** when multiple downloads are active.
  - Runs the Windows system tray on a dedicated Win32 message-pump thread (`adm-tray`) so tray updates, clicks, and completion popups stay responsive while windows are hidden.
- **Double-Click & Context Menu Quick Access**
  - Double-clicking an unfinished download's filename in the main dashboard (or choosing **Show Progress Window** from its context menu) opens only that download's mini progress window.
  - Double-clicking a completed download opens the downloaded file.
- **Improved Clarity & Fixes**
  - Renamed the clipboard watcher control to **`Clipboard: ON/OFF`** / **`Clipboard monitor: ON/OFF`** with descriptive tooltips and Settings helper text explaining automatic detection of copied direct download links.
  - Clicking the progress tray icon or selecting downloads/**Show All** keeps the Main Window hidden in the tray and keeps the Main Window `[X]` close button working reliably.
  - Fixed blank black mini progress windows when opening downloads and eliminated spurious horizontal scrollbars in the dashboard search bar and inspector throughput header.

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
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **65/65** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
