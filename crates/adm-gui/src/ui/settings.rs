use std::path::PathBuf;

use adm_core::browser::BrowserStatus;
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke, Vec2};

use crate::prefs::{AppearanceSettings, GuiPrefs};
use crate::theme::{input_margin, Palette, ThemeMode, ACCENT_PRESETS};
use crate::ui::format::parse_rate;
use crate::ui::icons::{paint_icon, IconKind};

/// Active tab inside the Settings window.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsTab {
    General,
    Appearance,
    Browser,
    About,
}

/// State for the Settings modal dialog.
pub struct SettingsDialog {
    pub open: bool,
    pub tab: SettingsTab,
    pub download_dir: String,
    pub default_connections: usize,
    pub max_concurrent: usize,
    pub global_speed_limit: String,
    pub clipboard_watch: bool,
    pub minimize_to_tray: bool,
    pub auto_start: bool,
    pub confirm_remove: bool,
    pub remove_delete_file: bool,
    pub prompt_on_incoming_link: bool,
    pub show_mini_progress_window: bool,
    pub auto_check_updates: bool,
    pub show_extension_prompt: bool,
    pub update_check_status: Option<String>,
    pub appearance: AppearanceSettings,
    pub original_appearance: AppearanceSettings,
    pub chrome_ext_id: String,
    pub native_host_status: Option<String>,
    pub error: Option<String>,
}

impl SettingsDialog {
    pub fn new(prefs: &GuiPrefs) -> Self {
        let appearance = prefs.appearance.sanitized();
        Self {
            open: false,
            tab: SettingsTab::General,
            download_dir: prefs.download_dir.to_string_lossy().into_owned(),
            default_connections: prefs.default_connections,
            max_concurrent: prefs.max_concurrent,
            global_speed_limit: if prefs.global_speed_limit_bps == 0 {
                "0".into()
            } else {
                format!("{}", prefs.global_speed_limit_bps)
            },
            clipboard_watch: prefs.clipboard_watch,
            minimize_to_tray: prefs.minimize_to_tray,
            auto_start: prefs.auto_start,
            confirm_remove: prefs.confirm_remove,
            remove_delete_file: prefs.remove_delete_file,
            prompt_on_incoming_link: prefs.prompt_on_incoming_link,
            show_mini_progress_window: prefs.show_mini_progress_window,
            auto_check_updates: prefs.auto_check_updates,
            show_extension_prompt: !prefs.dismiss_extension_prompt,
            update_check_status: None,
            original_appearance: appearance.clone(),
            appearance,
            chrome_ext_id: String::new(),
            native_host_status: None,
            error: None,
        }
    }

    pub fn sync_from_prefs(&mut self, prefs: &GuiPrefs) {
        self.download_dir = prefs.download_dir.to_string_lossy().into_owned();
        self.default_connections = prefs.default_connections;
        self.max_concurrent = prefs.max_concurrent;
        self.global_speed_limit = if prefs.global_speed_limit_bps == 0 {
            "0".into()
        } else {
            format!("{}", prefs.global_speed_limit_bps)
        };
        self.clipboard_watch = prefs.clipboard_watch;
        self.minimize_to_tray = prefs.minimize_to_tray;
        self.auto_start = prefs.auto_start;
        self.confirm_remove = prefs.confirm_remove;
        self.remove_delete_file = prefs.remove_delete_file;
        self.prompt_on_incoming_link = prefs.prompt_on_incoming_link;
        self.show_mini_progress_window = prefs.show_mini_progress_window;
        self.auto_check_updates = prefs.auto_check_updates;
        self.show_extension_prompt = !prefs.dismiss_extension_prompt;
        let appearance = prefs.appearance.sanitized();
        self.original_appearance = appearance.clone();
        self.appearance = appearance;
        self.error = None;
    }
}

/// Values emitted when the user saves settings.
pub struct SavedSettings {
    pub download_dir: PathBuf,
    pub default_connections: usize,
    pub max_concurrent: usize,
    pub global_speed_limit_bps: u64,
    pub clipboard_watch: bool,
    pub minimize_to_tray: bool,
    pub auto_start: bool,
    pub confirm_remove: bool,
    pub remove_delete_file: bool,
    pub prompt_on_incoming_link: bool,
    pub show_mini_progress_window: bool,
    pub auto_check_updates: bool,
    pub dismiss_extension_prompt: bool,
    pub appearance: AppearanceSettings,
}

/// Action returned from the Settings modal dialog.
pub enum SettingsAction {
    PreviewAppearance(AppearanceSettings),
    Save(SavedSettings),
    Cancel(AppearanceSettings),
    ResetDefaults,
    InstallNativeHost(Option<String>),
    OpenExtensionSetup,
    CheckForUpdates,
    CopyUrl(String),
}

fn settings_max_body_height(screen_h: f32, button_row_h: f32) -> f32 {
    let chrome_h = 168.0 + button_row_h * 2.0;
    (screen_h - chrome_h).max(110.0)
}

pub fn show_settings(
    ctx: &egui::Context,
    dlg: &mut SettingsDialog,
    ipc_port: Option<u16>,
    browsers: &[BrowserStatus],
    pal: Palette,
) -> Option<SettingsAction> {
    if !dlg.open {
        return None;
    }

    let mut action = None;
    let mut keep_open = dlg.open;
    let prev_appearance = dlg.appearance.clone();

    let screen = ctx.screen_rect().size();
    let win_w = (screen.x - 32.0).clamp(360.0, 520.0);
    let body_w = (win_w - 48.0).max(260.0);
    let button_row_h = {
        let style = ctx.style();
        (egui::TextStyle::Button.resolve(&style).size + style.spacing.button_padding.y * 2.0 + 8.0)
            .max(32.0)
    };
    let max_body_h = settings_max_body_height(screen.y, button_row_h);

    egui::Window::new("Settings")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .default_width(win_w)
        .min_width(win_w)
        .max_width(win_w)
        .max_size(Vec2::new(win_w, (screen.y - 20.0).max(220.0)))
        .show(ctx, |ui| {
            // Horizontally scrollable tab bar.
            egui::ScrollArea::horizontal()
                .id_salt("settings_tabs_scroll")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (tab, label) in [
                            (SettingsTab::General, "General"),
                            (SettingsTab::Appearance, "Appearance"),
                            (SettingsTab::Browser, "Browser"),
                            (SettingsTab::About, "About"),
                        ] {
                            let active = dlg.tab == tab;
                            let btn = if active {
                                egui::Button::new(
                                    crate::theme::semibold_text(label).color(pal.accent_text),
                                )
                                .fill(pal.accent)
                                .stroke(Stroke::NONE)
                            } else {
                                egui::Button::new(RichText::new(label).color(pal.text_primary))
                            };
                            if ui.add(btn).clicked() {
                                dlg.tab = tab;
                            }
                        }
                    });
                });

            ui.add_space(6.0);
            ui.separator();
            ui.add_space(8.0);

            egui::ScrollArea::vertical()
                .id_salt("settings_body_scroll")
                .max_height(max_body_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.set_min_width(body_w);
                    ui.set_max_width(body_w);
            match dlg.tab {
                SettingsTab::General => {
                    ui.label("Default download folder:");
                    ui.add(
                        egui::TextEdit::singleline(&mut dlg.download_dir)
                            .desired_width(ui.available_width())
                            .margin(input_margin()),
                    );

                    ui.add_space(8.0);
                    egui::Grid::new("general_settings_grid")
                        .num_columns(2)
                        .spacing([14.0, 8.0])
                        .show(ui, |ui| {
                            ui.label("Default connections:");
                            ui.add(egui::Slider::new(&mut dlg.default_connections, 1..=32));
                            ui.end_row();

                            ui.label("Max concurrent downloads:");
                            ui.add(egui::Slider::new(&mut dlg.max_concurrent, 1..=8));
                            ui.end_row();

                            ui.label("Global speed limit (0 / 5M / 10M):");
                            ui.add(
                                egui::TextEdit::singleline(&mut dlg.global_speed_limit)
                                    .desired_width(110.0)
                                    .margin(input_margin()),
                            );
                            ui.end_row();
                        });

                    ui.add_space(8.0);
                    ui.checkbox(
                        &mut dlg.clipboard_watch,
                        "Watch clipboard for downloadable links",
                    )
                    .on_hover_text(
                        "Automatically detects copied direct file links (.zip, .exe, .mp4, .pdf, .iso, etc.) and opens the Start Download popup.",
                    );
                    ui.label(
                        RichText::new(
                            "    Copying a direct file link (.zip, .exe, .mp4, .pdf, .iso, etc.) opens the Start Download popup.",
                        )
                        .small()
                        .color(pal.text_muted),
                    );
                    ui.checkbox(
                        &mut dlg.minimize_to_tray,
                        "Minimize to system tray when closing window",
                    );
                    let auto_start_label = if cfg!(target_os = "windows") {
                        "Start Arham Download Manager automatically when Windows starts"
                    } else if cfg!(target_os = "macos") {
                        "Start Arham Download Manager automatically when macOS starts"
                    } else {
                        "Start Arham Download Manager automatically on system startup"
                    };
                    ui.checkbox(&mut dlg.auto_start, auto_start_label)
                        .on_hover_text(
                            "Launches silently in the system tray when you log in so browser downloads are captured immediately.",
                        );

                    ui.add_space(10.0);
                    ui.separator();
                    ui.add_space(8.0);
                    ui.label(
                        crate::theme::semibold_text("CONFIRMATIONS & PROMPTS")
                            .small()
                            .color(pal.text_muted),
                    );
                    ui.add_space(4.0);
                    ui.checkbox(
                        &mut dlg.confirm_remove,
                        "Ask for confirmation before removing downloads",
                    );
                    ui.checkbox(
                        &mut dlg.remove_delete_file,
                        "Delete downloaded file from disk by default when removing",
                    );
                    ui.checkbox(
                        &mut dlg.prompt_on_incoming_link,
                        "Show Start Download popup when a link is attached",
                    );
                    ui.checkbox(
                        &mut dlg.show_mini_progress_window,
                        "Show mini download progress window while downloading",
                    );
                    ui.checkbox(
                        &mut dlg.auto_check_updates,
                        "Automatically check for updates on startup",
                    );
                    ui.checkbox(
                        &mut dlg.show_extension_prompt,
                        "Show startup browser extension reminder if missing",
                    );
                }

                SettingsTab::Appearance => {
                    ui.horizontal(|ui| {
                        ui.label("Theme mode:");
                        if ui
                            .selectable_label(dlg.appearance.theme_mode == ThemeMode::Dark, "Dark")
                            .clicked()
                        {
                            dlg.appearance.theme_mode = ThemeMode::Dark;
                        }
                        if ui
                            .selectable_label(
                                dlg.appearance.theme_mode == ThemeMode::Light,
                                "Light",
                            )
                            .clicked()
                        {
                            dlg.appearance.theme_mode = ThemeMode::Light;
                        }
                    });

                    ui.add_space(8.0);
                    ui.label("Accent color:");
                    ui.horizontal_wrapped(|ui| {
                        ui.spacing_mut().item_spacing.x = 6.0;
                        for (name, rgb) in ACCENT_PRESETS {
                            let color = Color32::from_rgb(rgb[0], rgb[1], rgb[2]);
                            let selected = dlg.appearance.accent_rgb == *rgb;
                            let (rect, resp) =
                                ui.allocate_exact_size(Vec2::splat(26.0), egui::Sense::click());
                            ui.painter().rect_filled(rect, CornerRadius::same(7), color);
                            if selected {
                                ui.painter().rect_stroke(
                                    rect.expand(2.0),
                                    CornerRadius::same(8),
                                    Stroke::new(2.0_f32, pal.text_primary),
                                    egui::StrokeKind::Outside,
                                );
                            }
                            if resp.on_hover_text(*name).clicked() {
                                dlg.appearance.accent_rgb = *rgb;
                            }
                        }
                        ui.add_space(4.0);
                        ui.color_edit_button_srgb(&mut dlg.appearance.accent_rgb);
                    });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("Font style:");
                        for preset in crate::fonts::FontPreset::ALL {
                            if ui
                                .selectable_label(
                                    dlg.appearance.font_preset == preset,
                                    preset.label(),
                                )
                                .clicked()
                            {
                                dlg.appearance.font_preset = preset;
                            }
                        }
                    });

                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Font size:");
                        ui.add(
                            egui::Slider::new(&mut dlg.appearance.font_size, 11.0..=20.0)
                                .step_by(1.0)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        for (label, val) in [("Small", 12.0), ("Normal", 14.0), ("Large", 16.0)] {
                            if ui.small_button(label).clicked() {
                                dlg.appearance.font_size = val;
                            }
                        }
                    });

                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        ui.label("Button padding X:");
                        ui.add(
                            egui::Slider::new(&mut dlg.appearance.button_padding_x, 6.0..=26.0)
                                .step_by(1.0)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal(|ui| {
                        ui.label("Button padding Y:");
                        ui.add(
                            egui::Slider::new(&mut dlg.appearance.button_padding_y, 3.0..=16.0)
                                .step_by(1.0)
                                .suffix(" px"),
                        );
                    });
                    ui.horizontal_wrapped(|ui| {
                        for (label, px, py) in [
                            ("Compact", 8.0, 4.0),
                            ("Comfortable", 12.0, 6.0),
                            ("Spacious", 18.0, 9.0),
                        ] {
                            if ui.small_button(label).clicked() {
                                dlg.appearance.button_padding_x = px;
                                dlg.appearance.button_padding_y = py;
                            }
                        }
                        ui.add_space(8.0);
                        ui.separator();
                        ui.add_space(4.0);
                        if ui.small_button("Reset Appearance").clicked() {
                            dlg.appearance = AppearanceSettings::default();
                        }
                    });

                    ui.add_space(10.0);
                    egui::Frame::NONE
                        .fill(pal.surface_alt)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::same(14))
                        .show(ui, |ui| {
                            ui.set_width((body_w - 28.0).max(200.0));
                            ui.label(
                                crate::theme::semibold_text("LIVE PREVIEW")
                                    .small()
                                    .color(pal.text_muted),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                crate::theme::semibold_text("Arham Download Manager")
                                    .heading()
                                    .color(pal.text_primary),
                            );
                            ui.label(
                                RichText::new("Sample body text showing your chosen font style and size.")
                                    .color(pal.text_muted),
                            );
                            ui.label(
                                RichText::new("14.8 MB/s  •  1.24 GiB / 2.50 GiB")
                                    .small()
                                    .monospace()
                                    .color(pal.accent),
                            );
                            ui.add_space(6.0);
                            ui.horizontal(|ui| {
                                let _ = ui.add(
                                    egui::Button::new(
                                        crate::theme::semibold_text("Primary Button")
                                            .color(pal.accent_text),
                                    )
                                    .fill(pal.accent)
                                    .stroke(Stroke::NONE),
                                );
                                let _ = ui.button("Secondary Button");
                            });
                        });
                }

                SettingsTab::Browser => {
                    ui.label(
                        crate::theme::semibold_text("BROWSER INTEGRATION")
                            .small()
                            .color(pal.text_muted),
                    );
                    let ipc_label = match ipc_port {
                        Some(port) => format!("IPC Bridge: Listening on 127.0.0.1:{port}"),
                        None => "IPC Bridge: Unavailable".into(),
                    };
                    ui.label(RichText::new(ipc_label).color(if ipc_port.is_some() {
                        pal.completed_seg
                    } else {
                        pal.failed_seg
                    }));
                    ui.label(
                        RichText::new("Native Host ID: com.arham.download_manager")
                            .small()
                            .color(pal.text_muted),
                    );
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        ui.label("Extension ID:");
                        ui.add(
                            egui::TextEdit::singleline(&mut dlg.chrome_ext_id)
                                .desired_width(220.0)
                                .margin(input_margin())
                                .hint_text("Chrome/Edge ID (optional)"),
                        );
                    });
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Install Native Host").clicked() {
                            let ext = dlg.chrome_ext_id.trim();
                            action = Some(SettingsAction::InstallNativeHost(
                                (!ext.is_empty()).then(|| ext.to_string()),
                            ));
                        }
                        if ui.button("Open Extension Setup Wizard...").clicked() {
                            action = Some(SettingsAction::OpenExtensionSetup);
                        }
                    });
                    if let Some(ref status) = dlg.native_host_status {
                        ui.add_space(4.0);
                        ui.label(RichText::new(status).small().color(pal.accent));
                    }

                    let installed_browsers: Vec<&BrowserStatus> =
                        browsers.iter().filter(|b| b.installed).collect();
                    if !installed_browsers.is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            crate::theme::semibold_text("DETECTED BROWSERS")
                                .small()
                                .color(pal.text_muted),
                        );
                        ui.add_space(4.0);
                        for st in installed_browsers {
                            ui.horizontal(|ui| {
                                ui.label(st.browser.label());
                                let (badge, color) = if st.extension_installed {
                                    ("Installed", pal.completed_seg)
                                } else {
                                    ("Not Installed", pal.retrying_seg)
                                };
                                ui.label(RichText::new(badge).small().strong().color(color));
                            });
                        }
                    }
                }

                SettingsTab::About => {
                    egui::Frame::NONE
                        .fill(pal.surface_alt)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::same(16))
                        .show(ui, |ui| {
                            ui.set_width((body_w - 32.0).max(200.0));
                            ui.horizontal(|ui| {
                                let (logo_rect, _) =
                                    ui.allocate_exact_size(Vec2::splat(48.0), egui::Sense::hover());
                                paint_icon(ui.painter(), logo_rect, IconKind::Logo, pal.accent);
                                ui.add_space(10.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        crate::theme::semibold_text("Arham Download Manager")
                                            .heading()
                                            .color(pal.text_primary),
                                    );
                                    ui.label(
                                        RichText::new(format!("Version {}", env!("CARGO_PKG_VERSION")))
                                            .small()
                                            .color(pal.text_muted),
                                    );
                                });
                            });

                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(8.0);

                            ui.label(
                                crate::theme::semibold_text("DEVELOPED BY")
                                    .small()
                                    .color(pal.text_muted),
                            );
                            ui.label(
                                crate::theme::semibold_text("Kamruzzman Shuvo").color(pal.accent),
                            );

                            ui.add_space(8.0);
                            ui.label(
                                crate::theme::semibold_text("GITHUB")
                                    .small()
                                    .color(pal.text_muted),
                            );
                            ui.horizontal(|ui| {
                                ui.hyperlink_to(
                                    "https://github.com/kazishuvo22",
                                    "https://github.com/kazishuvo22",
                                );
                                if ui.small_button("Copy").clicked() {
                                    action = Some(SettingsAction::CopyUrl(
                                        "https://github.com/kazishuvo22".into(),
                                    ));
                                }
                            });

                            ui.add_space(6.0);
                            ui.label(
                                crate::theme::semibold_text("PROJECT REPOSITORY")
                                    .small()
                                    .color(pal.text_muted),
                            );
                            ui.hyperlink_to(
                                "https://github.com/kazishuvo22/arham-download-manager",
                                "https://github.com/kazishuvo22/arham-download-manager",
                            );

                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.horizontal(|ui| {
                                if ui.button("Check for Updates").clicked() {
                                    dlg.update_check_status = Some("Checking for updates...".into());
                                    action = Some(SettingsAction::CheckForUpdates);
                                }
                                if let Some(ref st) = dlg.update_check_status {
                                    ui.label(RichText::new(st).small().color(pal.text_muted));
                                }
                            });

                            ui.add_space(10.0);
                            ui.separator();
                            ui.add_space(6.0);
                            ui.label(
                                RichText::new("Apache License 2.0 (LICENSE & NOTICE)")
                                    .small()
                                    .strong()
                                    .color(pal.text_muted),
                            );
                            ui.label(
                                RichText::new(
                                    "Free to use. If modified or reused, credit to Kamruzzman Shuvo is required.",
                                )
                                .small()
                                .color(pal.text_muted),
                            );
                        });
                }
            }
                });

            if let Some(ref err) = dlg.error {
                ui.add_space(6.0);
                ui.label(RichText::new(err).small().color(pal.failed_seg));
            }

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                let save_btn =
                    egui::Button::new(crate::theme::semibold_text("Save").color(pal.accent_text))
                        .fill(pal.accent)
                        .stroke(Stroke::NONE);
                if ui.add(save_btn).clicked() {
                    match parse_rate(&dlg.global_speed_limit) {
                        Ok(bps) => {
                            let appearance = dlg.appearance.sanitized();
                            dlg.original_appearance = appearance.clone();
                            action = Some(SettingsAction::Save(SavedSettings {
                                download_dir: PathBuf::from(dlg.download_dir.trim()),
                                default_connections: dlg.default_connections,
                                max_concurrent: dlg.max_concurrent,
                                global_speed_limit_bps: bps,
                                clipboard_watch: dlg.clipboard_watch,
                                minimize_to_tray: dlg.minimize_to_tray,
                                auto_start: dlg.auto_start,
                                confirm_remove: dlg.confirm_remove,
                                remove_delete_file: dlg.remove_delete_file,
                                prompt_on_incoming_link: dlg.prompt_on_incoming_link,
                                show_mini_progress_window: dlg.show_mini_progress_window,
                                auto_check_updates: dlg.auto_check_updates,
                                dismiss_extension_prompt: !dlg.show_extension_prompt,
                                appearance,
                            }));
                            dlg.error = None;
                            dlg.open = false;
                        }
                        Err(e) => dlg.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() {
                    dlg.appearance = dlg.original_appearance.clone();
                    dlg.open = false;
                    action = Some(SettingsAction::Cancel(dlg.original_appearance.clone()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button("Reset All Defaults")
                        .on_hover_text(
                            "Restore all General, Appearance, and confirmation settings to factory defaults",
                        )
                        .clicked()
                    {
                        action = Some(SettingsAction::ResetDefaults);
                    }
                });
            });
        });

    if !keep_open && dlg.open {
        dlg.appearance = dlg.original_appearance.clone();
        dlg.open = false;
        if action.is_none() {
            action = Some(SettingsAction::Cancel(dlg.original_appearance.clone()));
        }
    }

    if action.is_none() && dlg.appearance != prev_appearance {
        action = Some(SettingsAction::PreviewAppearance(
            dlg.appearance.sanitized(),
        ));
    }

    action
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_body_height_leaves_room_for_footer() {
        for screen_h in [420.0_f32, 600.0, 700.0] {
            for button_row_h in [32.0_f32, 56.0] {
                let body_h = settings_max_body_height(screen_h, button_row_h);
                assert!(
                    body_h + 140.0 + button_row_h * 2.0 <= screen_h,
                    "screen_h={screen_h}, button_row_h={button_row_h}, body_h={body_h} overflows footer"
                );
            }
        }
    }
}
