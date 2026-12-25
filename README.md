# Arham Download Manager

A lightweight, super-fast, cross-platform (Windows, macOS, Linux) multi-threaded download manager inspired by Internet Download Manager (IDM), built in Rust.

## Design Principles

- **Lightweight:** Small native release binary, minimal RAM footprint (~15–25 MB target for the native GUI; even lower for the CLI).
- **Super Fast:** IDM-style dynamic work-stealing HTTP Range segmentation with keep-alive connection reuse and zero-merge positional disk writes (`seek_write` on Windows, `write_at` on macOS/Linux).
- **Crash-Safe Resume:** SQLite (WAL mode) state persistence with `If-Range` (`ETag` / `Last-Modified`) validation to prevent silent file corruption.
- **Cross-Platform:** Shared Rust core engine targeting Windows, macOS, and Linux.

## Workspace Layout

```text
crates/
  adm-core/   # Platform-agnostic multi-threaded download engine library
  adm-cli/    # Lightweight headless CLI (`adm`) with ANSI segment progress bar
```

## Roadmap

- **Phase 1 (Current):** Core engine (`adm-core`), CLI (`adm`), deterministic local HTTP stress-test suite, benchmarks, and REA binary hardening audit.
- **Phase 2:** Lightweight pure-native desktop GUI (`egui` or `iced`) with IDM-style segment visualizer, queues, and system tray.
- **Phase 3:** Browser extension (Manifest V3) and Native Messaging host for download interception.
- **Phase 4:** Cross-platform installers (`.msi`, `.dmg`, `.AppImage`/`.deb`) and release hardening.
