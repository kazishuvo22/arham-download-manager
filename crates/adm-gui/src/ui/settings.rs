use std::path::PathBuf;

use eframe::egui::{self, RichText};

use crate::theme::{Palette, ThemeMode};
use crate::ui::format::parse_rate;

/// State for the Settings modal dialog.
pub struct SettingsDialog {
    pub open: bool,
    pub download_dir: String,
    pub default_connections: usize,
    pub max_concurrent: usize,
    pub global_speed_limit: String,
    pub clipboard_watch: bool,
    pub minimize_to_tray: bool,
    pub theme_mode: ThemeMode,
    pub chrome_ext_id: String,
    pub native_host_status: Option<String>,
    pub error: Option<String>,
}

impl SettingsDialog {
    pub fn new(
        download_dir: PathBuf,
        default_connections: usize,
        max_concurrent: usize,
        global_speed_limit_bps: u64,
        clipboard_watch: bool,
        minimize_to_tray: bool,
        theme_mode: ThemeMode,
    ) -> Self {
        Self {
            open: false,
            download_dir: download_dir.to_string_lossy().into_owned(),
            default_connections,
            max_concurrent,
            global_speed_limit: if global_speed_limit_bps == 0 {
                "0".into()
            } else {
                format!("{global_speed_limit_bps}")
            },
            clipboard_watch,
            minimize_to_tray,
            theme_mode,
            chrome_ext_id: String::new(),
            native_host_status: None,
            error: None,
        }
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
    pub theme_mode: ThemeMode,
}

/// Action returned from the Settings modal dialog.
pub enum SettingsAction {
    Save(SavedSettings),
    InstallNativeHost(Option<String>),
}

pub fn show_settings(
    ctx: &egui::Context,
    dlg: &mut SettingsDialog,
    ipc_port: Option<u16>,
    pal: Palette,
) -> Option<SettingsAction> {
    if !dlg.open {
        return None;
    }

    let mut action = None;
    let mut keep_open = dlg.open;

    egui::Window::new("Settings")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(460.0)
        .show(ctx, |ui| {
            ui.label("Default download folder:");
            ui.add(egui::TextEdit::singleline(&mut dlg.download_dir).desired_width(420.0));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Default connections:");
                ui.add(egui::Slider::new(&mut dlg.default_connections, 1..=32));
            });

            ui.horizontal(|ui| {
                ui.label("Max concurrent downloads:");
                ui.add(egui::Slider::new(&mut dlg.max_concurrent, 1..=8));
            });

            ui.horizontal(|ui| {
                ui.label("Global speed limit (0 / 5M / 10M):");
                ui.add(egui::TextEdit::singleline(&mut dlg.global_speed_limit).desired_width(90.0));
            });

            ui.add_space(6.0);
            ui.checkbox(
                &mut dlg.clipboard_watch,
                "Watch clipboard for downloadable URLs (opt-in)",
            );
            ui.checkbox(
                &mut dlg.minimize_to_tray,
                "Minimize to system tray when closing window",
            );

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Theme:");
                ui.radio_value(&mut dlg.theme_mode, ThemeMode::Dark, "Dark");
                ui.radio_value(&mut dlg.theme_mode, ThemeMode::Light, "Light");
            });

            ui.add_space(8.0);
            ui.separator();
            ui.add_space(4.0);
            ui.label(
                RichText::new("BROWSER INTEGRATION")
                    .small()
                    .strong()
                    .color(pal.text_muted),
            );
            let ipc_label = match ipc_port {
                Some(port) => format!("IPC Bridge: Listening on 127.0.0.1:{port}"),
                None => "IPC Bridge: Unavailable".into(),
            };
            ui.label(
                RichText::new(ipc_label)
                    .small()
                    .color(if ipc_port.is_some() {
                        pal.completed_seg
                    } else {
                        pal.failed_seg
                    }),
            );
            ui.label(
                RichText::new("Native Host ID: com.arham.download_manager")
                    .small()
                    .color(pal.text_muted),
            );
            ui.horizontal(|ui| {
                ui.label("Extension ID:");
                ui.add(
                    egui::TextEdit::singleline(&mut dlg.chrome_ext_id)
                        .desired_width(220.0)
                        .hint_text("Chrome/Edge ID (optional)"),
                );
                if ui.button("Install Native Host").clicked() {
                    let ext = dlg.chrome_ext_id.trim();
                    action = Some(SettingsAction::InstallNativeHost(
                        (!ext.is_empty()).then(|| ext.to_string()),
                    ));
                }
            });
            if let Some(ref status) = dlg.native_host_status {
                ui.label(RichText::new(status).small().color(pal.accent));
            }

            if let Some(ref err) = dlg.error {
                ui.add_space(4.0);
                ui.label(RichText::new(err).small().color(pal.failed_seg));
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui.button(RichText::new("Save").strong()).clicked() {
                    match parse_rate(&dlg.global_speed_limit) {
                        Ok(bps) => {
                            action = Some(SettingsAction::Save(SavedSettings {
                                download_dir: PathBuf::from(dlg.download_dir.trim()),
                                default_connections: dlg.default_connections,
                                max_concurrent: dlg.max_concurrent,
                                global_speed_limit_bps: bps,
                                clipboard_watch: dlg.clipboard_watch,
                                minimize_to_tray: dlg.minimize_to_tray,
                                theme_mode: dlg.theme_mode,
                            }));
                            dlg.error = None;
                            dlg.open = false;
                        }
                        Err(e) => dlg.error = Some(e),
                    }
                }
                if ui.button("Cancel").clicked() {
                    dlg.open = false;
                }
            });
        });

    if !keep_open {
        dlg.open = false;
    }
    action
}
