use adm_core::DownloadStatus;
use eframe::egui::{self, RichText};

use crate::theme::ThemeMode;

/// Actions emitted by the top toolbar.
#[derive(Debug, Default)]
pub struct ToolbarActions {
    pub open_add_url: bool,
    pub open_batch_import: bool,
    pub resume_selected: bool,
    pub pause_selected: bool,
    pub cancel_selected: bool,
    pub remove_selected: bool,
    pub pause_all: bool,
    pub resume_all: bool,
    pub start_demo: bool,
    pub open_settings: bool,
    pub toggle_clipboard: bool,
    pub toggle_theme: bool,
}

pub fn show(
    ctx: &egui::Context,
    selected_status: Option<DownloadStatus>,
    clipboard_enabled: bool,
    theme_mode: ThemeMode,
) -> ToolbarActions {
    let mut actions = ToolbarActions::default();

    egui::TopBottomPanel::top("adm_toolbar")
        .exact_height(46.0)
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                if ui.button(RichText::new("+ Add URL").strong()).clicked() {
                    actions.open_add_url = true;
                }
                if ui.button("Batch Import").clicked() {
                    actions.open_batch_import = true;
                }

                ui.separator();

                let can_resume = matches!(
                    selected_status,
                    Some(
                        DownloadStatus::Paused | DownloadStatus::Failed | DownloadStatus::Cancelled
                    )
                );
                let can_pause = matches!(
                    selected_status,
                    Some(DownloadStatus::Active | DownloadStatus::Pending)
                );
                let has_selection = selected_status.is_some();

                if ui
                    .add_enabled(can_resume, egui::Button::new("Resume"))
                    .clicked()
                {
                    actions.resume_selected = true;
                }
                if ui
                    .add_enabled(can_pause, egui::Button::new("Pause"))
                    .clicked()
                {
                    actions.pause_selected = true;
                }
                if ui
                    .add_enabled(can_pause, egui::Button::new("Cancel"))
                    .clicked()
                {
                    actions.cancel_selected = true;
                }
                if ui
                    .add_enabled(has_selection, egui::Button::new("Remove"))
                    .clicked()
                {
                    actions.remove_selected = true;
                }

                ui.separator();

                if ui.button("Pause All").clicked() {
                    actions.pause_all = true;
                }
                if ui.button("Resume All").clicked() {
                    actions.resume_all = true;
                }

                ui.separator();

                if ui
                    .button("Demo 16 MiB")
                    .on_hover_text("Run an in-process 8-thread 16 MiB localhost download demo")
                    .clicked()
                {
                    actions.start_demo = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let theme_label = match theme_mode {
                        ThemeMode::Dark => "Light",
                        ThemeMode::Light => "Dark",
                    };
                    if ui.button(theme_label).clicked() {
                        actions.toggle_theme = true;
                    }
                    if ui.button("Settings").clicked() {
                        actions.open_settings = true;
                    }
                    let cb_label = if clipboard_enabled {
                        "Clipboard: ON"
                    } else {
                        "Clipboard: OFF"
                    };
                    if ui.selectable_label(clipboard_enabled, cb_label).clicked() {
                        actions.toggle_clipboard = true;
                    }
                });
            });
        });

    actions
}
