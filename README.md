# Arham Download Manager

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager inspired by Internet Download Manager (IDM), built in Rust.

## Design Principles

- **Lightweight:** Pure native release binaries (**4.99 MiB** CLI `adm.exe`, **8.08 MiB** native GUI `adm-gui.exe` on Windows x64) with bundled SQLite & `rustls`, zero OpenSSL/WebView2/Electron overhead.
- **Super Fast:** IDM-style dynamic work-stealing HTTP Range segmentation with keep-alive HTTP/1.1 connection reuse and zero-merge positional disk writes (`seek_write` on Windows, `write_at` on macOS/Linux).
- **Crash-Safe Resume:** SQLite (WAL mode) state persistence with `If-Range` (`ETag` / `Last-Modified`) validation to prevent silent file corruption.
- **Cross-Platform:** Shared Rust core engine targeting Windows, macOS, and Linux.

## Workspace Layout

```text
crates/
  adm-core/   # Platform-agnostic multi-threaded download engine, categories & queue manager
  adm-cli/    # Lightweight headless CLI (`adm`) with ANSI segment progress bar
  adm-gui/    # Pure-native desktop GUI (`adm-gui`, eframe/egui) with tray & live visualizer
```

## Build & Run

```bash
# Run all unit, HTTP stress-test, queue, and GUI tests
cargo test --workspace

# Build optimized release binaries (LTO thin, stripped, panic=abort)
cargo build --release --workspace

# Launch the native desktop GUI
cargo run --release -p adm-gui
# or directly:
target/release/adm-gui.exe
```

### Desktop GUI (`adm-gui`) Features

- **Main Dashboard:** Status filters (`All`, `Active`, `Queued`, `Paused`, `Completed`, `Failed`), File Categories (`Compressed`, `Documents`, `Music`, `Programs`, `Video`, `Other`), live search, and right-click context menu.
- **IDM-Style Live Inspector:** Proportional multi-segment progress bar (showing dynamic work-stealing splits in real time), auto-scaled real-time throughput graph, per-segment table, and live per-download speed limiting.
- **Add URL & Batch Import:** Async URL preflight probe (filename, size, `Accept-Ranges` badge) plus multi-line batch URL import.
- **System Tray & Clipboard Watcher:** Minimize-to-tray background downloads (`Show Window`, `Pause All`, `Resume All`, `Quit`), opt-in clipboard URL detector, Dark/Light theme, and Settings modal.
- **Built-in Demo (`Demo 16 MiB`):** Starts an in-process localhost HTTP/1.1 range server so you can watch 8-thread segmentation, pause/resume, and speed graphing immediately.

### CLI Usage (`adm`)

```bash
# Multi-threaded download (8 connections by default) with live segment bar
adm download https://example.com/archive.tar.gz -o ./downloads -c 8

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

| Artifact | Size | SHA-256 |
| :--- | ---: | :--- |
| `target/release/adm.exe` (CLI) | `5,230,080` bytes (**4.99 MiB**) | `a9f5de23...9bc31` (Phase 1 audit) |
| `target/release/adm-gui.exe` (Desktop GUI) | `8,475,136` bytes (**8.08 MiB**) | `1c30dbf46cec30e8225c084fe530e6a3c3f6537f98baacae9e37dac6f3a6a486` |

- **Test suite:** `19/19` core unit + `8/8` HTTP integration + `2/2` queue manager + `1/1` GUI unit tests passing (0 warnings).

### Benchmark (`adm bench --size-mb 16 -c 8`)

| Mode | 1 Thread | 8 Threads | Speedup | Integrity |
| :--- | ---: | ---: | ---: | :--- |
| Uncapped localhost loopback | 142.19 MB/s (0.113s, 1 seg) | 155.41 MB/s (0.103s, 9 seg) | 1.09× | SHA-256 verified |
| 10.0 MB/s per-connection cap | 7.95 MB/s (2.012s, 1 seg) | **50.75 MB/s** (0.315s, 8 seg) | **6.38×** | SHA-256 verified |

### REA Binary Hardening & PE Import Audits

- **`adm-gui.exe`** (`inspect_binary_hardening` `ev_fe4e2144908c3fb252974d916cc1d527c1121b5446ae59d0f0da21338f734aed`, `inspect_pe_imports` `ev_e70c5fe88b103f32e74ff0a2faccd92e5d8308fd7f6bbedacf5d4f14fc45f82b`):
  - **Hardening:** `dynamic_base` (ASLR), `high_entropy_va`, `nx_compat` (DEP/NX), and `cfg_instrumented` enabled (`guard_cf` bit `0x4000` clear; Authenticode unsigned local build).
  - **Imports:** `26` DLLs, `405` functions, `0` delay-load imports, `0` parser issues — pure standard Windows Win32/OpenGL/CRT libraries (`kernel32.dll`, `user32.dll`, `gdi32.dll`, `opengl32.dll`, `ws2_32.dll`, `dwmapi.dll`, `shell32.dll`, `comctl32.dll`, `bcrypt.dll`, `VCRUNTIME140.dll`, `api-ms-win-crt-*.dll`). Zero Electron, WebView2, or OpenSSL DLLs.
- **`adm.exe`** (`inspect_binary_hardening` `ev_a00695019691a60b7b9d31cfb638ef76350ea772dea8a0078c032c98eeab14a3`, `inspect_pe_imports` `ev_8c286af9f78dee37a5ea4769c1b39dc3404e2ac0adcb983858e1f36f5fb4020f`):
  - **Hardening:** `dynamic_base` (ASLR), `high_entropy_va`, `nx_compat` (DEP/NX), and `cfg_instrumented` enabled (`guard_cf` bit `0x4000` clear; Authenticode unsigned local build).
  - **Imports:** `17` DLLs, `213` functions, `0` delay-load imports, `0` parser issues — only standard Windows system & CRT libraries.

## Roadmap

- **Phase 1 (Complete):** Core engine (`adm-core`), CLI (`adm`), HTTP stress-test suite, benchmarks, and REA binary audit.
- **Phase 2 (Complete):** Pure-native desktop GUI (`adm-gui`, `eframe`/`egui`), multi-download queue & categories, IDM-style live segment visualizer, throughput graph, system tray, clipboard watcher, local demo server, and REA binary audit.
- **Phase 3:** Browser extension (Manifest V3) and Native Messaging host for download interception.
- **Phase 4:** Cross-platform installers (`.msi`, `.dmg`, `.AppImage`/`.deb`), code signing, and release hardening.
