# Arham Download Manager v0.3.1

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust — with zero Electron, WebView2, or OpenSSL overhead.

## What's New in v0.3.1

- **Fixed Auto-Updater `HTTP 403 Forbidden` Error**
  - Update checks now resolve the latest release via GitHub's public web endpoint (`releases/latest`), `SHA256SUMS.txt`, and `RELEASE_NOTES.md` first, falling back to the REST API only if needed — eliminating unauthenticated 60 req/hr API rate-limit errors on shared/NAT IPs.
  - Reads `HEAD` `Content-Length` headers directly so reported download sizes are always accurate.
  - Improved rate-limit error messaging for `403` / `429` responses.
- **Cleaner Start Download Popup**
  - Removed the optional **Expected SHA-256** input from the automatic **Start Download** popup (still available in the manual **Add Download URL** dialog).

## Downloads

| Platform | Artifact |
| :--- | :--- |
| **Windows x64 (Recommended)** | `ArhamDownloadManager-0.3.1-Setup.exe` |
| **Windows x64 (Portable)** | `arham-download-manager-0.3.1-windows-x64.zip` |
| **macOS Apple Silicon (`arm64`)** | `arham-download-manager-0.3.1-macos-arm64.dmg` / `.tar.gz` |
| **macOS Intel (`x64`)** | `arham-download-manager-0.3.1-macos-x64.dmg` / `.tar.gz` |
| **Linux x64** | `arham-download-manager-0.3.1-linux-x64.deb` / `.tar.gz` |
| **Browser Extension** | Chrome/Edge/Brave `.zip` & Firefox `.xpi` |
| **Checksums** | `SHA256SUMS.txt` |

## Verification

- Verify downloaded artifacts against `SHA256SUMS.txt` attached to this release.
- Automated verification: `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings` (0 warnings), **61/61** Rust workspace tests passing, and **7/7** Edge publisher tests passing.

## License & Author

Developed by **Kamruzzman Shuvo** — [https://github.com/kazishuvo22](https://github.com/kazishuvo22)

Licensed under the **Apache License 2.0** (`LICENSE`). Free to use; if modified or reused, please retain credit as specified in `NOTICE`.
