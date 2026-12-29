# Arham Download Manager v0.5.3

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.5.3

- **Resizable, Persisted Download Table Columns (`adm-gui`)**
  - Drag any column divider left or right in the main dashboard to resize `Filename`, `Category`, `Status`, `Progress`, `Size`, `Speed`, or `ETA` (double-click a divider to reset).
  - Column widths are saved in `gui_settings.json` and always restored until you change them.
- **Clean Percent-Encoded Filenames (`adm-core::probe`, `adm-core::ipc`, `adm-core::queue`)**
  - Decodes `%20`, `%5B`, `%5D`, UTF-8, and double-encoded `%2520` sequences across `Content-Disposition` (both `filename*=` and plain `filename=`), URL path segments, query parameters (`filename`/`file`/`name`), and browser-extension filename hints while preserving literal `%` and `+` characters and normalizing whitespace.
- **Duplicate Completed-File Restart Prompt (`adm-core`, `adm-gui`)**
  - Downloading a file that already exists in the same folder now opens an independent popup asking whether to **Restart from Beginning**, **Open File**, or **Cancel** instead of overwriting silently.
- **Paused/Queued Duplicate Auto-Resume & Refresh Link (`adm-core`, `adm-gui`)**
  - Re-adding a file that is already paused, queued, or failed attempts to resume from the saved progress (auto-refreshing if a fresh duplicate link was provided).
  - If resuming fails (for example, an expired link), an independent **Refresh Link** popup lets you paste a new download URL (verified for byte-range support and matching size) to resume from your saved progress, or **Restart from Beginning**.
  - Added manual **Refresh Link...** actions to the download row context menu, inspector bar, and mini progress window.

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.5.3-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.5.3-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.5.3-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.5.3-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.5.3-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **105/105** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
