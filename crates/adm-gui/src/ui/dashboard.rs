use std::collections::BTreeSet;
use std::path::PathBuf;

use adm_core::{DownloadStatus, ManagedDownload};
use eframe::egui::{self, CornerRadius, RichText, Sense, Stroke, Vec2};

use crate::prefs::TableColumnWidths;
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
    RefreshLink(String),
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

const CHECKBOX_COL_W: f32 = 28.0;
const DIVIDER_W: f32 = 10.0;
const HEADER_H: f32 = 28.0;
const ROW_H: f32 = 34.0;

pub fn show(
    ui: &mut egui::Ui,
    items: &[&ManagedDownload],
    selected_ids: &BTreeSet<String>,
    sel: SelectionSummary,
    search_query: &mut String,
    columns: &mut TableColumnWidths,
    pal: Palette,
) -> (Option<RowAction>, bool) {
    let mut action = None;
    let mut columns_changed = false;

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
        return (action, columns_changed);
    }

    *columns = columns.sanitized();
    let defaults = TableColumnWidths::default();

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

                    let total_w = CHECKBOX_COL_W
                        + DIVIDER_W
                        + columns.filename
                        + DIVIDER_W
                        + columns.category
                        + DIVIDER_W
                        + columns.status
                        + DIVIDER_W
                        + columns.progress
                        + DIVIDER_W
                        + columns.size
                        + DIVIDER_W
                        + columns.speed
                        + DIVIDER_W
                        + columns.eta;

                    let mut divider_xs: Vec<f32> = Vec::with_capacity(7);
                    let mut active_drag_x: Option<f32> = None;

                    ui.spacing_mut().item_spacing = Vec2::ZERO;

                    // Header row with draggable resize dividers between columns.
                    let (header_rect, _) =
                        ui.allocate_exact_size(Vec2::new(total_w, HEADER_H), Sense::hover());
                    let mut x = header_rect.left();

                    let cb_rect = egui::Rect::from_min_size(
                        egui::pos2(x, header_rect.top()),
                        Vec2::new(CHECKBOX_COL_W, HEADER_H),
                    );
                    ui.allocate_new_ui(egui::UiBuilder::new().max_rect(cb_rect), |ui| {
                        ui.centered_and_justified(|ui| {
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
                        });
                    });
                    x += CHECKBOX_COL_W + DIVIDER_W;

                    let col_specs: [(&str, &str, f32, f32, f32, &mut f32); 7] = [
                        (
                            "filename",
                            "Filename",
                            120.0,
                            900.0,
                            defaults.filename,
                            &mut columns.filename,
                        ),
                        (
                            "category",
                            "Category",
                            64.0,
                            240.0,
                            defaults.category,
                            &mut columns.category,
                        ),
                        (
                            "status",
                            "Status",
                            72.0,
                            220.0,
                            defaults.status,
                            &mut columns.status,
                        ),
                        (
                            "progress",
                            "Progress",
                            90.0,
                            360.0,
                            defaults.progress,
                            &mut columns.progress,
                        ),
                        (
                            "size",
                            "Size",
                            90.0,
                            320.0,
                            defaults.size,
                            &mut columns.size,
                        ),
                        (
                            "speed",
                            "Speed",
                            70.0,
                            240.0,
                            defaults.speed,
                            &mut columns.speed,
                        ),
                        ("eta", "ETA", 54.0, 200.0, defaults.eta, &mut columns.eta),
                    ];

                    for (id_key, label, min_w, max_w, default_w, width_ref) in col_specs {
                        let w = *width_ref;
                        let cell_rect = egui::Rect::from_min_size(
                            egui::pos2(x, header_rect.top()),
                            Vec2::new(w, HEADER_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(cell_rect), |ui| {
                            ui.set_clip_rect(cell_rect);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add_space(2.0);
                                    ui.label(semibold_text(label).small().color(pal.text_muted));
                                },
                            );
                        });
                        x += w;

                        let div_rect = egui::Rect::from_min_size(
                            egui::pos2(x, header_rect.top()),
                            Vec2::new(DIVIDER_W, HEADER_H),
                        );
                        let div_resp = ui.interact(
                            div_rect,
                            egui::Id::new(("adm_col_resize", id_key)),
                            Sense::click_and_drag(),
                        );
                        let hovered = div_resp.hovered();
                        let dragged = div_resp.dragged();
                        if hovered || dragged {
                            ui.ctx().set_cursor_icon(egui::CursorIcon::ResizeHorizontal);
                        }
                        if dragged {
                            let dx = div_resp.drag_delta().x;
                            *width_ref = (*width_ref + dx).clamp(min_w, max_w);
                            active_drag_x = Some(div_rect.center().x);
                        }
                        if div_resp.drag_stopped() {
                            columns_changed = true;
                        }
                        if div_resp.double_clicked() {
                            *width_ref = default_w;
                            columns_changed = true;
                        }
                        div_resp.on_hover_text("Drag to resize column (double-click to reset)");

                        let line_color = if hovered || dragged {
                            pal.accent
                        } else {
                            pal.border
                        };
                        let stroke_w = if hovered || dragged { 1.5_f32 } else { 1.0_f32 };
                        ui.painter().line_segment(
                            [
                                egui::pos2(div_rect.center().x, header_rect.top() + 4.0),
                                egui::pos2(div_rect.center().x, header_rect.bottom() - 4.0),
                            ],
                            Stroke::new(stroke_w, line_color),
                        );
                        divider_xs.push(div_rect.center().x);
                        x += DIVIDER_W;
                    }

                    // Bottom header separator line.
                    ui.painter().line_segment(
                        [
                            egui::pos2(header_rect.left(), header_rect.bottom()),
                            egui::pos2(header_rect.right(), header_rect.bottom()),
                        ],
                        Stroke::new(1.0_f32, pal.border),
                    );

                    let body_top = header_rect.bottom();
                    let mut body_bottom = body_top;

                    for (row_idx, item) in items.iter().enumerate() {
                        let (row_rect, _) =
                            ui.allocate_exact_size(Vec2::new(total_w, ROW_H), Sense::hover());
                        body_bottom = row_rect.bottom();
                        let is_selected = selected_ids.contains(&item.id);

                        if is_selected {
                            let tint = egui::Color32::from_rgba_unmultiplied(
                                pal.accent.r(),
                                pal.accent.g(),
                                pal.accent.b(),
                                28,
                            );
                            ui.painter()
                                .rect_filled(row_rect, CornerRadius::same(4), tint);
                        } else if row_idx % 2 == 1 {
                            ui.painter().rect_filled(
                                row_rect,
                                CornerRadius::ZERO,
                                ui.visuals().faint_bg_color,
                            );
                        }

                        let mut cx = row_rect.left();
                        let cb_rect = egui::Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(CHECKBOX_COL_W, ROW_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(cb_rect), |ui| {
                            ui.centered_and_justified(|ui| {
                                let mut row_checked = is_selected;
                                if ui.checkbox(&mut row_checked, "").changed() {
                                    action = Some(RowAction::ToggleSelect(item.id.clone()));
                                }
                            });
                        });
                        cx += CHECKBOX_COL_W + DIVIDER_W;

                        // 1. Filename column
                        let fn_rect = egui::Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(columns.filename, ROW_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(fn_rect), |ui| {
                            ui.set_clip_rect(fn_rect);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add_space(2.0);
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
                                    ui.add_space(6.0);

                                    let name_text = if is_selected {
                                        semibold_text(&item.filename).color(pal.accent)
                                    } else {
                                        RichText::new(&item.filename).color(pal.text_primary)
                                    };

                                    let resp = ui
                                        .add(
                                            egui::Button::new(name_text)
                                                .selected(is_selected)
                                                .frame(is_selected)
                                                .truncate(),
                                        )
                                        .on_hover_text(format!("{}\n{}", item.filename, item.url));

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
                                            if item.status != DownloadStatus::Completed
                                                && ui.button("Refresh Link...").clicked()
                                            {
                                                action =
                                                    Some(RowAction::RefreshLink(item.id.clone()));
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
                                },
                            );
                        });
                        cx += columns.filename + DIVIDER_W;

                        // 2. Category column
                        let cat_rect = egui::Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(columns.category, ROW_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(cat_rect), |ui| {
                            ui.set_clip_rect(cat_rect);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(item.category.label())
                                            .small()
                                            .color(pal.text_muted),
                                    );
                                },
                            );
                        });
                        cx += columns.category + DIVIDER_W;

                        // 3. Status column
                        let st_rect = egui::Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(columns.status, ROW_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(st_rect), |ui| {
                            ui.set_clip_rect(st_rect);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add_space(2.0);
                                    status_pill(ui, item.status, pal);
                                },
                            );
                        });
                        cx += columns.status + DIVIDER_W;

                        // 4. Progress column
                        let pr_rect = egui::Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(columns.progress, ROW_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(pr_rect), |ui| {
                            ui.set_clip_rect(pr_rect);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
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
                                            .desired_width((columns.progress - 6.0).max(40.0))
                                            .corner_radius(CornerRadius::same(6))
                                            .fill(bar_fill)
                                            .text(
                                                RichText::new(format!("{:5.1}%", pct * 100.0))
                                                    .monospace()
                                                    .color(pct_color),
                                            ),
                                    );
                                },
                            );
                        });
                        cx += columns.progress + DIVIDER_W;

                        // 5. Size column
                        let sz_rect = egui::Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(columns.size, ROW_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(sz_rect), |ui| {
                            ui.set_clip_rect(sz_rect);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add_space(2.0);
                                    let size_str = match item.total_bytes {
                                        Some(total) => format!(
                                            "{} / {}",
                                            format_bytes(item.downloaded_bytes),
                                            format_bytes(total)
                                        ),
                                        None => format_bytes(item.downloaded_bytes),
                                    };
                                    ui.label(RichText::new(size_str).small().monospace());
                                },
                            );
                        });
                        cx += columns.size + DIVIDER_W;

                        // 6. Speed column
                        let sp_rect = egui::Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(columns.speed, ROW_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(sp_rect), |ui| {
                            ui.set_clip_rect(sp_rect);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add_space(2.0);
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
                                },
                            );
                        });
                        cx += columns.speed + DIVIDER_W;

                        // 7. ETA column
                        let eta_rect = egui::Rect::from_min_size(
                            egui::pos2(cx, row_rect.top()),
                            Vec2::new(columns.eta, ROW_H),
                        );
                        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(eta_rect), |ui| {
                            ui.set_clip_rect(eta_rect);
                            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                            ui.with_layout(
                                egui::Layout::left_to_right(egui::Align::Center),
                                |ui| {
                                    ui.add_space(2.0);
                                    ui.label(
                                        RichText::new(if item.status == DownloadStatus::Active {
                                            format_eta(item.eta_secs)
                                        } else {
                                            "--".into()
                                        })
                                        .small()
                                        .monospace(),
                                    );
                                },
                            );
                        });
                    }

                    // Faint vertical column separator lines across body rows.
                    let faint_border = egui::Color32::from_rgba_unmultiplied(
                        pal.border.r(),
                        pal.border.g(),
                        pal.border.b(),
                        80,
                    );
                    for dx in divider_xs {
                        ui.painter().line_segment(
                            [egui::pos2(dx, body_top), egui::pos2(dx, body_bottom)],
                            Stroke::new(1.0_f32, faint_border),
                        );
                    }

                    // Crisp accent guide line while dragging a column divider.
                    if let Some(drag_x) = active_drag_x {
                        ui.painter().line_segment(
                            [
                                egui::pos2(drag_x, body_top),
                                egui::pos2(drag_x, body_bottom),
                            ],
                            Stroke::new(1.5_f32, pal.accent),
                        );
                    }
                });
        });

    (action, columns_changed)
}
