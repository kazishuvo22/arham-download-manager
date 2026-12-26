# Arham Download Manager

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager inspired by Internet Download Manager (IDM), built in Rust.

## Design Principles

- **Lightweight:** Pure native release binaries (**5.10 MiB** CLI `adm.exe`, **8.36 MiB** native GUI `adm-gui.exe`, **0.46 MiB** native messaging host `adm-native-host.exe` on Windows x64, with MSVC Control Flow Guard enabled) using bundled SQLite & `rustls`, zero OpenSSL/WebView2/Electron overhead.
- **Super Fast:** IDM-style dynamic work-stealing HTTP Range segmentation with keep-alive HTTP/1.1 connection reuse, zero-merge positional disk writes (`seek_write` on Windows, `write_at` on macOS/Linux), and concurrent HLS (`.m3u8`) segment downloading.
- **Crash-Safe Resume:** SQLite (WAL mode) state persistence with `If-Range` (`ETag` / `Last-Modified`) validation to prevent silent file corruption.
- **Cross-Platform:** Shared Rust core engine targeting Windows, macOS, and Linux.

## Workspace Layout

```text
crates/
  adm-core/         # Multi-threaded HTTP/HLS engine, categories, queue manager & authenticated IPC
  adm-cli/          # Lightweight headless CLI (`adm`) with ANSI segment progress bar
  adm-gui/          # Pure-native desktop GUI (`adm-gui`, eframe/egui) with vector icons, tray & settings
  adm-native-host/  # Ultra-lean WebExtensions Native Messaging host (`adm-native-host`)
  adm-setup/        # Self-extracting graphical Windows `Setup.exe` installer & uninstaller
assets/             # Multi-resolution app icon (`adm.ico`, `icon-256.png`)
browser-extension/  # Zero-dependency Manifest V3 extension (Chrome, Edge, Brave, Firefox)
```

## Build & Run

```bash
# Run all unit, HTTP stress-test, HLS, IPC, queue, GUI, and native-host tests
cargo test --workspace

# Build optimized release binaries (LTO thin, stripped, panic=abort)
cargo build --release --workspace

# Launch the native desktop GUI
cargo run --release -p adm-gui
# or directly:
target/release/adm-gui.exe
```

### Browser Integration (Phase 3)

1. Load `browser-extension/` as an unpacked extension:
   - **Chrome / Edge / Brave:** Open `chrome://extensions` (or `edge://extensions`), enable **Developer mode**, click **Load unpacked**, select `browser-extension/`, and copy the assigned Extension ID.
   - **Firefox:** Open `about:debugging#/runtime/this-firefox`, click **Load Temporary Add-on**, and select `browser-extension/manifest.json`.
2. Register the native messaging host (`com.arham.download_manager`):
   ```bash
   # Via CLI (Windows / macOS / Linux)
   target/release/adm-native-host.exe --install --extension-id <YOUR_EXTENSION_ID>

   # Or inside adm-gui -> Settings -> Browser Integration -> Install Native Host
   ```
3. Downloads (with cookies, `Referer`, and `User-Agent`), right-click links, and detected HLS/media streams (`.m3u8`, `.mpd`, `.mp4`, `.webm`) hand off securely to `adm-gui` over an authenticated `127.0.0.1` IPC bridge (`ipc_endpoint.json`). If `adm-gui` is closed, `adm-native-host` attempts to launch it automatically; if unavailable, the browser safely keeps its own download.

### Desktop GUI (`adm-gui`) Features

- **Main Dashboard:** Status filters (`All`, `Active`, `Queued`, `Paused`, `Completed`, `Failed`), File Categories (`Compressed`, `Documents`, `Music`, `Programs`, `Video`, `Other`), live search, and right-click context menu.
- **IDM-Style Live Inspector:** Proportional multi-segment progress bar (showing dynamic work-stealing splits in real time), auto-scaled real-time throughput graph, per-segment table, and live per-download speed limiting.
- **Add URL & Batch Import:** Async URL preflight probe (filename, size, `Accept-Ranges` badge) plus multi-line batch URL import.
- **Appearance Settings (Persisted):** Tabbed Settings window (`General` / `Appearance` / `Browser`) with live preview for **Theme Mode** (`Dark` / `Light`), **Accent Color** (6 curated swatches + custom RGB picker), **Font Size** (`11–20 px` slider + presets), and **Button Padding** (`X: 6–26 px`, `Y: 3–16 px` sliders + presets), persisted to `gui_settings.json`.
- **Vector Icons & Embedded Windows Icon:** Crisp painted vector icons across the toolbar, sidebar, table, empty state, and inspector, plus multi-resolution `assets/adm.ico` (16/32/48/256 px) embedded into `adm-gui.exe` and `adm-setup.exe`.
- **Reliable System Tray:** Immediate OS-callback handlers (`MenuEvent::set_event_handler` / `TrayIconEvent::set_event_handler`) ensure `Quit`, `Show Window`, `Pause All`, and `Resume All` execute reliably even when minimized/hidden in the tray.
- **Built-in Demo (`Demo 16 MiB`):** Starts an in-process localhost HTTP/1.1 range server so you can watch 8-thread segmentation, pause/resume, and speed graphing immediately.

### CLI Usage (`adm`)

```bash
# Multi-threaded download (8 connections by default) with live segment bar
adm download https://example.com/archive.tar.gz -o ./downloads -c 8

# Multi-threaded HLS stream download (master -> highest bitrate variant -> merged .ts)
adm download https://example.com/master.m3u8 -o ./downloads -c 8

# With speed cap (e.g. 5M or 500K) and SHA-256 verification
adm download https://example.com/file.iso -c 16 --limit 5M --sha256 <expected-hex>

# Inspect remote headers, filename, ETag, and Range support
adm inspect https://example.com/file.iso

# List persisted downloads and resume a paused/interrupted download (Ctrl+C pauses cleanly)
adm list
adm resume <download-id> -c 8

# Run in-process localhost throughput benchmark
adm bench --size-mb 16 -c 8
adm bench --size-mb 16 -c 8 --per-conn-mbps 10
```

## Packaging, Installers & CI/CD (Phase 4)

All platforms share reproducible, lightweight packaging scripts under `packaging/`:

| Platform | Script / Config | Artifacts |
| :--- | :--- | :--- |
| **Windows x64** | `packaging/windows/package-windows.ps1`, `arham-download-manager.wxs`, `arham-download-manager.iss` | Graphical `ArhamDownloadManager-<ver>-Setup.exe` (self-extracting `adm-setup` wizard + uninstaller + Add/Remove Programs entry + shortcuts + user `PATH` + native host), portable `.zip`, and optional WiX v4 `.msi` / Inno Setup `.iss` |
| **macOS** | `packaging/macos/package-macos.sh`, `Info.plist` | `Arham Download Manager.app` bundle, `.tar.gz`, and `.dmg` (optional `APPLE_SIGNING_IDENTITY` codesign) |
| **Linux** | `packaging/linux/package-linux.sh`, `arham-download-manager.desktop` | Portable `.tar.gz` (with `install.sh`/`uninstall.sh`), `.deb` (via `dpkg-deb`), and optional `.AppImage` |
| **Browser Extension** | `packaging/extension/package-extension.py` | Deterministic `extension-chromium.zip` & `extension-firefox.xpi` (`9,110` bytes, identical SHA-256 `48eb7a79...00004`) |

```powershell
# Package Windows portable bundle & browser extension archives locally
powershell -ExecutionPolicy Bypass -File packaging/windows/package-windows.ps1
python packaging/extension/package-extension.py
```

- **GitHub Actions CI (`.github/workflows/ci.yml`):** Runs `cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, `cargo test --workspace`, `cargo build --release --workspace`, extension syntax/JSON checks, and packaging smoke tests on `windows-latest`, `macos-latest`, and `ubuntu-latest`.
- **GitHub Actions Release (`.github/workflows/release.yml`):** Triggered by `v*` tags (or manual dispatch). Builds Windows x64, macOS (`arm64` & `x64`), Linux x64, and browser extension archives, supports optional Authenticode (`WINDOWS_CERT_PFX_BASE64`, `WINDOWS_CERT_PASSWORD`) and Apple (`APPLE_SIGNING_IDENTITY`) signing secrets, generates consolidated `SHA256SUMS.txt`, and publishes GitHub Release assets.

## Release Metrics & Audits (Windows x86_64)

### Binary Footprint & Tests (CFG-Hardened Release)

| Artifact | Size | SHA-256 | Notes |
| :--- | ---: | :--- | :--- |
| `target/release/adm-native-host.exe` | `480,256` bytes (**0.46 MiB**) | `ab8fd895...03d1b` | Pure `std` + `serde`, CFG enabled (+3.5 KiB vs pre-CFG) |
| `target/release/adm.exe` (CLI) | `5,345,280` bytes (**5.10 MiB**) | `f9d7b250...8d9b4` | HTTP/HTTPS/HLS + bundled SQLite + `rustls`, CFG enabled |
| `target/release/adm-gui.exe` (Desktop GUI) | `8,885,248` bytes (**8.47 MiB**) | `2c783e99...17a8` | Pure native `eframe`/`egui` + vector icons + embedded `.ico` + CFG enabled |
| `dist/ArhamDownloadManager-0.1.0-Setup.exe` | `11,261,436` bytes (**10.74 MiB**) | `54775e50...7d90` | Graphical SFX installer/uninstaller (`ADMSETP1` overlay), CFG enabled |
| `dist/arham-download-manager-0.1.0-windows-x64.zip` | `7,413,897` bytes (**7.07 MiB**) | `99089bc7...e0d8` | Complete portable suite (GUI, CLI, native host, extension, docs, scripts) |
| `dist/arham-download-manager-0.1.0-extension-chromium.zip` / `.xpi` | `9,110` bytes (**8.9 KiB**) | `48eb7a79...00004` | Deterministic Manifest V3 archive, 0 external requests |

- **Quality gates:** `cargo fmt --all -- --check` clean, `cargo clippy --workspace --all-targets -- -D warnings` clean (0 warnings), `cargo test --workspace` **43/43** passing (`24` core unit, `8` HTTP stress, `2` queue, `1` IPC, `1` HLS, `3` GUI unit, `2` native-host protocol, `2` setup bundle unit).
- **Binary hardening config (`.cargo/config.toml`):** `-C control-flow-guard` on Windows MSVC (`x86_64`/`aarch64`), `-Wl,-z,relro,-z,now` (Full RELRO) on Linux GNU (`x86_64`/`aarch64`). Unix IPC endpoint file (`ipc_endpoint.json`) is restricted to mode `0600`.

### Benchmark (`adm bench --size-mb 16 -c 8`, CFG-Hardened)

| Mode | 1 Thread | 8 Threads | Speedup | Integrity |
| :--- | ---: | ---: | ---: | :--- |
| Uncapped localhost loopback | 117.68 MB/s (0.136s, 1 seg) | **195.86 MB/s** (0.082s, 10 seg) | **1.66×** | SHA-256 verified |
| 10.0 MB/s per-connection cap | 7.98 MB/s (2.006s, 1 seg) | **53.08 MB/s** (0.301s, 8 seg) | **6.65×** | SHA-256 verified |

### REA Security, Hardening & Release Exposure Audits

- **Phase 4 CFG-Hardened `inspect_binary_hardening` (all 3 Windows executables):**
  - `adm-native-host.exe` (`ev_f6c1829672b3fc4eceb2e61110f165028db135dff3f76ed97ea492736053de59`), `adm.exe` (`ev_794b7db0792ad00febee0aa3bf8f1cc583977f0188441b7bfb7c3c3de6ee50b9`), `adm-gui.exe` (`ev_7d7e8362c1dda6483007cc7e1f4ce857ba5eaff671597e0fad3cceeb58871b1a`):
  - **Observed enabled:** `dynamic_base` (ASLR), `high_entropy_va`, `nx_compat` (DEP/NX), **`guard_cf`** (`DllCharacteristics` bit `0x4000`, upgraded from disabled in Phases 1–3), and `cfg_instrumented`.
  - **Observed disabled:** `authenticode_present` (unsigned local build; optional CI signing supported in `release.yml`).
- **Phase 4 `audit_release_exposure` on `dist/arham-download-manager-0.1.0-windows-x64`** (`ev_77cdcd6a9d277ba774bc0ecbd4a52cf72061253afdc78a30d0b2fe2ce9021b1e`):
  - `0` high, `0` medium, `1` low (`native.pdb_path`: MSVC CodeView PDB filenames `adm_gui.pdb`, `adm_native_host.pdb`, `adm.pdb` referenced in PE debug directory).
  - `native.debug_companions`: `not_observed` (`0` `.pdb`/`.map`/`.dSYM`/`.debug` files shipped).
  - `text.credential_markers`: `not_observed` (`9` text files scanned, `0` hits).
  - `packaging.extractable_payload`: `not_observed`.
  - `unknown`/`not_assessed` checks retained transparently (`javascript.source_maps`, `go.build_paths`, `rust.dependency_metadata`, `native.hardening` — verified separately above, `android.manifest`).
- **Phase 4 `inspect_artifact` on `dist/arham-download-manager-0.1.0-windows-x64.zip`** (`ev_09d4e9eac08cd6d2f46b0b89c9677584f47682339412ad9cb61ec201628a7a73`, parent `ev_805341308dda911e5d507e75cf67ee9ba2216644efa9b15da640743b163cb311`):
  - `16` nodes, `16` occurrences, `0` integrity contradictions, `0` symlinks, complete central-directory coverage.
- **Earlier Audits (Imports & JS Extension):**
  - `adm-native-host.exe` imports (`ev_b4a8af61a2039a33feea3ee2712b9b076b1ccb14082d949975b3abce59bc2b4e`): `12` standard Windows/CRT DLLs, `129` imports, `0` delay-load imports.
  - `browser-extension/` (`ev_cbfb3dbcbd86d2bb29f3237466672baab33f3389f9bc4214e3353839a21d696e`): `4` relevant files, `2` parsed JS sources, `0` parse failures, `0` direct external request relations, `0` child-process relations.
  - `adm-gui.exe` imports (`ev_e70c5fe88b103f32e74ff0a2faccd92e5d8308fd7f6bbedacf5d4f14fc45f82b`): `26` standard Win32/OpenGL/CRT DLLs, zero Electron/WebView2/OpenSSL DLLs.
  - `adm.exe` imports (`ev_8c286af9f78dee37a5ea4769c1b39dc3404e2ac0adcb983858e1f36f5fb4020f`): `17` standard Windows system/CRT DLLs.

## Roadmap

- **Phase 1 (Complete):** Core engine (`adm-core`), CLI (`adm`), HTTP stress-test suite, benchmarks, and REA binary audit.
- **Phase 2 (Complete):** Pure-native desktop GUI (`adm-gui`, `eframe`/`egui`), multi-download queue & categories, IDM-style live segment visualizer, throughput graph, system tray, clipboard watcher, local demo server, and REA binary audit.
- **Phase 3 (Complete):** Authenticated local IPC bridge, multi-threaded HLS (`.m3u8`) downloader, ultra-lean Native Messaging host (`adm-native-host`), Manifest V3 browser extension (Chrome/Edge/Brave/Firefox), and REA audits.
- **Phase 4 (Complete):** Formatting/clippy gates, Unix IPC `0600` permissions, MSVC Control Flow Guard & Linux Full RELRO hardening, cross-platform packaging (`.zip`/WiX `.msi`, `.app`/`.dmg`/`.tar.gz`, `.deb`/`.tar.gz`/`.AppImage`, deterministic `.zip`/`.xpi`), GitHub Actions CI & release workflows with optional signing, and final REA release exposure audit.
- **Phase 5 (Complete):** Immediate OS-callback system tray `Quit`/`Show` fix, persistent Appearance Settings (font size, accent color, button padding, Dark/Light), redesigned vector-icon UI with embedded `assets/adm.ico`, and native self-extracting Windows `Setup.exe` graphical installer & uninstaller (`adm-setup`).
  - **REA Audits:**
    - `adm-gui.exe` resources (`inspect_pe_resources` `ev_dccc2920a4387ee3ebbd7a7703ce87734bd9fa7ff58d081ca41e1345b29048b0`): `4` embedded 32-bit `RT_ICON` entries (16/32/48/256 px), `1` `RT_GROUP_ICON`, `1` `RT_VERSION`, `0` header anomalies.
    - `adm-gui.exe` hardening (`inspect_binary_hardening` `ev_44c9633762ae310d5143f27318fff1fb12873c64d0004c9ceca8f5212063f550`): ASLR, `high_entropy_va`, DEP/NX, `guard_cf`, `cfg_instrumented` enabled.
    - `ArhamDownloadManager-0.1.0-Setup.exe` hardening (`ev_cb32e841a8c920193bd5b8f40ad9c00f1c51a11a4af7df6b903183f53c3e23f5`) & overlay (`ev_27582882b9b2f57f7f796109fef4f4f5cc5ff630a032470d8189bbb217f5cd4a`): CFG enabled; clean PE end `3,850,240`, gzip `ADMSETP1` payload overlay `7,411,196` bytes, `0` header anomalies.
