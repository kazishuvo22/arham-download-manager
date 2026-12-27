#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
#![cfg_attr(not(windows), allow(dead_code))]

mod bundle;
mod ops;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::sync::Arc;
use std::time::Duration;

use eframe::egui::{
    self, Color32, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect,
    RichText, Shape, Stroke, TextStyle, Vec2,
};

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Light.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const SEMIBOLD_FAMILY: &str = "semibold";

fn semibold_text(text: impl Into<String>) -> RichText {
    RichText::new(text).family(FontFamily::Name(Arc::from(SEMIBOLD_FAMILY)))
}

use crate::ops::{
    default_install_dir, detect_running_services, install_all, launch_app, uninstall_all,
    InstallOptions, ProgressMsg, RunningService,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardPage {
    Welcome,
    UninstallConfirm,
    ConfirmStopServices,
    Working,
    Done,
    Failed,
}

struct SetupApp {
    uninstall_mode: bool,
    page: WizardPage,
    install_dir: String,
    desktop_shortcut: bool,
    start_menu_shortcut: bool,
    add_to_path: bool,
    register_native_host: bool,
    auto_start: bool,
    remove_user_data: bool,
    launch_after: bool,
    running_services: Vec<RunningService>,
    status_label: String,
    progress: f32,
    error_message: Option<String>,
    rx: Option<Receiver<ProgressMsg>>,
}

impl SetupApp {
    fn new(
        cc: &eframe::CreationContext<'_>,
        uninstall_mode: bool,
        custom_dir: Option<PathBuf>,
    ) -> Self {
        apply_setup_theme(&cc.egui_ctx);
        let dir = custom_dir.unwrap_or_else(default_install_dir);
        Self {
            uninstall_mode,
            page: if uninstall_mode {
                WizardPage::UninstallConfirm
            } else {
                WizardPage::Welcome
            },
            install_dir: dir.to_string_lossy().into_owned(),
            desktop_shortcut: true,
            start_menu_shortcut: true,
            add_to_path: true,
            register_native_host: true,
            auto_start: true,
            remove_user_data: false,
            launch_after: true,
            running_services: Vec::new(),
            status_label: if uninstall_mode {
                "Ready to uninstall.".into()
            } else {
                "Ready to install.".into()
            },
            progress: 0.0,
            error_message: None,
            rx: None,
        }
    }

    fn try_begin_install(&mut self) {
        let services = detect_running_services();
        if !services.is_empty() {
            self.running_services = services;
            self.page = WizardPage::ConfirmStopServices;
        } else {
            self.start_install(false);
        }
    }

    fn try_begin_uninstall(&mut self) {
        let services = detect_running_services();
        if !services.is_empty() {
            self.running_services = services;
            self.page = WizardPage::ConfirmStopServices;
        } else {
            self.start_uninstall(false);
        }
    }

    fn start_install(&mut self, stop_services: bool) {
        let opts = InstallOptions {
            install_dir: PathBuf::from(self.install_dir.trim()),
            create_desktop_shortcut: self.desktop_shortcut,
            create_start_menu_shortcut: self.start_menu_shortcut,
            add_to_path: self.add_to_path,
            register_native_host: self.register_native_host,
            auto_start: Some(self.auto_start),
            stop_running_services: stop_services,
        };
        let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("adm-setup.exe"));
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.page = WizardPage::Working;
        self.progress = 0.02;
        self.status_label = "Starting installation...".into();
        std::thread::spawn(move || install_all(opts, exe_path, tx));
    }

    fn start_uninstall(&mut self, stop_services: bool) {
        let dir = PathBuf::from(self.install_dir.trim());
        let remove_user_data = self.remove_user_data;
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.page = WizardPage::Working;
        self.progress = 0.05;
        self.status_label = "Starting uninstallation...".into();
        std::thread::spawn(move || uninstall_all(dir, stop_services, remove_user_data, tx));
    }
}

impl eframe::App for SetupApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(ref rx) = self.rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    ProgressMsg::Status { label, fraction } => {
                        self.status_label = label;
                        self.progress = fraction.clamp(0.0, 1.0);
                    }
                    ProgressMsg::Done { message } => {
                        self.status_label = message;
                        self.progress = 1.0;
                        self.page = WizardPage::Done;
                        self.rx = None;
                        break;
                    }
                    ProgressMsg::Error(err) => {
                        self.error_message = Some(err);
                        self.page = WizardPage::Failed;
                        self.rx = None;
                        break;
                    }
                }
            }
        }

        let accent = Color32::from_rgb(56, 189, 248);
        let accent_text = Color32::from_rgb(10, 15, 24);
        let card = Color32::from_rgb(24, 30, 42);
        let border = Color32::from_rgb(42, 52, 71);
        let muted = Color32::from_rgb(148, 163, 184);

        egui::TopBottomPanel::top("setup_header")
            .exact_height(78.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(19, 24, 33))
                    .stroke(Stroke::new(1.0_f32, border))
                    .inner_margin(egui::Margin::symmetric(20, 14)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let (logo_rect, _) =
                        ui.allocate_exact_size(Vec2::splat(44.0), egui::Sense::hover());
                    paint_logo(ui.painter(), logo_rect, accent);
                    ui.add_space(10.0);
                    ui.vertical(|ui| {
                        ui.label(
                            semibold_text("Arham Download Manager")
                                .size(19.0)
                                .color(Color32::from_rgb(241, 245, 249)),
                        );
                        let subtitle = if self.uninstall_mode {
                            format!("Uninstall Wizard  •  v{}", env!("CARGO_PKG_VERSION"))
                        } else {
                            format!("Setup Wizard  •  v{}", env!("CARGO_PKG_VERSION"))
                        };
                        ui.label(RichText::new(subtitle).small().color(muted));
                    });
                });
            });

        egui::TopBottomPanel::bottom("setup_footer")
            .exact_height(58.0)
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(19, 24, 33))
                    .stroke(Stroke::new(1.0_f32, border))
                    .inner_margin(egui::Margin::symmetric(20, 12)),
            )
            .show(ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let step_text = match self.page {
                        WizardPage::Welcome => "Step 1 of 3 — Configure",
                        WizardPage::UninstallConfirm => "Confirm Removal",
                        WizardPage::ConfirmStopServices => "Confirmation Required",
                        WizardPage::Working => "Step 2 of 3 — Working...",
                        WizardPage::Done => "Step 3 of 3 — Complete",
                        WizardPage::Failed => "Error",
                    };
                    ui.label(RichText::new(step_text).small().color(muted));

                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| match self.page {
                            WizardPage::Welcome => {
                                let btn =
                                    egui::Button::new(semibold_text("Install").color(accent_text))
                                        .fill(accent)
                                        .stroke(Stroke::NONE)
                                        .min_size(Vec2::new(104.0, 32.0));
                                if ui.add(btn).clicked() {
                                    self.try_begin_install();
                                }
                                if ui
                                    .add(
                                        egui::Button::new("Cancel").min_size(Vec2::new(84.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            WizardPage::UninstallConfirm => {
                                let btn = egui::Button::new(
                                    semibold_text("Uninstall").color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(225, 29, 72))
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(104.0, 32.0));
                                if ui.add(btn).clicked() {
                                    self.try_begin_uninstall();
                                }
                                if ui
                                    .add(
                                        egui::Button::new("Cancel").min_size(Vec2::new(84.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            WizardPage::ConfirmStopServices => {
                                let warn_accent = Color32::from_rgb(245, 158, 11);
                                let btn = egui::Button::new(
                                    semibold_text("Yes, Stop & Continue").color(accent_text),
                                )
                                .fill(warn_accent)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(152.0, 32.0));
                                if ui.add(btn).clicked() {
                                    if self.uninstall_mode {
                                        self.start_uninstall(true);
                                    } else {
                                        self.start_install(true);
                                    }
                                }
                                if ui
                                    .add(
                                        egui::Button::new("No, Stop Setup")
                                            .min_size(Vec2::new(112.0, 32.0)),
                                    )
                                    .clicked()
                                {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                                if ui
                                    .add(egui::Button::new("Back").min_size(Vec2::new(68.0, 32.0)))
                                    .clicked()
                                {
                                    self.page = if self.uninstall_mode {
                                        WizardPage::UninstallConfirm
                                    } else {
                                        WizardPage::Welcome
                                    };
                                }
                            }
                            WizardPage::Working => {
                                ui.add_enabled(
                                    false,
                                    egui::Button::new("Please wait...")
                                        .min_size(Vec2::new(112.0, 32.0)),
                                );
                            }
                            WizardPage::Done => {
                                let btn =
                                    egui::Button::new(semibold_text("Finish").color(accent_text))
                                        .fill(accent)
                                        .stroke(Stroke::NONE)
                                        .min_size(Vec2::new(104.0, 32.0));
                                if ui.add(btn).clicked() {
                                    if !self.uninstall_mode && self.launch_after {
                                        launch_app(&PathBuf::from(self.install_dir.trim()));
                                    }
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                            }
                            WizardPage::Failed => {
                                if ui
                                    .add(egui::Button::new("Close").min_size(Vec2::new(96.0, 32.0)))
                                    .clicked()
                                {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                }
                                let retry = egui::Button::new(
                                    semibold_text("Try Again").color(accent_text),
                                )
                                .fill(accent)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(96.0, 32.0));
                                if ui.add(retry).clicked() {
                                    self.error_message = None;
                                    self.page = if self.uninstall_mode {
                                        WizardPage::UninstallConfirm
                                    } else {
                                        WizardPage::Welcome
                                    };
                                }
                            }
                        },
                    );
                });
            });

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(Color32::from_rgb(15, 19, 26))
                    .inner_margin(egui::Margin::same(22)),
            )
            .show(ctx, |ui| match self.page {
                WizardPage::Welcome => {
                    ui.label(
                        semibold_text("Install Location")
                            .color(Color32::from_rgb(241, 245, 249)),
                    );
                    ui.add_space(4.0);
                    ui.add(
                        egui::TextEdit::singleline(&mut self.install_dir)
                            .desired_width(ui.available_width()),
                    );
                    ui.add_space(16.0);

                    egui::Frame::NONE
                        .fill(card)
                        .stroke(Stroke::new(1.0_f32, border))
                        .corner_radius(10)
                        .inner_margin(14.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                semibold_text("INSTALLATION OPTIONS")
                                    .small()
                                    .color(muted),
                            );
                            ui.add_space(6.0);
                            ui.checkbox(
                                &mut self.start_menu_shortcut,
                                RichText::new("Create Start Menu shortcut")
                                    .color(Color32::from_rgb(241, 245, 249)),
                            );
                            ui.checkbox(
                                &mut self.desktop_shortcut,
                                RichText::new("Create Desktop shortcut")
                                    .color(Color32::from_rgb(241, 245, 249)),
                            );
                            ui.checkbox(
                                &mut self.add_to_path,
                                RichText::new("Add CLI tool (adm.exe) to user PATH")
                                    .color(Color32::from_rgb(241, 245, 249)),
                            );
                            ui.checkbox(
                                &mut self.register_native_host,
                                RichText::new("Install & register browser extension (Chrome, Edge, Brave, Firefox)")
                                    .color(Color32::from_rgb(241, 245, 249)),
                            );
                            ui.checkbox(
                                &mut self.auto_start,
                                RichText::new("Start Arham Download Manager when Windows starts")
                                    .color(Color32::from_rgb(241, 245, 249)),
                            );
                        });
                    ui.add_space(12.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Developed by Kamruzzman Shuvo  •")
                                .small()
                                .color(muted),
                        );
                        ui.hyperlink_to(
                            "https://github.com/kazishuvo22",
                            "https://github.com/kazishuvo22",
                        );
                    });
                }
                WizardPage::UninstallConfirm => {
                    ui.add_space(12.0);
                    ui.label(
                        semibold_text("Remove Arham Download Manager from this computer?")
                            .size(16.0)
                            .color(Color32::from_rgb(241, 245, 249)),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("Install folder: {}", self.install_dir)).color(muted),
                    );
                    ui.add_space(12.0);
                    egui::Frame::NONE
                        .fill(card)
                        .stroke(Stroke::new(1.0_f32, border))
                        .corner_radius(10)
                        .inner_margin(14.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.checkbox(
                                &mut self.remove_user_data,
                                RichText::new("Also delete user data (settings and download history)")
                                    .color(Color32::from_rgb(241, 245, 249)),
                            );
                            ui.add_space(4.0);
                            if self.remove_user_data {
                                ui.label(
                                    RichText::new(
                                        "Checked: your settings and download history will be permanently deleted.",
                                    )
                                    .small()
                                    .color(Color32::from_rgb(244, 63, 94)),
                                );
                            } else {
                                ui.label(
                                    RichText::new(
                                        "Unchecked: your settings and download history will be kept.",
                                    )
                                    .small()
                                    .color(accent),
                                );
                            }
                        });
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Your downloaded files will NOT be deleted.").color(accent),
                    );
                }
                WizardPage::ConfirmStopServices => {
                    let action_verb = if self.uninstall_mode {
                        "uninstalling"
                    } else {
                        "installing"
                    };
                    ui.label(
                        semibold_text("Arham Download Manager is Running")
                            .size(17.0)
                            .color(Color32::from_rgb(245, 158, 11)),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!(
                            "All existing Arham Download Manager services must be stopped before {action_verb}. Do you want to stop the running services below and continue?"
                        ))
                        .color(Color32::from_rgb(226, 232, 240)),
                    );
                    ui.add_space(12.0);
                    egui::Frame::NONE
                        .fill(card)
                        .stroke(Stroke::new(1.0_f32, border))
                        .corner_radius(10)
                        .inner_margin(12.0)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.label(
                                semibold_text("RUNNING SERVICES")
                                    .small()
                                    .color(muted),
                            );
                            ui.add_space(4.0);
                            egui::ScrollArea::vertical()
                                .max_height(115.0)
                                .auto_shrink([false, true])
                                .show(ui, |ui| {
                                    for svc in &self.running_services {
                                        ui.label(
                                            RichText::new(format!(
                                                "• {} ({})  —  PID {}",
                                                svc.display_name, svc.exe_name, svc.pid
                                            ))
                                            .color(Color32::from_rgb(241, 245, 249)),
                                        );
                                    }
                                });
                        });
                    ui.add_space(10.0);
                    ui.label(
                        RichText::new("Active downloads will be safely paused and can be resumed after reopening Arham Download Manager.")
                            .small()
                            .color(muted),
                    );
                }
                WizardPage::Working => {
                    ui.add_space(36.0);
                    ui.label(
                        RichText::new(&self.status_label)
                            .size(14.0)
                            .color(Color32::from_rgb(241, 245, 249)),
                    );
                    ui.add_space(12.0);
                    ui.add(
                        egui::ProgressBar::new(self.progress)
                            .desired_height(20.0)
                            .corner_radius(CornerRadius::same(6))
                            .fill(accent)
                            .text(format!("{:.0}%", self.progress * 100.0)),
                    );
                }
                WizardPage::Done => {
                    ui.add_space(28.0);
                    ui.label(
                        semibold_text(if self.uninstall_mode {
                            "Uninstallation Complete"
                        } else {
                            "Installation Complete!"
                        })
                        .size(18.0)
                        .color(Color32::from_rgb(34, 197, 94)),
                    );
                    ui.add_space(8.0);
                    ui.label(RichText::new(&self.status_label).color(muted));
                    if !self.uninstall_mode {
                        ui.add_space(16.0);
                        ui.checkbox(
                            &mut self.launch_after,
                            RichText::new("Launch Arham Download Manager now")
                                .color(Color32::from_rgb(241, 245, 249)),
                        );
                    }
                    ui.add_space(14.0);
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Developed by Kamruzzman Shuvo  •")
                                .small()
                                .color(muted),
                        );
                        ui.hyperlink_to(
                            "https://github.com/kazishuvo22",
                            "https://github.com/kazishuvo22",
                        );
                    });
                }
                WizardPage::Failed => {
                    ui.add_space(28.0);
                    ui.label(
                        semibold_text("Operation Failed")
                            .size(18.0)
                            .color(Color32::from_rgb(244, 63, 94)),
                    );
                    ui.add_space(8.0);
                    if let Some(ref err) = self.error_message {
                        ui.label(RichText::new(err).color(muted));
                    }
                }
            });

        if self.page == WizardPage::Working {
            ctx.request_repaint_after(Duration::from_millis(50));
        }
    }
}

fn paint_logo(painter: &egui::Painter, rect: Rect, _color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let p = |fx: f32, fy: f32| Pos2::new(c.x + fx * s, c.y + fy * s);
    let rounding = CornerRadius::same((s * 0.22).round().clamp(2.0, 255.0) as u8);
    painter.rect_filled(rect, rounding, Color32::from_rgb(245, 247, 250));
    painter.rect_stroke(
        rect,
        rounding,
        Stroke::new(1.0_f32, Color32::from_rgb(203, 213, 225)),
        egui::StrokeKind::Inside,
    );
    let ink = Color32::from_rgb(11, 13, 18);
    let polys: &[&[(f32, f32)]] = &[
        &[(-0.147, -0.186), (-0.055, 0.006), (-0.240, 0.006)],
        &[
            (-0.2395, 0.005),
            (-0.0555, 0.005),
            (-0.081, 0.059),
            (-0.266, 0.059),
        ],
        &[
            (-0.2655, 0.058),
            (-0.167, 0.058),
            (-0.034, 0.236),
            (-0.351, 0.236),
        ],
        &[
            (-0.3505, 0.235),
            (-0.166, 0.235),
            (-0.194, 0.295),
            (-0.380, 0.295),
        ],
        &[
            (-0.095, -0.295),
            (0.095, -0.295),
            (0.266, 0.059),
            (0.076, 0.059),
        ],
        &[
            (0.167, 0.058),
            (0.2655, 0.058),
            (0.351, 0.236),
            (0.034, 0.236),
        ],
        &[
            (0.166, 0.235),
            (0.3505, 0.235),
            (0.380, 0.295),
            (0.194, 0.295),
        ],
    ];
    for poly in polys {
        painter.add(Shape::convex_polygon(
            poly.iter().map(|&(fx, fy)| p(fx, fy)).collect(),
            ink,
            Stroke::NONE,
        ));
    }
}

fn generate_setup_icon_rgba() -> (Vec<u8>, u32, u32) {
    const SIZE: usize = 64;
    const SAMPLES: usize = 4;
    const INV_SAMPLES: f32 = 1.0 / ((SAMPLES * SAMPLES) as f32);
    const HALF_BOX: f32 = 0.26;
    const CORNER_R: f32 = 0.20;

    const GLYPH_POLYS: &[&[(f32, f32)]] = &[
        &[(0.353, 0.314), (0.445, 0.506), (0.260, 0.506)],
        &[
            (0.2605, 0.505),
            (0.4445, 0.505),
            (0.419, 0.559),
            (0.234, 0.559),
        ],
        &[
            (0.2345, 0.558),
            (0.333, 0.558),
            (0.466, 0.736),
            (0.149, 0.736),
        ],
        &[
            (0.1495, 0.735),
            (0.334, 0.735),
            (0.306, 0.795),
            (0.120, 0.795),
        ],
        &[
            (0.405, 0.205),
            (0.595, 0.205),
            (0.766, 0.559),
            (0.576, 0.559),
        ],
        &[
            (0.667, 0.558),
            (0.7655, 0.558),
            (0.851, 0.736),
            (0.534, 0.736),
        ],
        &[
            (0.666, 0.735),
            (0.8505, 0.735),
            (0.880, 0.795),
            (0.694, 0.795),
        ],
    ];

    let in_poly = |px: f32, py: f32, poly: &[(f32, f32)]| -> bool {
        let mut pos = false;
        let mut neg = false;
        for i in 0..poly.len() {
            let (x1, y1) = poly[i];
            let (x2, y2) = poly[(i + 1) % poly.len()];
            let cross = (x2 - x1) * (py - y1) - (y2 - y1) * (px - x1);
            if cross > 0.0 {
                pos = true;
            } else if cross < 0.0 {
                neg = true;
            }
            if pos && neg {
                return false;
            }
        }
        true
    };

    let border_w = (1.0 / SIZE as f32).max(0.010);
    let mut rgba = vec![0u8; SIZE * SIZE * 4];

    for y in 0..SIZE {
        for x in 0..SIZE {
            let (mut sum_r, mut sum_g, mut sum_b, mut sum_a) = (0.0_f32, 0.0_f32, 0.0_f32, 0.0_f32);
            for sy in 0..SAMPLES {
                let ny = (y as f32 + (sy as f32 + 0.5) / SAMPLES as f32) / SIZE as f32;
                let t = ((ny - 0.04) / 0.92).clamp(0.0, 1.0);
                let bg_r = 248.0 + (233.0 - 248.0) * t;
                let bg_g = 250.0 + (238.0 - 250.0) * t;
                let bg_b = 252.0 + (244.0 - 252.0) * t;
                for sx in 0..SAMPLES {
                    let nx = (x as f32 + (sx as f32 + 0.5) / SAMPLES as f32) / SIZE as f32;
                    let dx = ((nx - 0.5).abs() - HALF_BOX).max(0.0);
                    let dy = ((ny - 0.5).abs() - HALF_BOX).max(0.0);
                    let dist = (dx * dx + dy * dy).sqrt() - CORNER_R;
                    if dist > 0.0 {
                        continue;
                    }
                    let (sr, sg, sb) = if GLYPH_POLYS.iter().any(|p| in_poly(nx, ny, p)) {
                        (11.0, 13.0, 18.0)
                    } else if dist >= -border_w {
                        (203.0, 213.0, 225.0)
                    } else {
                        (bg_r, bg_g, bg_b)
                    };
                    sum_r += sr;
                    sum_g += sg;
                    sum_b += sb;
                    sum_a += 1.0;
                }
            }
            if sum_a > 0.0 {
                let idx = (y * SIZE + x) * 4;
                rgba[idx] = (sum_r / sum_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 1] = (sum_g / sum_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 2] = (sum_b / sum_a).round().clamp(0.0, 255.0) as u8;
                rgba[idx + 3] = (sum_a * INV_SAMPLES * 255.0).round().clamp(0.0, 255.0) as u8;
            }
        }
    }

    (rgba, SIZE as u32, SIZE as u32)
}

fn apply_setup_theme(ctx: &egui::Context) {
    let fonts_id = egui::Id::new("adm_setup_fonts_loaded");
    if !ctx.data(|d| d.get_temp::<bool>(fonts_id).unwrap_or(false)) {
        let mut defs = FontDefinitions::default();
        let default_prop = defs
            .families
            .get(&FontFamily::Proportional)
            .cloned()
            .unwrap_or_default();
        defs.font_data.insert(
            "inter_regular".to_owned(),
            Arc::new(FontData::from_static(INTER_REGULAR)),
        );
        defs.font_data.insert(
            "inter_semibold".to_owned(),
            Arc::new(FontData::from_static(INTER_SEMIBOLD)),
        );
        let mut prop = vec!["inter_regular".to_owned()];
        prop.extend(default_prop.iter().cloned());
        let mut semi = vec!["inter_semibold".to_owned(), "inter_regular".to_owned()];
        semi.extend(default_prop);
        defs.families.insert(FontFamily::Proportional, prop);
        defs.families
            .insert(FontFamily::Name(Arc::from(SEMIBOLD_FAMILY)), semi);
        ctx.set_fonts(defs);
        ctx.data_mut(|d| d.insert_temp(fonts_id, true));
    }

    let text_primary = Color32::from_rgb(241, 245, 249);
    let border = Color32::from_rgb(56, 68, 92);
    let accent = Color32::from_rgb(56, 189, 248);

    let mut style = (*ctx.style()).clone();
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new(18.0, FontFamily::Name(Arc::from(SEMIBOLD_FAMILY))),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(14.0, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Button,
        FontId::new(14.0, FontFamily::Proportional),
    );
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new(12.0, FontFamily::Proportional),
    );

    let mut visuals = egui::Visuals::dark();
    visuals.panel_fill = Color32::from_rgb(15, 19, 26);
    visuals.window_fill = Color32::from_rgb(24, 30, 42);
    visuals.extreme_bg_color = Color32::from_rgb(12, 16, 22);
    visuals.faint_bg_color = Color32::from_rgb(19, 24, 33);
    visuals.override_text_color = Some(text_primary);
    visuals.hyperlink_color = accent;
    visuals.selection.bg_fill = Color32::from_rgb(24, 78, 119);
    visuals.selection.stroke = Stroke::new(1.0_f32, accent);

    visuals.widgets.noninteractive.bg_fill = Color32::from_rgb(19, 24, 33);
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, text_primary);

    visuals.widgets.inactive.bg_fill = Color32::from_rgb(30, 38, 52);
    visuals.widgets.inactive.weak_bg_fill = Color32::from_rgb(30, 38, 52);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = Color32::from_rgb(40, 50, 68);
    visuals.widgets.hovered.weak_bg_fill = Color32::from_rgb(40, 50, 68);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = Color32::from_rgb(24, 60, 88);
    visuals.widgets.active.weak_bg_fill = Color32::from_rgb(24, 60, 88);
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, Color32::WHITE);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    style.visuals = visuals;
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);

    // Lock to dark theme and populate both slots so OS Light mode never overrides widget contrast.
    ctx.set_theme(egui::Theme::Dark);
    ctx.set_style_of(egui::Theme::Dark, style.clone());
    ctx.set_style_of(egui::Theme::Light, style);
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let uninstall_mode = args.iter().any(|a| a == "--uninstall");
    let custom_dir = args
        .windows(2)
        .find(|w| w[0] == "--dir")
        .map(|w| PathBuf::from(&w[1]));
    let silent = args.iter().any(|a| a == "--silent");
    let remove_user_data = args.iter().any(|a| a == "--remove-user-data");
    let relaunch = args.iter().any(|a| a == "--relaunch");
    let wait_pid = args
        .windows(2)
        .find(|w| w[0] == "--wait-pid")
        .and_then(|w| w[1].parse::<u32>().ok());

    if silent {
        let dir = custom_dir.unwrap_or_else(default_install_dir);
        if let Some(pid) = wait_pid {
            ops::wait_for_pid_exit(pid, 15_000);
        }
        let (tx, rx) = mpsc::channel();
        if uninstall_mode {
            uninstall_all(dir.clone(), true, remove_user_data, tx);
        } else {
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("adm-setup.exe"));
            let opts = InstallOptions {
                install_dir: dir.clone(),
                create_desktop_shortcut: false,
                create_start_menu_shortcut: false,
                add_to_path: false,
                register_native_host: false,
                auto_start: None,
                stop_running_services: true,
            };
            install_all(opts, exe, tx);
        }
        while let Ok(msg) = rx.recv() {
            if matches!(msg, ProgressMsg::Error(_)) {
                std::process::exit(1);
            }
            if matches!(msg, ProgressMsg::Done { .. }) {
                if !uninstall_mode && relaunch {
                    launch_app(&dir);
                }
                return Ok(());
            }
        }
        return Ok(());
    }

    let title = if uninstall_mode {
        "Arham Download Manager Uninstall"
    } else {
        "Arham Download Manager Setup"
    };

    let (icon_rgba, width, height) = generate_setup_icon_rgba();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([560.0, 455.0])
            .with_resizable(false)
            .with_maximize_button(false)
            .with_icon(Arc::new(egui::IconData {
                rgba: icon_rgba,
                width,
                height,
            })),
        ..Default::default()
    };

    eframe::run_native(
        title,
        options,
        Box::new(move |cc| Ok(Box::new(SetupApp::new(cc, uninstall_mode, custom_dir)))),
    )
}
