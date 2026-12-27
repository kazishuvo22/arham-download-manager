use eframe::egui::{self, Stroke, Vec2};

use crate::theme::{semibold_text, Palette, ThemeMode};
use crate::ui::icons::{icon_button, paint_icon, primary_icon_button, IconKind};

/// Capability summary of the currently selected download rows.
#[derive(Debug, Default, Clone, Copy)]
pub struct SelectionSummary {
    pub count: usize,
    pub can_resume: bool,
    pub can_pause: bool,
    pub can_cancel: bool,
    pub can_restart: bool,
}

/// Actions emitted by the top toolbar.
#[derive(Debug, Default)]
pub struct ToolbarActions {
    pub open_add_url: bool,
    pub open_batch_import: bool,
    pub resume_selected: bool,
    pub pause_selected: bool,
    pub restart_selected: bool,
    pub cancel_selected: bool,
    pub remove_selected: bool,
    pub pause_all: bool,
    pub resume_all: bool,
    pub open_settings: bool,
    pub open_about: bool,
    pub toggle_clipboard: bool,
    pub toggle_theme: bool,
}

pub fn show(
    ctx: &egui::Context,
    sel: SelectionSummary,
    clipboard_enabled: bool,
    theme_mode: ThemeMode,
    pal: Palette,
) -> ToolbarActions {
    let mut actions = ToolbarActions::default();

    let bar_height = {
        let style = ctx.style();
        let fs = egui::TextStyle::Button.resolve(&style).size;
        (fs + style.spacing.button_padding.y * 2.0 + 20.0).max(56.0)
    };

    egui::TopBottomPanel::top("adm_toolbar")
        .resizable(false)
        .min_height(bar_height)
        .frame(
            egui::Frame::NONE
                .fill(pal.surface_alt)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .inner_margin(egui::Margin::symmetric(14, 8)),
        )
        .show(ctx, |ui| {
            let right_w_id = egui::Id::new("adm_toolbar_right_w");
            let cached_right_w = ui
                .ctx()
                .data(|d| d.get_temp::<f32>(right_w_id))
                .unwrap_or(280.0);

            egui::ScrollArea::horizontal()
                .id_salt("adm_toolbar_scroll")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal_centered(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;

                        // Crisp brand badge.
                        let (logo_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(28.0), egui::Sense::hover());
                        paint_icon(ui.painter(), logo_rect, IconKind::Logo, pal.accent);
                        let fs = egui::TextStyle::Body.resolve(&ctx.style()).size;
                        ui.label(
                            semibold_text("Arham")
                                .size((fs * 1.08).max(14.5))
                                .color(pal.text_primary),
                        );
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

                        let has_selection = sel.count > 0;

                        if icon_button(ui, IconKind::Play, "Resume", sel.can_resume, pal)
                            .on_hover_text("Resume selected download(s)")
                            .clicked()
                        {
                            actions.resume_selected = true;
                        }
                        if icon_button(ui, IconKind::Pause, "Pause", sel.can_pause, pal)
                            .on_hover_text("Pause selected download(s)")
                            .clicked()
                        {
                            actions.pause_selected = true;
                        }
                        if icon_button(ui, IconKind::Restart, "Restart", sel.can_restart, pal)
                            .on_hover_text("Restart selected download(s) from the beginning")
                            .clicked()
                        {
                            actions.restart_selected = true;
                        }
                        if icon_button(ui, IconKind::Stop, "Cancel", sel.can_cancel, pal)
                            .on_hover_text("Cancel selected download(s)")
                            .clicked()
                        {
                            actions.cancel_selected = true;
                        }
                        if icon_button(ui, IconKind::Trash, "Remove", has_selection, pal)
                            .on_hover_text("Remove selected entry/entries from list")
                            .clicked()
                        {
                            actions.remove_selected = true;
                        }

                        let spacer = (ui.available_width() - cached_right_w).max(12.0);
                        ui.add_space(spacer);

                        let right_resp = ui.horizontal_centered(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let cb_label = if clipboard_enabled {
                                "Clipboard: ON"
                            } else {
                                "Clipboard: OFF"
                            };
                            let cb_tip = if clipboard_enabled {
                                "Clipboard Monitor (ON)\nAutomatically detects copied direct download links (.zip, .exe, .mp4, .pdf, .iso, etc.) and opens the Start Download popup.\nClick to turn off."
                            } else {
                                "Clipboard Monitor (OFF)\nWhen enabled, copying any direct download link (.zip, .exe, .mp4, .pdf, .iso, etc.) automatically opens the Start Download popup.\nClick to enable."
                            };
                            if clipboard_enabled {
                                if primary_icon_button(ui, IconKind::Clipboard, cb_label, true, pal)
                                    .on_hover_text(cb_tip)
                                    .clicked()
                                {
                                    actions.toggle_clipboard = true;
                                }
                            } else if icon_button(ui, IconKind::Clipboard, cb_label, true, pal)
                                .on_hover_text(cb_tip)
                                .clicked()
                            {
                                actions.toggle_clipboard = true;
                            }
                            if icon_button(ui, IconKind::Settings, "Settings", true, pal)
                                .on_hover_text("Open Settings (Fonts, Colors, Padding, Browser)")
                                .clicked()
                            {
                                actions.open_settings = true;
                            }
                            if icon_button(ui, IconKind::Info, "", true, pal)
                                .on_hover_text("About Arham Download Manager")
                                .clicked()
                            {
                                actions.open_about = true;
                            }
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
                        });

                        let measured_w = right_resp.response.rect.width();
                        if (measured_w - cached_right_w).abs() > 1.0 {
                            ui.ctx().data_mut(|d| d.insert_temp(right_w_id, measured_w));
                        }
                    });
                });
        });

    actions
}
