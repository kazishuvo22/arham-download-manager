<p>
  <img src="assets/icon-256.png" alt="Arham Download Manager" width="84" height="84" />
</p>

# Arham Download Manager

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager built in pure Rust.

- **Lightweight:** Native release binaries (**5.10 MiB** CLI `adm.exe`, **8.47 MiB** GUI `adm-gui.exe`, **0.46 MiB** browser native messaging host `adm-native-host.exe`, **10.74 MiB** self-extracting graphical installer `Setup.exe`) with bundled SQLite and `rustls` — zero Electron, WebView2, or OpenSSL overhead.
- **Super Fast:** Dynamic work-stealing HTTP Range segmentation (1–32 connections), keep-alive HTTP/1.1 connection reuse, zero-merge positional disk writes (`seek_write` on Windows, `write_at` on macOS/Linux), and concurrent HLS (`.m3u8`) segment downloading.
- **Crash-Safe Resume:** SQLite (WAL mode) state persistence with `If-Range` (`ETag` / `Last-Modified`) validation to prevent silent file corruption.
- **Cross-Platform:** Shared Rust engine targeting Windows, macOS, and Linux.

## Screenshots

### Main Dashboard (Dark Mode)
![Main Download Manager Dashboard](assets/screenshots/01-dashboard-dark.png)

### Add Download URL Dialog
![Add Download URL Dialog](assets/screenshots/02-add-download-dialog.png)

<table>
  <tr>
    <td align="center" width="33%">
      <img src="assets/screenshots/03-settings-general.png" alt="General Preferences and Queue Settings" /><br />
      <sub><strong>General &amp; Queue Settings</strong></sub>
    </td>
    <td align="center" width="33%">
      <img src="assets/screenshots/04-settings-appearance.png" alt="Appearance and Theme Customization" /><br />
      <sub><strong>Appearance &amp; Theme</strong></sub>
    </td>
    <td align="center" width="33%">
      <img src="assets/screenshots/05-settings-browser-integration.png" alt="Browser Extension Bridge Settings" /><br />
      <sub><strong>Browser Integration</strong></sub>
    </td>
  </tr>
</table>

## Features

### High-Speed Multi-Threaded Engine (`adm-core`)
- Dynamic work-stealing HTTP Range segmentation (1–32 connections per download) with per-segment boundary protection against overlapping writes.
- Keep-alive HTTP/1.1 sockets and `Accept-Encoding: identity` to guarantee exact byte offsets.
- Zero-merge positional disk writes directly to `.admpart`, followed by atomic finalize.
- Token-bucket global and per-download bandwidth throttling (`0` = unlimited fast path).
- Crash-safe SQLite WAL persistence, exponential backoff retry (`429`/`503`/transient socket drops), and streaming SHA-256 verification.
- Multi-threaded HLS (`.m3u8`) master/media playlist parser and downloader (auto-selects highest bitrate variant).
- Automatic file category classification and concurrent queue management (`1–8` active transfers).

### Pure-Native Desktop App (`adm-gui`)
- Modern `eframe`/`egui` desktop UI with custom painted vector icons and multi-resolution embedded app icon (`assets/adm.ico`, 16/32/48/256 px).
- Main dashboard with status filters (`All`, `Active`, `Queued`, `Paused`, `Completed`, `Failed`), file categories (`Compressed`, `Documents`, `Music`, `Programs`, `Video`, `Other`), live search, and right-click context menu.
- Live transfer inspector featuring a proportional multi-segment progress bar, auto-scaled real-time throughput graph, per-segment table, and live per-download speed limiting.
- Add URL dialog with async preflight probe (filename, size, `Accept-Ranges` badge) plus multi-line Batch Import.
- Persistent tabbed **Settings** (`General` / `Appearance` / `Browser`) with live preview saved to `gui_settings.json`:
  - **Theme Mode:** Dark / Light
  - **Accent Color:** 6 curated swatches (Cyan, Cobalt, Indigo, Emerald, Amber, Rose) + custom RGB color picker
  - **Font Size:** `11.0–20.0 px` slider + quick presets (`Small`, `Normal`, `Large`)
  - **Button Padding:** Horizontal (`6–26 px`) & Vertical (`3–16 px`) sliders + quick presets (`Compact`, `Comfortable`, `Spacious`)
- Independent per-download mini progress windows (`show_viewport_deferred`) with a custom draggable title bar (**Minimize to Tray** beside minimize and close), pinned **Pause / Resume / Cancel / Restart** and **Main Window** footer, proportional segment bar, and a live scrollable **`SEGMENTS (N)`** table.
- Dual system tray integration: a persistent **Main tray icon** (`Show Main Window`, `Pause All`, `Resume All`, `Quit`) plus a separate live-percentage **Download Progress tray icon** that appears only while downloading with per-download quick access and **Show All**.
- Opt-in clipboard URL watcher and a **Start Download** confirmation popup (**Start Download**, **Download Later**, or **Cancel**) whenever a link is attached from a browser extension, clipboard, or command line.
- Built-in automatic updater that checks GitHub Releases on startup (or via **Settings → About → Check for Updates**), displays a **New Version Available** notice popup, downloads and SHA-256-verifies the release asset, and installs/relaunches automatically.

### Browser Integration
- Zero-dependency Manifest V3 extension (`browser-extension/`) for **Chrome, Edge, Brave, and Firefox**.
- Automatic browser detection & Extension ID discovery (`adm-core::browser`): on install (`Setup.exe`) and app launch, `adm-native-host --setup-browsers` syncs all detected Chromium Extension IDs into the native host manifest and automatically registers the bundled `arham-download-manager.xpi` for Firefox.
- If any installed browser is missing the extension, `adm-gui` opens a guided **Add Browser Extension** assistant on startup (also accessible anytime from **Settings → Browser**) with 1-click browser launch, folder open, path copy, and live auto-detection.
- Communicates through the ultra-lean pure-`std` native messaging host (`adm-native-host`) over an authenticated `127.0.0.1` loopback IPC bridge (256-bit token in `ipc_endpoint.json`, restricted to `0600` on Unix).
- Hands off downloads with cookies, `Referer`, and `User-Agent`, supports right-click link capture, and passively detects HLS/media streams (`.m3u8`, `.mpd`, `.mp4`, `.webm`). If `adm-gui` is closed, `adm-native-host` attempts to launch it automatically; if unavailable, the browser keeps its own download.

### Headless CLI (`adm`)
- Subcommands: `download`, `resume`, `list`, `inspect`, and `bench`.
- Live ANSI multi-segment progress bar, bandwidth cap (`--limit`), SHA-256 verification (`--sha256`), and clean `Ctrl+C` pause.

## Installation

### Windows
- **Graphical Installer (Recommended):** Run `dist/ArhamDownloadManager-0.5.2-Setup.exe` (self-extracting `adm-setup` wizard). Supports custom install directory, Start Menu & Desktop shortcuts, optional start-with-Windows registration, adding `adm.exe` to user `PATH`, registering the browser native host, and clean uninstallation via Windows **Installed Apps** (keeps user data by default).
- **Portable Bundle:** Extract `dist/arham-download-manager-0.5.2-windows-x64.zip` and optionally run `install.ps1` / `uninstall.ps1`.
- **Optional MSI / Inno Setup:** Packaging templates are included at `packaging/windows/arham-download-manager.wxs` (WiX v4) and `packaging/windows/arham-download-manager.iss` (Inno Setup 6).

### macOS
- Package or download `Arham Download Manager.app` / `.dmg` / `.tar.gz` built via `packaging/macos/package-macos.sh`.
- **First launch (unsigned release builds):** GitHub Releases builds without an Apple Developer ID are ad-hoc signed so Apple Silicon (`arm64`) recognizes a valid bundle seal. If macOS still warns on first launch, open **System Settings → Privacy & Security → Open Anyway**, or run:
  ```bash
  xattr -dr com.apple.quarantine "/Applications/Arham Download Manager.app"
  ```

### Linux
- Install the `.deb` package, extract the portable `.tar.gz` (with `install.sh` / `uninstall.sh`), or build an optional `.AppImage` via `packaging/linux/package-linux.sh`.

### Browser Extension
1. Load `browser-extension/` (or install the deterministic `.zip` / `.xpi` generated by `packaging/extension/package-extension.py`):
   - **Chrome / Edge / Brave:** Open `chrome://extensions` (or `edge://extensions`), enable **Developer mode**, click **Load unpacked**, select `browser-extension/`, and copy the assigned Extension ID.
   - **Firefox:** Open `about:debugging#/runtime/this-firefox`, click **Load Temporary Add-on**, and select `browser-extension/manifest.json`.
2. Register the native messaging host (`com.arham.download_manager`):
   ```bash
   # Via CLI (Windows / macOS / Linux)
   adm-native-host --install --extension-id <YOUR_EXTENSION_ID>

   # Or inside adm-gui -> Settings -> Browser -> Install Native Host
   ```

## Usage

### Desktop GUI
```bash
cargo run --release -p adm-gui
# or run the built executable directly:
target/release/adm-gui.exe
```

### CLI Examples
```bash
# Multi-threaded download (8 connections by default) with live segment bar
adm download https://example.com/archive.tar.gz -o ./downloads -c 8

# Multi-threaded HLS stream download (master -> highest bitrate variant -> merged .ts)
adm download https://example.com/master.m3u8 -o ./downloads -c 8

# Speed cap (e.g. 5M or 500K) and SHA-256 verification
adm download https://example.com/file.iso -c 16 --limit 5M --sha256 <expected-hex>

# Inspect remote headers, filename, ETag, and Range support
adm inspect https://example.com/file.iso

# List persisted downloads and resume a paused/interrupted transfer
adm list
adm resume <download-id> -c 8

# Run in-process localhost throughput benchmark
adm bench --size-mb 16 -c 8
adm bench --size-mb 16 -c 8 --per-conn-mbps 10
```

## Build & Package From Source

```bash
# Run formatting, lints, and all unit/integration tests
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace

# Build optimized release binaries (LTO thin, stripped, panic=abort)
cargo build --release --workspace
```

```powershell
# Windows: build portable .zip + graphical Setup.exe + deterministic extension archives
powershell -ExecutionPolicy Bypass -File packaging/windows/package-windows.ps1
python packaging/extension/package-extension.py
# Edge Add-ons Store submission .zip (strips Firefox-only browser_specific_settings)
python packaging/extension/package-extension.py --target edge
```

### Extension Store Publishing

Copy [`.env.example`](.env.example) to `.env` (gitignored) and configure credentials for the target store. Each store has its own dedicated publisher script and command guide:

| Store | Publisher Script | Guide | Quick Command |
| :--- | :--- | :--- | :--- |
| **Microsoft Edge Add-ons** (Publish API v1.1) | [packaging/extension/publish/edge.py](packaging/extension/publish/edge.py) | [docs/publishing/edge.md](docs/publishing/edge.md) | `python packaging/extension/publish/edge.py` |

```bash
# macOS / Linux packaging
bash packaging/macos/package-macos.sh
bash packaging/linux/package-linux.sh
```

## Architecture

```text
crates/
  adm-core/         # Multi-threaded HTTP/HLS engine, categories, queue manager & authenticated IPC
  adm-cli/          # Lightweight headless CLI (`adm`) with ANSI segment progress bar
  adm-gui/          # Pure-native desktop GUI (`adm-gui`, eframe/egui) with vector icons, tray & settings
  adm-native-host/  # Ultra-lean WebExtensions Native Messaging host (`adm-native-host`)
  adm-setup/        # Self-extracting graphical Windows `Setup.exe` installer & uninstaller
assets/             # Multi-resolution app icon (`adm.ico`, `icon-256.png`)
browser-extension/  # Zero-dependency Manifest V3 extension (Chrome, Edge, Brave, Firefox)
packaging/          # Windows, macOS, Linux, icon generator, and extension packagers
.github/workflows/  # Cross-platform CI (`ci.yml`) and tag-triggered release (`release.yml`)
```

## Performance & Footprint

### Release Artifacts (Windows x86_64)

| Artifact | Size | SHA-256 | Notes |
| :--- | ---: | :--- | :--- |
| `target/release/adm-native-host.exe` | `480,256` bytes (**0.46 MiB**) | `ab8fd895...03d1b` | Pure `std` + `serde`, CFG enabled |
| `target/release/adm.exe` (CLI) | `5,345,280` bytes (**5.10 MiB**) | `f9d7b250...8d9b4` | HTTP/HTTPS/HLS + bundled SQLite + `rustls`, CFG enabled |
| `target/release/adm-gui.exe` (Desktop GUI) | `8,885,248` bytes (**8.47 MiB**) | `2c783e99...17a8` | Native `eframe`/`egui` + vector icons + embedded `.ico` + CFG |
| `dist/ArhamDownloadManager-0.1.0-Setup.exe` | `11,261,436` bytes (**10.74 MiB**) | `54775e50...7d90` | Graphical SFX installer/uninstaller (`ADMSETP1`), CFG enabled |
| `dist/arham-download-manager-0.1.0-windows-x64.zip` | `7,413,897` bytes (**7.07 MiB**) | `99089bc7...e0d8` | Complete portable suite |
| `dist/arham-download-manager-0.1.0-extension-chromium.zip` / `.xpi` | `9,110` bytes (**8.9 KiB**) | `48eb7a79...00004` | Deterministic Manifest V3 archive, 0 external requests |

- **Tests (`cargo test --workspace`):** **43/43** passing with 0 warnings (`24` core unit, `8` HTTP stress, `2` queue, `1` IPC, `1` HLS, `3` GUI unit, `2` native-host protocol, `2` setup bundle unit).

### Benchmark (`adm bench --size-mb 16 -c 8`)

| Mode | 1 Thread | 8 Threads | Speedup | Integrity |
| :--- | ---: | ---: | ---: | :--- |
| Uncapped localhost loopback | 117.68 MB/s (0.136s, 1 seg) | **195.86 MB/s** (0.082s, 10 seg) | **1.66×** | SHA-256 verified |
| 10.0 MB/s per-connection cap | 7.98 MB/s (2.006s, 1 seg) | **53.08 MB/s** (0.301s, 8 seg) | **6.65×** | SHA-256 verified |

## Security, Hardening & Verification

- **Compiler & Linker Hardening (`.cargo/config.toml`):** `-C control-flow-guard` on Windows MSVC (`x86_64`/`aarch64`), `-Wl,-z,relro,-z,now` (Full RELRO) on Linux GNU (`x86_64`/`aarch64`).
- **IPC Security:** Authenticated `127.0.0.1` loopback listener with a per-user 256-bit SHA-256 token compared in constant time; `ipc_endpoint.json` is restricted to mode `0600` on Unix.
- **CI/CD Pipelines:** `.github/workflows/ci.yml` runs formatting, Clippy (`-D warnings`), tests, release builds, extension validation, and packaging smoke tests on Windows, macOS, and Linux. `.github/workflows/release.yml` builds tagged `v*` releases with optional Authenticode (`WINDOWS_CERT_PFX_BASE64`, `WINDOWS_CERT_PASSWORD`) and Apple (`APPLE_SIGNING_IDENTITY`) code signing and publishes consolidated `SHA256SUMS.txt`.

### Static Artifact Verification (REA)

- **Binary Hardening (`inspect_binary_hardening`):** All Windows release executables have `dynamic_base` (ASLR), `high_entropy_va`, `nx_compat` (DEP/NX), `guard_cf` (`0x4000`), and `cfg_instrumented` enabled (local builds are unsigned; `authenticode_present: disabled`).
  - `adm-gui.exe`: `ev_44c9633762ae310d5143f27318fff1fb12873c64d0004c9ceca8f5212063f550`
  - `adm.exe`: `ev_794b7db0792ad00febee0aa3bf8f1cc583977f0188441b7bfb7c3c3de6ee50b9`
  - `adm-native-host.exe`: `ev_f6c1829672b3fc4eceb2e61110f165028db135dff3f76ed97ea492736053de59`
  - `ArhamDownloadManager-0.1.0-Setup.exe`: `ev_cb32e841a8c920193bd5b8f40ad9c00f1c51a11a4af7df6b903183f53c3e23f5`
- **PE Resources & Overlay:**
  - `adm-gui.exe` (`inspect_pe_resources` `ev_dccc2920a4387ee3ebbd7a7703ce87734bd9fa7ff58d081ca41e1345b29048b0`): `4` embedded 32-bit `RT_ICON` entries (16/32/48/256 px), `1` `RT_GROUP_ICON`, `1` `RT_VERSION`, `0` header anomalies.
  - `ArhamDownloadManager-0.1.0-Setup.exe` (`inspect_pe_overlay` `ev_27582882b9b2f57f7f796109fef4f4f5cc5ff630a032470d8189bbb217f5cd4a`): PE image end `3,850,240`, gzip `ADMSETP1` overlay `7,411,196` bytes, `0` header anomalies.
- **Release Exposure & Extension Audits:**
  - Portable bundle (`audit_release_exposure` `ev_77cdcd6a9d277ba774bc0ecbd4a52cf72061253afdc78a30d0b2fe2ce9021b1e`): `0` high, `0` medium, `1` low (`native.pdb_path` CodeView filename references), `0` debug companions shipped, `0` credential markers (`9` text files scanned).
  - Browser extension (`analyze_javascript_application` `ev_cbfb3dbcbd86d2bb29f3237466672baab33f3389f9bc4214e3353839a21d696e`): `4` relevant files, `2` parsed JS sources, `0` parse failures, `0` direct external request relations, `0` child-process relations.

## License

Released under the [Apache License 2.0](LICENSE) with mandatory attribution via the [NOTICE](NOTICE) file.

Anyone is free to use this software (for personal or commercial purposes) at no cost. If you reuse, redistribute, or modify it (in source or binary form), you must retain the `LICENSE` and `NOTICE` credit to **Kamruzzman Shuvo** ([https://github.com/kazishuvo22](https://github.com/kazishuvo22)) and clearly mark any modified files.
