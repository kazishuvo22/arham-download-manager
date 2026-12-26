# Arham Download Manager

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager inspired by Internet Download Manager (IDM), built in Rust.

## Design Principles

- **Lightweight:** Pure native release binaries (**5.05 MiB** CLI `adm.exe`, **8.30 MiB** native GUI `adm-gui.exe`, **0.45 MiB** native messaging host `adm-native-host.exe` on Windows x64) with bundled SQLite & `rustls`, zero OpenSSL/WebView2/Electron overhead.
- **Super Fast:** IDM-style dynamic work-stealing HTTP Range segmentation with keep-alive HTTP/1.1 connection reuse, zero-merge positional disk writes (`seek_write` on Windows, `write_at` on macOS/Linux), and concurrent HLS (`.m3u8`) segment downloading.
- **Crash-Safe Resume:** SQLite (WAL mode) state persistence with `If-Range` (`ETag` / `Last-Modified`) validation to prevent silent file corruption.
- **Cross-Platform:** Shared Rust core engine targeting Windows, macOS, and Linux.

## Workspace Layout

```text
crates/
  adm-core/         # Multi-threaded HTTP/HLS engine, categories, queue manager & authenticated IPC
  adm-cli/          # Lightweight headless CLI (`adm`) with ANSI segment progress bar
  adm-gui/          # Pure-native desktop GUI (`adm-gui`, eframe/egui) with tray & live visualizer
  adm-native-host/  # Ultra-lean WebExtensions Native Messaging host (`adm-native-host`)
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
- **System Tray, Clipboard Watcher & Browser Settings:** Minimize-to-tray background downloads, opt-in clipboard URL detector, Dark/Light theme, authenticated IPC listener status, and one-click Native Host registration.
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

## Release Metrics & Audits (Windows x86_64)

### Binary Footprint & Tests

| Artifact | Size | Notes |
| :--- | ---: | :--- |
| `target/release/adm-native-host.exe` | `476,672` bytes (**0.45 MiB**) | SHA-256 `bb0e649e...742e4`, pure `std` + `serde` |
| `target/release/adm.exe` (CLI) | `5,292,032` bytes (**5.05 MiB**) | HTTP/HTTPS/HLS + bundled SQLite + `rustls` |
| `target/release/adm-gui.exe` (Desktop GUI) | `8,700,928` bytes (**8.30 MiB**) | Pure native `eframe`/`egui` + tray + IPC server |
| `browser-extension/` (Manifest V3) | `11,596` bytes (**11.3 KiB** text) | Zero dependencies, 0 external HTTP requests |

- **Test suite (`cargo test --workspace`):** **39/39** passing with 0 warnings (`24` core unit, `8` HTTP stress, `2` queue, `1` IPC, `1` HLS, `1` GUI unit, `2` native-host protocol).

### Benchmark (`adm bench --size-mb 16 -c 8`)

| Mode | 1 Thread | 8 Threads | Speedup | Integrity |
| :--- | ---: | ---: | ---: | :--- |
| Uncapped localhost loopback | 142.19 MB/s (0.113s, 1 seg) | 155.41 MB/s (0.103s, 9 seg) | 1.09× | SHA-256 verified |
| 10.0 MB/s per-connection cap | 7.95 MB/s (2.012s, 1 seg) | **50.75 MB/s** (0.315s, 8 seg) | **6.38×** | SHA-256 verified |

### REA Security & Hygiene Audits

- **`adm-native-host.exe`** (`inspect_binary_hardening` `ev_3c509732f6c929fef80befc258568e6dfd8b3805da0cea69435cb3dc51ffa673`, `inspect_pe_imports` `ev_b4a8af61a2039a33feea3ee2712b9b076b1ccb14082d949975b3abce59bc2b4e`):
  - **Hardening:** `dynamic_base` (ASLR), `high_entropy_va`, `nx_compat` (DEP/NX), and `cfg_instrumented` enabled (`guard_cf` bit `0x4000` clear; unsigned local build).
  - **Imports:** Only `12` standard Windows system/CRT DLLs, `129` functions, `0` delay-load imports, `0` parser issues.
- **`browser-extension/`** (`analyze_javascript_application` `ev_cbfb3dbcbd86d2bb29f3237466672baab33f3389f9bc4214e3353839a21d696e`):
  - `4` relevant files, `2` parsed JS sources, `0` parse failures, `0` invalid UTF-8 files, `0` direct external request relations, `0` child-process relations.
- **`adm-gui.exe`** (Phase 2 audit: `ev_fe4e2144908c3fb252974d916cc1d527c1121b5446ae59d0f0da21338f734aed`, `ev_e70c5fe88b103f32e74ff0a2faccd92e5d8308fd7f6bbedacf5d4f14fc45f82b`):
  - ASLR, `high_entropy_va`, DEP/NX, and `cfg_instrumented` enabled; `26` standard Win32/OpenGL/CRT DLLs, zero Electron/WebView2/OpenSSL DLLs.
- **`adm.exe`** (Phase 1 audit: `ev_a00695019691a60b7b9d31cfb638ef76350ea772dea8a0078c032c98eeab14a3`, `ev_8c286af9f78dee37a5ea4769c1b39dc3404e2ac0adcb983858e1f36f5fb4020f`):
  - ASLR, `high_entropy_va`, DEP/NX, and `cfg_instrumented` enabled; `17` standard Windows system/CRT DLLs.

## Roadmap

- **Phase 1 (Complete):** Core engine (`adm-core`), CLI (`adm`), HTTP stress-test suite, benchmarks, and REA binary audit.
- **Phase 2 (Complete):** Pure-native desktop GUI (`adm-gui`, `eframe`/`egui`), multi-download queue & categories, IDM-style live segment visualizer, throughput graph, system tray, clipboard watcher, local demo server, and REA binary audit.
- **Phase 3 (Complete):** Authenticated local IPC bridge, multi-threaded HLS (`.m3u8`) downloader, ultra-lean Native Messaging host (`adm-native-host`), Manifest V3 browser extension (Chrome/Edge/Brave/Firefox), and REA audits.
- **Phase 4:** Cross-platform installers (`.msi`, `.dmg`, `.AppImage`/`.deb`), code signing, and release hardening.
