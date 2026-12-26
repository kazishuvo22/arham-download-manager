use adm_core::DownloadStatus;
use eframe::egui::{self, RichText, Stroke, Vec2};

use crate::theme::{Palette, ThemeMode};
use crate::ui::icons::{icon_button, paint_icon, primary_icon_button, IconKind};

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
    pub open_about: bool,
    pub toggle_clipboard: bool,
    pub toggle_theme: bool,
}

pub fn show(
    ctx: &egui::Context,
    selected_status: Option<DownloadStatus>,
    clipboard_enabled: bool,
    theme_mode: ThemeMode,
    pal: Palette,
) -> ToolbarActions {
    let mut actions = ToolbarActions::default();

    let bar_height = {
        let style = ctx.style();
        let fs = egui::TextStyle::Button.resolve(&style).size;
        (fs + style.spacing.button_padding.y * 2.0 + 18.0).max(52.0)
    };

    egui::TopBottomPanel::top("adm_toolbar")
        .exact_height(bar_height)
        .frame(
            egui::Frame::NONE
                .fill(pal.surface_alt)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;

                // Crisp brand badge.
                let (logo_rect, _) =
                    ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
                paint_icon(ui.painter(), logo_rect, IconKind::Logo, pal.accent);
                ui.label(RichText::new("Arham").strong().color(pal.text_primary));
                ui.add_space(4.0);

                ui.separator();
                ui.add_space(2.0);

                if primary_icon_button(ui, IconKind::Plus, "Add URL", true, pal).clicked() {
                    actions.open_add_url = true;
                }
                if icon_button(ui, IconKind::Batch, "Batch", true, pal).clicked() {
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

                if icon_button(ui, IconKind::Play, "Resume", can_resume, pal)
                    .on_hover_text("Resume selected download")
                    .clicked()
                {
                    actions.resume_selected = true;
                }
                if icon_button(ui, IconKind::Pause, "Pause", can_pause, pal)
                    .on_hover_text("Pause selected download")
                    .clicked()
                {
                    actions.pause_selected = true;
                }
                if icon_button(ui, IconKind::Stop, "Cancel", can_pause, pal)
                    .on_hover_text("Cancel selected download")
                    .clicked()
                {
                    actions.cancel_selected = true;
                }
                if icon_button(ui, IconKind::Trash, "Remove", has_selection, pal)
                    .on_hover_text("Remove selected entry from list")
                    .clicked()
                {
                    actions.remove_selected = true;
                }

                ui.separator();

                if icon_button(ui, IconKind::Bolt, "Demo 16 MiB", true, pal)
                    .on_hover_text("Run an in-process 8-thread 16 MiB localhost download demo")
                    .clicked()
                {
                    actions.start_demo = true;
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    let (theme_icon, theme_tip) = match theme_mode {
                        ThemeMode::Dark => (IconKind::Sun, "Switch to Light theme"),
                        ThemeMode::Light => (IconKind::Moon, "Switch to Dark theme"),
                    };
                    if icon_button(ui, theme_icon, "", true, pal)
                        .on_hover_text(theme_tip)
                        .clicked()
                    {
                        actions.toggle_theme = true;
                    }
                    if icon_button(ui, IconKind::Info, "", true, pal)
                        .on_hover_text("About Arham Download Manager")
                        .clicked()
                    {
                        actions.open_about = true;
                    }
                    if icon_button(ui, IconKind::Settings, "Settings", true, pal)
                        .on_hover_text("Open Settings (Fonts, Colors, Padding, Browser)")
                        .clicked()
                    {
                        actions.open_settings = true;
                    }
                    let cb_label = if clipboard_enabled {
                        "Watch ON"
                    } else {
                        "Watch OFF"
                    };
                    if clipboard_enabled {
                        if primary_icon_button(ui, IconKind::Clipboard, cb_label, true, pal)
                            .on_hover_text("Opt-in clipboard URL watcher")
                            .clicked()
                        {
                            actions.toggle_clipboard = true;
                        }
                    } else if icon_button(ui, IconKind::Clipboard, cb_label, true, pal)
                        .on_hover_text("Opt-in clipboard URL watcher")
                        .clicked()
                    {
                        actions.toggle_clipboard = true;
                    }
                });
            });
        });

    actions
}
