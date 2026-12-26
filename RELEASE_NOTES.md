# Arham Download Manager v0.1.0

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## Highlights

- **High-Speed Multi-Threaded Engine (`adm-core`)**
  - Dynamic work-stealing HTTP Range segmentation (1–32 connections per download) with keep-alive HTTP/1.1 reuse and zero-merge positional disk writes (`.admpart`).
  - Crash-safe SQLite WAL resume with `If-Range` (`ETag` / `Last-Modified`) validation, token-bucket global and per-download speed limits, streaming SHA-256 verification, and concurrent HLS (`.m3u8`) downloading.
- **Pure-Native Desktop App (`adm-gui`)**
  - Crisp `eframe`/`egui` interface with custom A-arrow brand icon, vector UI icons, Dark & Light themes, customizable accent colors, font size (`11–20 px`), button padding, and **Reset All Defaults**.
  - Responsive X and Y scrolling across toolbar, sidebar, dashboard, inspector, and modals with solid visible scrollbars and consistent box/input padding.
  - Reliable system tray (`Show Window`, `Pause All`, `Resume All`, `Quit`), including immediate Win32 window restore after closing to the tray.
- **Multi-Selection, Queueing & Popups**
  - Full multi-file selection (checkboxes, Select All, `Ctrl/Cmd+Click`, `Shift+Click`, `Ctrl/Cmd+A`) with batch `Resume`, `Pause`, `Restart`, `Cancel`, and `Remove`.
  - Configurable max concurrent downloads (`1–8`, default `3`) with automatic queueing; completed downloads disable `Resume`/`Pause` while keeping `Restart` and `Open File` ready.
  - Remove confirmation dialog (optional disk deletion + **Don't ask me again**) and **Download Complete** popup with **Open File** and **Open in Explorer / Reveal in Finder / Open Folder**.
- **Browser Integration**
  - Manifest V3 extension for Chrome, Edge, Brave, and Firefox paired with the pure-`std` native messaging host (`adm-native-host`) over authenticated loopback IPC.
  - Automatic browser/extension detection, Firefox XPI registration, and a guided startup setup assistant with live auto-sync.
- **Headless CLI (`adm`)**
  - `download`, `resume`, `list`, `inspect`, and `bench` subcommands with live ANSI segment progress bars, speed caps, and SHA-256 verification.

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.1.0-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.1.0-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.1.0-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.1.0-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.1.0-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated workspace verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), and **50/50** unit & integration tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
