use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc};
use std::time::Duration;

use adm_core::DownloadManager;
use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::icon::generate_app_icon_rgba;

/// Action emitted by the native system tray menu or icon click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    PauseAll,
    ResumeAll,
    Quit,
}

/// Cross-platform system tray controller with immediate OS-callback handling.
///
/// Using `set_event_handler` ensures `Quit`, `Show`, `Pause All`, and `Resume All`
/// work even when the main window is hidden (`ViewportCommand::Visible(false)`) and
/// `eframe::App::update` is not actively ticking.
pub struct TrayController {
    _tray: TrayIcon,
    action_rx: mpsc::Receiver<TrayAction>,
    quit_requested: Arc<AtomicBool>,
}

impl TrayController {
    /// Creates the system tray icon, menu, and immediate event handlers.
    /// Returns `None` if the OS session does not support tray icons.
    pub fn try_new(
        ctx: egui::Context,
        manager: DownloadManager,
        ipc_endpoint_path: PathBuf,
    ) -> Option<Self> {
        let (rgba, width, height) = generate_app_icon_rgba();
        let icon = Icon::from_rgba(rgba, width, height).ok()?;

        let menu = Menu::new();
        let show_item = MenuItem::new("Show Window", true, None);
        let pause_all_item = MenuItem::new("Pause All", true, None);
        let resume_all_item = MenuItem::new("Resume All", true, None);
        let quit_item = MenuItem::new("Quit", true, None);

        let id_show = show_item.id().clone();
        let id_pause_all = pause_all_item.id().clone();
        let id_resume_all = resume_all_item.id().clone();
        let id_quit = quit_item.id().clone();

        let _ = menu.append(&show_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&pause_all_item);
        let _ = menu.append(&resume_all_item);
        let _ = menu.append(&PredefinedMenuItem::separator());
        let _ = menu.append(&quit_item);

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Arham Download Manager")
            .with_icon(icon)
            .build()
            .ok()?;

        let (action_tx, action_rx) = mpsc::channel();
        let quit_requested = Arc::new(AtomicBool::new(false));

        let menu_tx = action_tx.clone();
        let menu_ctx = ctx.clone();
        let menu_quit_flag = Arc::clone(&quit_requested);
        MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
            if event.id == id_show {
                let _ = menu_tx.send(TrayAction::Show);
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                menu_ctx.request_repaint();
            } else if event.id == id_pause_all {
                manager.pause_all();
                let _ = menu_tx.send(TrayAction::PauseAll);
                menu_ctx.request_repaint();
            } else if event.id == id_resume_all {
                manager.resume_all();
                let _ = menu_tx.send(TrayAction::ResumeAll);
                menu_ctx.request_repaint();
            } else if event.id == id_quit {
                menu_quit_flag.store(true, Ordering::SeqCst);
                manager.pause_all();
                let _ = std::fs::remove_file(&ipc_endpoint_path);
                let _ = menu_tx.send(TrayAction::Quit);
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                menu_ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                menu_ctx.request_repaint();

                // Safety net: if a hidden Win32 window never pumps another frame,
                // exit cleanly after giving the event loop a moment to unwind.
                std::thread::spawn(|| {
                    std::thread::sleep(Duration::from_millis(350));
                    std::process::exit(0);
                });
            }
        }));

        let icon_tx = action_tx;
        let icon_ctx = ctx;
        TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
            if matches!(
                event,
                TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                } | TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
            ) {
                let _ = icon_tx.send(TrayAction::Show);
                icon_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
                icon_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                icon_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
                icon_ctx.request_repaint();
            }
        }));

        Some(Self {
            _tray: tray,
            action_rx,
            quit_requested,
        })
    }

    /// Returns `true` once the user clicked `Quit` from the tray menu.
    pub fn quit_requested(&self) -> bool {
        self.quit_requested.load(Ordering::SeqCst)
    }

    /// Non-blockingly receives the next pending tray action, if any.
    pub fn poll(&self) -> Option<TrayAction> {
        self.action_rx.try_recv().ok()
    }
}
