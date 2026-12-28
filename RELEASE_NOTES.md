# Arham Download Manager v0.5.2

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.5.2

- **Independent Per-Download Start Download Popups (`adm-gui`, `adm-native-host`)**
  - Each incoming download link (browser extension, clipboard, or CLI) opens its own staggered, borderless native **Start Download** window with **Minimize (`_`)**, **Close (`X`)**, draggable title bar, resize edges, and live probe status — without waking or showing a hidden Main Window.
  - Cold-launching from the browser extension passes `--minimized` so only the Start Download window appears.
- **Minimize Button on Download Complete Boxes (`adm-gui`)**
  - Added a **Minimize (`_`)** button directly beside **Close (`X`)** on each per-file Download Complete popup so you can minimize it to the taskbar/dock without dismissing it.
- **macOS Apple Silicon (`arm64`) Packaging Fix (`packaging/macos/package-macos.sh`)**
  - Cleans `.DS_Store` and extended attributes (`xattr -cr`), verifies Mach-O architecture slices (`lipo -archs`), performs inside-out ad-hoc signing (`codesign --force --sign -`) when no Developer ID identity is set followed by `codesign --verify --deep --strict --verbose=2`, sets `COPYFILE_DISABLE=1` for `.tar.gz`, and stages `.app` + `/Applications` symlink in a clean folder for `hdiutil create`.

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.5.2-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.5.2-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.5.2-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.5.2-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.5.2-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **97/97** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
