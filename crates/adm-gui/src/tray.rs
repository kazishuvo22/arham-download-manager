use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use adm_core::{DownloadManager, DownloadStatus, ManagedDownload};
use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::icon::{generate_app_icon_rgba, generate_progress_tray_icon_rgba};
use crate::ui::format::format_speed;
use crate::ui::mini_window::{mini_viewport_id_for, MiniSharedState};

const MAIN_TRAY_ID: &str = "adm-main-tray";
const MINI_TRAY_ID: &str = "adm-mini-tray";

const MAIN_SHOW_ID: &str = "adm_main_show";
const MAIN_PAUSE_ID: &str = "adm_main_pause";
const MAIN_RESUME_ID: &str = "adm_main_resume";
const MAIN_QUIT_ID: &str = "adm_main_quit";

const MINI_SHOW_ALL_ID: &str = "adm_mini_show_all";
const MINI_SHOW_MAIN_ID: &str = "adm_mini_show_main";
const MINI_PAUSE_ALL_ID: &str = "adm_mini_pause_all";
const MINI_DL_PREFIX: &str = "adm_mini_dl:";

/// Action emitted by either the main system tray icon or the separate download progress tray icon.
#[derive(Debug, Clone, PartialEq)]
pub enum TrayAction {
    Show,
    ShowMini(String),
    ShowAllMini,
    ToggleMiniFlyout(Option<(f64, f64)>),
    PauseAll,
    ResumeAll,
    Quit,
}

/// One active download entry displayed in the separate mini tray menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MiniTrayDownloadEntry {
    pub id: String,
    pub label: String,
}

/// Live aggregate download progress rendered in the separate mini download tray icon.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MiniTraySnapshot {
    pub active_count: usize,
    pub percent: u8,
    pub tooltip: String,
    pub entries: Vec<MiniTrayDownloadEntry>,
}

/// Computes the snapshot for the separate mini download tray icon.
/// Returns `None` whenever no download is actively downloading (hides the mini tray icon).
pub fn compute_mini_tray_snapshot(
    items: &[ManagedDownload],
    aggregate_speed_bps: f64,
) -> Option<MiniTraySnapshot> {
    let active: Vec<&ManagedDownload> = items
        .iter()
        .filter(|i| i.status == DownloadStatus::Active)
        .collect();

    if active.is_empty() {
        return None;
    }

    let mut total_known = 0u64;
    let mut downloaded_known = 0u64;
    let mut entries = Vec::with_capacity(active.len());

    for item in &active {
        let item_label = if let Some(total) = item.total_bytes.filter(|&t| t > 0) {
            total_known = total_known.saturating_add(total);
            downloaded_known = downloaded_known.saturating_add(item.downloaded_bytes.min(total));
            let pct = ((item.downloaded_bytes as f64 / total as f64) * 100.0).clamp(0.0, 100.0);
            format!("{pct:.1}% — {}", truncate_middle(&item.filename, 36))
        } else {
            format!("Active — {}", truncate_middle(&item.filename, 36))
        };
        entries.push(MiniTrayDownloadEntry {
            id: item.id.clone(),
            label: item_label,
        });
    }

    let pct = if total_known > 0 {
        ((downloaded_known as f64 / total_known as f64) * 100.0)
            .round()
            .clamp(0.0, 100.0) as u8
    } else {
        0
    };
    let speed_str = format_speed(aggregate_speed_bps);

    let tooltip = if active.len() == 1 {
        let name = active[0].filename.trim();
        let prefix = format!("Downloading • {pct}% • {speed_str} — ");
        let max_name_chars = 120usize.saturating_sub(prefix.chars().count()).max(8);
        let short_name: String = if name.chars().count() > max_name_chars {
            let cut: String = name
                .chars()
                .take(max_name_chars.saturating_sub(3))
                .collect();
            format!("{cut}...")
        } else {
            name.to_string()
        };
        format!("{prefix}{short_name}")
    } else {
        format!(
            "Downloading • {pct}% • {speed_str} ({} active)",
            active.len()
        )
    };

    Some(MiniTraySnapshot {
        active_count: active.len(),
        percent: pct,
        tooltip,
        entries,
    })
}

fn truncate_middle(s: &str, max_chars: usize) -> String {
    let len = s.chars().count();
    if len <= max_chars || max_chars < 6 {
        return s.to_string();
    }
    let head = max_chars / 2 - 1;
    let tail = max_chars - head - 3;
    let prefix: String = s.chars().take(head).collect();
    let suffix: String = s.chars().skip(len - tail).collect();
    format!("{prefix}...{suffix}")
}

#[cfg(any(windows, test))]
fn is_offscreen_origin(x: i32, y: i32) -> bool {
    x < -10_000 || y < -10_000
}

#[cfg(any(windows, test))]
fn centered_origin(
    area_left: i32,
    area_top: i32,
    area_w: i32,
    area_h: i32,
    win_w: i32,
    win_h: i32,
) -> (i32, i32) {
    let x = area_left + ((area_w - win_w) / 2).max(0);
    let y = area_top + ((area_h - win_h) / 2).max(0);
    (x, y)
}

/// Immediately restores and brings a hidden or minimized native window to the foreground.
pub fn restore_native_window(hwnd: Option<isize>) {
    #[cfg(windows)]
    {
        if let Some(h) = hwnd.filter(|&v| v != 0) {
            const SW_SHOW: i32 = 5;
            const SW_RESTORE: i32 = 9;
            const SPI_GETWORKAREA: u32 = 0x0030;
            const SM_CXSCREEN: i32 = 0;
            const SM_CYSCREEN: i32 = 1;
            const HWND_TOPMOST: isize = -1;
            const HWND_NOTOPMOST: isize = -2;
            const SWP_NOSIZE: u32 = 0x0001;
            const SWP_NOMOVE: u32 = 0x0002;
            const SWP_NOZORDER: u32 = 0x0004;
            const SWP_NOACTIVATE: u32 = 0x0010;
            const SWP_SHOWWINDOW: u32 = 0x0040;

            #[repr(C)]
            #[derive(Default)]
            struct Rect {
                left: i32,
                top: i32,
                right: i32,
                bottom: i32,
            }

            extern "system" {
                fn IsIconic(hwnd: isize) -> i32;
                fn GetWindowRect(hwnd: isize, rect: *mut Rect) -> i32;
                fn SystemParametersInfoW(
                    action: u32,
                    param: u32,
                    pv_param: *mut Rect,
                    win_ini: u32,
                ) -> i32;
                fn GetSystemMetrics(index: i32) -> i32;
                fn SetWindowPos(
                    hwnd: isize,
                    insert_after: isize,
                    x: i32,
                    y: i32,
                    cx: i32,
                    cy: i32,
                    flags: u32,
                ) -> i32;
                fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
                fn BringWindowToTop(hwnd: isize) -> i32;
                fn SetForegroundWindow(hwnd: isize) -> i32;
                fn GetForegroundWindow() -> isize;
                fn GetWindowThreadProcessId(hwnd: isize, process_id: *mut u32) -> u32;
                fn GetCurrentThreadId() -> u32;
                fn AttachThreadInput(id_attach: u32, id_attach_to: u32, attach: i32) -> i32;
                fn InvalidateRect(hwnd: isize, rect: *const core::ffi::c_void, erase: i32) -> i32;
            }

            // Safety: `h` is the live Win32 HWND obtained for this application's window.
            unsafe {
                let mut win_rect = Rect::default();
                if GetWindowRect(h, &mut win_rect) != 0
                    && is_offscreen_origin(win_rect.left, win_rect.top)
                {
                    let win_w = (win_rect.right - win_rect.left).max(640);
                    let win_h = (win_rect.bottom - win_rect.top).max(420);
                    let mut work = Rect::default();
                    let (area_left, area_top, area_w, area_h) =
                        if SystemParametersInfoW(SPI_GETWORKAREA, 0, &mut work, 0) != 0 {
                            (
                                work.left,
                                work.top,
                                (work.right - work.left).max(win_w),
                                (work.bottom - work.top).max(win_h),
                            )
                        } else {
                            (
                                0,
                                0,
                                GetSystemMetrics(SM_CXSCREEN).max(win_w),
                                GetSystemMetrics(SM_CYSCREEN).max(win_h),
                            )
                        };
                    let (x, y) = centered_origin(area_left, area_top, area_w, area_h, win_w, win_h);
                    SetWindowPos(h, 0, x, y, 0, 0, SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE);
                }

                let cmd = if IsIconic(h) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                ShowWindow(h, cmd);
                // Pulse TOPMOST -> NOTOPMOST so the window lifts above other processes'
                // foreground windows even when Windows' foreground lock is active.
                SetWindowPos(
                    h,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                SetWindowPos(
                    h,
                    HWND_NOTOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_SHOWWINDOW,
                );
                BringWindowToTop(h);
                if SetForegroundWindow(h) == 0 {
                    let fg = GetForegroundWindow();
                    if fg != 0 && fg != h {
                        let fg_tid = GetWindowThreadProcessId(fg, std::ptr::null_mut());
                        let cur_tid = GetCurrentThreadId();
                        if fg_tid != 0 && fg_tid != cur_tid {
                            AttachThreadInput(cur_tid, fg_tid, 1);
                            BringWindowToTop(h);
                            SetForegroundWindow(h);
                            AttachThreadInput(cur_tid, fg_tid, 0);
                        }
                    }
                }
                InvalidateRect(h, std::ptr::null(), 0);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

/// Immediately hides a native window without altering focus.
pub fn hide_native_window(hwnd: Option<isize>) {
    #[cfg(windows)]
    {
        if let Some(h) = hwnd.filter(|&v| v != 0) {
            const SW_HIDE: i32 = 0;

            extern "system" {
                fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
            }

            // Safety: `h` is the live Win32 HWND obtained for this application's window.
            unsafe {
                ShowWindow(h, SW_HIDE);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

/// Returns whether a native window is currently visible according to the OS.
pub fn is_native_window_visible(hwnd: Option<isize>) -> bool {
    #[cfg(windows)]
    {
        if let Some(h) = hwnd.filter(|&v| v != 0) {
            extern "system" {
                fn IsWindowVisible(hwnd: isize) -> i32;
            }

            // Safety: `h` is the live Win32 HWND obtained for this application's window.
            return unsafe { IsWindowVisible(h) != 0 };
        }
        false
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
        true
    }
}

/// Wakes a hidden window's UI event loop so it runs a frame without showing or focusing it.
pub fn nudge_hidden_window_repaint(hwnd: Option<isize>) {
    #[cfg(windows)]
    {
        if let Some(h) = hwnd.filter(|&v| v != 0) {
            const WM_PAINT: u32 = 0x000F;

            extern "system" {
                fn PostMessageW(hwnd: isize, msg: u32, wparam: usize, lparam: isize) -> i32;
            }

            // Safety: `h` is the live Win32 HWND obtained for this application's window.
            unsafe {
                PostMessageW(h, WM_PAINT, 0, 0);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

struct MiniTrayHandle {
    tray: TrayIcon,
    #[cfg(target_os = "linux")]
    menu: Menu,
    #[cfg(target_os = "linux")]
    entry_items: Vec<MenuItem>,
    #[cfg(target_os = "linux")]
    last_entry_ids: Vec<String>,
    last_tooltip: String,
    last_icon_key: Option<(u8, [u8; 3])>,
}

fn sync_mini_tray(
    mini_handle: &mut Option<MiniTrayHandle>,
    mini_active_count: &AtomicUsize,
    snap: Option<&MiniTraySnapshot>,
    accent_rgb: [u8; 3],
) {
    let Some(snap) = snap else {
        mini_active_count.store(0, Ordering::Relaxed);
        *mini_handle = None;
        return;
    };

    mini_active_count.store(snap.active_count, Ordering::Relaxed);

    if mini_handle.is_none() {
        let (rgba, w, h) = generate_progress_tray_icon_rgba(snap.percent, accent_rgb);
        let Ok(icon) = Icon::from_rgba(rgba, w, h) else {
            return;
        };
        #[cfg(target_os = "linux")]
        let menu = Menu::new();
        #[cfg(target_os = "linux")]
        let builder = TrayIconBuilder::new()
            .with_id(MINI_TRAY_ID)
            .with_menu(Box::new(menu.clone()))
            .with_menu_on_left_click(true)
            .with_tooltip(&snap.tooltip)
            .with_icon(icon);
        #[cfg(not(target_os = "linux"))]
        let builder = TrayIconBuilder::new()
            .with_id(MINI_TRAY_ID)
            .with_menu_on_left_click(false)
            .with_tooltip(&snap.tooltip)
            .with_icon(icon);
        let Ok(tray) = builder.build() else {
            return;
        };
        *mini_handle = Some(MiniTrayHandle {
            tray,
            #[cfg(target_os = "linux")]
            menu,
            #[cfg(target_os = "linux")]
            entry_items: Vec::new(),
            #[cfg(target_os = "linux")]
            last_entry_ids: Vec::new(),
            last_tooltip: snap.tooltip.clone(),
            last_icon_key: Some((snap.percent, accent_rgb)),
        });
    }

    let Some(handle) = mini_handle.as_mut() else {
        return;
    };

    if handle.last_tooltip != snap.tooltip {
        let _ = handle.tray.set_tooltip(Some(&snap.tooltip));
        handle.last_tooltip.clone_from(&snap.tooltip);
    }

    let next_icon_key = Some((snap.percent, accent_rgb));
    if handle.last_icon_key != next_icon_key {
        let (rgba, w, h) = generate_progress_tray_icon_rgba(snap.percent, accent_rgb);
        if let Ok(icon) = Icon::from_rgba(rgba, w, h) {
            let _ = handle.tray.set_icon(Some(icon));
        }
        handle.last_icon_key = next_icon_key;
    }

    #[cfg(target_os = "linux")]
    {
        let next_ids: Vec<String> = snap.entries.iter().map(|e| e.id.clone()).collect();
        if handle.last_entry_ids == next_ids && !handle.entry_items.is_empty() {
            for (item, entry) in handle.entry_items.iter().zip(snap.entries.iter()) {
                item.set_text(&entry.label);
            }
        } else {
            while handle.menu.remove_at(0).is_some() {}
            handle.entry_items.clear();
            for entry in &snap.entries {
                let item = MenuItem::with_id(
                    format!("{MINI_DL_PREFIX}{}", entry.id),
                    &entry.label,
                    true,
                    None,
                );
                let _ = handle.menu.append(&item);
                handle.entry_items.push(item);
            }
            let _ = handle.menu.append(&PredefinedMenuItem::separator());
            if snap.active_count > 1 {
                let show_all = MenuItem::with_id(MINI_SHOW_ALL_ID, "Show All", true, None);
                let _ = handle.menu.append(&show_all);
            }
            let show_main = MenuItem::with_id(MINI_SHOW_MAIN_ID, "Show Main Window", true, None);
            let pause_all = MenuItem::with_id(MINI_PAUSE_ALL_ID, "Pause All", true, None);
            let _ = handle.menu.append(&show_main);
            let _ = handle.menu.append(&pause_all);
            handle.last_entry_ids = next_ids;
        }
    }
}

fn open_mini_from_tray(
    ctx: &egui::Context,
    manager: &DownloadManager,
    mini_shared: &Arc<Mutex<MiniSharedState>>,
    main_hwnd: Option<isize>,
    target_id: Option<String>,
    action_tx: &mpsc::Sender<TrayAction>,
) {
    let resolved_id = target_id.or_else(|| {
        let items = manager.list_items();
        items
            .iter()
            .find(|i| i.status == DownloadStatus::Active)
            .or_else(|| items.iter().find(|i| i.status != DownloadStatus::Completed))
            .map(|i| i.id.clone())
    });

    let Some(id) = resolved_id else {
        restore_native_window(main_hwnd);
        let _ = action_tx.send(TrayAction::Show);
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd_to(
            egui::ViewportId::ROOT,
            egui::ViewportCommand::Minimized(false),
        );
        ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
        return;
    };

    let mini_hwnd = if let Ok(mut s) = mini_shared.lock() {
        s.open_for(&id);
        s.hwnd_for(&id)
    } else {
        None
    };

    if let Some(h) = mini_hwnd {
        // Restore the deferred mini window directly without waking a hidden Main Window
        // or queuing a stale `ShowMini` action.
        restore_native_window(Some(h));
        let vp = mini_viewport_id_for(&id);
        ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Focus);
        ctx.request_repaint_of(vp);
    } else {
        let _ = action_tx.send(TrayAction::ShowMini(id));
        nudge_hidden_window_repaint(main_hwnd);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

fn open_all_mini_from_tray(
    ctx: &egui::Context,
    manager: &DownloadManager,
    mini_shared: &Arc<Mutex<MiniSharedState>>,
    main_hwnd: Option<isize>,
    action_tx: &mpsc::Sender<TrayAction>,
) {
    let active_ids: Vec<String> = manager
        .list_items()
        .into_iter()
        .filter(|i| i.status == DownloadStatus::Active)
        .map(|i| i.id)
        .collect();

    if active_ids.is_empty() {
        return;
    }

    let mut needs_root_create = false;
    for id in active_ids {
        let mini_hwnd = if let Ok(mut s) = mini_shared.lock() {
            s.open_for(&id);
            s.hwnd_for(&id)
        } else {
            None
        };

        if let Some(h) = mini_hwnd {
            restore_native_window(Some(h));
            let vp = mini_viewport_id_for(&id);
            ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Focus);
            ctx.request_repaint_of(vp);
        } else {
            needs_root_create = true;
        }
    }

    if needs_root_create {
        let _ = action_tx.send(TrayAction::ShowAllMini);
        nudge_hidden_window_repaint(main_hwnd);
        ctx.request_repaint_of(egui::ViewportId::ROOT);
    }
}

#[allow(clippy::too_many_arguments)]
fn build_main_tray_and_handlers(
    ctx: egui::Context,
    manager: DownloadManager,
    mini_shared: Arc<Mutex<MiniSharedState>>,
    ipc_endpoint_path: PathBuf,
    main_hwnd: Option<isize>,
    action_tx: mpsc::Sender<TrayAction>,
    quit_requested: Arc<AtomicBool>,
    mini_active_count: Arc<AtomicUsize>,
) -> Option<TrayIcon> {
    let (rgba, width, height) = generate_app_icon_rgba();
    let icon = Icon::from_rgba(rgba, width, height).ok()?;

    let menu = Menu::new();
    let show_item = MenuItem::with_id(MAIN_SHOW_ID, "Show Main Window", true, None);
    let pause_all_item = MenuItem::with_id(MAIN_PAUSE_ID, "Pause All", true, None);
    let resume_all_item = MenuItem::with_id(MAIN_RESUME_ID, "Resume All", true, None);
    let quit_item = MenuItem::with_id(MAIN_QUIT_ID, "Quit", true, None);

    let _ = menu.append(&show_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&pause_all_item);
    let _ = menu.append(&resume_all_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&quit_item);

    let tray = TrayIconBuilder::new()
        .with_id(MAIN_TRAY_ID)
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_tooltip("Arham Download Manager")
        .with_icon(icon)
        .build()
        .ok()?;

    let menu_tx = action_tx.clone();
    let menu_ctx = ctx.clone();
    let menu_manager = manager.clone();
    let menu_mini_shared = Arc::clone(&mini_shared);
    let menu_quit_flag = Arc::clone(&quit_requested);

    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        let id_str = event.id.as_ref();
        if id_str == MAIN_SHOW_ID || id_str == MINI_SHOW_MAIN_ID {
            restore_native_window(main_hwnd);
            let _ = menu_tx.send(TrayAction::Show);
            menu_ctx
                .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
            menu_ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
            menu_ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            menu_ctx.request_repaint_of(egui::ViewportId::ROOT);
        } else if id_str == MAIN_PAUSE_ID || id_str == MINI_PAUSE_ALL_ID {
            menu_manager.pause_all();
            let _ = menu_tx.send(TrayAction::PauseAll);
            nudge_hidden_window_repaint(main_hwnd);
            menu_ctx.request_repaint_of(egui::ViewportId::ROOT);
        } else if id_str == MAIN_RESUME_ID {
            menu_manager.resume_all();
            let _ = menu_tx.send(TrayAction::ResumeAll);
            nudge_hidden_window_repaint(main_hwnd);
            menu_ctx.request_repaint_of(egui::ViewportId::ROOT);
        } else if id_str == MAIN_QUIT_ID {
            menu_quit_flag.store(true, Ordering::SeqCst);
            menu_manager.pause_all();
            let _ = std::fs::remove_file(&ipc_endpoint_path);
            let _ = menu_tx.send(TrayAction::Quit);
            nudge_hidden_window_repaint(main_hwnd);
            menu_ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Close);
            menu_ctx.request_repaint_of(egui::ViewportId::ROOT);

            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(350));
                std::process::exit(0);
            });
        } else if id_str == MINI_SHOW_ALL_ID {
            open_all_mini_from_tray(
                &menu_ctx,
                &menu_manager,
                &menu_mini_shared,
                main_hwnd,
                &menu_tx,
            );
        } else if let Some(dl_id) = id_str.strip_prefix(MINI_DL_PREFIX) {
            open_mini_from_tray(
                &menu_ctx,
                &menu_manager,
                &menu_mini_shared,
                main_hwnd,
                Some(dl_id.to_string()),
                &menu_tx,
            );
        }
    }));

    let icon_tx = action_tx;
    let icon_ctx = ctx;
    let icon_manager = manager;
    let icon_mini_shared = mini_shared;
    TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
        let (tray_id, is_left, is_right, pos) = match event {
            TrayIconEvent::Click {
                id,
                position,
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } => (id, true, false, Some((position.x, position.y))),
            TrayIconEvent::Click {
                id,
                position,
                button: MouseButton::Right,
                button_state: MouseButtonState::Up,
                ..
            } => (id, false, true, Some((position.x, position.y))),
            TrayIconEvent::DoubleClick {
                id,
                position,
                button: MouseButton::Left,
                ..
            } => (id, true, false, Some((position.x, position.y))),
            _ => return,
        };
        if tray_id.as_ref() == MAIN_TRAY_ID && is_left {
            restore_native_window(main_hwnd);
            let _ = icon_tx.send(TrayAction::Show);
            icon_ctx
                .send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Visible(true));
            icon_ctx.send_viewport_cmd_to(
                egui::ViewportId::ROOT,
                egui::ViewportCommand::Minimized(false),
            );
            icon_ctx.send_viewport_cmd_to(egui::ViewportId::ROOT, egui::ViewportCommand::Focus);
            icon_ctx.request_repaint_of(egui::ViewportId::ROOT);
        } else if tray_id.as_ref() == MINI_TRAY_ID {
            let active_count = mini_active_count.load(Ordering::Relaxed);
            if is_left && active_count == 1 {
                open_mini_from_tray(
                    &icon_ctx,
                    &icon_manager,
                    &icon_mini_shared,
                    main_hwnd,
                    None,
                    &icon_tx,
                );
            } else if (is_left && active_count > 1) || (is_right && active_count >= 1) {
                let _ = icon_tx.send(TrayAction::ToggleMiniFlyout(pos));
                nudge_hidden_window_repaint(main_hwnd);
                icon_ctx.request_repaint_of(egui::ViewportId::ROOT);
            }
        }
    }));

    Some(tray)
}

/// Cross-platform system tray controller managing two separate tray icons:
/// - Main tray icon (always visible, standard logo, restores main window).
/// - Mini download tray icon (visible only while downloading, live percentage badge,
///   single click opens mini window directly or lists active downloads when > 1).
pub struct TrayController {
    #[cfg(not(windows))]
    _main_tray: TrayIcon,
    #[cfg(not(windows))]
    mini_tray: Option<MiniTrayHandle>,
    #[cfg(not(windows))]
    mini_active_count: Arc<AtomicUsize>,
    #[cfg(windows)]
    stop_flag: Arc<AtomicBool>,
    #[cfg(windows)]
    accent_rgb: Arc<Mutex<[u8; 3]>>,
    action_rx: mpsc::Receiver<TrayAction>,
    quit_requested: Arc<AtomicBool>,
}

impl TrayController {
    pub fn try_new(
        ctx: egui::Context,
        manager: DownloadManager,
        mini_shared: Arc<Mutex<MiniSharedState>>,
        ipc_endpoint_path: PathBuf,
        native_hwnd: Option<isize>,
        retry_on_boot: bool,
    ) -> Option<Self> {
        let (action_tx, action_rx) = mpsc::channel();
        let quit_requested = Arc::new(AtomicBool::new(false));
        let mini_active_count = Arc::new(AtomicUsize::new(0));

        #[cfg(windows)]
        {
            let stop_flag = Arc::new(AtomicBool::new(false));
            let accent_rgb = Arc::new(Mutex::new([56, 189, 248]));
            let (init_tx, init_rx) = mpsc::channel();

            let thread_stop = Arc::clone(&stop_flag);
            let thread_accent = Arc::clone(&accent_rgb);
            let thread_quit = Arc::clone(&quit_requested);
            let thread_active_count = Arc::clone(&mini_active_count);
            let thread_ctx = ctx;
            let thread_manager = manager;

            std::thread::Builder::new()
                .name("adm-tray".into())
                .spawn(move || {
                    let max_attempts = if retry_on_boot { 10 } else { 1 };
                    let mut main_tray_opt = None;
                    for attempt in 0..max_attempts {
                        if let Some(t) = build_main_tray_and_handlers(
                            thread_ctx.clone(),
                            thread_manager.clone(),
                            Arc::clone(&mini_shared),
                            ipc_endpoint_path.clone(),
                            native_hwnd,
                            action_tx.clone(),
                            Arc::clone(&thread_quit),
                            Arc::clone(&thread_active_count),
                        ) {
                            main_tray_opt = Some(t);
                            break;
                        }
                        if attempt + 1 < max_attempts {
                            std::thread::sleep(Duration::from_millis(500));
                        }
                    }
                    let Some(main_tray) = main_tray_opt else {
                        let _ = init_tx.send(false);
                        return;
                    };
                    let _ = init_tx.send(true);

                    let mut mini_handle: Option<MiniTrayHandle> = None;
                    let initial_items = thread_manager.list_items();
                    let mut known_completed: std::collections::HashSet<String> = initial_items
                        .iter()
                        .filter(|i| i.status == DownloadStatus::Completed)
                        .map(|i| i.id.clone())
                        .collect();
                    let mut known_active: std::collections::HashSet<String> = initial_items
                        .iter()
                        .filter(|i| i.status == DownloadStatus::Active)
                        .map(|i| i.id.clone())
                        .collect();

                    run_windows_tray_loop(
                        &mut mini_handle,
                        &thread_active_count,
                        &thread_manager,
                        &thread_ctx,
                        native_hwnd,
                        &thread_stop,
                        &thread_accent,
                        &mut known_completed,
                        &mut known_active,
                    );
                    drop(mini_handle);
                    drop(main_tray);
                })
                .ok()?;

            let timeout = if retry_on_boot {
                Duration::from_secs(8)
            } else {
                Duration::from_secs(3)
            };
            if !init_rx.recv_timeout(timeout).unwrap_or(false) {
                return None;
            }

            Some(Self {
                stop_flag,
                accent_rgb,
                action_rx,
                quit_requested,
            })
        }

        #[cfg(not(windows))]
        {
            let _ = retry_on_boot;
            let main_tray = build_main_tray_and_handlers(
                ctx,
                manager,
                mini_shared,
                ipc_endpoint_path,
                native_hwnd,
                action_tx,
                Arc::clone(&quit_requested),
                Arc::clone(&mini_active_count),
            )?;
            Some(Self {
                _main_tray: main_tray,
                mini_tray: None,
                mini_active_count,
                action_rx,
                quit_requested,
            })
        }
    }

    pub fn sync_progress(
        &mut self,
        items: &[ManagedDownload],
        aggregate_speed_bps: f64,
        accent_rgb: [u8; 3],
    ) {
        #[cfg(windows)]
        {
            let _ = (items, aggregate_speed_bps);
            if let Ok(mut guard) = self.accent_rgb.lock() {
                *guard = accent_rgb;
            }
        }
        #[cfg(not(windows))]
        {
            let snap = compute_mini_tray_snapshot(items, aggregate_speed_bps);
            sync_mini_tray(
                &mut self.mini_tray,
                &self.mini_active_count,
                snap.as_ref(),
                accent_rgb,
            );
        }
    }

    pub fn quit_requested(&self) -> bool {
        self.quit_requested.load(Ordering::SeqCst)
    }

    pub fn poll(&self) -> Option<TrayAction> {
        self.action_rx.try_recv().ok()
    }
}

#[cfg(windows)]
impl Drop for TrayController {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn run_windows_tray_loop(
    mini_handle: &mut Option<MiniTrayHandle>,
    mini_active_count: &AtomicUsize,
    manager: &DownloadManager,
    ctx: &egui::Context,
    native_hwnd: Option<isize>,
    stop_flag: &AtomicBool,
    accent_rgb: &Mutex<[u8; 3]>,
    known_completed: &mut std::collections::HashSet<String>,
    known_active: &mut std::collections::HashSet<String>,
) {
    #[repr(C)]
    struct Msg {
        hwnd: isize,
        message: u32,
        wparam: usize,
        lparam: isize,
        time: u32,
        pt_x: i32,
        pt_y: i32,
    }

    const QS_ALLINPUT: u32 = 0x04FF;
    const PM_REMOVE: u32 = 0x0001;

    extern "system" {
        fn MsgWaitForMultipleObjects(
            count: u32,
            handles: *const isize,
            wait_all: i32,
            milliseconds: u32,
            wake_mask: u32,
        ) -> u32;
        fn PeekMessageW(
            msg: *mut Msg,
            hwnd: isize,
            filter_min: u32,
            filter_max: u32,
            remove_msg: u32,
        ) -> i32;
        fn TranslateMessage(msg: *const Msg) -> i32;
        fn DispatchMessageW(msg: *const Msg) -> isize;
    }

    while !stop_flag.load(Ordering::Relaxed) {
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 250, QS_ALLINPUT);
            let mut msg = std::mem::zeroed::<Msg>();
            while PeekMessageW(&mut msg, 0, 0, 0, PM_REMOVE) != 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }

        if stop_flag.load(Ordering::Relaxed) {
            break;
        }

        let items = manager.list_items();
        let speed = manager.aggregate_speed_bps();
        let accent = accent_rgb.lock().map(|g| *g).unwrap_or([56, 189, 248]);
        let snap = compute_mini_tray_snapshot(&items, speed);
        sync_mini_tray(mini_handle, mini_active_count, snap.as_ref(), accent);

        known_completed.retain(|id| {
            items
                .iter()
                .any(|i| &i.id == id && i.status == DownloadStatus::Completed)
        });
        known_active.retain(|id| {
            items
                .iter()
                .any(|i| &i.id == id && i.status == DownloadStatus::Active)
        });
        let mut newly_completed = false;
        let mut newly_active = false;
        for item in &items {
            if item.status == DownloadStatus::Completed && known_completed.insert(item.id.clone()) {
                newly_completed = true;
            }
            if item.status == DownloadStatus::Active && known_active.insert(item.id.clone()) {
                newly_active = true;
            }
        }
        if newly_completed || newly_active {
            // Wake the hidden UI loop without showing Main Window; `AdmApp::update` opens an
            // independent completion window or mini progress window without waking Main Window.
            nudge_hidden_window_repaint(native_hwnd);
            ctx.request_repaint_of(egui::ViewportId::ROOT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use adm_core::FileCategory;

    fn sample_item(
        id: &str,
        filename: &str,
        status: DownloadStatus,
        downloaded: u64,
        total: Option<u64>,
    ) -> ManagedDownload {
        ManagedDownload {
            id: id.into(),
            url: "https://example.com/file".into(),
            filename: filename.into(),
            file_path: PathBuf::from(filename),
            category: FileCategory::Other,
            status,
            total_bytes: total,
            downloaded_bytes: downloaded,
            speed_bps: 2.0 * 1024.0 * 1024.0,
            eta_secs: Some(10.0),
            active_connections: 4,
            error_message: None,
            segments: Vec::new(),
            speed_history: Vec::new(),
            created_at: 0,
        }
    }

    #[test]
    fn mini_tray_snapshot_is_none_when_no_active_downloads() {
        let paused = sample_item("1", "a.zip", DownloadStatus::Paused, 50, Some(100));
        let done = sample_item("2", "b.zip", DownloadStatus::Completed, 100, Some(100));
        assert!(compute_mini_tray_snapshot(&[paused, done], 0.0).is_none());
    }

    #[test]
    fn mini_tray_snapshot_lists_entries_and_clamps_tooltip() {
        let long_name = format!("{}.zip", "very-long-archive-name-".repeat(8));
        let single = sample_item("1", &long_name, DownloadStatus::Active, 45, Some(100));
        let snap_one = compute_mini_tray_snapshot(&[single], 2.0 * 1024.0 * 1024.0)
            .expect("single active snapshot");
        assert_eq!(snap_one.active_count, 1);
        assert_eq!(snap_one.percent, 45);
        assert_eq!(snap_one.entries.len(), 1);
        assert!(snap_one.entries[0].label.contains("45.0%"));
        assert!(snap_one.tooltip.chars().count() <= 120);

        let a = sample_item("1", "alpha.zip", DownloadStatus::Active, 50, Some(100));
        let b = sample_item("2", "beta.iso", DownloadStatus::Active, 150, Some(300));
        let snap_multi = compute_mini_tray_snapshot(&[a, b], 4.0 * 1024.0 * 1024.0)
            .expect("multi active snapshot");
        assert_eq!(snap_multi.active_count, 2);
        assert_eq!(snap_multi.percent, 50);
        assert_eq!(snap_multi.entries.len(), 2);
        assert!(snap_multi.entries[0].label.contains("alpha.zip"));
        assert!(snap_multi.entries[0].label.contains("50.0%"));
        assert!(snap_multi.entries[1].label.contains("beta.iso"));
        assert!(snap_multi.entries[1].label.contains("50.0%"));
        assert!(snap_multi.tooltip.contains("2 active"));
    }

    #[test]
    fn native_window_helpers_handle_none_hwnd() {
        hide_native_window(None);
        nudge_hidden_window_repaint(None);
        #[cfg(windows)]
        assert!(!is_native_window_visible(None));
        #[cfg(not(windows))]
        assert!(is_native_window_visible(None));
    }

    #[test]
    fn offscreen_and_centered_origin_helpers_work() {
        assert!(is_offscreen_origin(-32000, -32000));
        assert!(is_offscreen_origin(-32000, 100));
        assert!(is_offscreen_origin(100, -32000));
        assert!(!is_offscreen_origin(0, 0));
        assert!(!is_offscreen_origin(120, 80));

        assert_eq!(centered_origin(0, 0, 1920, 1040, 1140, 700), (390, 170));
        assert_eq!(centered_origin(100, 40, 800, 600, 1140, 700), (100, 40));
    }
}
