# AGENTS.md — Arham Download Manager

Guidance for AI coding agents working in this repository. Keep changes minimal, cross-platform (Windows, macOS, Linux), and aligned with the project's low-footprint pure-Rust design.

## Tech Stack & Workspace Layout

Rust 2021 Cargo workspace (`Cargo.toml`, `resolver = "2"`, release profile: `opt-level = 3`, `lto = "thin"`, `codegen-units = 1`, `strip = true`, `panic = "abort"`):

- `crates/adm-core/` — Shared download engine library: multi-threaded HTTP Range work-stealing (`engine.rs`, `worker.rs`, `scheduler.rs`), HLS `.m3u8` downloader (`hls.rs`), preflight probing (`probe.rs`), positional `.admpart` storage + atomic finalize (`storage.rs`), SQLite WAL persistence (`state.rs`), queue & categories (`queue.rs`, `category.rs`), token-bucket throttling (`throttle.rs`), streaming SHA-256 verification (`verifier.rs`), authenticated loopback IPC (`ipc.rs`), browser discovery (`browser.rs`), and GitHub Releases updater (`updater.rs`). Integration tests live in `crates/adm-core/tests/`.
- `crates/adm-cli/` — Headless CLI binary `adm` (`clap`, `tokio`) with `download`, `resume`, `list`, `inspect`, and `bench` subcommands.
- `crates/adm-gui/` — Pure-native desktop GUI binary `adm-gui` (`eframe`/`egui` 0.31 `glow`, `tray-icon`, `arboard`). Core modules: `app.rs`, `prefs.rs` (`gui_settings.json`), `theme.rs`, `tray.rs`, `clipboard.rs`, `icon.rs`, and `ui/{dashboard,dialogs,inspector,mini_window,settings,sidebar,toolbar,icons,format}.rs`.
- `crates/adm-native-host/` — Minimal WebExtensions Native Messaging host binary `adm-native-host` (`adm-core` + `serde`/`serde_json` only). Bridges Chrome/Edge/Brave/Firefox to `adm-gui` over loopback IPC and handles `--install`, `--uninstall`, `--setup-browsers`, and `--print-manifest`.
- `crates/adm-setup/` — Self-extracting graphical Windows installer/uninstaller (`eframe` + `flate2`) reading an appended `ADMSETP1` gzip payload trailer (`bundle.rs`, `ops.rs`).
- `browser-extension/` — Zero-dependency Manifest V3 extension (`manifest.json`, `background.js`, `popup.{html,js,css}`) for Chrome, Edge, Brave, and Firefox.
- `packaging/` — Cross-platform packagers (`windows/package-windows.ps1`, `windows/arham-download-manager.{iss,wxs}`, `macos/package-macos.sh`, `linux/package-linux.sh`), icon generator (`icons/generate_icons.py`), deterministic extension packager (`extension/package-extension.py`), and Edge Add-ons Publish API v1.1 client + tests (`extension/publish/{edge,env_util,test_edge}.py`).
- `.github/workflows/` — CI (`ci.yml`) and tag-triggered `v*` release pipeline (`release.yml`).

## Build, Lint & Test Commands

Run these before finishing any code change (matches `.github/workflows/ci.yml`):

```bash
# Rust formatting, lints, tests, and release build
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo build --release --workspace
```

Targeted checks when working on specific areas:

```bash
# Single crate tests
cargo test -p adm-core
cargo test -p adm-gui

# Browser extension syntax & deterministic packaging
python -m json.tool browser-extension/manifest.json > /dev/null
node --check browser-extension/background.js
node --check browser-extension/popup.js
python packaging/extension/package-extension.py
python packaging/extension/package-extension.py --target edge

# Edge publisher unit/loopback tests
python -m unittest packaging/extension/publish/test_edge.py
```

Platform packaging scripts:

```powershell
# Windows portable .zip + graphical Setup.exe (after release build)
powershell -ExecutionPolicy Bypass -File packaging/windows/package-windows.ps1
```

```bash
# macOS / Linux
bash packaging/macos/package-macos.sh
bash packaging/linux/package-linux.sh
```

Note: On Linux CI/dev hosts, building `adm-gui` requires `pkg-config`, `libgtk-3-dev`, `libayatana-appindicator3-dev`, `libxdo-dev`, `libxcb-render0-dev`, `libxcb-shape0-dev`, `libxcb-xfixes0-dev`, `libxkbcommon-dev`, `libgl1-mesa-dev`, and `libx11-dev`.

## Architecture Invariants & Gotchas

- **Zero runtime bloat:** No Electron, WebView2, or OpenSSL. `reqwest` uses `default-features = false` with `rustls-tls`; `rusqlite` uses `bundled`; `adm-native-host` must stay lean without GUI or heavy runtime dependencies. Preserve `.cargo/config.toml` hardening flags (Windows CFG, Linux Full RELRO).
- **Exact HTTP Range & crash-safe resume:** Requests use `Accept-Encoding: identity` so byte offsets match disk positions. Resume validates `If-Range` (`ETag` / `Last-Modified`), writes directly to `.admpart` via positional I/O, persists segment state in SQLite WAL mode, and atomically renames on completion.
- **Authenticated loopback IPC:** `adm-gui` listens on `127.0.0.1` and writes `ipc_endpoint.json` (256-bit token, `0600` on Unix). All `IpcEnvelope` requests must authenticate with constant-time token comparison. Keep `BrowserMessage` in `adm-native-host` and `IpcRequest`/`IpcResponse` in `adm-core::ipc` in sync.
- **GUI deferred mini viewports & dual tray (`adm-gui`):**
  - Each download gets an independent deferred viewport (`show_viewport_deferred`, keyed by `mini_viewport_id_for(id)`).
  - Keep only visible mini viewports alive (do not keep hidden viewports open, or they render as blank black windows), kick unrendered deferred viewports until `rendered_once` is set, and keep `clear_color` synchronized with the active theme palette.
  - Clicking the download progress tray icon must restore/focus the target mini window directly (via captured Win32 HWND on Windows) without waking a hidden main window.
- **Settings compatibility (`adm-gui/src/prefs.rs`):** Keep `#[serde(default)]` on `GuiPrefs` and `AppearanceSettings` and clamp numeric UI settings in `AppearanceSettings::sanitized()` so existing `gui_settings.json` files upgrade safely.
- **Updater rate limits (`adm-core/src/updater.rs`):** Resolve the latest release via the GitHub web `releases/latest` endpoint first (to avoid unauthenticated GitHub API 403 rate limits) and verify downloaded release assets against `SHA256SUMS.txt`.
- **Installer bundle safety (`adm-setup/src/bundle.rs`):** Always validate extracted archive paths through `sanitize_relative_path` (no path traversal or absolute paths) and preserve Windows sharing-violation retry behavior during upgrades.
- **Browser extension packaging:** Keep `browser_specific_settings.gecko` in `browser-extension/manifest.json` for Firefox; `package-extension.py --target edge` strips it automatically for Edge Add-ons Store submissions. Keep `browser-extension/` dependency-free with zero external network requests.

## Conventions & Boundaries

- **Commit messages:** Use Conventional Commits with scope, matching git history: `<type>(<scope>): <imperative summary>` (e.g., `feat(gui): ...`, `fix(updater): ...`, `refactor(gui): ...`, `chore(release): ...`, `docs: ...`).
- **Version bumps:** Keep all version locations in sync when cutting a release:
  1. `Cargo.toml` (`[workspace.package].version`) and `Cargo.lock`
  2. `browser-extension/manifest.json` (`version`)
  3. `packaging/windows/arham-download-manager.iss`
  4. `CHANGELOG.md`, `RELEASE_NOTES.md`, and `README.md`
- **Never commit secrets or artifacts:** Never commit `.env` (use `.env.example` as template), `/target`, `/dist`, `*.zip`, `*.admpart`, or `*.db*`.
- **License & attribution:** Preserve Apache-2.0 `LICENSE` and `NOTICE` attribution headers/files.
- **Before modifying code:** Read the target module and its tests first, follow existing error handling (`AdmError` / `thiserror` in `adm-core`), and avoid `#[allow(...)]` or clippy suppressions unless strictly justified.
