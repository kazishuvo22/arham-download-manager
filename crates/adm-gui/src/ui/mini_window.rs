use std::collections::HashSet;
use std::sync::Arc;

use adm_core::{DownloadStatus, ManagedDownload, SegmentState};
use eframe::egui::{self, CornerRadius, Rect, RichText, Stroke, Vec2, ViewportClass};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, format_eta, format_speed};
use crate::ui::icons::{icon_button, paint_icon, status_pill, IconKind};

/// State of the compact floating download progress window.
#[derive(Debug, Default)]
pub struct MiniWindowState {
    pub open: bool,
    pub tracked_id: Option<String>,
    pub dismissed_ids: HashSet<String>,
}

impl MiniWindowState {
    pub fn open_for(&mut self, id: String) {
        self.dismissed_ids.remove(&id);
        self.tracked_id = Some(id);
        self.open = true;
    }
}

/// Actions emitted by the mini download progress window.
#[derive(Debug, Clone)]
pub enum MiniWindowAction {
    Pause(String),
    Resume(String),
    Cancel(String),
    Restart(String),
    SelectTracked(String),
    MinimizeToTray,
    ShowMainWindow,
    HideOnly,
}

/// Renders the compact mini download progress window as an independent OS window
/// (or falls back to an embedded `egui::Window` if the backend does not support multi-viewport).
pub fn show_mini_window(
    ctx: &egui::Context,
    state: &mut MiniWindowState,
    items: &[ManagedDownload],
    pal: Palette,
    app_icon: &Arc<egui::IconData>,
    has_tray: bool,
) -> Option<MiniWindowAction> {
    if !state.open {
        return None;
    }

    let unfinished: Vec<&ManagedDownload> = items
        .iter()
        .filter(|i| i.status != DownloadStatus::Completed)
        .collect();

    let selected_item = state
        .tracked_id
        .as_deref()
        .and_then(|id| items.iter().find(|i| i.id == id))
        .or_else(|| {
            unfinished
                .iter()
                .copied()
                .find(|i| i.status == DownloadStatus::Active)
        })
        .or_else(|| unfinished.first().copied())?;

    let item_id = selected_item.id.clone();
    let pct_f32 = selected_item
        .total_bytes
        .filter(|&t| t > 0)
        .map(|t| (selected_item.downloaded_bytes as f64 / t as f64).clamp(0.0, 1.0) as f32)
        .unwrap_or(0.0);
    let pct_text = if selected_item.total_bytes.is_some_and(|t| t > 0) {
        format!("{:.1}%", pct_f32 * 100.0)
    } else {
        "—".into()
    };

    let short_name = truncate_middle(&selected_item.filename, 36);
    let title = format!("{pct_text} — {short_name} | Arham");

    let builder = egui::ViewportBuilder::default()
        .with_title(title)
        .with_inner_size([460.0, 300.0])
        .with_min_inner_size([380.0, 248.0])
        .with_resizable(true)
        .with_minimize_button(true)
        .with_maximize_button(false)
        .with_icon(Arc::clone(app_icon));

    let vp_id = egui::ViewportId::from_hash_of("adm_mini_progress_window");
    let mut action = None;

    ctx.show_viewport_immediate(vp_id, builder, |mini_ctx, class| {
        if class == ViewportClass::Embedded {
            let mut keep_open = true;
            egui::Window::new(format!("{pct_text} — {short_name}"))
                .id(egui::Id::new("adm_mini_progress_embedded"))
                .open(&mut keep_open)
                .collapsible(false)
                .resizable(true)
                .default_size([450.0, 290.0])
                .show(mini_ctx, |ui| {
                    if let Some(a) =
                        render_mini_body(ui, selected_item, &unfinished, pct_f32, pal, has_tray)
                    {
                        action = Some(a);
                    }
                });
            if !keep_open && action.is_none() {
                action = Some(MiniWindowAction::HideOnly);
            }
            return;
        }

        if mini_ctx.input(|i| i.viewport().close_requested()) {
            mini_ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            action = Some(MiniWindowAction::HideOnly);
            return;
        }

        if has_tray && mini_ctx.input(|i| i.viewport().minimized) == Some(true) {
            action = Some(MiniWindowAction::MinimizeToTray);
            return;
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(mini_ctx, |ui| {
                if let Some(a) =
                    render_mini_body(ui, selected_item, &unfinished, pct_f32, pal, has_tray)
                {
                    action = Some(a);
                }
            });
    });

    if state.tracked_id.as_deref() != Some(item_id.as_str()) {
        state.tracked_id = Some(item_id);
    }

    action
}

fn render_mini_body(
    ui: &mut egui::Ui,
    item: &ManagedDownload,
    unfinished: &[&ManagedDownload],
    pct: f32,
    pal: Palette,
    has_tray: bool,
) -> Option<MiniWindowAction> {
    let mut action = None;

    // Header: category icon, filename, status pill, and multi-download switcher.
    ui.horizontal(|ui| {
        let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), egui::Sense::hover());
        paint_icon(
            ui.painter(),
            ic_rect,
            IconKind::for_category(item.category),
            pal.accent,
        );
        ui.add_space(4.0);
        let display = truncate_middle(&item.filename, 34);
        ui.label(
            RichText::new(display)
                .strong()
                .size(14.5)
                .color(pal.text_primary),
        )
        .on_hover_text(format!("{}\n{}", item.filename, item.url));

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            status_pill(ui, item.status, pal);
            if unfinished.len() > 1 {
                let idx = unfinished.iter().position(|u| u.id == item.id).unwrap_or(0);
                if ui
                    .small_button(">")
                    .on_hover_text("Next unfinished")
                    .clicked()
                {
                    let next = &unfinished[(idx + 1) % unfinished.len()];
                    action = Some(MiniWindowAction::SelectTracked(next.id.clone()));
                }
                ui.label(
                    RichText::new(format!("{}/{}", idx + 1, unfinished.len()))
                        .small()
                        .color(pal.text_muted),
                );
                if ui
                    .small_button("<")
                    .on_hover_text("Previous unfinished")
                    .clicked()
                {
                    let prev = &unfinished[(idx + unfinished.len() - 1) % unfinished.len()];
                    action = Some(MiniWindowAction::SelectTracked(prev.id.clone()));
                }
            }
        });
    });

    ui.add_space(10.0);

    // Progress card with large percentage, bar, and proportional segment strip.
    egui::Frame::NONE
        .fill(pal.surface_alt)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(10)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let pct_label = if item.total_bytes.is_some_and(|t| t > 0) {
                    format!("{:.1}%", pct * 100.0)
                } else {
                    "Active".into()
                };
                ui.label(
                    RichText::new(pct_label)
                        .size(26.0)
                        .strong()
                        .color(pal.accent),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format_speed(item.speed_bps))
                                .strong()
                                .color(pal.text_primary),
                        );
                        ui.label(
                            RichText::new(format!("ETA: {}", format_eta(item.eta_secs)))
                                .small()
                                .color(pal.text_muted),
                        );
                    });
                });
            });

            ui.add_space(8.0);
            let bar_color = match item.status {
                DownloadStatus::Completed => pal.completed_seg,
                DownloadStatus::Failed | DownloadStatus::Cancelled => pal.failed_seg,
                DownloadStatus::Paused => pal.paused_seg,
                _ => pal.accent,
            };
            ui.add(
                egui::ProgressBar::new(pct)
                    .desired_height(14.0)
                    .corner_radius(CornerRadius::same(6))
                    .fill(bar_color),
            );

            ui.add_space(6.0);
            paint_compact_segments(ui, item, pal);
        });

    ui.add_space(10.0);

    // Compact transfer details grid.
    let size_text = match item.total_bytes {
        Some(t) => format!(
            "{} / {}",
            format_bytes(item.downloaded_bytes),
            format_bytes(t)
        ),
        None => format!("{} / Unknown", format_bytes(item.downloaded_bytes)),
    };
    egui::Grid::new("mini_window_stats_grid")
        .num_columns(4)
        .spacing([14.0, 6.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Downloaded:").small().color(pal.text_muted));
            ui.label(RichText::new(size_text).small().color(pal.text_primary));
            ui.label(RichText::new("Connections:").small().color(pal.text_muted));
            ui.label(
                RichText::new(format!("{}", item.active_connections))
                    .small()
                    .color(pal.text_primary),
            );
            ui.end_row();

            ui.label(RichText::new("Save to:").small().color(pal.text_muted));
            let dir_str = item
                .file_path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| item.file_path.to_string_lossy().into_owned());
            ui.label(
                RichText::new(truncate_middle(&dir_str, 26))
                    .small()
                    .color(pal.text_primary),
            )
            .on_hover_text(item.file_path.to_string_lossy());
            ui.label(RichText::new("Segments:").small().color(pal.text_muted));
            ui.label(
                RichText::new(format!("{}", item.segments.len()))
                    .small()
                    .color(pal.text_primary),
            );
            ui.end_row();
        });

    if let Some(ref err) = item.error_message {
        ui.add_space(4.0);
        ui.label(RichText::new(err).small().color(pal.failed_seg));
    }

    ui.add_space(10.0);
    ui.separator();
    ui.add_space(8.0);

    // Footer controls.
    ui.horizontal(|ui| {
        let can_pause = matches!(
            item.status,
            DownloadStatus::Active | DownloadStatus::Pending
        );
        let can_resume = matches!(
            item.status,
            DownloadStatus::Paused | DownloadStatus::Failed | DownloadStatus::Cancelled
        );

        if can_pause {
            if icon_button(ui, IconKind::Pause, "Pause", true, pal).clicked() {
                action = Some(MiniWindowAction::Pause(item.id.clone()));
            }
            if icon_button(ui, IconKind::Stop, "Cancel", true, pal).clicked() {
                action = Some(MiniWindowAction::Cancel(item.id.clone()));
            }
        } else if can_resume {
            if icon_button(ui, IconKind::Play, "Resume", true, pal).clicked() {
                action = Some(MiniWindowAction::Resume(item.id.clone()));
            }
            if icon_button(ui, IconKind::Restart, "Restart", true, pal).clicked() {
                action = Some(MiniWindowAction::Restart(item.id.clone()));
            }
        }

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui.button("Main Window").clicked() {
                action = Some(MiniWindowAction::ShowMainWindow);
            }
            let tray_label = if has_tray { "Minimize to Tray" } else { "Hide" };
            if ui.button(tray_label).clicked() {
                action = Some(if has_tray {
                    MiniWindowAction::MinimizeToTray
                } else {
                    MiniWindowAction::HideOnly
                });
            }
        });
    });

    action
}

fn paint_compact_segments(ui: &mut egui::Ui, item: &ManagedDownload, pal: Palette) {
    let w = ui.available_width().max(80.0);
    let h = 8.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), egui::Sense::hover());
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(4), pal.surface);

    let Some(total) = item.total_bytes.filter(|&t| t > 0) else {
        return;
    };

    for seg in &item.segments {
        let end = seg.end.min(total);
        if end <= seg.start {
            continue;
        }
        let cursor = seg.start.saturating_add(seg.downloaded).min(end);
        let x0 = rect.left() + (seg.start as f32 / total as f32) * rect.width();
        let x1 = rect.left() + (cursor as f32 / total as f32) * rect.width();
        let seg_color = match seg.state {
            SegmentState::Completed => pal.completed_seg,
            SegmentState::Active => pal.active_seg,
            SegmentState::Failed => pal.failed_seg,
            SegmentState::Paused | SegmentState::Retrying => pal.paused_seg,
            SegmentState::Pending => pal.surface,
        };
        if x1 > x0 {
            let fill = Rect::from_min_max(
                egui::pos2(x0, rect.top()),
                egui::pos2(x1.max(x0 + 1.5), rect.bottom()),
            );
            painter.rect_filled(fill, CornerRadius::same(2), seg_color);
        }
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, pal.border),
        egui::StrokeKind::Inside,
    );
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let len = s.chars().count();
    if len <= max_chars || max_chars < 6 {
        return s.to_string();
    }
    let head = max_chars / 2 - 1;
    let tail = max_chars - head - 3;
    let prefix: String = s.chars().take(head).collect();
    let suffix: String = s.chars().skip(len - tail).collect();
    format!("{prefix}...{suffix}")
}
