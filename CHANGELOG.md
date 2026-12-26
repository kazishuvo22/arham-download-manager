# Changelog

All notable changes to **Arham Download Manager** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.2.0] - 2026-12-26

### Added
- **Start Download confirmation popup:** Whenever a link is attached from a browser extension (IPC), clipboard watcher, or CLI URL argument, a centered popup prompts with **Start Download**, **Download Later** (saves to queue as `Paused` via `DownloadManager::enqueue_paused`), and **Cancel** / **Cancel All**. Preserves browser `Referer`, `Cookie`, and `User-Agent` headers and auto-wakes the window from the Windows system tray.
- **Download Later & prompt toggle:** Added a **Download Later** button to the manual **Add URL** dialog and a **Show Start Download popup when a link is attached** checkbox in **Settings → General**.
- **Automatic software updater (`adm-core::updater`, `adm-gui`, `adm-setup`):** Checks GitHub Releases on startup (configurable) or manually via **Settings → About → Check for Updates**, shows a **New Version Available** notice popup (`Update Now`, `Remind Me Later`, `Skip This Version`), streams the matching OS/architecture asset with live progress, verifies its SHA-256 checksum against `SHA256SUMS.txt`, and supports silent in-place Windows updates with automatic relaunch (`--wait-pid` / `--relaunch`).

### Changed
- Windows PE `VERSIONINFO` metadata in `adm-gui.exe` and `adm-setup.exe` is now derived automatically from the workspace version in `Cargo.toml`.

### Removed
- Removed the built-in 16 MiB localhost demo download from the GUI toolbar and empty state.

## [0.1.0] - 2026-12-26

### Added
- **Multi-threaded HTTP Range engine (`adm-core`):** Dynamic work-stealing segmentation (1–32 connections per download), keep-alive HTTP/1.1 connection reuse, zero-merge positional disk writes (`.admpart`), token-bucket global and per-download speed limiting, exponential backoff retries, streaming SHA-256 verification, and concurrent HLS (`.m3u8`) master/media playlist downloading.
- **Crash-safe resume & queue manager:** SQLite WAL state persistence with `If-Range` (`ETag` / `Last-Modified`) validation, configurable concurrent downloads (`1–8`, default `3`) with automatic queueing, download restart from byte 0, and concurrency-safe batch operations (`Resume`, `Pause`, `Restart`, `Cancel`, `Remove`).
- **Pure-native cross-platform desktop GUI (`adm-gui`):** Built with `eframe`/`egui` (zero Electron, WebView2, or OpenSSL) featuring custom A-arrow branding, painted vector UI icons, Dark and Light themes locked against OS overrides, customizable accent colors, font size (`11–20 px`), button padding, and **Reset All Defaults**.
- **Multi-selection, inspector & popups:** Row checkboxes, Select All, `Ctrl/Cmd+Click`, `Shift+Click` range selection, and `Ctrl/Cmd+A`; live proportional multi-segment progress bar and throughput graph; Remove confirmation dialog with optional disk deletion and **Don't ask me again**; and a **Download Complete** popup with **Open File** and **Open in Explorer / Reveal in Finder / Open Folder**.
- **Responsive layout & padding:** Solid, visible X and Y scrollbars across the toolbar, sidebar (with pinned **LIVE SPEED** card), dashboard table, inspector, Settings, and modal dialogs, with consistent inner padding across all boxes and text input fields.
- **System tray integration:** Reliable `Show Window`, `Pause All`, `Resume All`, and `Quit` controls powered by immediate OS event handlers, including direct Win32 window restore on Windows after closing to the system tray.
- **Browser integration:** Zero-dependency Manifest V3 extension (`browser-extension/`) for Chrome, Edge, Brave, and Firefox; ultra-lean pure-`std` native messaging host (`adm-native-host`) communicating over an authenticated `127.0.0.1` loopback IPC bridge; automatic browser/extension detection, Firefox XPI registration, and guided startup setup assistant.
- **Headless CLI (`adm`):** Subcommands for `download`, `resume`, `list`, `inspect`, and `bench` with live ANSI segment progress bars, speed capping, and SHA-256 verification.
- **Cross-platform packaging & installers:** Native Windows self-extracting graphical installer (`ArhamDownloadManager-0.1.0-Setup.exe`) and portable `.zip`, macOS `.dmg` and `.tar.gz` (`arm64` / `x64`), Linux `.deb` and `.tar.gz`, and deterministic browser extension `.zip` / `.xpi` archives.
- **About & Licensing:** In-app **About** section with developer credit to **Kamruzzman Shuvo** (`https://github.com/kazishuvo22`), licensed under **Apache License 2.0** with mandatory attribution in `NOTICE`.
