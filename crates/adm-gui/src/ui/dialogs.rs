use std::path::{Path, PathBuf};
use std::sync::mpsc;

use adm_core::{DownloadConfig, ProbeResult};
use eframe::egui::{self, RichText};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, parse_rate};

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
