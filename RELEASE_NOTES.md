# Arham Download Manager v0.5.0

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.5.0

- **Modern Cross-Platform Typography (`adm-gui` & `adm-setup`)**
  - Bundled static **Inter** (`Light` + `Regular`, optical-weight-matched for crisp gamma rendering) and **JetBrains Mono** (`Light`) fonts (SIL OFL 1.1, attributed in `NOTICE`) with integer pixel-snapped sizes across Windows, macOS, and Linux.
  - Balanced emphasis weights on headings, toolbar/sidebar section headers, primary buttons, and mini-window progress readouts; tabular **JetBrains Mono** on speeds, sizes, ETAs, percentages, and segment ranges.
  - **Settings → Appearance → Font style** lets you switch live between **Inter (Modern)** (default), **System Native**, and **Classic**, with an enhanced live preview card and locked-width tab layout that eliminates horizontal flicker beside **Reset Appearance**.
  - Automatic cached OS Unicode fallback ensures international filenames (including Bengali, Indic, Arabic, symbols, and emojis) render cleanly on every OS.

- **Cross-Platform Auto-Start on OS Login**
  - **Windows:** Registers/unregisters `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` (`ArhamDownloadManager`) via native `advapi32` FFI.
  - **macOS:** Creates/removes `~/Library/LaunchAgents/com.arham.download-manager.plist` (`RunAtLoad = true`).
  - **Linux:** Creates/removes `$XDG_CONFIG_HOME/autostart/arham-download-manager.desktop` (fallback `~/.config/autostart/...`), including `APPIMAGE` path awareness.
- **Silent System-Tray Startup**
  - Login launches pass `--autostart` (`--minimized` and `--tray` also supported) so Arham Download Manager starts quietly in the system tray without popping up the main window or dialogs.
  - Toggle anytime in **Settings → General**; the app syncs with actual OS startup state and refreshes the registered executable path automatically after moves or updates.
- **Installer Startup Option & Safe Keep-User-Data Uninstall**
  - **Windows Setup Wizard:** Added **"Start Arham Download Manager when Windows starts"** (preserves existing choice during `--silent` updates).
  - **Windows Uninstaller:** Added **"Also delete user data (settings and download history)"** — **unchecked by default** so your settings and download history are kept unless you explicitly choose to delete them.
  - **Fix:** Replaced recursive `rmdir /S /Q` during uninstall with safe `del /F /Q "uninstall.exe" & rmdir "<dir>"` so user data inside `%LOCALAPPDATA%\ArhamDownloadManager` is never accidentally removed when kept.
  - **Fix:** Windows Desktop & Start Menu shortcuts now resolve real Windows Known Folders (`SHGetKnownFolderPath`), fixing shortcut creation/removal on OneDrive-redirected or custom Desktop locations.
  - **Fix:** Enforced single-instance execution across Windows, macOS, and Linux — clicking the Desktop shortcut while already running or hidden in the tray now restores and focuses the existing window instead of opening a duplicate instance.
  - **Security:** Hardened loopback IPC with a 256 KiB frame limit and atomic `0600` Unix endpoint/lock file creation, validated auto-start executable paths, rejected empty install directories, and switched deferred Windows uninstall cleanup to single-quoted PowerShell `-LiteralPath`.
  - **Linux `uninstall.sh`:** Removes the autostart `.desktop` entry and keeps user data unless `--remove-user-data` is passed.

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.5.0-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.5.0-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.5.0-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.5.0-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.5.0-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **81/81** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
