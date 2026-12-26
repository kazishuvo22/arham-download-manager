use adm_core::{DownloadStatus, FileCategory, ManagedDownload};
use eframe::egui::{self, RichText};

use crate::app::StatusFilter;
use crate::theme::Palette;
use crate::ui::format::format_speed;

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
    egui::SidePanel::left("adm_sidebar")
        .resizable(false)
        .exact_width(196.0)
        .show(ctx, |ui| {
            ui.add_space(6.0);
            ui.label(
                RichText::new("STATUS")
                    .small()
                    .strong()
                    .color(pal.text_muted),
            );
            ui.add_space(2.0);

            let count_status = |f: StatusFilter| -> usize {
                items
                    .iter()
                    .filter(|i| match f {
                        StatusFilter::All => true,
                        StatusFilter::Active => i.status == DownloadStatus::Active,
                        StatusFilter::Queued => i.status == DownloadStatus::Pending,
                        StatusFilter::Paused => i.status == DownloadStatus::Paused,
                        StatusFilter::Completed => i.status == DownloadStatus::Completed,
                        StatusFilter::Failed => {
                            matches!(i.status, DownloadStatus::Failed | DownloadStatus::Cancelled)
                        }
                    })
                    .count()
            };

            let statuses = [
                (StatusFilter::All, "All"),
                (StatusFilter::Active, "Active"),
                (StatusFilter::Queued, "Queued"),
                (StatusFilter::Paused, "Paused"),
                (StatusFilter::Completed, "Completed"),
                (StatusFilter::Failed, "Failed"),
            ];

            for (filter, label) in statuses {
                let selected = *status_filter == filter;
                let text = format!("{label} ({})", count_status(filter));
                if ui.selectable_label(selected, text).clicked() {
                    *status_filter = filter;
                }
            }

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(6.0);
            ui.label(
                RichText::new("CATEGORIES")
                    .small()
                    .strong()
                    .color(pal.text_muted),
            );
            ui.add_space(2.0);

            let count_cat = |c: FileCategory| -> usize {
                items
                    .iter()
                    .filter(|i| c == FileCategory::All || i.category == c)
                    .count()
            };

            if ui
                .selectable_label(
                    *category_filter == FileCategory::All,
                    format!("All ({})", count_cat(FileCategory::All)),
                )
                .clicked()
            {
                *category_filter = FileCategory::All;
            }
            for cat in FileCategory::ALL_CONCRETE {
                let selected = *category_filter == cat;
                let text = format!("{} ({})", cat.label(), count_cat(cat));
                if ui.selectable_label(selected, text).clicked() {
                    *category_filter = cat;
                }
            }

            ui.with_layout(egui::Layout::bottom_up(egui::Align::LEFT), |ui| {
                ui.add_space(6.0);
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(egui::Stroke::new(1.0_f32, pal.border))
                    .corner_radius(6)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.label(
                            RichText::new(format!(
                                "Clipboard: {}",
                                if clipboard_enabled { "Watching" } else { "Off" }
                            ))
                            .small()
                            .color(pal.text_muted),
                        );
                        ui.label(
                            RichText::new(format!("Active: {active_count}"))
                                .small()
                                .color(pal.text_muted),
                        );
                        ui.label(
                            RichText::new(format_speed(aggregate_speed_bps))
                                .strong()
                                .color(pal.accent),
                        );
                    });
            });
        });
}
