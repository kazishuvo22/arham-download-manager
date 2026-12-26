use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use adm_core::browser::BrowserStatus;
use adm_core::{DownloadConfig, ProbeResult};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, parse_rate};
use crate::ui::icons::{icon_button, paint_icon, primary_icon_button, IconKind};

/// State for the Add Single URL modal dialog.
pub struct AddUrlDialog {
    pub open: bool,
    pub url: String,
    pub dest_dir: String,
    pub connections: usize,
    pub speed_limit: String,
    pub sha256: String,
    pub error: Option<String>,
    pub probing: bool,
    pub probe_result: Option<ProbeResult>,
    pub probe_rx: Option<mpsc::Receiver<Result<ProbeResult, String>>>,
}

impl AddUrlDialog {
    pub fn new(default_dir: PathBuf, default_connections: usize) -> Self {
        Self {
            open: false,
            url: String::new(),
            dest_dir: default_dir.to_string_lossy().into_owned(),
            connections: default_connections,
            speed_limit: "0".into(),
            sha256: String::new(),
            error: None,
            probing: false,
            probe_result: None,
            probe_rx: None,
        }
    }

    pub fn open_with_url(&mut self, url: String, default_dir: &Path, default_conn: usize) {
        self.open = true;
        self.url = url;
        self.dest_dir = default_dir.to_string_lossy().into_owned();
        self.connections = default_conn;
        self.error = None;
        self.probe_result = None;
        self.probing = false;
        self.probe_rx = None;
    }

    pub fn poll_probe(&mut self) {
        if let Some(ref rx) = self.probe_rx {
            if let Ok(res) = rx.try_recv() {
                self.probing = false;
                self.probe_rx = None;
                match res {
                    Ok(probe) => {
                        self.probe_result = Some(probe);
                        self.error = None;
                    }
                    Err(e) => {
                        self.error = Some(e);
                    }
                }
            }
        }
    }
}

/// Action returned from the Add URL dialog.
pub enum AddUrlAction {
    Inspect(String),
    Start {
        url: String,
        output_dir: PathBuf,
        config: Box<DownloadConfig>,
    },
}

pub fn show_add_url(
    ctx: &egui::Context,
    dlg: &mut AddUrlDialog,
    pal: Palette,
) -> Option<AddUrlAction> {
    if !dlg.open {
        return None;
    }
    dlg.poll_probe();

    let mut action = None;
    let mut keep_open = dlg.open;

    egui::Window::new("Add Download URL")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.label("Download URL:");
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut dlg.url)
                        .desired_width(390.0)
                        .hint_text("https://example.com/file.zip"),
                );
                let btn = ui.add_enabled(
                    !dlg.probing && !dlg.url.trim().is_empty(),
                    egui::Button::new(if dlg.probing { "Probing..." } else { "Inspect" }),
                );
                if btn.clicked() {
                    dlg.probing = true;
                    dlg.error = None;
                    dlg.probe_result = None;
                    action = Some(AddUrlAction::Inspect(dlg.url.trim().to_string()));
                }
            });

            if let Some(ref probe) = dlg.probe_result {
                ui.add_space(4.0);
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(egui::Stroke::new(1.0_f32, pal.border))
                    .corner_radius(5)
                    .inner_margin(8.0)
                    .show(ui, |ui| {
                        ui.label(RichText::new(format!("File: {}", probe.filename)).strong());
                        let size_str = probe
                            .total_size
                            .map(format_bytes)
                            .unwrap_or_else(|| "Unknown".into());
                        let range_str = if probe.accept_ranges {
                            "Supported (multi-thread)"
                        } else {
                            "Not supported (single-stream)"
                        };
                        ui.label(
                            RichText::new(format!("Size: {size_str}  |  Ranges: {range_str}"))
                                .small()
                                .color(pal.text_muted),
                        );
                    });
            }

            ui.add_space(6.0);
            ui.label("Save to folder:");
            ui.add(egui::TextEdit::singleline(&mut dlg.dest_dir).desired_width(480.0));

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label("Connections:");
                ui.add(egui::Slider::new(&mut dlg.connections, 1..=32));
                ui.add_space(12.0);
                ui.label("Speed limit:");
                ui.add(
                    egui::TextEdit::singleline(&mut dlg.speed_limit)
                        .desired_width(80.0)
                        .hint_text("0 / 5M"),
                );
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label("Expected SHA-256 (optional):");
                ui.add(
                    egui::TextEdit::singleline(&mut dlg.sha256)
                        .desired_width(290.0)
                        .hint_text("64-char hex digest"),
                );
            });

            if let Some(ref err) = dlg.error {
                ui.add_space(4.0);
                ui.label(RichText::new(err).small().color(pal.failed_seg));
            }

            ui.add_space(10.0);
            ui.horizontal(|ui| {
                if ui
                    .button(RichText::new("Start Download").strong())
                    .clicked()
                {
                    let url = dlg.url.trim().to_string();
                    if !url.starts_with("http://") && !url.starts_with("https://") {
                        dlg.error = Some("URL must start with http:// or https://".into());
                    } else {
                        match parse_rate(&dlg.speed_limit) {
                            Ok(bps) => {
                                let sha = dlg.sha256.trim();
                                let config = DownloadConfig {
                                    max_connections: dlg.connections,
                                    speed_limit_bps: bps,
                                    expected_sha256: (!sha.is_empty()).then(|| sha.to_string()),
                                    ..Default::default()
                                };
                                action = Some(AddUrlAction::Start {
                                    url,
                                    output_dir: PathBuf::from(dlg.dest_dir.trim()),
                                    config: Box::new(config),
                                });
                            }
                            Err(e) => dlg.error = Some(e),
                        }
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

/// State for the Batch URL Import modal dialog.
pub struct BatchDialog {
    pub open: bool,
    pub text: String,
    pub dest_dir: String,
    pub connections: usize,
}

impl BatchDialog {
    pub fn new(default_dir: PathBuf, default_connections: usize) -> Self {
        Self {
            open: false,
            text: String::new(),
            dest_dir: default_dir.to_string_lossy().into_owned(),
            connections: default_connections,
        }
    }

    pub fn extracted_urls(&self) -> Vec<String> {
        self.text
            .lines()
            .map(str::trim)
            .filter(|l| l.starts_with("http://") || l.starts_with("https://"))
            .map(ToString::to_string)
            .collect()
    }
}

pub fn show_batch(
    ctx: &egui::Context,
    dlg: &mut BatchDialog,
    pal: Palette,
) -> Option<(Vec<String>, PathBuf, usize)> {
    if !dlg.open {
        return None;
    }

    let mut result = None;
    let mut keep_open = dlg.open;

    egui::Window::new("Batch URL Import")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.label("Paste one HTTP/HTTPS URL per line:");
            egui::ScrollArea::vertical()
                .max_height(180.0)
                .show(ui, |ui| {
                    ui.add(
                        egui::TextEdit::multiline(&mut dlg.text)
                            .desired_rows(8)
                            .desired_width(f32::INFINITY)
                            .hint_text(
                                "https://example.com/file1.zip\nhttps://example.com/file2.iso",
                            ),
                    );
                });

            let count = dlg.extracted_urls().len();
            ui.label(
                RichText::new(format!("{count} valid URLs detected"))
                    .small()
                    .color(pal.text_muted),
            );

            ui.add_space(6.0);
            ui.label("Save to folder:");
            ui.add(egui::TextEdit::singleline(&mut dlg.dest_dir).desired_width(480.0));
            ui.horizontal(|ui| {
                ui.label("Connections per download:");
                ui.add(egui::Slider::new(&mut dlg.connections, 1..=32));
            });

            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(count > 0, egui::Button::new("Add All to Queue"))
                    .clicked()
                {
                    let urls = dlg.extracted_urls();
                    let dir = PathBuf::from(dlg.dest_dir.trim());
                    result = Some((urls, dir, dlg.connections));
                    dlg.text.clear();
                    dlg.open = false;
                }
                if ui.button("Cancel").clicked() {
                    dlg.open = false;
                }
            });
        });

    if !keep_open {
        dlg.open = false;
    }
    result
}

/// State for the guided Browser Extension setup assistant modal.
pub struct ExtensionSetupDialog {
    pub open: bool,
    pub browsers: Vec<BrowserStatus>,
    pub extension_dir: Option<PathBuf>,
    pub status_message: Option<String>,
    pub last_scan: Instant,
}

impl ExtensionSetupDialog {
    pub fn new(browsers: Vec<BrowserStatus>, extension_dir: Option<PathBuf>) -> Self {
        Self {
            open: false,
            browsers,
            extension_dir,
            status_message: None,
            last_scan: Instant::now(),
        }
    }

    pub fn missing_count(&self) -> usize {
        self.browsers
            .iter()
            .filter(|b| b.installed && !b.extension_installed)
            .count()
    }
}

/// Action emitted by the Browser Extension setup assistant modal.
pub enum ExtensionSetupAction {
    AddToBrowser(BrowserStatus),
    OpenExtensionFolder(PathBuf),
    CopyExtensionPath(String),
    RescanAndSync,
    DismissForever,
}

pub fn show_extension_setup(
    ctx: &egui::Context,
    dlg: &mut ExtensionSetupDialog,
    pal: Palette,
) -> Option<ExtensionSetupAction> {
    if !dlg.open {
        return None;
    }

    let mut action = None;
    let mut keep_open = dlg.open;

    egui::Window::new("Add Browser Extension")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(520.0)
        .show(ctx, |ui| {
            ui.label(
                RichText::new(
                    "Install the Arham Download Manager extension in your browsers for automatic download interception and media/HLS capture.",
                )
                .color(pal.text_muted),
            );
            ui.add_space(10.0);

            let detected: Vec<BrowserStatus> = dlg
                .browsers
                .iter()
                .filter(|b| b.installed)
                .cloned()
                .collect();

            if detected.is_empty() {
                ui.label(
                    RichText::new("No supported browsers (Chrome, Edge, Brave, Firefox) were detected.")
                        .color(pal.text_muted),
                );
            } else {
                for st in &detected {
                    egui::Frame::NONE
                        .fill(pal.surface_alt)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::symmetric(12, 8))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(st.browser.label())
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    if st.extension_installed {
                                        let id_hint = st
                                            .detected_extension_id
                                            .as_deref()
                                            .map(|id| {
                                                if id.len() > 16 {
                                                    format!("Installed ({}...)", &id[..12])
                                                } else {
                                                    format!("Installed ({id})")
                                                }
                                            })
                                            .unwrap_or_else(|| "Installed".into());
                                        ui.label(
                                            RichText::new(id_hint)
                                                .small()
                                                .color(pal.completed_seg),
                                        );
                                    } else {
                                        ui.label(
                                            RichText::new("Not Installed")
                                                .small()
                                                .color(pal.retrying_seg),
                                        );
                                    }
                                });

                                ui.with_layout(
                                    egui::Layout::right_to_left(egui::Align::Center),
                                    |ui| {
                                        if st.extension_installed {
                                            let pill = egui::Frame::NONE
                                                .fill(Color32::from_rgba_unmultiplied(
                                                    pal.completed_seg.r(),
                                                    pal.completed_seg.g(),
                                                    pal.completed_seg.b(),
                                                    36,
                                                ))
                                                .corner_radius(CornerRadius::same(12))
                                                .inner_margin(egui::Margin::symmetric(10, 4));
                                            pill.show(ui, |ui| {
                                                ui.label(
                                                    RichText::new("Ready")
                                                        .small()
                                                        .strong()
                                                        .color(pal.completed_seg),
                                                );
                                            });
                                        } else {
                                            let label =
                                                format!("Add to {}", st.browser.short_name());
                                            if primary_icon_button(
                                                ui,
                                                IconKind::Plus,
                                                &label,
                                                true,
                                                pal,
                                            )
                                            .clicked()
                                            {
                                                action = Some(ExtensionSetupAction::AddToBrowser(
                                                    st.clone(),
                                                ));
                                            }
                                        }
                                    },
                                );
                            });
                        });
                    ui.add_space(6.0);
                }

                if dlg.missing_count() == 0 {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new("All detected browsers have the extension installed!")
                            .strong()
                            .color(pal.completed_seg),
                    );
                }
            }

            if let Some(ref ext_dir) = dlg.extension_dir {
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(6.0);
                ui.label(
                    RichText::new("EXTENSION FOLDER")
                        .small()
                        .strong()
                        .color(pal.text_muted),
                );
                let path_str = ext_dir.to_string_lossy().into_owned();
                ui.horizontal(|ui| {
                    ui.label(RichText::new(&path_str).small().color(pal.text_primary));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if icon_button(ui, IconKind::Folder, "Open Folder", true, pal).clicked() {
                        action = Some(ExtensionSetupAction::OpenExtensionFolder(ext_dir.clone()));
                    }
                    if icon_button(ui, IconKind::Copy, "Copy Path", true, pal).clicked() {
                        action = Some(ExtensionSetupAction::CopyExtensionPath(path_str));
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new(
                        "Chrome/Edge/Brave: enable Developer mode -> click 'Load unpacked' -> select the opened folder. Arham auto-detects and connects immediately.",
                    )
                    .small()
                    .color(pal.text_muted),
                );
            }

            if let Some(ref msg) = dlg.status_message {
                ui.add_space(6.0);
                ui.label(RichText::new(msg).small().color(pal.accent));
            }

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button("Re-scan").clicked() {
                    action = Some(ExtensionSetupAction::RescanAndSync);
                }
                if ui.button("Remind Me Later").clicked() {
                    dlg.open = false;
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Don't Ask Again").clicked() {
                        dlg.open = false;
                        action = Some(ExtensionSetupAction::DismissForever);
                    }
                });
            });
        });

    if !keep_open {
        dlg.open = false;
    }
    action
}

/// State for the Remove Download confirmation modal dialog.
#[derive(Debug, Default)]
pub struct RemoveConfirmDialog {
    pub open: bool,
    pub download_id: String,
    pub filename: String,
    pub file_path: PathBuf,
    pub delete_from_disk: bool,
    pub dont_ask_again: bool,
}

impl RemoveConfirmDialog {
    pub fn open_for(
        &mut self,
        id: String,
        filename: String,
        file_path: PathBuf,
        default_delete_from_disk: bool,
    ) {
        self.open = true;
        self.download_id = id;
        self.filename = filename;
        self.file_path = file_path;
        self.delete_from_disk = default_delete_from_disk;
        self.dont_ask_again = false;
    }
}

/// Action emitted by the Remove Download confirmation dialog.
pub enum RemoveConfirmAction {
    Confirm {
        id: String,
        delete_from_disk: bool,
        dont_ask_again: bool,
    },
    Cancel,
}

pub fn show_remove_confirm(
    ctx: &egui::Context,
    dlg: &mut RemoveConfirmDialog,
    pal: Palette,
) -> Option<RemoveConfirmAction> {
    if !dlg.open {
        return None;
    }

    let mut action = None;
    let mut keep_open = dlg.open;

    egui::Window::new("Remove Download")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(440.0)
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                let (icon_rect, _) =
                    ui.allocate_exact_size(egui::Vec2::splat(26.0), egui::Sense::hover());
                let icon_color = if dlg.delete_from_disk {
                    pal.failed_seg
                } else {
                    pal.retrying_seg
                };
                paint_icon(ui.painter(), icon_rect, IconKind::Alert, icon_color);
                ui.add_space(6.0);
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new(format!(
                            "Remove \"{}\" from the download list?",
                            dlg.filename
                        ))
                        .strong()
                        .color(pal.text_primary),
                    );
                    if !dlg.file_path.as_os_str().is_empty() {
                        ui.label(
                            RichText::new(dlg.file_path.display().to_string())
                                .small()
                                .color(pal.text_muted),
                        );
                    }
                });
            });

            ui.add_space(12.0);
            ui.checkbox(
                &mut dlg.delete_from_disk,
                "Also delete downloaded file from disk",
            );
            if dlg.delete_from_disk {
                ui.label(
                    RichText::new(
                        "The local file and any partial .admpart file will be permanently deleted.",
                    )
                    .small()
                    .color(pal.failed_seg),
                );
            }
            ui.add_space(4.0);
            ui.checkbox(&mut dlg.dont_ask_again, "Don't ask me again");

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let confirm_label = if dlg.delete_from_disk {
                    "Remove & Delete File"
                } else {
                    "Remove"
                };
                let confirm_btn =
                    egui::Button::new(RichText::new(confirm_label).strong().color(Color32::WHITE))
                        .fill(pal.failed_seg)
                        .stroke(Stroke::NONE);
                if ui.add(confirm_btn).clicked() {
                    action = Some(RemoveConfirmAction::Confirm {
                        id: dlg.download_id.clone(),
                        delete_from_disk: dlg.delete_from_disk,
                        dont_ask_again: dlg.dont_ask_again,
                    });
                    dlg.open = false;
                }
                if ui.button("Cancel").clicked() {
                    action = Some(RemoveConfirmAction::Cancel);
                    dlg.open = false;
                }
            });
        });

    if !keep_open && dlg.open {
        dlg.open = false;
        if action.is_none() {
            action = Some(RemoveConfirmAction::Cancel);
        }
    }

    action
}
