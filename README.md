# Arham Download Manager

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager inspired by Internet Download Manager (IDM), built in Rust.

## Design Principles

- **Lightweight:** Single native release binary (**4.99 MiB** for `adm.exe` on Windows x64), bundled SQLite & `rustls`, zero OpenSSL/WebView/Electron overhead.
- **Super Fast:** IDM-style dynamic work-stealing HTTP Range segmentation with keep-alive HTTP/1.1 connection reuse and zero-merge positional disk writes (`seek_write` on Windows, `write_at` on macOS/Linux).
- **Crash-Safe Resume:** SQLite (WAL mode) state persistence with `If-Range` (`ETag` / `Last-Modified`) validation to prevent silent file corruption.
- **Cross-Platform:** Shared Rust core engine targeting Windows, macOS, and Linux.

## Workspace Layout

```text
crates/
  adm-core/   # Platform-agnostic multi-threaded download engine library
  adm-cli/    # Lightweight headless CLI (`adm`) with ANSI segment progress bar
```

## Build & Run

```bash
# Run unit tests + 8-scenario local HTTP stress-test suite
cargo test --workspace

# Build optimized release binary (LTO thin, stripped, panic=abort)
cargo build --release --workspace
```

### CLI Usage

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

## Phase 1 Results (Windows x86_64)

### Binary Footprint & Tests

- **Release binary (`target/release/adm.exe`):** `5,228,032 bytes` (**4.99 MiB**)
- **SHA-256:** `a9f5de2305a90d074d0a94b17b72cd5b6fd6e1c9a679d98c18780ce0eea9bc31`
- **Test suite:** `18/18` unit tests + `8/8` local HTTP integration tests passing (0 warnings)

### Benchmark (`adm bench --size-mb 16 -c 8`)

| Mode | 1 Thread | 8 Threads | Speedup | Integrity |
| :--- | ---: | ---: | ---: | :--- |
| Uncapped localhost loopback | 142.19 MB/s (0.113s, 1 seg) | 155.41 MB/s (0.103s, 9 seg) | 1.09× | SHA-256 verified |
| 10.0 MB/s per-connection cap | 7.95 MB/s (2.012s, 1 seg) | **50.75 MB/s** (0.315s, 8 seg) | **6.38×** | SHA-256 verified |

### REA Binary Hardening & PE Import Audit

Audited `target/release/adm.exe` with REA (`inspect_binary_hardening`, `inspect_pe_imports`):

- **Hardening flags observed** (`ev_a00695019691a60b7b9d31cfb638ef76350ea772dea8a0078c032c98eeab14a3`):
  - `dynamic_base` (ASLR): **enabled**
  - `high_entropy_va`: **enabled**
  - `nx_compat` (DEP/NX): **enabled**
  - `cfg_instrumented` (`IMAGE_GUARD_CF_INSTRUMENTED` linker flag): **enabled** (`guard_cf` `DllCharacteristics` bit `0x4000` is clear)
  - `authenticode_present`: disabled (unsigned local build)
- **PE Imports observed** (`ev_8c286af9f78dee37a5ea4769c1b39dc3404e2ac0adcb983858e1f36f5fb4020f`):
  - `17` DLLs, `213` functions, `0` delay-load imports, `0` parser issues
  - Only standard Windows system & MSVC CRT libraries (`kernel32.dll`, `ntdll.dll`, `ws2_32.dll`, `bcrypt.dll`, `bcryptprimitives.dll`, `ADVAPI32.dll`, `VCRUNTIME140.dll`, `api-ms-win-core-synch-l1-2-0.dll`, `api-ms-win-crt-*.dll`) — zero external third-party DLL dependencies.

## Roadmap

- **Phase 1 (Complete):** Core engine (`adm-core`), CLI (`adm`), deterministic local HTTP stress-test suite, benchmarks, and REA binary audit.
- **Phase 2:** Lightweight pure-native desktop GUI (`egui` or `iced`) with IDM-style segment visualizer, queues, and system tray.
- **Phase 3:** Browser extension (Manifest V3) and Native Messaging host for download interception.
- **Phase 4:** Cross-platform installers (`.msi`, `.dmg`, `.AppImage`/`.deb`), code signing, and release hardening.
