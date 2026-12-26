# Changelog

All notable changes to **Arham Download Manager** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.4.0] - 2026-12-26

### Added
- **Mini download progress popup window (`adm-gui`):** Opens an independent native progress popup while downloading (configurable via **Settings → General → Show mini download progress popup while downloading**) showing live percentage in the title bar, category icon, filename, status pill, multi-download switcher (`< 1/N >`), live speed/ETA, accent progress bar, proportional multi-segment bar, compact stats grid, **Pause / Resume**, **Cancel / Restart**, **Minimize to Tray**, and **Main Window** controls.
- **Double-click & context menu quick access:** Double-clicking an unfinished download's filename in the main dashboard (or choosing **Show Progress Window** from its context menu) opens the mini progress popup directly; double-clicking a completed download opens the downloaded file.
- **Live system tray percentage & background updates:** Renders a dynamic 64×64 badge tray icon showing aggregate progress (`0–100%`) with an accent progress bar, updates the tray tooltip and top status menu row with live percentage/speed/ETA, adds a **Show Download Progress** tray menu item, and runs the Windows system tray on a dedicated Win32 message-pump thread (`adm-tray`) so tray progress updates, clicks, and completion popups remain responsive even while all windows are hidden in the tray.

## [0.3.1] - 2026-12-26

### Fixed
- **Auto-updater HTTP 403 rate limit:** Resolved latest releases via GitHub's public web endpoint (`releases/latest`), `SHA256SUMS.txt`, and `RELEASE_NOTES.md` first — falling back to the REST API only if the web check fails — eliminating `HTTP 403 Forbidden` errors on shared/NAT IPs. Also reads `HEAD` `Content-Length` headers directly for reliable asset size reporting.

### Changed
- Removed the optional **Expected SHA-256** field from the automatic **Start Download** popup to keep incoming link confirmations clean and focused (the optional SHA-256 field remains available in the manual **Add Download URL** dialog).

## [0.3.0] - 2026-12-26

### Added
- **Running-service detection & confirmation in installer/uninstaller (`adm-setup`):** Detects active `adm-gui.exe`, `adm-native-host.exe`, and `adm.exe` processes before installing or uninstalling, displays a **Confirmation Required** screen listing each running service and PID (**Yes, Stop & Continue** / **No, Stop Setup** / **Back**), stops lingering services during silent auto-updates, and retries file creation briefly on Windows sharing violations (`os error 32`).
- **Edge Add-ons Store packaging target:** Added `--target edge` and `--output` options plus manifest validation to `packaging/extension/package-extension.py`, automatically stripping Firefox-only `browser_specific_settings` from `edge` and `chromium` `.zip` archives.
- **Microsoft Edge Add-ons Publish API v1.1 client:** Added zero-dependency modular publisher under `packaging/extension/publish/` (`edge.py`, `env_util.py`, `test_edge.py`), `.env.example`, and dedicated guide `docs/publishing/edge.md`.
- **Privacy Policy, Screenshots & Store Assets:** Added `PRIVACY.md`, desktop screenshot gallery in `README.md` (`assets/screenshots/`), and deterministic Edge Add-ons Store promotional/screenshot generator (`packaging/store/generate-edge-store-assets.ps1` -> `assets/store/edge/`).

### Fixed
- Suppressed console window flashes (`CREATE_NO_WINDOW`) for background Windows installer and uninstaller helper commands.
- Excluded `*.zip`, `.env` / `.env.*` (keeping `.env.example`), and Python bytecode (`__pycache__/`, `*.py[cod]`) in `.gitignore`.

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
