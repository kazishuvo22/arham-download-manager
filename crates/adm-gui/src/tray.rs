use tray_icon::menu::{Menu, MenuEvent, MenuId, MenuItem, PredefinedMenuItem};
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

/// Optional cross-platform system tray controller with graceful fallback.
pub struct TrayController {
    _tray: TrayIcon,
    id_show: MenuId,
    id_pause_all: MenuId,
    id_resume_all: MenuId,
    id_quit: MenuId,
}

impl TrayController {
    /// Creates the system tray icon and menu. Returns `None` if the OS session
    /// does not support tray icons.
    pub fn try_new() -> Option<Self> {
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

        Some(Self {
            _tray: tray,
            id_show,
            id_pause_all,
            id_resume_all,
            id_quit,
        })
    }

    /// Non-blockingly polls for pending tray menu or icon events.
    pub fn poll(&self) -> Option<TrayAction> {
        if let Ok(event) = MenuEvent::receiver().try_recv() {
            if event.id == self.id_show {
                return Some(TrayAction::Show);
            } else if event.id == self.id_pause_all {
                return Some(TrayAction::PauseAll);
            } else if event.id == self.id_resume_all {
                return Some(TrayAction::ResumeAll);
            } else if event.id == self.id_quit {
                return Some(TrayAction::Quit);
            }
        }

        if let Ok(event) = TrayIconEvent::receiver().try_recv() {
            match event {
                TrayIconEvent::DoubleClick {
                    button: MouseButton::Left,
                    ..
                }
                | TrayIconEvent::Click {
                    button: MouseButton::Left,
                    ..
                } => return Some(TrayAction::Show),
                _ => {}
            }
        }

        None
    }
}
