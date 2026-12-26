use adm_core::{DownloadStatus, FileCategory, ManagedDownload};
use eframe::egui::{self, RichText, Stroke};

use crate::app::StatusFilter;
use crate::theme::Palette;
use crate::ui::format::format_speed;
use crate::ui::icons::{nav_row, IconKind};

pub struct SidebarStats {
    pub aggregate_speed_bps: f64,
    pub active_count: usize,
    pub clipboard_enabled: bool,
}

pub fn show(
    ctx: &egui::Context,
    items: &[ManagedDownload],
    status_filter: &mut StatusFilter,
    category_filter: &mut FileCategory,
    stats: SidebarStats,
    pal: Palette,
) {
    let aggregate_speed_bps = stats.aggregate_speed_bps;
    let active_count = stats.active_count;
    let clipboard_enabled = stats.clipboard_enabled;
    let fs = egui::TextStyle::Body.resolve(&ctx.style()).size;
    let side_width = (fs * 14.5).clamp(210.0, 260.0);

    egui::SidePanel::left("adm_sidebar")
        .resizable(false)
        .exact_width(side_width)
        .frame(
            egui::Frame::NONE
                .fill(pal.surface_alt)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .inner_margin(egui::Margin::same(12)),
        )
        .show(ctx, |ui| {
            // Pin the LIVE SPEED card in its own bottom sub-panel so it never overlaps
            // or clips the scrollable navigation list on short windows.
            egui::TopBottomPanel::bottom("adm_sidebar_live_speed")
                .show_separator_line(false)
                .frame(egui::Frame::NONE.inner_margin(egui::Margin {
                    left: 0,
                    right: 0,
                    top: 10,
                    bottom: 0,
                }))
                .show_inside(ui, |ui| {
                    egui::Frame::NONE
                        .fill(pal.surface_card)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(9)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                RichText::new("LIVE SPEED")
                                    .small()
                                    .strong()
                                    .color(pal.text_muted),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format_speed(aggregate_speed_bps))
                                    .size((fs * 1.25).max(16.0))
                                    .strong()
                                    .color(pal.accent),
                            );
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new(format!("Active transfers: {active_count}"))
                                    .small()
                                    .color(pal.text_muted),
                            );
                            ui.label(
                                RichText::new(format!(
                                    "Clipboard monitor: {}",
                                    if clipboard_enabled { "ON" } else { "OFF" }
                                ))
                                .small()
                                .color(if clipboard_enabled {
                                    pal.completed_seg
                                } else {
                                    pal.text_muted
                                }),
                            )
                            .on_hover_text(
                                "When ON, copying a direct download link (.zip, .exe, .mp4, .pdf, .iso, etc.) automatically opens the Start Download popup.",
                            );
                        });
                });

            egui::CentralPanel::default()
                .frame(egui::Frame::NONE)
                .show_inside(ui, |ui| {
                    egui::ScrollArea::both()
                        .id_salt("adm_sidebar_nav_scroll")
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            ui.add_space(2.0);
                            ui.label(
                                RichText::new("DOWNLOADS")
                                    .small()
                                    .strong()
                                    .color(pal.text_muted),
                            );
                            ui.add_space(4.0);

                            let count_status = |f: StatusFilter| -> usize {
                                items
                                    .iter()
                                    .filter(|i| match f {
                                        StatusFilter::All => true,
                                        StatusFilter::Active => i.status == DownloadStatus::Active,
                                        StatusFilter::Queued => i.status == DownloadStatus::Pending,
                                        StatusFilter::Paused => i.status == DownloadStatus::Paused,
                                        StatusFilter::Completed => {
                                            i.status == DownloadStatus::Completed
                                        }
                                        StatusFilter::Failed => {
                                            matches!(
                                                i.status,
                                                DownloadStatus::Failed | DownloadStatus::Cancelled
                                            )
                                        }
                                    })
                                    .count()
                            };

                            let statuses = [
                                (StatusFilter::All, IconKind::FilterAll, "All"),
                                (StatusFilter::Active, IconKind::Download, "Active"),
                                (StatusFilter::Queued, IconKind::Clock, "Queued"),
                                (StatusFilter::Paused, IconKind::Pause, "Paused"),
                                (StatusFilter::Completed, IconKind::Check, "Completed"),
                                (StatusFilter::Failed, IconKind::Alert, "Failed"),
                            ];

                            for (filter, icon, label) in statuses {
                                let selected = *status_filter == filter;
                                if nav_row(ui, icon, label, count_status(filter), selected, pal)
                                    .clicked()
                                {
                                    *status_filter = filter;
                                }
                            }

                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new("CATEGORIES")
                                    .small()
                                    .strong()
                                    .color(pal.text_muted),
                            );
                            ui.add_space(4.0);

                            let count_cat = |c: FileCategory| -> usize {
                                items
                                    .iter()
                                    .filter(|i| c == FileCategory::All || i.category == c)
                                    .count()
                            };

                            if nav_row(
                                ui,
                                IconKind::for_category(FileCategory::All),
                                "All Files",
                                count_cat(FileCategory::All),
                                *category_filter == FileCategory::All,
                                pal,
                            )
                            .clicked()
                            {
                                *category_filter = FileCategory::All;
                            }
                            for cat in FileCategory::ALL_CONCRETE {
                                let selected = *category_filter == cat;
                                if nav_row(
                                    ui,
                                    IconKind::for_category(cat),
                                    cat.label(),
                                    count_cat(cat),
                                    selected,
                                    pal,
                                )
                                .clicked()
                                {
                                    *category_filter = cat;
                                }
                            }
                            ui.add_space(4.0);
                        });
                });
        });
}
