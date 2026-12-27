use std::collections::BTreeSet;
use std::path::PathBuf;

use adm_core::{DownloadStatus, ManagedDownload};
use eframe::egui::{self, CornerRadius, RichText, Stroke, Vec2};

use crate::theme::{input_margin, semibold_text, Palette};
use crate::ui::format::{format_bytes, format_eta, format_speed};
use crate::ui::icons::{paint_icon, primary_icon_button, status_pill, IconKind};
use crate::ui::toolbar::SelectionSummary;

/// Action triggered from a row, selection control, or empty-state CTA in the main dashboard.
#[derive(Debug, Clone)]
pub enum RowAction {
    SelectSingle(String),
    ToggleSelect(String),
    SelectRange(String),
    SelectAllVisible,
    ClearSelection,
    DoubleClick(String),
    ShowProgress(String),
    Resume(String),
    Pause(String),
    Restart(String),
    Cancel(String),
    Remove(String),
    ResumeSelected,
    PauseSelected,
    RestartSelected,
    CancelSelected,
    RemoveSelected,
    OpenFile(PathBuf),
    OpenFolder(PathBuf),
    CopyUrl(String),
    OpenAddUrl,
}

pub fn show(
    ui: &mut egui::Ui,
    items: &[&ManagedDownload],
    selected_ids: &BTreeSet<String>,
    sel: SelectionSummary,
    search_query: &mut String,
    pal: Palette,
) -> Option<RowAction> {
    let mut action = None;

    ui.add_space(2.0);
    // Search & count bar inside a horizontally scrollable row so nothing overlaps when narrow.
    let right_w_id = egui::Id::new("adm_dashboard_search_right_w");
    let cached_right_w = ui
        .ctx()
        .data(|d| d.get_temp::<f32>(right_w_id))
        .unwrap_or(180.0);
    let avail = ui.available_width();
    let search_w = (avail - cached_right_w - 60.0).clamp(150.0, 320.0);
    egui::ScrollArea::horizontal()
        .id_salt("dashboard_search_scroll")
        .auto_shrink([false, true])
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 8.0;
                let (icon_rect, _) =
                    ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                paint_icon(ui.painter(), icon_rect, IconKind::Search, pal.text_muted);
                ui.add(
                    egui::TextEdit::singleline(search_query)
                        .desired_width(search_w)
                        .margin(input_margin())
                        .hint_text("Search filename or URL..."),
                );
                if !search_query.is_empty() && ui.small_button("Clear").clicked() {
                    search_query.clear();
                }

                let spacer = (ui.available_width() - cached_right_w - 4.0).max(12.0);
                ui.add_space(spacer);

                let right_resp = ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if !selected_ids.is_empty() {
                        ui.label(
                            RichText::new(format!("{} selected", selected_ids.len()))
                                .small()
                                .strong()
                                .color(pal.accent),
                        );
                        if ui.small_button("Clear sel").clicked() {
                            action = Some(RowAction::ClearSelection);
                        }
                    }
                    ui.label(
                        RichText::new(format!("{} items", items.len()))
                            .small()
                            .color(pal.text_muted),
                    );
                });
                let measured_w = right_resp.response.rect.width();
                if (measured_w - cached_right_w).abs() > 1.0 {
                    ui.ctx().data_mut(|d| d.insert_temp(right_w_id, measured_w));
                    ui.ctx().request_repaint();
                }
            });
        });

    ui.add_space(10.0);

    if items.is_empty() {
        egui::ScrollArea::both()
            .id_salt("dashboard_empty_scroll")
            .auto_shrink([false, false])
            .show(ui, |ui| {
                ui.add_space(20.0);
                ui.vertical_centered(|ui| {
                    egui::Frame::NONE
                        .fill(pal.surface_alt)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(12)
                        .inner_margin(egui::Margin::symmetric(28, 24))
                        .show(ui, |ui| {
                            ui.set_max_width(480.0);
                            ui.vertical_centered(|ui| {
                                let (badge, _) =
                                    ui.allocate_exact_size(Vec2::splat(56.0), egui::Sense::hover());
                                paint_icon(ui.painter(), badge, IconKind::Logo, pal.accent);
                                ui.add_space(12.0);
                                ui.label(
                                    semibold_text("Ready for super-fast downloads")
                                        .heading()
                                        .color(pal.text_primary),
                                );
                                ui.add_space(6.0);
                                ui.label(
                                    RichText::new(
                                        "Click Add URL, use Batch Import, or capture links directly from your browser.",
                                    )
                                    .color(pal.text_muted),
                                );
                                ui.add_space(16.0);
                                if primary_icon_button(ui, IconKind::Plus, "Add URL", true, pal)
                                    .clicked()
                                {
                                    action = Some(RowAction::OpenAddUrl);
                                }
                            });
                        });
                });
                ui.add_space(20.0);
            });
        return action;
    }

    egui::Frame::NONE
        .fill(pal.surface_alt)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(10)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            egui::ScrollArea::both()
                .id_salt("downloads_table_scroll")
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    let all_visible_selected =
                        !items.is_empty() && items.iter().all(|i| selected_ids.contains(&i.id));
                    egui::Grid::new("downloads_table")
                        .num_columns(8)
                        .striped(true)
                        .spacing([14.0, 10.0])
                        .min_col_width(24.0)
                        .show(ui, |ui| {
                            let mut select_all = all_visible_selected;
                            if ui
                                .checkbox(&mut select_all, "")
                                .on_hover_text("Select / deselect all visible downloads (Ctrl+A)")
                                .changed()
                            {
                                action = Some(if select_all {
                                    RowAction::SelectAllVisible
                                } else {
                                    RowAction::ClearSelection
                                });
                            }
                            for h in [
                                "Filename", "Category", "Status", "Progress", "Size", "Speed",
                                "ETA",
                            ] {
                                ui.label(semibold_text(h).small().color(pal.text_muted));
                            }
                            ui.end_row();

                            for item in items {
                                let is_selected = selected_ids.contains(&item.id);
                                let mut row_checked = is_selected;
                                if ui.checkbox(&mut row_checked, "").changed() {
                                    action = Some(RowAction::ToggleSelect(item.id.clone()));
                                }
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
                                        semibold_text(display_name).color(pal.accent)
                                    } else {
                                        RichText::new(display_name).color(pal.text_primary)
                                    };

                                    let resp = ui
                                        .selectable_label(is_selected, name_text)
                                        .on_hover_text(&item.url);

                                    if resp.double_clicked() {
                                        action = Some(RowAction::DoubleClick(item.id.clone()));
                                    } else if resp.clicked() {
                                        let mods = ui.input(|i| i.modifiers);
                                        if mods.shift {
                                            action = Some(RowAction::SelectRange(item.id.clone()));
                                        } else if mods.command || mods.ctrl {
                                            action = Some(RowAction::ToggleSelect(item.id.clone()));
                                        } else {
                                            action = Some(RowAction::SelectSingle(item.id.clone()));
                                        }
                                    }
                                    resp.context_menu(|ui| {
                                        if is_selected && selected_ids.len() > 1 {
                                            let n = selected_ids.len();
                                            if ui
                                                .add_enabled(
                                                    sel.can_resume,
                                                    egui::Button::new(format!(
                                                        "Resume Selected ({n})"
                                                    )),
                                                )
                                                .clicked()
                                            {
                                                action = Some(RowAction::ResumeSelected);
                                                ui.close_menu();
                                            }
                                            if ui
                                                .add_enabled(
                                                    sel.can_pause,
                                                    egui::Button::new(format!(
                                                        "Pause Selected ({n})"
                                                    )),
                                                )
                                                .clicked()
                                            {
                                                action = Some(RowAction::PauseSelected);
                                                ui.close_menu();
                                            }
                                            if ui
                                                .button(format!("Restart Selected ({n})"))
                                                .clicked()
                                            {
                                                action = Some(RowAction::RestartSelected);
                                                ui.close_menu();
                                            }
                                            if ui
                                                .add_enabled(
                                                    sel.can_cancel,
                                                    egui::Button::new(format!(
                                                        "Cancel Selected ({n})"
                                                    )),
                                                )
                                                .clicked()
                                            {
                                                action = Some(RowAction::CancelSelected);
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui.button(format!("Remove Selected ({n})")).clicked()
                                            {
                                                action = Some(RowAction::RemoveSelected);
                                                ui.close_menu();
                                            }
                                        } else {
                                            let can_resume = matches!(
                                                item.status,
                                                DownloadStatus::Paused
                                                    | DownloadStatus::Failed
                                                    | DownloadStatus::Cancelled
                                            );
                                            let can_pause = matches!(
                                                item.status,
                                                DownloadStatus::Active | DownloadStatus::Pending
                                            );
                                            if ui
                                                .add_enabled(
                                                    can_resume,
                                                    egui::Button::new("Resume"),
                                                )
                                                .clicked()
                                            {
                                                action = Some(RowAction::Resume(item.id.clone()));
                                                ui.close_menu();
                                            }
                                            if ui
                                                .add_enabled(can_pause, egui::Button::new("Pause"))
                                                .clicked()
                                            {
                                                action = Some(RowAction::Pause(item.id.clone()));
                                                ui.close_menu();
                                            }
                                            if ui.button("Restart").clicked() {
                                                action = Some(RowAction::Restart(item.id.clone()));
                                                ui.close_menu();
                                            }
                                            if ui
                                                .add_enabled(can_pause, egui::Button::new("Cancel"))
                                                .clicked()
                                            {
                                                action = Some(RowAction::Cancel(item.id.clone()));
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if item.status != DownloadStatus::Completed
                                                && ui.button("Show Progress Window").clicked()
                                            {
                                                action =
                                                    Some(RowAction::ShowProgress(item.id.clone()));
                                                ui.close_menu();
                                            }
                                            if item.status == DownloadStatus::Completed
                                                && ui.button("Open File").clicked()
                                            {
                                                action = Some(RowAction::OpenFile(
                                                    item.file_path.clone(),
                                                ));
                                                ui.close_menu();
                                            }
                                            let folder_label = if cfg!(windows) {
                                                "Open in Explorer"
                                            } else {
                                                "Open Folder"
                                            };
                                            if ui.button(folder_label).clicked() {
                                                action = Some(RowAction::OpenFolder(
                                                    item.file_path.clone(),
                                                ));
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
                                let pct_color = if pct >= 0.45 {
                                    egui::Color32::WHITE
                                } else {
                                    pal.text_primary
                                };
                                ui.add(
                                    egui::ProgressBar::new(pct)
                                        .desired_width(136.0)
                                        .corner_radius(CornerRadius::same(6))
                                        .fill(bar_fill)
                                        .text(
                                            RichText::new(format!("{:5.1}%", pct * 100.0))
                                                .monospace()
                                                .color(pct_color),
                                        ),
                                );

                                let size_str = match item.total_bytes {
                                    Some(total) => format!(
                                        "{} / {}",
                                        format_bytes(item.downloaded_bytes),
                                        format_bytes(total)
                                    ),
                                    None => format_bytes(item.downloaded_bytes),
                                };
                                ui.label(RichText::new(size_str).small().monospace());
                                ui.label(
                                    RichText::new(if item.status == DownloadStatus::Active {
                                        format_speed(item.speed_bps)
                                    } else {
                                        "--".into()
                                    })
                                    .small()
                                    .monospace()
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
                                    .small()
                                    .monospace(),
                                );
                                ui.end_row();
                            }
                        });
                });
        });

    action
}
