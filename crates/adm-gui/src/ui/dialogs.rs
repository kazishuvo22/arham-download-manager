use std::collections::VecDeque;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::Instant;

use adm_core::browser::BrowserStatus;
use adm_core::{DownloadConfig, ProbeResult, ReleaseUpdate};
use eframe::egui::{self, Color32, CornerRadius, RichText, Stroke};

use crate::theme::{input_margin, Palette};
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
    DownloadLater {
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

    let screen = ctx.screen_rect().size();
    let max_body_h = (screen.y - 160.0).max(140.0);

    egui::Window::new("Add Download URL")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(520.0)
        .max_size(screen - egui::Vec2::splat(24.0))
        .show(ctx, |ui| {
            egui::ScrollArea::both()
                .id_salt("add_url_body_scroll")
                .max_height(max_body_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.label("Download URL:");
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::TextEdit::singleline(&mut dlg.url)
                                .desired_width(390.0)
                                .margin(input_margin())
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
                        ui.add_space(6.0);
                        egui::Frame::NONE
                            .fill(pal.surface_alt)
                            .stroke(egui::Stroke::new(1.0_f32, pal.border))
                            .corner_radius(8)
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.label(
                                    RichText::new(format!("File: {}", probe.filename)).strong(),
                                );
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
                                    RichText::new(format!(
                                        "Size: {size_str}  |  Ranges: {range_str}"
                                    ))
                                    .small()
                                    .color(pal.text_muted),
                                );
                            });
                    }

                    ui.add_space(6.0);
                    ui.label("Save to folder:");
                    ui.add(
                        egui::TextEdit::singleline(&mut dlg.dest_dir)
                            .desired_width(480.0)
                            .margin(input_margin()),
                    );

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Connections:");
                        ui.add(egui::Slider::new(&mut dlg.connections, 1..=32));
                        ui.add_space(12.0);
                        ui.label("Speed limit:");
                        ui.add(
                            egui::TextEdit::singleline(&mut dlg.speed_limit)
                                .desired_width(80.0)
                                .margin(input_margin())
                                .hint_text("0 / 5M"),
                        );
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Expected SHA-256 (optional):");
                        ui.add(
                            egui::TextEdit::singleline(&mut dlg.sha256)
                                .desired_width(290.0)
                                .margin(input_margin())
                                .hint_text("64-char hex digest"),
                        );
                    });

                    if let Some(ref err) = dlg.error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(err).small().color(pal.failed_seg));
                    }
                });

            ui.add_space(10.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let start_clicked =
                    primary_icon_button(ui, IconKind::Play, "Start Download", true, pal).clicked();
                let later_clicked =
                    icon_button(ui, IconKind::Clock, "Download Later", true, pal).clicked();
                if start_clicked || later_clicked {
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
                                action = Some(if start_clicked {
                                    AddUrlAction::Start {
                                        url,
                                        output_dir: PathBuf::from(dlg.dest_dir.trim()),
                                        config: Box::new(config),
                                    }
                                } else {
                                    AddUrlAction::DownloadLater {
                                        url,
                                        output_dir: PathBuf::from(dlg.dest_dir.trim()),
                                        config: Box::new(config),
                                    }
                                });
                            }
                            Err(e) => dlg.error = Some(e),
                        }
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        dlg.open = false;
                    }
                });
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

    let screen = ctx.screen_rect().size();
    let max_body_h = (screen.y - 160.0).max(140.0);

    egui::Window::new("Batch URL Import")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(true)
        .default_width(520.0)
        .max_size(screen - egui::Vec2::splat(24.0))
        .show(ctx, |ui| {
            let mut count = 0usize;
            egui::ScrollArea::both()
                .id_salt("batch_body_scroll")
                .max_height(max_body_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.label("Paste one HTTP/HTTPS URL per line:");
                    egui::ScrollArea::vertical()
                        .id_salt("batch_urls_text_scroll")
                        .max_height(180.0)
                        .show(ui, |ui| {
                            ui.add(
                                egui::TextEdit::multiline(&mut dlg.text)
                                    .desired_rows(8)
                                    .desired_width(f32::INFINITY)
                                    .margin(input_margin())
                                    .hint_text(
                                        "https://example.com/file1.zip\nhttps://example.com/file2.iso",
                                    ),
                            );
                        });

                    count = dlg.extracted_urls().len();
                    ui.label(
                        RichText::new(format!("{count} valid URLs detected"))
                            .small()
                            .color(pal.text_muted),
                    );

                    ui.add_space(6.0);
                    ui.label("Save to folder:");
                    ui.add(
                        egui::TextEdit::singleline(&mut dlg.dest_dir)
                            .desired_width(480.0)
                            .margin(input_margin()),
                    );
                    ui.horizontal(|ui| {
                        ui.label("Connections per download:");
                        ui.add(egui::Slider::new(&mut dlg.connections, 1..=32));
                    });
                });

            ui.add_space(10.0);
            ui.separator();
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

    let screen = ctx.screen_rect().size();
    let max_body_h = (screen.y - 160.0).max(140.0);

    egui::Window::new("Add Browser Extension")
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(520.0)
        .max_size(screen - egui::Vec2::splat(24.0))
        .show(ctx, |ui| {
            egui::ScrollArea::both()
                .id_salt("ext_setup_body_scroll")
                .max_height(max_body_h)
                .auto_shrink([false, true])
                .show(ui, |ui| {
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
                        .inner_margin(egui::Margin::symmetric(14, 10))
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
                });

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

/// State for the Remove Download confirmation modal dialog (single or batch).
#[derive(Debug, Default)]
pub struct RemoveConfirmDialog {
    pub open: bool,
    pub download_ids: Vec<String>,
    pub filenames: Vec<String>,
    pub file_paths: Vec<PathBuf>,
    pub delete_from_disk: bool,
    pub dont_ask_again: bool,
}

impl RemoveConfirmDialog {
    pub fn open_for_many(
        &mut self,
        ids: Vec<String>,
        filenames: Vec<String>,
        file_paths: Vec<PathBuf>,
        default_delete_from_disk: bool,
    ) {
        self.open = true;
        self.download_ids = ids;
        self.filenames = filenames;
        self.file_paths = file_paths;
        self.delete_from_disk = default_delete_from_disk;
        self.dont_ask_again = false;
    }
}

/// Action emitted by the Remove Download confirmation dialog.
pub enum RemoveConfirmAction {
    Confirm {
        ids: Vec<String>,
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
    if !dlg.open || dlg.download_ids.is_empty() {
        return None;
    }

    let mut action = None;
    let mut keep_open = dlg.open;
    let count = dlg.download_ids.len();

    let title = if count == 1 {
        "Remove Download"
    } else {
        "Remove Downloads"
    };

    let screen = ctx.screen_rect().size();

    egui::Window::new(title)
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(450.0)
        .max_size(screen - egui::Vec2::splat(24.0))
        .show(ctx, |ui| {
            egui::ScrollArea::both()
                .id_salt("remove_confirm_body_scroll")
                .max_height((screen.y - 160.0).max(120.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
            egui::Frame::NONE
                .fill(pal.surface_alt)
                .stroke(Stroke::new(1.0_f32, pal.border))
                .corner_radius(8)
                .inner_margin(egui::Margin::same(12))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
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
                            if count == 1 {
                                let name = dlg.filenames.first().map(|s| s.as_str()).unwrap_or("");
                                ui.label(
                                    RichText::new(format!(
                                        "Remove \"{name}\" from the download list?"
                                    ))
                                    .strong()
                                    .color(pal.text_primary),
                                );
                                if let Some(p) =
                                    dlg.file_paths.first().filter(|p| !p.as_os_str().is_empty())
                                {
                                    ui.label(
                                        RichText::new(p.display().to_string())
                                            .small()
                                            .color(pal.text_muted),
                                    );
                                }
                            } else {
                                ui.label(
                                    RichText::new(format!(
                                        "Remove {count} selected downloads from the list?"
                                    ))
                                    .strong()
                                    .color(pal.text_primary),
                                );
                                let preview: Vec<&str> =
                                    dlg.filenames.iter().take(3).map(|s| s.as_str()).collect();
                                let extra = count.saturating_sub(preview.len());
                                let summary = if extra > 0 {
                                    format!("{}, and {extra} more", preview.join(", "))
                                } else {
                                    preview.join(", ")
                                };
                                ui.label(RichText::new(summary).small().color(pal.text_muted));
                            }
                        });
                    });
                });

            ui.add_space(12.0);
            let disk_label = if count == 1 {
                "Also delete downloaded file from disk"
            } else {
                "Also delete downloaded files from disk"
            };
            ui.checkbox(&mut dlg.delete_from_disk, disk_label);
            if dlg.delete_from_disk {
                ui.label(
                    RichText::new(
                        "The local file(s) and any partial .admpart file(s) will be permanently deleted.",
                    )
                    .small()
                    .color(pal.failed_seg),
                );
            }
            ui.add_space(4.0);
            ui.checkbox(&mut dlg.dont_ask_again, "Don't ask me again");
                });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let confirm_label = match (dlg.delete_from_disk, count == 1) {
                    (true, true) => "Remove & Delete File",
                    (true, false) => "Remove & Delete Files",
                    (false, _) => "Remove",
                };
                let confirm_btn =
                    egui::Button::new(RichText::new(confirm_label).strong().color(Color32::WHITE))
                        .fill(pal.failed_seg)
                        .stroke(Stroke::NONE);
                if ui.add(confirm_btn).clicked() {
                    action = Some(RemoveConfirmAction::Confirm {
                        ids: dlg.download_ids.clone(),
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

/// Completed download entry queued for the completion popup.
#[derive(Debug, Clone)]
pub struct CompletedNotification {
    pub id: String,
    pub filename: String,
    pub file_path: PathBuf,
    pub total_bytes: u64,
}

/// Action emitted by the Download Complete popup dialog.
pub enum CompletePopupAction {
    OpenFile(PathBuf),
    OpenInExplorer(PathBuf),
    Dismiss,
    DismissAll,
}

pub fn show_download_complete(
    ctx: &egui::Context,
    queue: &VecDeque<CompletedNotification>,
    pal: Palette,
) -> Option<CompletePopupAction> {
    let item = queue.front()?;
    let mut action = None;
    let mut keep_open = true;

    let title = if queue.len() > 1 {
        format!("Download Complete (1 of {})", queue.len())
    } else {
        "Download Complete".into()
    };

    let screen = ctx.screen_rect().size();

    egui::Window::new(title)
        .id(egui::Id::new("adm_download_complete_popup"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .default_width(450.0)
        .max_size(screen - egui::Vec2::splat(24.0))
        .show(ctx, |ui| {
            egui::ScrollArea::both()
                .id_salt("complete_popup_body_scroll")
                .max_height((screen.y - 160.0).max(120.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .fill(pal.surface_alt)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (badge, _) = ui.allocate_exact_size(
                                    egui::Vec2::splat(36.0),
                                    egui::Sense::hover(),
                                );
                                let tint = Color32::from_rgba_unmultiplied(
                                    pal.completed_seg.r(),
                                    pal.completed_seg.g(),
                                    pal.completed_seg.b(),
                                    42,
                                );
                                ui.painter()
                                    .rect_filled(badge, CornerRadius::same(10), tint);
                                paint_icon(
                                    ui.painter(),
                                    badge.shrink(8.0),
                                    IconKind::Check,
                                    pal.completed_seg,
                                );
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&item.filename)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "Size: {}",
                                            format_bytes(item.total_bytes)
                                        ))
                                        .small()
                                        .color(pal.completed_seg),
                                    );
                                });
                            });
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(item.file_path.display().to_string())
                                    .small()
                                    .color(pal.text_muted),
                            );
                        });
                });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if primary_icon_button(ui, IconKind::External, "Open File", true, pal).clicked() {
                    action = Some(CompletePopupAction::OpenFile(item.file_path.clone()));
                }
                let explorer_label = if cfg!(windows) {
                    "Open in Explorer"
                } else if cfg!(target_os = "macos") {
                    "Reveal in Finder"
                } else {
                    "Open Folder"
                };
                if icon_button(ui, IconKind::Folder, explorer_label, true, pal).clicked() {
                    action = Some(CompletePopupAction::OpenInExplorer(item.file_path.clone()));
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Close").clicked() {
                        action = Some(CompletePopupAction::Dismiss);
                    }
                    if queue.len() > 1 && ui.button("Close All").clicked() {
                        action = Some(CompletePopupAction::DismissAll);
                    }
                });
            });
        });

    if !keep_open && action.is_none() {
        action = Some(CompletePopupAction::Dismiss);
    }

    action
}

/// Incoming download link awaiting user choice: Start, Download Later, or Cancel.
pub struct IncomingDownloadPrompt {
    pub url: String,
    pub filename: String,
    pub dest_dir: String,
    pub connections: usize,
    pub speed_limit: String,
    pub sha256: String,
    pub source_label: String,
    pub base_config: DownloadConfig,
    pub error: Option<String>,
    pub probing: bool,
    pub probe_result: Option<ProbeResult>,
    pub probe_rx: Option<mpsc::Receiver<Result<ProbeResult, String>>>,
}

impl IncomingDownloadPrompt {
    pub fn poll_probe(&mut self) {
        if let Some(ref rx) = self.probe_rx {
            if let Ok(res) = rx.try_recv() {
                self.probing = false;
                self.probe_rx = None;
                match res {
                    Ok(probe) => {
                        if !probe.filename.trim().is_empty() {
                            self.filename = probe.filename.clone();
                        }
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

/// Action emitted by the Start Download popup for an attached link.
pub enum IncomingDownloadAction {
    StartNow {
        url: String,
        output_dir: PathBuf,
        config: Box<DownloadConfig>,
    },
    DownloadLater {
        url: String,
        output_dir: PathBuf,
        config: Box<DownloadConfig>,
    },
    Cancel,
    CancelAll,
}

pub fn show_incoming_download(
    ctx: &egui::Context,
    queue: &mut VecDeque<IncomingDownloadPrompt>,
    pal: Palette,
) -> Option<IncomingDownloadAction> {
    let total = queue.len();
    let item = queue.front_mut()?;
    item.poll_probe();

    let mut action = None;
    let mut keep_open = true;
    let title = if total > 1 {
        format!("Start Download (1 of {total})")
    } else {
        "Start Download".into()
    };
    let screen = ctx.screen_rect().size();

    egui::Window::new(title)
        .id(egui::Id::new("adm_incoming_download_popup"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .default_width(520.0)
        .max_size(screen - egui::Vec2::splat(24.0))
        .show(ctx, |ui| {
            egui::ScrollArea::both()
                .id_salt("incoming_download_body_scroll")
                .max_height((screen.y - 170.0).max(140.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .fill(pal.surface_alt)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(8)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (badge, _) = ui.allocate_exact_size(
                                    egui::Vec2::splat(34.0),
                                    egui::Sense::hover(),
                                );
                                let tint = Color32::from_rgba_unmultiplied(
                                    pal.accent.r(),
                                    pal.accent.g(),
                                    pal.accent.b(),
                                    38,
                                );
                                ui.painter().rect_filled(badge, CornerRadius::same(9), tint);
                                paint_icon(
                                    ui.painter(),
                                    badge.shrink(7.0),
                                    IconKind::Download,
                                    pal.accent,
                                );
                                ui.add_space(8.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&item.filename)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    let status_line = if item.probing {
                                        format!("From {}  |  Inspecting file...", item.source_label)
                                    } else if let Some(ref probe) = item.probe_result {
                                        let size_str = probe
                                            .total_size
                                            .map(format_bytes)
                                            .unwrap_or_else(|| "Unknown size".into());
                                        let range_str = if probe.accept_ranges {
                                            "Multi-thread supported"
                                        } else {
                                            "Single-stream"
                                        };
                                        format!(
                                            "From {}  |  {size_str}  |  {range_str}",
                                            item.source_label
                                        )
                                    } else {
                                        format!("From {}", item.source_label)
                                    };
                                    ui.label(
                                        RichText::new(status_line).small().color(pal.text_muted),
                                    );
                                });
                            });
                            if !item.base_config.headers.is_empty() {
                                ui.add_space(4.0);
                                ui.label(
                                    RichText::new(
                                        "Browser session headers (Referer / Cookies) attached",
                                    )
                                    .small()
                                    .color(pal.completed_seg),
                                );
                            }
                        });

                    ui.add_space(8.0);
                    ui.label("Download URL:");
                    ui.add(
                        egui::TextEdit::singleline(&mut item.url)
                            .desired_width(ui.available_width())
                            .margin(input_margin()),
                    );

                    ui.add_space(6.0);
                    ui.label("Save to folder:");
                    ui.add(
                        egui::TextEdit::singleline(&mut item.dest_dir)
                            .desired_width(ui.available_width())
                            .margin(input_margin()),
                    );

                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label("Connections:");
                        ui.add(egui::Slider::new(&mut item.connections, 1..=32));
                        ui.add_space(12.0);
                        ui.label("Speed limit:");
                        ui.add(
                            egui::TextEdit::singleline(&mut item.speed_limit)
                                .desired_width(80.0)
                                .margin(input_margin())
                                .hint_text("0 / 5M"),
                        );
                    });

                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        ui.label("Expected SHA-256 (optional):");
                        ui.add(
                            egui::TextEdit::singleline(&mut item.sha256)
                                .desired_width(260.0)
                                .margin(input_margin())
                                .hint_text("64-char hex digest"),
                        );
                    });

                    if let Some(ref err) = item.error {
                        ui.add_space(4.0);
                        ui.label(RichText::new(err).small().color(pal.failed_seg));
                    }
                });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let start_clicked =
                    primary_icon_button(ui, IconKind::Play, "Start Download", true, pal).clicked();
                let later_clicked =
                    icon_button(ui, IconKind::Clock, "Download Later", true, pal).clicked();

                if start_clicked || later_clicked {
                    let url = item.url.trim().to_string();
                    if !url.starts_with("http://") && !url.starts_with("https://") {
                        item.error = Some("URL must start with http:// or https://".into());
                    } else {
                        match parse_rate(&item.speed_limit) {
                            Ok(bps) => {
                                let sha = item.sha256.trim();
                                let mut cfg = item.base_config.clone();
                                cfg.max_connections = item.connections;
                                cfg.speed_limit_bps = bps;
                                cfg.expected_sha256 = (!sha.is_empty()).then(|| sha.to_string());
                                let output_dir = PathBuf::from(item.dest_dir.trim());
                                action = Some(if start_clicked {
                                    IncomingDownloadAction::StartNow {
                                        url,
                                        output_dir,
                                        config: Box::new(cfg),
                                    }
                                } else {
                                    IncomingDownloadAction::DownloadLater {
                                        url,
                                        output_dir,
                                        config: Box::new(cfg),
                                    }
                                });
                            }
                            Err(e) => item.error = Some(e),
                        }
                    }
                }

                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Cancel").clicked() {
                        action = Some(IncomingDownloadAction::Cancel);
                    }
                    if total > 1 && ui.button("Cancel All").clicked() {
                        action = Some(IncomingDownloadAction::CancelAll);
                    }
                });
            });
        });

    if !keep_open && action.is_none() {
        action = Some(IncomingDownloadAction::Cancel);
    }

    action
}

/// Live state for the automatic updater modal dialog.
#[derive(Debug, Clone)]
pub enum UpdateDialogState {
    Idle,
    Downloading {
        downloaded: u64,
        total: u64,
        status: String,
    },
    Error(String),
    InstalledNotice(String),
}

/// State for the New Version Available update popup.
pub struct UpdateDialog {
    pub open: bool,
    pub update: Option<ReleaseUpdate>,
    pub state: UpdateDialogState,
}

impl Default for UpdateDialog {
    fn default() -> Self {
        Self {
            open: false,
            update: None,
            state: UpdateDialogState::Idle,
        }
    }
}

impl UpdateDialog {
    pub fn show_release(&mut self, update: ReleaseUpdate) {
        self.update = Some(update);
        self.state = UpdateDialogState::Idle;
        self.open = true;
    }
}

/// Action emitted by the Update Available modal dialog.
pub enum UpdateDialogAction {
    StartUpdate,
    RemindLater,
    SkipVersion(String),
    OpenReleasePage(String),
}

pub fn show_update_dialog(
    ctx: &egui::Context,
    dlg: &mut UpdateDialog,
    pal: Palette,
) -> Option<UpdateDialogAction> {
    if !dlg.open {
        return None;
    }
    let Some(update) = dlg.update.clone() else {
        dlg.open = false;
        return None;
    };

    let mut action = None;
    let mut keep_open = dlg.open;
    let is_downloading = matches!(dlg.state, UpdateDialogState::Downloading { .. });
    let screen = ctx.screen_rect().size();

    egui::Window::new("New Version Available")
        .id(egui::Id::new("adm_update_available_popup"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::Vec2::ZERO)
        .default_width(500.0)
        .max_size(screen - egui::Vec2::splat(24.0))
        .show(ctx, |ui| {
            egui::ScrollArea::both()
                .id_salt("update_dialog_body_scroll")
                .max_height((screen.y - 170.0).max(150.0))
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .fill(pal.surface_alt)
                        .stroke(Stroke::new(1.0_f32, pal.border))
                        .corner_radius(10)
                        .inner_margin(egui::Margin::same(12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.horizontal(|ui| {
                                let (badge, _) = ui.allocate_exact_size(
                                    egui::Vec2::splat(40.0),
                                    egui::Sense::hover(),
                                );
                                paint_icon(ui.painter(), badge, IconKind::Logo, pal.accent);
                                ui.add_space(10.0);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&update.release_name)
                                            .strong()
                                            .color(pal.text_primary),
                                    );
                                    let size_txt = if update.asset_size > 0 {
                                        format!("  |  {}", format_bytes(update.asset_size))
                                    } else {
                                        String::new()
                                    };
                                    ui.label(
                                        RichText::new(format!(
                                            "v{}  →  v{}{size_txt}",
                                            update.current_version, update.latest_version
                                        ))
                                        .small()
                                        .strong()
                                        .color(pal.accent),
                                    );
                                });
                            });
                        });

                    if !update.release_notes.trim().is_empty() {
                        ui.add_space(10.0);
                        ui.label(
                            RichText::new("WHAT'S NEW")
                                .small()
                                .strong()
                                .color(pal.text_muted),
                        );
                        ui.add_space(4.0);
                        egui::Frame::NONE
                            .fill(pal.surface_alt)
                            .stroke(Stroke::new(1.0_f32, pal.border))
                            .corner_radius(8)
                            .inner_margin(egui::Margin::same(12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::ScrollArea::vertical()
                                    .id_salt("update_notes_scroll")
                                    .max_height(170.0)
                                    .show(ui, |ui| {
                                        ui.label(
                                            RichText::new(update.release_notes.trim())
                                                .small()
                                                .color(pal.text_primary),
                                        );
                                    });
                            });
                    }

                    match &dlg.state {
                        UpdateDialogState::Idle => {}
                        UpdateDialogState::Downloading {
                            downloaded,
                            total,
                            status,
                        } => {
                            ui.add_space(12.0);
                            let pct = if *total > 0 {
                                (*downloaded as f32 / *total as f32).clamp(0.0, 1.0)
                            } else {
                                0.0
                            };
                            let text_color = if pct >= 0.45 {
                                Color32::WHITE
                            } else {
                                pal.text_primary
                            };
                            let bar_label = if *total > 0 {
                                format!(
                                    "{:.0}%  ({} / {})",
                                    pct * 100.0,
                                    format_bytes(*downloaded),
                                    format_bytes(*total)
                                )
                            } else {
                                format_bytes(*downloaded)
                            };
                            ui.add(
                                egui::ProgressBar::new(pct)
                                    .desired_width(ui.available_width())
                                    .corner_radius(CornerRadius::same(6))
                                    .fill(pal.accent)
                                    .text(RichText::new(bar_label).color(text_color)),
                            );
                            ui.add_space(4.0);
                            ui.label(RichText::new(status).small().color(pal.text_muted));
                        }
                        UpdateDialogState::Error(err) => {
                            ui.add_space(10.0);
                            ui.label(RichText::new(err).small().color(pal.failed_seg));
                        }
                        UpdateDialogState::InstalledNotice(msg) => {
                            ui.add_space(10.0);
                            ui.label(RichText::new(msg).small().color(pal.completed_seg));
                        }
                    }
                });

            ui.add_space(12.0);
            ui.separator();
            ui.add_space(8.0);
            ui.horizontal(|ui| match &dlg.state {
                UpdateDialogState::Downloading { .. } => {
                    ui.label(
                        RichText::new("Please wait while the update installs...")
                            .small()
                            .color(pal.text_muted),
                    );
                }
                UpdateDialogState::InstalledNotice(_) => {
                    if primary_icon_button(ui, IconKind::Check, "Close", true, pal).clicked() {
                        dlg.open = false;
                        action = Some(UpdateDialogAction::RemindLater);
                    }
                }
                UpdateDialogState::Error(_) => {
                    if primary_icon_button(ui, IconKind::Download, "Retry", true, pal).clicked() {
                        action = Some(UpdateDialogAction::StartUpdate);
                    }
                    if ui.button("Open Release Page").clicked() {
                        action = Some(UpdateDialogAction::OpenReleasePage(update.html_url.clone()));
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            dlg.open = false;
                            action = Some(UpdateDialogAction::RemindLater);
                        }
                    });
                }
                UpdateDialogState::Idle => {
                    if primary_icon_button(ui, IconKind::Download, "Update Now", true, pal)
                        .clicked()
                    {
                        action = Some(UpdateDialogAction::StartUpdate);
                    }
                    if ui.button("Remind Me Later").clicked() {
                        dlg.open = false;
                        action = Some(UpdateDialogAction::RemindLater);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Skip This Version").clicked() {
                            dlg.open = false;
                            action = Some(UpdateDialogAction::SkipVersion(
                                update.latest_version.clone(),
                            ));
                        }
                    });
                }
            });
        });

    if !keep_open && !is_downloading && dlg.open {
        dlg.open = false;
        if action.is_none() {
            action = Some(UpdateDialogAction::RemindLater);
        }
    }

    action
}
