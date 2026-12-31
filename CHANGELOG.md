# Changelog

All notable changes to **Arham Download Manager** are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [0.5.4] - 2026-12-31

### Fixed
- **Popups always surface in front of the active window (`adm-gui`):** Newly opened and re-surfaced independent popups — mini download progress windows, after-download completion boxes, Start Download prompts, and Duplicate / Refresh Link dialogs — now open with a brief one-shot `AlwaysOnTop` hold (~300ms / >=2 painted frames) before automatically demoting back to `Normal`, ensuring they appear above whatever window you are working in instead of spawning behind it, without staying permanently pinned.
- **Windows tray/window restore Z-order lift (`adm-gui`):** `restore_native_window` now pulses `HWND_TOPMOST` -> `HWND_NOTOPMOST` with a brief `AttachThreadInput` fallback when `SetForegroundWindow` is blocked by Windows' foreground lock, and avoids frame-0 `ViewportCommand::Focus` synthetic Alt keypresses on Windows background auto-popups.

## [0.5.3] - 2026-12-29

### Added
- **Resizable, persisted download table columns (`adm-gui`):** Drag any column header divider left or right to resize `Filename`, `Category`, `Status`, `Progress`, `Size`, `Speed`, or `ETA` (double-click a divider to reset it). Your last-set column widths are saved in `gui_settings.json` and restored across restarts.
- **Duplicate completed-file confirmation popup (`adm-core`, `adm-gui`):** Downloading a file that already exists in the same folder (whether completed in history or already present on disk) opens an independent native confirmation window asking whether to **Restart from Beginning**, **Open File**, or **Cancel** instead of silently overwriting.
- **Resume-recovery & Refresh Link popup (`adm-core`, `adm-gui`):** When downloading the same file that is queued, paused, or failed, Arham now resumes from the saved progress instead of creating a duplicate. If the saved link cannot resume (e.g., expired `403`/`404` URL), it opens an independent **Refresh Link** window where you can paste a new download URL (validated for range support and matching size) and resume without losing downloaded bytes, or **Restart from Beginning**. Also added manual **Refresh Link...** actions to the row context menu, inspector bar, and mini progress window.

### Fixed
- **Clean percent-encoded filenames (`adm-core::probe`, `adm-core::ipc`, `adm-core::queue`):** Repeatedly decodes percent-encoded sequences (including `%20`, `%5B`, `%5D`, UTF-8 sequences, and double-encoded `%2520`) in `Content-Disposition` (both `filename*=` and plain `filename=`), URL path segments, query parameters (`filename`/`file`/`name`), and IPC filename hints, while collapsing whitespace and trimming trailing spaces/dots.

## [0.5.2] - 2026-12-28

### Added
- **Independent per-download Start Download popup windows (`adm-gui`, `adm-native-host`):** Each incoming download link (browser extension, clipboard, or CLI) now opens its own staggered, borderless native **Start Download** window (`show_viewport_deferred`) with draggable title bar, **Minimize (`_`)**, **Close (`X`)**, resize edges, and live probe status — without waking or showing a hidden Main Window. Cold launches from the browser extension now pass `--minimized` so only the Start Download window appears.
- **Minimize button on Download Complete popups (`adm-gui`):** Added a **Minimize (`_`)** button directly beside **Close (`X`)** in the title bar of each per-file completion box so it can be minimized to the taskbar/dock without dismissing it.

### Fixed
- **macOS Apple Silicon (`arm64`) app bundle packaging (`packaging/macos/package-macos.sh`):** Stripped stray `.DS_Store` and extended attributes (`xattr -cr`), verified Mach-O slice architectures (`lipo -archs`), applied clean inside-out ad-hoc `codesign --force --sign -` when no Developer ID identity is configured followed by `codesign --verify --deep --strict --verbose=2`, prevented AppleDouble `._*` entries in tarballs (`COPYFILE_DISABLE=1`), and staged `.app` + `/Applications` symlink inside a clean folder for `hdiutil create`.

## [0.5.1] - 2026-12-27

### Added
- **Independent per-file Download Complete popup windows (`adm-gui`):** Each completed download opens its own borderless native completion box (`show_viewport_deferred`, staggered on-screen) with **Open File**, **Open in Explorer / Reveal in Finder / Open Folder**, and **Close** (`Esc` also dismisses) — without waking or showing a hidden or minimized Main Window.
- **Live-updating Active Downloads system tray flyout (`adm-gui`):** Clicking the downloading system tray icon on Windows & macOS opens a live-updating borderless flyout showing real-time per-file percentages, progress bars, byte counts, and speeds/ETAs (with **Show All**, **Pause All**, and **Main Window**). Linux AppIndicator updates menu item labels in-place via `MenuItem::set_text`.
- **Pure-Rust Markdown renderer for Update Available release notes (`adm-gui`):** Properly renders headings, nested bullets and numbered lists, bold, italic, inline code chips, clickable HTTP(S) links, blockquotes, fenced code blocks, horizontal rules, and GFM tables in both Dark and Light modes with zero external dependencies.

### Fixed
- **Windows Open in Explorer directory & file selection (`adm-gui`):** Replaced quoted `explorer /select,...` with native Win32 Shell `SHOpenFolderAndSelectItems` (with properly quoted `explorer.exe /select,"<path>"` fallback and `\\?\` / `/` normalization) so both the Download Complete box and the Main Window always open the exact containing directory and highlight the exact file.

## [0.5.0] - 2026-12-27

### Added
- **Modern cross-platform typography (`adm-gui`, `adm-setup`):** Bundled static **Inter** (`Light` + `Regular`, optical-weight-matched for `egui_glow` gamma rendering) and **JetBrains Mono** (`Light`) fonts under SIL Open Font License 1.1 (`assets/fonts/`, attributed in `NOTICE`) with integer pixel-snapped sizing so headings, active titles, primary buttons, and live transfer metrics render crisply across Windows, macOS, and Linux.
- **Font Style selector & live preview:** Added **Settings → Appearance → Font style** with **Inter (Modern)** (default), **System Native** (`Segoe UI` / `SF Pro` / `Noto Sans` with Inter fallback), and **Classic**, plus an expanded live preview card showing heading, body, monospace transfer readout, and button samples.
- **Automatic OS Unicode fallback:** Added cached, bounded runtime fallback probing for international filenames (Bengali, Indic, Arabic, symbols, and emojis) on Windows, macOS, and Linux.
- **Cross-platform OS auto-start (`adm-core::autostart`, `adm-gui`, `adm-setup`):** Automatically start Arham Download Manager on login on Windows (`HKCU\Software\Microsoft\Windows\CurrentVersion\Run` via `advapi32`), macOS (`~/Library/LaunchAgents/com.arham.download-manager.plist`), and Linux (`$XDG_CONFIG_HOME/autostart/arham-download-manager.desktop` with `APPIMAGE` path awareness).
- **Silent system-tray launch & Settings toggle:** Added `--autostart`, `--minimized`, and `--tray` CLI flags so login launches start hidden in the system tray (falling back to visible if no tray is available), plus a platform-aware **Settings → General** checkbox that syncs directly with OS startup registration and refreshes the registered executable path after updates or moves.
- **Installer startup option & keep-user-data uninstall toggle:** Added **"Start Arham Download Manager when Windows starts"** in the Setup Wizard (preserving existing preference during `--silent` updates) and **"Also delete user data (settings and download history)"** in the Uninstall Wizard (unchecked by default so user data is kept).
- **Linux uninstall cleanup:** `uninstall.sh` removes the XDG autostart `.desktop` entry and keeps user data unless `--remove-user-data` is passed.

### Fixed
- **Safe Windows uninstallation:** Replaced recursive `rmdir /S /Q` during uninstall with safe `del /F /Q "uninstall.exe" & rmdir "<dir>"` so persisted user settings and download history (`gui_settings.json`, `state.db`) in `%LOCALAPPDATA%\ArhamDownloadManager` are never deleted when keeping user data.
- **Redirected Windows Desktop & Start Menu shortcuts:** Resolved real Windows Known Folders (`SHGetKnownFolderPath`) when creating/removing Desktop and Start Menu shortcuts, fixing shortcut creation on OneDrive-redirected or custom Desktop locations.
- **Single-instance enforcement:** Re-launching Arham Download Manager (for example via the Desktop shortcut while already running or hidden in the system tray) now focuses the existing window via authenticated loopback IPC instead of opening a duplicate instance.
- **IPC & installer security hardening:** Bounded IPC frame reads to 256 KiB (preventing pre-auth memory exhaustion), created Unix `ipc_endpoint.json.tmp` and `adm_gui.lock` directly with `0600` permissions, validated auto-start executable paths (absolute, no control characters), rejected empty install directories in `adm-setup`, and switched deferred uninstall cleanup to single-quoted PowerShell `-LiteralPath`.

## [0.4.0] - 2026-12-26

### Added
- **Independent mini download progress window per download (`adm-gui`):** Opens each active/unfinished download in its own independent native borderless progress window (`show_viewport_deferred`, toggleable via **Settings → General → Show mini download progress popup while downloading**) with a custom draggable title bar (**Minimize to Tray** beside minimize and close), pinned bottom footer (**Pause / Cancel** or **Resume / Restart** and **Main Window**), live percentage/speed/ETA, accent progress bar, proportional multi-segment bar, compact stats grid, and a live scrollable **`SEGMENTS (N)`** table (`#`, `Range`, `Done`, `State`). Multiple simultaneous downloads open as separate staggered windows side-by-side.
- **Separate live download progress system tray icon:** Keeps the standard **Main tray icon** (`Arham Download Manager`) separate from a dedicated **Download Progress tray icon** that appears automatically only while at least 1 download is actively transferring and hides when idle, paused, or completed. Renders a dynamic 64×64 progress badge (`0–100%`) and live tooltip; left-clicking opens the active mini window directly when 1 download is running, or opens a live per-download progress list (`pct% — filename`) with **Show All**, **Show Main Window**, and **Pause All** when multiple downloads are active. Runs the Windows tray on a dedicated Win32 message-pump thread (`adm-tray`).
- **Double-click & context menu quick access:** Double-clicking an unfinished download's filename in the main dashboard (or choosing **Show Progress Window** from its context menu) opens only that download's mini progress window; double-clicking a completed download opens the file.

### Changed
- Renamed the toolbar and sidebar clipboard watcher controls to **`Clipboard: ON/OFF`** and **`Clipboard monitor: ON/OFF`** with descriptive tooltips and Settings helper text explaining automatic detection of copied direct download links.

### Fixed
- Kept the Main Window hidden in the system tray when clicking the progress tray icon or selecting downloads/**Show All** from its menu, waking the hidden UI loop silently without flashing or breaking the Main Window `[X]` close button.
- Kept only visible mini viewports alive, kicked newly created deferred mini viewports until painted, and matched `App::clear_color` to the active theme surface so opening one or multiple downloads never shows blank black windows.
- Replaced hardcoded right-cluster widths in the dashboard search bar and inspector throughput header with dynamically measured widths to eliminate spurious horizontal scrollbars.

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
