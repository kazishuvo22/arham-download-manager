#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod bundle;
mod ops;

use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::time::Duration;

use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, RichText, Shape, Stroke, Vec2};

use crate::ops::{
    default_install_dir, install_all, launch_app, uninstall_all, InstallOptions, ProgressMsg,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum WizardPage {
    Welcome,
    UninstallConfirm,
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
    launch_after: bool,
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
            launch_after: true,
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

    fn start_install(&mut self) {
        let opts = InstallOptions {
            install_dir: PathBuf::from(self.install_dir.trim()),
            create_desktop_shortcut: self.desktop_shortcut,
            create_start_menu_shortcut: self.start_menu_shortcut,
            add_to_path: self.add_to_path,
            register_native_host: self.register_native_host,
        };
        let exe_path = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("adm-setup.exe"));
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.page = WizardPage::Working;
        self.progress = 0.02;
        self.status_label = "Starting installation...".into();
        std::thread::spawn(move || install_all(opts, exe_path, tx));
    }

    fn start_uninstall(&mut self) {
        let dir = PathBuf::from(self.install_dir.trim());
        let (tx, rx) = mpsc::channel();
        self.rx = Some(rx);
        self.page = WizardPage::Working;
        self.progress = 0.05;
        self.status_label = "Starting uninstallation...".into();
        std::thread::spawn(move || uninstall_all(dir, tx));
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
                            RichText::new("Arham Download Manager")
                                .size(19.0)
                                .strong()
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
                        WizardPage::Working => "Step 2 of 3 — Working...",
                        WizardPage::Done => "Step 3 of 3 — Complete",
                        WizardPage::Failed => "Error",
                    };
                    ui.label(RichText::new(step_text).small().color(muted));

                    ui.with_layout(
                        egui::Layout::right_to_left(egui::Align::Center),
                        |ui| match self.page {
                            WizardPage::Welcome => {
                                let btn = egui::Button::new(
                                    RichText::new("Install").strong().color(accent_text),
                                )
                                .fill(accent)
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(104.0, 32.0));
                                if ui.add(btn).clicked() {
                                    self.start_install();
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
                                    RichText::new("Uninstall").strong().color(Color32::WHITE),
                                )
                                .fill(Color32::from_rgb(225, 29, 72))
                                .stroke(Stroke::NONE)
                                .min_size(Vec2::new(104.0, 32.0));
                                if ui.add(btn).clicked() {
                                    self.start_uninstall();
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
                            WizardPage::Working => {
                                ui.add_enabled(
                                    false,
                                    egui::Button::new("Please wait...")
                                        .min_size(Vec2::new(112.0, 32.0)),
                                );
                            }
                            WizardPage::Done => {
                                let btn = egui::Button::new(
                                    RichText::new("Finish").strong().color(accent_text),
                                )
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
                        RichText::new("Install Location")
                            .strong()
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
                                RichText::new("INSTALLATION OPTIONS")
                                    .small()
                                    .strong()
                                    .color(muted),
                            );
                            ui.add_space(6.0);
                            ui.checkbox(
                                &mut self.start_menu_shortcut,
                                "Create Start Menu shortcut",
                            );
                            ui.checkbox(&mut self.desktop_shortcut, "Create Desktop shortcut");
                            ui.checkbox(
                                &mut self.add_to_path,
                                "Add CLI tool (adm.exe) to user PATH",
                            );
                            ui.checkbox(
                                &mut self.register_native_host,
                                "Install & register browser extension (Chrome, Edge, Brave, Firefox)",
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
                        RichText::new("Remove Arham Download Manager from this computer?")
                            .size(16.0)
                            .strong()
                            .color(Color32::from_rgb(241, 245, 249)),
                    );
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new(format!("Install folder: {}", self.install_dir)).color(muted),
                    );
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new("Your downloaded files will NOT be deleted.").color(accent),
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
                        RichText::new(if self.uninstall_mode {
                            "Uninstallation Complete"
                        } else {
                            "Installation Complete!"
                        })
                        .size(18.0)
                        .strong()
                        .color(Color32::from_rgb(34, 197, 94)),
                    );
                    ui.add_space(8.0);
                    ui.label(RichText::new(&self.status_label).color(muted));
                    if !self.uninstall_mode {
                        ui.add_space(16.0);
                        ui.checkbox(&mut self.launch_after, "Launch Arham Download Manager now");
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
                        RichText::new("Operation Failed")
                            .size(18.0)
                            .strong()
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

fn paint_logo(painter: &egui::Painter, rect: Rect, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let p = |fx: f32, fy: f32| Pos2::new(c.x + fx * s, c.y + fy * s);
    painter.rect_filled(rect, CornerRadius::same((s * 0.24) as u8), color);
    let white = Color32::WHITE;
    let st = Stroke::new((s * 0.11).max(2.0), white);
    painter.line_segment([p(0.0, -0.26), p(0.0, 0.14)], st);
    painter.add(Shape::convex_polygon(
        vec![p(-0.22, 0.02), p(0.22, 0.02), p(0.0, 0.24)],
        white,
        Stroke::NONE,
    ));
    painter.line_segment([p(-0.24, 0.30), p(0.24, 0.30)], st);
}

fn apply_setup_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    let mut visuals = egui::Visuals::dark();
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);
    style.visuals = visuals;
    style.spacing.button_padding = egui::vec2(12.0, 6.0);
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    ctx.set_style(style);
}

fn main() -> eframe::Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let uninstall_mode = args.iter().any(|a| a == "--uninstall");
    let custom_dir = args
        .windows(2)
        .find(|w| w[0] == "--dir")
        .map(|w| PathBuf::from(&w[1]));
    let silent = args.iter().any(|a| a == "--silent");

    if silent {
        let dir = custom_dir.unwrap_or_else(default_install_dir);
        let (tx, rx) = mpsc::channel();
        if uninstall_mode {
            uninstall_all(dir, tx);
        } else {
            let exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("adm-setup.exe"));
            let opts = InstallOptions {
                install_dir: dir,
                create_desktop_shortcut: false,
                create_start_menu_shortcut: false,
                add_to_path: false,
                register_native_host: false,
            };
            install_all(opts, exe, tx);
        }
        while let Ok(msg) = rx.recv() {
            if matches!(msg, ProgressMsg::Error(_)) {
                std::process::exit(1);
            }
            if matches!(msg, ProgressMsg::Done { .. }) {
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

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(title)
            .with_inner_size([560.0, 420.0])
            .with_resizable(false)
            .with_maximize_button(false),
        ..Default::default()
    };

    eframe::run_native(
        title,
        options,
        Box::new(move |cc| Ok(Box::new(SetupApp::new(cc, uninstall_mode, custom_dir)))),
    )
}
