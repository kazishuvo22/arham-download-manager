use adm_core::{DownloadStatus, ManagedDownload};
use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, format_eta, format_speed};
use crate::ui::icons::{icon_button, paint_icon, primary_icon_button, status_pill, IconKind};

/// Action triggered from a row or empty-state CTA in the main dashboard.
#[derive(Debug, Clone)]
pub enum RowAction {
    Select(String),
    Resume(String),
    Pause(String),
    Cancel(String),
    Remove(String),
    OpenFolder(std::path::PathBuf),
    CopyUrl(String),
    OpenAddUrl,
    StartDemo,
}

pub fn show(
    ui: &mut egui::Ui,
    items: &[&ManagedDownload],
    selected_id: Option<&str>,
    search_query: &mut String,
    pal: Palette,
) -> Option<RowAction> {
    let mut action = None;

    ui.add_space(4.0);
    // Search & count bar inside a subtle card header.
    ui.horizontal(|ui| {
        let (icon_rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
        paint_icon(ui.painter(), icon_rect, IconKind::Search, pal.text_muted);
        ui.add(
            egui::TextEdit::singleline(search_query)
                .desired_width(300.0)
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

    ui.add_space(8.0);

    if items.is_empty() {
        ui.add_space(36.0);
        ui.vertical_centered(|ui| {
            egui::Frame::NONE
                .fill(pal.surface_alt)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(12)
                .inner_margin(egui::Margin::symmetric(36, 32))
                .show(ui, |ui| {
                    ui.vertical_centered(|ui| {
                        let (badge, _) =
                            ui.allocate_exact_size(Vec2::splat(52.0), egui::Sense::hover());
                        ui.painter()
                            .rect_filled(badge, CornerRadius::same(14), pal.accent_soft);
                        paint_icon(
                            ui.painter(),
                            badge.shrink(12.0),
                            IconKind::Download,
                            pal.accent,
                        );
                        ui.add_space(12.0);
                        ui.label(
                            RichText::new("Ready for super-fast downloads")
                                .heading()
                                .strong()
                                .color(pal.text_primary),
                        );
                        ui.add_space(4.0);
                        ui.label(
                            RichText::new("Paste a link or try the built-in 8-thread 16 MiB demo.")
                                .color(pal.text_muted),
                        );
                        ui.add_space(16.0);
                        ui.horizontal(|ui| {
                            if primary_icon_button(ui, IconKind::Plus, "Add URL", true, pal)
                                .clicked()
                            {
                                action = Some(RowAction::OpenAddUrl);
                            }
                            if icon_button(ui, IconKind::Bolt, "Demo 16 MiB", true, pal).clicked() {
                                action = Some(RowAction::StartDemo);
                            }
                        });
                    });
                });
        });
        return action;
    }

    egui::Frame::NONE
        .fill(pal.surface_alt)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(10)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Grid::new("downloads_table")
                        .num_columns(7)
                        .striped(true)
                        .spacing([14.0, 8.0])
                        .min_col_width(52.0)
                        .show(ui, |ui| {
                            for h in [
                                "Filename", "Category", "Status", "Progress", "Size", "Speed",
                                "ETA",
                            ] {
                                ui.label(RichText::new(h).small().strong().color(pal.text_muted));
                            }
                            ui.end_row();

                            for item in items {
                                let is_selected = selected_id == Some(item.id.as_str());
                                let display_name = if item.filename.chars().count() > 40 {
                                    let prefix: String = item.filename.chars().take(37).collect();
                                    format!("{prefix}...")
                                } else {
                                    item.filename.clone()
                                };

                                ui.horizontal(|ui| {
                                    let (ic, _) = ui.allocate_exact_size(
                                        Vec2::splat(16.0),
                                        egui::Sense::hover(),
                                    );
                                    paint_icon(
                                        ui.painter(),
                                        ic,
                                        IconKind::for_category(item.category),
                                        if is_selected {
                                            pal.accent
                                        } else {
                                            pal.text_muted
                                        },
                                    );

                                    let name_text = if is_selected {
                                        RichText::new(display_name).strong().color(pal.accent)
                                    } else {
                                        RichText::new(display_name).color(pal.text_primary)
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
                                            action =
                                                Some(RowAction::OpenFolder(item.file_path.clone()));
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
                                });

                                ui.label(
                                    RichText::new(item.category.label())
                                        .small()
                                        .color(pal.text_muted),
                                );

                                status_pill(ui, item.status, pal);

                                let pct = item.progress_ratio() as f32;
                                let bar_fill = if item.status == DownloadStatus::Completed {
                                    pal.completed_seg
                                } else if item.status == DownloadStatus::Failed
                                    || item.status == DownloadStatus::Cancelled
                                {
                                    pal.failed_seg
                                } else {
                                    pal.accent
                                };
                                ui.add(
                                    egui::ProgressBar::new(pct)
                                        .desired_width(136.0)
                                        .corner_radius(CornerRadius::same(6))
                                        .fill(bar_fill)
                                        .text(format!("{:5.1}%", pct * 100.0)),
                                );

                                let size_str = match item.total_bytes {
                                    Some(total) => format!(
                                        "{} / {}",
                                        format_bytes(item.downloaded_bytes),
                                        format_bytes(total)
                                    ),
                                    None => format_bytes(item.downloaded_bytes),
                                };
                                ui.label(RichText::new(size_str).small());
                                ui.label(
                                    RichText::new(if item.status == DownloadStatus::Active {
                                        format_speed(item.speed_bps)
                                    } else {
                                        "--".into()
                                    })
                                    .small()
                                    .color(
                                        if item.status == DownloadStatus::Active {
                                            pal.accent
                                        } else {
                                            pal.text_muted
                                        },
                                    ),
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
        });

    action
}
