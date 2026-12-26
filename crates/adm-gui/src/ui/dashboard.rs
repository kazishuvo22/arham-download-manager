use adm_core::{DownloadStatus, ManagedDownload};
use eframe::egui::{self, Color32, RichText, Stroke};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, format_eta, format_speed};

/// Context-menu action triggered on a row in the main dashboard.
#[derive(Debug, Clone)]
pub enum RowAction {
    Select(String),
    Resume(String),
    Pause(String),
    Cancel(String),
    Remove(String),
    OpenFolder(std::path::PathBuf),
    CopyUrl(String),
}

pub fn show(
    ui: &mut egui::Ui,
    items: &[&ManagedDownload],
    selected_id: Option<&str>,
    search_query: &mut String,
    pal: Palette,
) -> Option<RowAction> {
    let mut action = None;

    ui.horizontal(|ui| {
        ui.label(RichText::new("Filter:").color(pal.text_muted));
        ui.add(
            egui::TextEdit::singleline(search_query)
                .desired_width(280.0)
                .hint_text("Search filename or URL..."),
        );
        if !search_query.is_empty() && ui.small_button("Clear").clicked() {
            search_query.clear();
        }
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.label(
                RichText::new(format!("{} items", items.len()))
                    .small()
                    .color(pal.text_muted),
            );
        });
    });

    ui.add_space(4.0);
    ui.separator();

    if items.is_empty() {
        ui.add_space(48.0);
        ui.vertical_centered(|ui| {
            ui.label(
                RichText::new("No downloads match this filter.")
                    .size(15.0)
                    .color(pal.text_muted),
            );
            ui.add_space(6.0);
            ui.label(
                RichText::new("Click '+ Add URL' or 'Batch Import' to start downloading.")
                    .small()
                    .color(pal.text_muted),
            );
        });
        return action;
    }

    egui::ScrollArea::vertical()
        .auto_shrink([false, false])
        .show(ui, |ui| {
            egui::Grid::new("downloads_table")
                .num_columns(7)
                .striped(true)
                .spacing([12.0, 6.0])
                .min_col_width(48.0)
                .show(ui, |ui| {
                    // Header row.
                    for h in [
                        "Filename", "Category", "Status", "Progress", "Size", "Speed", "ETA",
                    ] {
                        ui.label(RichText::new(h).small().strong().color(pal.text_muted));
                    }
                    ui.end_row();

                    for item in items {
                        let is_selected = selected_id == Some(item.id.as_str());
                        let display_name = if item.filename.chars().count() > 42 {
                            let prefix: String = item.filename.chars().take(39).collect();
                            format!("{prefix}...")
                        } else {
                            item.filename.clone()
                        };
                        let name_text = if is_selected {
                            RichText::new(display_name).strong().color(pal.accent)
                        } else {
                            RichText::new(display_name)
                        };

                        let resp = ui
                            .selectable_label(is_selected, name_text)
                            .on_hover_text(&item.url);

                        if resp.clicked() {
                            action = Some(RowAction::Select(item.id.clone()));
                        }
                        resp.context_menu(|ui| {
                            if ui.button("Resume").clicked() {
                                action = Some(RowAction::Resume(item.id.clone()));
                                ui.close_menu();
                            }
                            if ui.button("Pause").clicked() {
                                action = Some(RowAction::Pause(item.id.clone()));
                                ui.close_menu();
                            }
                            if ui.button("Cancel").clicked() {
                                action = Some(RowAction::Cancel(item.id.clone()));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Open Folder").clicked() {
                                action = Some(RowAction::OpenFolder(item.file_path.clone()));
                                ui.close_menu();
                            }
                            if ui.button("Copy URL").clicked() {
                                action = Some(RowAction::CopyUrl(item.url.clone()));
                                ui.close_menu();
                            }
                            ui.separator();
                            if ui.button("Remove").clicked() {
                                action = Some(RowAction::Remove(item.id.clone()));
                                ui.close_menu();
                            }
                        });

                        ui.label(
                            RichText::new(item.category.label())
                                .small()
                                .color(pal.text_muted),
                        );

                        let (status_label, status_color) = status_badge(item.status, pal);
                        ui.label(
                            RichText::new(status_label)
                                .small()
                                .strong()
                                .color(status_color),
                        );

                        let pct = item.progress_ratio() as f32;
                        ui.add(
                            egui::ProgressBar::new(pct)
                                .desired_width(130.0)
                                .text(format!("{:5.1}%", pct * 100.0)),
                        );

                        let size_str = match item.total_bytes {
                            Some(total) => {
                                format!(
                                    "{} / {}",
                                    format_bytes(item.downloaded_bytes),
                                    format_bytes(total)
                                )
                            }
                            None => format_bytes(item.downloaded_bytes),
                        };
                        ui.label(RichText::new(size_str).small());
                        ui.label(
                            RichText::new(if item.status == DownloadStatus::Active {
                                format_speed(item.speed_bps)
                            } else {
                                "--".into()
                            })
                            .small(),
                        );
                        ui.label(
                            RichText::new(if item.status == DownloadStatus::Active {
                                format_eta(item.eta_secs)
                            } else {
                                "--".into()
                            })
                            .small(),
                        );
                        ui.end_row();
                    }
                });
        });

    let _ = Stroke::new(1.0_f32, Color32::TRANSPARENT);
    action
}

pub fn status_badge(status: DownloadStatus, pal: Palette) -> (&'static str, Color32) {
    match status {
        DownloadStatus::Pending => ("Queued", pal.text_muted),
        DownloadStatus::Active => ("Active", pal.active_seg),
        DownloadStatus::Paused => ("Paused", pal.paused_seg),
        DownloadStatus::Completed => ("Done", pal.completed_seg),
        DownloadStatus::Failed => ("Failed", pal.failed_seg),
        DownloadStatus::Cancelled => ("Cancelled", pal.failed_seg),
    }
}
