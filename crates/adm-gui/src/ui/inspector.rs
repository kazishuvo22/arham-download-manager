use adm_core::{DownloadStatus, ManagedDownload, SegmentState};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Stroke, Vec2};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, format_eta, format_speed, parse_rate};
use crate::ui::icons::{icon_button, IconKind};

/// Action emitted by the live transfer inspector panel.
#[derive(Debug, Clone)]
pub enum InspectorAction {
    Pause(String),
    Resume(String),
    Restart(String),
    Cancel(String),
    SetSpeedLimit { id: String, bps: u64 },
    OpenFile(std::path::PathBuf),
    OpenFolder(std::path::PathBuf),
    CopyUrl(String),
}

pub fn show(
    ctx: &egui::Context,
    item: &ManagedDownload,
    speed_input: &mut String,
    pal: Palette,
) -> Option<InspectorAction> {
    let mut action = None;

    egui::TopBottomPanel::bottom("adm_inspector")
        .resizable(true)
        .default_height(232.0)
        .min_height(180.0)
        .max_height(380.0)
        .frame(
            egui::Frame::NONE
                .fill(pal.surface_alt)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .inner_margin(egui::Margin::symmetric(14, 10)),
        )
        .show(ctx, |ui| {
            ui.add_space(4.0);
            // Header row with filename, status, and quick controls.
            ui.horizontal(|ui| {
                ui.label(RichText::new(&item.filename).strong().color(pal.accent));
                let size_text = match item.total_bytes {
                    Some(t) => format!(
                        "{} / {}",
                        format_bytes(item.downloaded_bytes),
                        format_bytes(t)
                    ),
                    None => format_bytes(item.downloaded_bytes),
                };
                ui.label(RichText::new(size_text).small().color(pal.text_muted));
                ui.label(
                    RichText::new(format!(
                        "  {}  |  ETA {}  |  {} conn  |  {} seg",
                        format_speed(item.speed_bps),
                        format_eta(item.eta_secs),
                        item.active_connections,
                        item.segments.len()
                    ))
                    .small()
                    .color(pal.text_muted),
                );

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let folder_label = if cfg!(windows) {
                        "Open in Explorer"
                    } else {
                        "Open Folder"
                    };
                    if icon_button(ui, IconKind::Folder, folder_label, true, pal).clicked() {
                        action = Some(InspectorAction::OpenFolder(item.file_path.clone()));
                    }
                    if item.status == DownloadStatus::Completed
                        && icon_button(ui, IconKind::External, "Open File", true, pal).clicked()
                    {
                        action = Some(InspectorAction::OpenFile(item.file_path.clone()));
                    }
                    if icon_button(ui, IconKind::Copy, "Copy URL", true, pal).clicked() {
                        action = Some(InspectorAction::CopyUrl(item.url.clone()));
                    }
                    let can_pause = matches!(
                        item.status,
                        DownloadStatus::Active | DownloadStatus::Pending
                    );
                    let can_resume = matches!(
                        item.status,
                        DownloadStatus::Paused | DownloadStatus::Failed | DownloadStatus::Cancelled
                    );
                    if icon_button(ui, IconKind::Restart, "Restart", true, pal)
                        .on_hover_text("Restart download from byte 0")
                        .clicked()
                    {
                        action = Some(InspectorAction::Restart(item.id.clone()));
                    }
                    if icon_button(ui, IconKind::Stop, "Cancel", can_pause, pal).clicked() {
                        action = Some(InspectorAction::Cancel(item.id.clone()));
                    }
                    if icon_button(ui, IconKind::Pause, "Pause", can_pause, pal).clicked() {
                        action = Some(InspectorAction::Pause(item.id.clone()));
                    }
                    if icon_button(ui, IconKind::Play, "Resume", can_resume, pal).clicked() {
                        action = Some(InspectorAction::Resume(item.id.clone()));
                    }
                });
            });

            if let Some(ref err) = item.error_message {
                ui.label(
                    RichText::new(format!("Error: {err}"))
                        .small()
                        .color(pal.failed_seg),
                );
            }

            ui.add_space(4.0);
            // IDM-style multi-segment visual progress bar.
            draw_segment_bar(ui, item, pal);

            ui.add_space(6.0);
            // Two-column layout: Speed graph (left) + Per-connection table (right).
            let avail_h = ui.available_height().max(70.0);
            ui.columns(2, |cols| {
                cols[0].vertical(|ui| {
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("THROUGHPUT")
                                .small()
                                .strong()
                                .color(pal.text_muted),
                        );
                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            if ui.small_button("Apply").clicked() {
                                if let Ok(bps) = parse_rate(speed_input) {
                                    action = Some(InspectorAction::SetSpeedLimit {
                                        id: item.id.clone(),
                                        bps,
                                    });
                                }
                            }
                            ui.add(
                                egui::TextEdit::singleline(speed_input)
                                    .desired_width(58.0)
                                    .hint_text("0/5M"),
                            );
                            ui.label(RichText::new("Limit:").small().color(pal.text_muted));
                        });
                    });
                    draw_speed_graph(ui, &item.speed_history, (avail_h - 28.0).max(52.0), pal);
                });

                cols[1].vertical(|ui| {
                    ui.label(
                        RichText::new("SEGMENTS")
                            .small()
                            .strong()
                            .color(pal.text_muted),
                    );
                    egui::ScrollArea::vertical()
                        .id_salt("segments_scroll")
                        .max_height((avail_h - 24.0).max(52.0))
                        .show(ui, |ui| {
                            egui::Grid::new("segment_detail_grid")
                                .num_columns(4)
                                .striped(true)
                                .spacing([10.0, 3.0])
                                .show(ui, |ui| {
                                    for h in ["#", "Range", "Done", "State"] {
                                        ui.label(
                                            RichText::new(h).small().strong().color(pal.text_muted),
                                        );
                                    }
                                    ui.end_row();

                                    for seg in &item.segments {
                                        let color = segment_color(seg.state, pal);
                                        ui.label(RichText::new(format!("#{}", seg.id)).small());
                                        ui.label(
                                            RichText::new(format!(
                                                "{}-{}",
                                                format_bytes(seg.start),
                                                format_bytes(seg.end)
                                            ))
                                            .small()
                                            .color(pal.text_muted),
                                        );
                                        ui.label(
                                            RichText::new(format!(
                                                "{} ({:.0}%)",
                                                format_bytes(seg.downloaded),
                                                seg.progress_ratio() * 100.0
                                            ))
                                            .small(),
                                        );
                                        ui.label(
                                            RichText::new(seg.state.as_str()).small().color(color),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                });
            });
        });

    action
}

fn draw_segment_bar(ui: &mut egui::Ui, item: &ManagedDownload, pal: Palette) {
    let desired = Vec2::new(ui.available_width().max(120.0), 22.0);
    let (rect, _resp) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(4), pal.bar_bg);

    let Some(total) = item.total_bytes.filter(|&t| t > 0) else {
        if item.status == DownloadStatus::Completed {
            painter.rect_filled(rect, CornerRadius::same(4), pal.completed_seg);
        }
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, pal.border),
            egui::StrokeKind::Inside,
        );
        return;
    };

    if item.segments.is_empty() {
        let ratio = item.progress_ratio() as f32;
        let fill_rect =
            Rect::from_min_size(rect.min, Vec2::new(rect.width() * ratio, rect.height()));
        let color = if item.status == DownloadStatus::Completed {
            pal.completed_seg
        } else {
            pal.active_seg
        };
        painter.rect_filled(fill_rect, CornerRadius::same(4), color);
    } else {
        for seg in &item.segments {
            let x0 = rect.left() + (seg.start as f32 / total as f32) * rect.width();
            let seg_end_x =
                rect.left() + (seg.end.saturating_add(1) as f32 / total as f32) * rect.width();
            let done_bytes = seg.downloaded.min(seg.total_len());
            let fill_x = rect.left()
                + (seg.start.saturating_add(done_bytes) as f32 / total as f32) * rect.width();

            let color = segment_color(seg.state, pal);
            if fill_x > x0 {
                let r =
                    Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(fill_x, rect.bottom()));
                painter.rect_filled(r, CornerRadius::ZERO, color);
            }
            // Draw crisp 1px separator between dynamically split segments.
            if seg_end_x < rect.right() - 0.5 {
                painter.line_segment(
                    [
                        Pos2::new(seg_end_x, rect.top()),
                        Pos2::new(seg_end_x, rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, pal.bar_bg),
                );
            }
        }
    }

    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, pal.border),
        egui::StrokeKind::Inside,
    );
}

fn draw_speed_graph(ui: &mut egui::Ui, history: &[f64], height: f32, pal: Palette) {
    let desired = Vec2::new(ui.available_width().max(100.0), height);
    let (rect, _resp) = ui.allocate_exact_size(desired, egui::Sense::hover());
    let painter = ui.painter_at(rect);

    painter.rect_filled(rect, CornerRadius::same(4), pal.bar_bg);

    // Subtle horizontal gridlines.
    for frac in [0.25_f32, 0.5, 0.75] {
        let y = rect.bottom() - rect.height() * frac;
        painter.line_segment(
            [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
            Stroke::new(0.5_f32, pal.border),
        );
    }

    if history.len() >= 2 {
        let peak = history.iter().copied().fold(1024.0_f64 * 1024.0, f64::max);
        let n = history.len();
        let mut pts = Vec::with_capacity(n);
        for (i, &val) in history.iter().enumerate() {
            let x = rect.left() + (i as f32 / (n - 1) as f32) * rect.width();
            let norm = (val / peak).clamp(0.0, 1.0) as f32;
            let y = rect.bottom() - norm * (rect.height() - 6.0) - 3.0;
            pts.push(Pos2::new(x, y));
        }

        // Translucent fill under line.
        let fill_color =
            Color32::from_rgba_unmultiplied(pal.accent.r(), pal.accent.g(), pal.accent.b(), 45);
        for w in pts.windows(2) {
            let quad = vec![
                w[0],
                w[1],
                Pos2::new(w[1].x, rect.bottom()),
                Pos2::new(w[0].x, rect.bottom()),
            ];
            painter.add(egui::Shape::convex_polygon(quad, fill_color, Stroke::NONE));
        }
        painter.add(egui::Shape::line(pts, Stroke::new(1.8_f32, pal.accent)));

        painter.text(
            Pos2::new(rect.left() + 6.0, rect.top() + 4.0),
            egui::Align2::LEFT_TOP,
            format!("peak {}", format_speed(peak)),
            egui::FontId::proportional(10.5),
            pal.text_muted,
        );
    } else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "Waiting for speed samples...",
            egui::FontId::proportional(11.0),
            pal.text_muted,
        );
    }

    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, pal.border),
        egui::StrokeKind::Inside,
    );
}

fn segment_color(state: SegmentState, pal: Palette) -> Color32 {
    match state {
        SegmentState::Completed => pal.completed_seg,
        SegmentState::Active => pal.active_seg,
        SegmentState::Retrying => pal.retrying_seg,
        SegmentState::Paused | SegmentState::Pending => pal.paused_seg,
        SegmentState::Failed => pal.failed_seg,
    }
}
