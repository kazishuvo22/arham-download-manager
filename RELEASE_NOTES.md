# Arham Download Manager v0.5.1

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.5.1

- **Independent Per-File Download Complete Popups (`adm-gui`)**
  - Each completed download now opens its own borderless native completion window (`show_viewport_deferred`, staggered on-screen) with **Open File**, **Open in Explorer / Reveal in Finder / Open Folder**, and **Close** (`Esc` also dismisses).
  - Completing a download no longer wakes or pops up a hidden or minimized Main Window.
- **Live-Updating Active Downloads System Tray Flyout (`adm-gui`)**
  - On **Windows & macOS**, clicking the downloading system tray icon opens a live-updating borderless flyout showing real-time per-file percentages, progress bars, downloaded/total bytes, and live speed/ETA (plus **Show All**, **Pause All**, and **Main Window**).
  - On **Linux**, AppIndicator menu item labels update in-place via `MenuItem::set_text` without rebuilding unchanged download rows.
- **Markdown Rendering in Update Available Dialog (`adm-gui`)**
  - Added a zero-dependency pure-Rust Markdown renderer for release notes supporting headings, paragraphs, nested bullets/numbered lists, bold, italic, inline code chips, clickable HTTP(S) links, blockquotes, fenced code blocks, horizontal rules, and GFM tables in both Dark and Light themes.
- **Windows Open in Explorer Fix (`adm-gui`)**
  - Switched **Open in Explorer** (used by both the Download Complete box and the Main Window) to the native Windows Shell `SHOpenFolderAndSelectItems` API with `\\?\` / `/` normalization and a properly quoted `explorer.exe /select,"<path>"` fallback so Explorer always opens the exact containing folder and selects the exact file.

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.5.1-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.5.1-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.5.1-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.5.1-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.5.1-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **94/94** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
