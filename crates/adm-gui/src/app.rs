use std::path::PathBuf;
use std::time::Duration;

use adm_core::{DownloadManager, FileCategory};
use eframe::egui;
use tokio::runtime::Runtime;

use crate::theme::{apply_theme, Palette, ThemeMode};

/// High-level download status filter shown in the left sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Active,
    Queued,
    Paused,
    Completed,
    Failed,
}

/// Main native desktop application state.
pub struct AdmApp {
    pub rt: Runtime,
    pub manager: DownloadManager,
    pub default_download_dir: PathBuf,
    pub selected_id: Option<String>,
    pub status_filter: StatusFilter,
    pub category_filter: FileCategory,
    pub search_query: String,
    pub theme_mode: ThemeMode,
}

impl AdmApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rt: Runtime,
        manager: DownloadManager,
        default_download_dir: PathBuf,
    ) -> Self {
        let theme_mode = ThemeMode::Dark;
        apply_theme(&cc.egui_ctx, theme_mode);

        Self {
            rt,
            manager,
            default_download_dir,
            selected_id: None,
            status_filter: StatusFilter::All,
            category_filter: FileCategory::All,
            search_query: String::new(),
            theme_mode,
        }
    }
}

impl eframe::App for AdmApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let pal = Palette::for_mode(self.theme_mode);
        let active = self.manager.active_count();

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.vertical_centered(|ui| {
                ui.add_space(40.0);
                ui.heading(
                    egui::RichText::new(format!(
                        "Arham Download Manager v{}",
                        adm_core::VERSION
                    ))
                    .color(pal.accent),
                );
                ui.label(
                    egui::RichText::new("Lightweight pure-native desktop engine ready.")
                        .color(pal.text_muted),
                );
                ui.label(format!(
                    "Downloads tracked: {} | Active: {}",
                    self.manager.list_items().len(),
                    active
                ));
            });
        });

        let interval = if active > 0 {
            Duration::from_millis(66)
        } else {
            Duration::from_millis(250)
        };
        ctx.request_repaint_after(interval);
    }
}
