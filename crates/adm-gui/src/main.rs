#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod clipboard;
mod fonts;
mod icon;
mod prefs;
mod single_instance;
mod theme;
mod tray;
mod ui;

use std::path::PathBuf;
use std::sync::Arc;

use adm_core::{default_state_db_path, DownloadConfig, DownloadManager};
use eframe::egui;

use crate::app::AdmApp;

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let start_minimized_arg = args
        .iter()
        .any(|a| a == "--autostart" || a == "--minimized" || a == "--tray");
    let initial_url = args
        .iter()
        .find(|a| a.starts_with("http://") || a.starts_with("https://"))
        .cloned();
    let start_minimized = start_minimized_arg && initial_url.is_none();

    let Some(_single_instance_guard) = single_instance::SingleInstanceGuard::try_acquire() else {
        let _ = single_instance::activate_existing_instance(
            &adm_core::default_ipc_endpoint_path(),
            initial_url.as_deref(),
            start_minimized,
        );
        return Ok(());
    };

    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .thread_name("adm-worker")
        .build()
        .expect("failed to start Tokio runtime");

    let db_path = default_state_db_path();
    let default_cfg = DownloadConfig {
        state_db_path: Some(db_path.clone()),
        ..Default::default()
    };
    let manager = DownloadManager::new(db_path, 3, default_cfg, rt.handle().clone())
        .expect("failed to initialize download manager");

    let default_dir = default_downloads_dir();
    let (icon_rgba, width, height) = icon::generate_app_icon_rgba();
    let mut viewport = egui::ViewportBuilder::default()
        .with_title("Arham Download Manager")
        .with_inner_size([1140.0, 700.0])
        .with_min_inner_size([640.0, 420.0])
        .with_visible(!start_minimized)
        .with_active(!start_minimized)
        .with_icon(Arc::new(egui::IconData {
            rgba: icon_rgba,
            width,
            height,
        }));
    if start_minimized {
        // `eframe` 0.31 calls `window.set_visible(true)` once right after painting frame 1;
        // place the window off-screen so that single frame never flashes or steals focus.
        viewport = viewport.with_position([-32000.0, -32000.0]);
    }

    let options = eframe::NativeOptions {
        viewport,
        ..Default::default()
    };

    eframe::run_native(
        "Arham Download Manager",
        options,
        Box::new(move |cc| {
            Ok(Box::new(AdmApp::new(
                cc,
                rt,
                manager,
                default_dir,
                initial_url,
                start_minimized,
            )))
        }),
    )
}

fn default_downloads_dir() -> PathBuf {
    #[cfg(windows)]
    if let Ok(profile) = std::env::var("USERPROFILE") {
        let p = PathBuf::from(profile).join("Downloads");
        if p.exists() {
            return p;
        }
    }
    #[cfg(unix)]
    if let Ok(home) = std::env::var("HOME") {
        let p = PathBuf::from(home).join("Downloads");
        if p.exists() {
            return p;
        }
    }
    std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."))
}
