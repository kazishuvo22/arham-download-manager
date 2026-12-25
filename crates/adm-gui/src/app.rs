use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Duration;

use adm_core::{probe_url, DownloadConfig, DownloadEngine, DownloadManager, FileCategory};
use eframe::egui;
use tokio::runtime::Runtime;

use crate::theme::{apply_theme, Palette, ThemeMode};
use crate::ui::dashboard::{self, RowAction};
use crate::ui::dialogs::{self, AddUrlAction, AddUrlDialog, BatchDialog};
use crate::ui::format::open_containing_folder;
use crate::ui::inspector::{self, InspectorAction};
use crate::ui::{sidebar, toolbar};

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
    pub add_dialog: AddUrlDialog,
    pub batch_dialog: BatchDialog,
    pub status_toast: Option<String>,
    pub inspector_speed_input: String,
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
        let default_conns = manager.default_connections();

        Self {
            rt,
            manager,
            default_download_dir: default_download_dir.clone(),
            selected_id: None,
            status_filter: StatusFilter::All,
            category_filter: FileCategory::All,
            search_query: String::new(),
            theme_mode,
            add_dialog: AddUrlDialog::new(default_download_dir.clone(), default_conns),
            batch_dialog: BatchDialog::new(default_download_dir, default_conns),
            status_toast: None,
            inspector_speed_input: "0".into(),
        }
    }

    fn copy_to_clipboard(&mut self, text: &str) {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_text(text.to_string());
            self.status_toast = Some("Copied URL to clipboard".into());
        }
    }
}

impl eframe::App for AdmApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let pal = Palette::for_mode(self.theme_mode);
        let all_items = self.manager.list_items();
        let active_count = self.manager.active_count();
        let aggregate_speed = self.manager.aggregate_speed_bps();

        let selected_status = self
            .selected_id
            .as_deref()
            .and_then(|id| all_items.iter().find(|i| i.id == id))
            .map(|i| i.status);

        let tb = toolbar::show(ctx, selected_status, self.theme_mode);
        if tb.open_add_url {
            self.add_dialog.open_with_url(
                String::new(),
                &self.default_download_dir,
                self.manager.default_connections(),
            );
        }
        if tb.open_batch_import {
            self.batch_dialog.dest_dir =
                self.default_download_dir.to_string_lossy().into_owned();
            self.batch_dialog.connections = self.manager.default_connections();
            self.batch_dialog.open = true;
        }
        if tb.resume_selected {
            if let Some(ref id) = self.selected_id {
                let _ = self.manager.resume(id);
            }
        }
        if tb.pause_selected {
            if let Some(ref id) = self.selected_id {
                self.manager.pause(id);
            }
        }
        if tb.cancel_selected {
            if let Some(ref id) = self.selected_id {
                self.manager.cancel(id);
            }
        }
        if tb.remove_selected {
            if let Some(id) = self.selected_id.take() {
                let _ = self.manager.remove(&id, false);
            }
        }
        if tb.pause_all {
            self.manager.pause_all();
        }
        if tb.resume_all {
            self.manager.resume_all();
        }
        if tb.toggle_theme {
            self.theme_mode = match self.theme_mode {
                ThemeMode::Dark => ThemeMode::Light,
                ThemeMode::Light => ThemeMode::Dark,
            };
            apply_theme(ctx, self.theme_mode);
        }

        sidebar::show(
            ctx,
            &all_items,
            &mut self.status_filter,
            &mut self.category_filter,
            aggregate_speed,
            active_count,
            pal,
        );

        if let Some(selected_item) = self
            .selected_id
            .as_deref()
            .and_then(|id| all_items.iter().find(|i| i.id == id))
        {
            if let Some(insp_action) =
                inspector::show(ctx, selected_item, &mut self.inspector_speed_input, pal)
            {
                match insp_action {
                    InspectorAction::Pause(id) => self.manager.pause(&id),
                    InspectorAction::Resume(id) => {
                        let _ = self.manager.resume(&id);
                    }
                    InspectorAction::Cancel(id) => self.manager.cancel(&id),
                    InspectorAction::SetSpeedLimit { id, bps } => {
                        self.manager.set_download_speed_limit(&id, bps);
                    }
                    InspectorAction::OpenFolder(path) => open_containing_folder(&path),
                    InspectorAction::CopyUrl(url) => self.copy_to_clipboard(&url),
                }
            }
        }

        let query = self.search_query.trim().to_ascii_lowercase();
        let filtered: Vec<_> = all_items
            .iter()
            .filter(|i| match self.status_filter {
                StatusFilter::All => true,
                StatusFilter::Active => i.status == adm_core::DownloadStatus::Active,
                StatusFilter::Queued => i.status == adm_core::DownloadStatus::Pending,
                StatusFilter::Paused => i.status == adm_core::DownloadStatus::Paused,
                StatusFilter::Completed => i.status == adm_core::DownloadStatus::Completed,
                StatusFilter::Failed => matches!(
                    i.status,
                    adm_core::DownloadStatus::Failed | adm_core::DownloadStatus::Cancelled
                ),
            })
            .filter(|i| {
                self.category_filter == FileCategory::All || i.category == self.category_filter
            })
            .filter(|i| {
                query.is_empty()
                    || i.filename.to_ascii_lowercase().contains(&query)
                    || i.url.to_ascii_lowercase().contains(&query)
            })
            .collect();

        egui::CentralPanel::default().show(ctx, |ui| {
            if let Some(row_action) = dashboard::show(
                ui,
                &filtered,
                self.selected_id.as_deref(),
                &mut self.search_query,
                pal,
            ) {
                match row_action {
                    RowAction::Select(id) => self.selected_id = Some(id),
                    RowAction::Resume(id) => {
                        let _ = self.manager.resume(&id);
                    }
                    RowAction::Pause(id) => self.manager.pause(&id),
                    RowAction::Cancel(id) => self.manager.cancel(&id),
                    RowAction::Remove(id) => {
                        if self.selected_id.as_deref() == Some(id.as_str()) {
                            self.selected_id = None;
                        }
                        let _ = self.manager.remove(&id, false);
                    }
                    RowAction::OpenFolder(path) => open_containing_folder(&path),
                    RowAction::CopyUrl(url) => self.copy_to_clipboard(&url),
                }
            }
        });

        if let Some(add_action) = dialogs::show_add_url(ctx, &mut self.add_dialog, pal) {
            match add_action {
                AddUrlAction::Inspect(url) => {
                    let (tx, rx) = mpsc::channel();
                    self.add_dialog.probe_rx = Some(rx);
                    self.rt.spawn(async move {
                        let cfg = DownloadConfig::default();
                        let res = match DownloadEngine::build_client(&cfg) {
                            Ok(client) => probe_url(&client, &url, &[])
                                .await
                                .map_err(|e| e.to_string()),
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = tx.send(res);
                    });
                }
                AddUrlAction::Start {
                    url,
                    output_dir,
                    config,
                } => match self.manager.enqueue(url, output_dir, Some(config)) {
                    Ok(id) => {
                        self.selected_id = Some(id);
                        self.add_dialog.open = false;
                    }
                    Err(e) => self.add_dialog.error = Some(e.to_string()),
                },
            }
        }

        if let Some((urls, dir, conns)) = dialogs::show_batch(ctx, &mut self.batch_dialog, pal) {
            let cfg = DownloadConfig {
                max_connections: conns,
                ..Default::default()
            };
            let _ = self.manager.enqueue_batch(urls, dir, Some(cfg));
        }

        let interval = if active_count > 0 || self.add_dialog.probing {
            Duration::from_millis(66)
        } else {
            Duration::from_millis(250)
        };
        ctx.request_repaint_after(interval);
    }
}
