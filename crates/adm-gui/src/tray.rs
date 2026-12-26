use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;

use adm_core::{DownloadManager, DownloadStatus, ManagedDownload};
use eframe::egui;
use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::icon::{generate_app_icon_rgba, generate_progress_tray_icon_rgba};
use crate::ui::format::format_speed;

/// Action emitted by the native system tray menu or icon click.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayAction {
    Show,
    ShowMini,
    PauseAll,
    ResumeAll,
    Quit,
}

/// Live aggregate download progress rendered in the tray icon, tooltip, and status menu row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayProgressSnapshot {
    pub active_count: usize,
    pub percent: Option<u8>,
    pub tooltip: String,
    pub menu_status: String,
}

/// Computes the tray percentage, tooltip (clamped for Win32 `szTip`), and top menu status label.
pub fn compute_tray_progress_snapshot(
    items: &[ManagedDownload],
    aggregate_speed_bps: f64,
) -> TrayProgressSnapshot {
    let active: Vec<&ManagedDownload> = items
        .iter()
        .filter(|i| i.status == DownloadStatus::Active)
        .collect();

    if active.is_empty() {
        return TrayProgressSnapshot {
            active_count: 0,
            percent: None,
            tooltip: "Arham Download Manager".into(),
            menu_status: "Idle — 0 active downloads".into(),
        };
    }

    let mut total_known = 0u64;
    let mut downloaded_known = 0u64;
    for item in &active {
        if let Some(total) = item.total_bytes {
            if total > 0 {
                total_known = total_known.saturating_add(total);
                downloaded_known =
                    downloaded_known.saturating_add(item.downloaded_bytes.min(total));
            }
        }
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
        let prefix = format!("Arham DM • {pct}% • {speed_str} — ");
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
        format!("Arham DM • {pct}% • {speed_str} ({} active)", active.len())
    };

    let menu_status = format!(
        "Downloading: {pct}%  •  {speed_str} ({} active)",
        active.len()
    );

    TrayProgressSnapshot {
        active_count: active.len(),
        percent: Some(pct),
        tooltip,
        menu_status,
    }
}

/// Immediately restores and brings a hidden or minimized native window to the foreground.
///
/// On Windows, `winit`'s `request_redraw` posts `WM_PAINT`, which Win32 never delivers to a
/// hidden (`!IsWindowVisible`) window. Restoring via Win32 `ShowWindow` directly from the tray
/// event callback guarantees `eframe`'s event loop resumes and processes viewport commands.
pub fn restore_native_window(hwnd: Option<isize>) {
    #[cfg(windows)]
    {
        if let Some(h) = hwnd.filter(|&v| v != 0) {
            const SW_SHOW: i32 = 5;
            const SW_RESTORE: i32 = 9;

            extern "system" {
                fn IsIconic(hwnd: isize) -> i32;
                fn ShowWindow(hwnd: isize, cmd_show: i32) -> i32;
                fn BringWindowToTop(hwnd: isize) -> i32;
                fn SetForegroundWindow(hwnd: isize) -> i32;
                fn InvalidateRect(hwnd: isize, rect: *const core::ffi::c_void, erase: i32) -> i32;
            }

            // Safety: `h` is the live Win32 HWND obtained from `eframe::CreationContext`
            // for this application's root window. All called user32 functions accept a valid
            // HWND and null rect pointer without transferring ownership.
            unsafe {
                let cmd = if IsIconic(h) != 0 {
                    SW_RESTORE
                } else {
                    SW_SHOW
                };
                ShowWindow(h, cmd);
                BringWindowToTop(h);
                SetForegroundWindow(h);
                InvalidateRect(h, std::ptr::null(), 0);
            }
        }
    }
    #[cfg(not(windows))]
    {
        let _ = hwnd;
    }
}

fn build_tray_and_menu(
    ctx: egui::Context,
    manager: DownloadManager,
    ipc_endpoint_path: PathBuf,
    native_hwnd: Option<isize>,
    action_tx: mpsc::Sender<TrayAction>,
    quit_requested: Arc<AtomicBool>,
) -> Option<(TrayIcon, MenuItem)> {
    let (rgba, width, height) = generate_app_icon_rgba();
    let icon = Icon::from_rgba(rgba, width, height).ok()?;

    let menu = Menu::new();
    let status_item = MenuItem::new("Idle — 0 active downloads", false, None);
    let show_mini_item = MenuItem::new("Show Download Progress", true, None);
    let show_item = MenuItem::new("Show Main Window", true, None);
    let pause_all_item = MenuItem::new("Pause All", true, None);
    let resume_all_item = MenuItem::new("Resume All", true, None);
    let quit_item = MenuItem::new("Quit", true, None);

    let id_show_mini = show_mini_item.id().clone();
    let id_show = show_item.id().clone();
    let id_pause_all = pause_all_item.id().clone();
    let id_resume_all = resume_all_item.id().clone();
    let id_quit = quit_item.id().clone();

    let _ = menu.append(&status_item);
    let _ = menu.append(&PredefinedMenuItem::separator());
    let _ = menu.append(&show_mini_item);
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

    let menu_tx = action_tx.clone();
    let menu_ctx = ctx.clone();
    let menu_quit_flag = Arc::clone(&quit_requested);
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == id_show_mini {
            restore_native_window(native_hwnd);
            let _ = menu_tx.send(TrayAction::ShowMini);
            menu_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            menu_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            menu_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            menu_ctx.request_repaint();
        } else if event.id == id_show {
            restore_native_window(native_hwnd);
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
                button_state: MouseButtonState::Up,
                ..
            } | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            }
        ) {
            restore_native_window(native_hwnd);
            let _ = icon_tx.send(TrayAction::Show);
            icon_ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            icon_ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            icon_ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            icon_ctx.request_repaint();
        }
    }));

    Some((tray, status_item))
}

fn apply_snapshot(
    tray: &TrayIcon,
    status_item: &MenuItem,
    snap: &TrayProgressSnapshot,
    accent_rgb: [u8; 3],
    last_tooltip: &mut String,
    last_menu_status: &mut String,
    last_icon_key: &mut Option<(u8, [u8; 3])>,
) {
    if *last_tooltip != snap.tooltip {
        let _ = tray.set_tooltip(Some(&snap.tooltip));
        last_tooltip.clone_from(&snap.tooltip);
    }
    if *last_menu_status != snap.menu_status {
        status_item.set_text(&snap.menu_status);
        last_menu_status.clone_from(&snap.menu_status);
    }
    let next_key = snap.percent.map(|p| (p, accent_rgb));
    if *last_icon_key != next_key {
        let (rgba, w, h) = match snap.percent {
            Some(pct) => generate_progress_tray_icon_rgba(pct, accent_rgb),
            None => generate_app_icon_rgba(),
        };
        if let Ok(icon) = Icon::from_rgba(rgba, w, h) {
            let _ = tray.set_icon(Some(icon));
        }
        *last_icon_key = next_key;
    }
}

/// Cross-platform system tray controller with live percentage icon/tooltip updates.
///
/// On Windows, the tray icon runs on a dedicated Win32 message-pump thread so percentage
/// updates and newly completed download wakes continue even while all UI windows are hidden.
pub struct TrayController {
    #[cfg(not(windows))]
    tray: TrayIcon,
    #[cfg(not(windows))]
    status_item: MenuItem,
    #[cfg(not(windows))]
    last_tooltip: String,
    #[cfg(not(windows))]
    last_menu_status: String,
    #[cfg(not(windows))]
    last_icon_key: Option<(u8, [u8; 3])>,
    #[cfg(windows)]
    stop_flag: Arc<AtomicBool>,
    #[cfg(windows)]
    accent_rgb: Arc<Mutex<[u8; 3]>>,
    action_rx: mpsc::Receiver<TrayAction>,
    quit_requested: Arc<AtomicBool>,
    native_hwnd: Option<isize>,
}

impl TrayController {
    /// Creates the system tray icon, menu, and live progress updater.
    /// Returns `None` if the OS session does not support tray icons.
    pub fn try_new(
        ctx: egui::Context,
        manager: DownloadManager,
        ipc_endpoint_path: PathBuf,
        native_hwnd: Option<isize>,
    ) -> Option<Self> {
        let (action_tx, action_rx) = mpsc::channel();
        let quit_requested = Arc::new(AtomicBool::new(false));

        #[cfg(windows)]
        {
            let stop_flag = Arc::new(AtomicBool::new(false));
            let accent_rgb = Arc::new(Mutex::new([56, 189, 248]));
            let (init_tx, init_rx) = mpsc::channel();

            let thread_stop = Arc::clone(&stop_flag);
            let thread_accent = Arc::clone(&accent_rgb);
            let thread_quit = Arc::clone(&quit_requested);
            let thread_ctx = ctx;
            let thread_manager = manager;

            std::thread::Builder::new()
                .name("adm-tray".into())
                .spawn(move || {
                    let Some((tray, status_item)) = build_tray_and_menu(
                        thread_ctx.clone(),
                        thread_manager.clone(),
                        ipc_endpoint_path,
                        native_hwnd,
                        action_tx,
                        thread_quit,
                    ) else {
                        let _ = init_tx.send(false);
                        return;
                    };
                    let _ = init_tx.send(true);

                    let mut last_tooltip = String::from("Arham Download Manager");
                    let mut last_menu_status = String::from("Idle — 0 active downloads");
                    let mut last_icon_key: Option<(u8, [u8; 3])> = None;
                    let mut known_completed: std::collections::HashSet<String> = thread_manager
                        .list_items()
                        .into_iter()
                        .filter(|i| i.status == DownloadStatus::Completed)
                        .map(|i| i.id)
                        .collect();

                    run_windows_tray_loop(
                        &tray,
                        &status_item,
                        &thread_manager,
                        &thread_ctx,
                        native_hwnd,
                        &thread_stop,
                        &thread_accent,
                        &mut last_tooltip,
                        &mut last_menu_status,
                        &mut last_icon_key,
                        &mut known_completed,
                    );
                    drop(tray);
                })
                .ok()?;

            if !init_rx
                .recv_timeout(Duration::from_secs(3))
                .unwrap_or(false)
            {
                return None;
            }

            Some(Self {
                stop_flag,
                accent_rgb,
                action_rx,
                quit_requested,
                native_hwnd,
            })
        }

        #[cfg(not(windows))]
        {
            let (tray, status_item) = build_tray_and_menu(
                ctx,
                manager,
                ipc_endpoint_path,
                native_hwnd,
                action_tx,
                Arc::clone(&quit_requested),
            )?;
            Some(Self {
                tray,
                status_item,
                last_tooltip: String::from("Arham Download Manager"),
                last_menu_status: String::from("Idle — 0 active downloads"),
                last_icon_key: None,
                action_rx,
                quit_requested,
                native_hwnd,
            })
        }
    }

    /// Updates live progress displayed in the tray icon, tooltip, and status menu item.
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
            let snap = compute_tray_progress_snapshot(items, aggregate_speed_bps);
            apply_snapshot(
                &self.tray,
                &self.status_item,
                &snap,
                accent_rgb,
                &mut self.last_tooltip,
                &mut self.last_menu_status,
                &mut self.last_icon_key,
            );
        }
    }

    /// Immediately restores and brings the main window to the foreground.
    pub fn restore_window(&self) {
        restore_native_window(self.native_hwnd);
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

#[cfg(windows)]
impl Drop for TrayController {
    fn drop(&mut self) {
        self.stop_flag.store(true, Ordering::SeqCst);
    }
}

#[cfg(windows)]
#[allow(clippy::too_many_arguments)]
fn run_windows_tray_loop(
    tray: &TrayIcon,
    status_item: &MenuItem,
    manager: &DownloadManager,
    ctx: &egui::Context,
    native_hwnd: Option<isize>,
    stop_flag: &AtomicBool,
    accent_rgb: &Mutex<[u8; 3]>,
    last_tooltip: &mut String,
    last_menu_status: &mut String,
    last_icon_key: &mut Option<(u8, [u8; 3])>,
    known_completed: &mut std::collections::HashSet<String>,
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
        // Safety: `Msg` matches Win32 `MSG` layout; waits up to 300ms for queued tray messages
        // and dispatches them on the thread that created `TrayIcon`.
        unsafe {
            MsgWaitForMultipleObjects(0, std::ptr::null(), 0, 300, QS_ALLINPUT);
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
        let snap = compute_tray_progress_snapshot(&items, speed);
        apply_snapshot(
            tray,
            status_item,
            &snap,
            accent,
            last_tooltip,
            last_menu_status,
            last_icon_key,
        );

        // If a download finishes while all windows are hidden in tray, wake the GUI so
        // the Download Complete popup surfaces immediately.
        known_completed.retain(|id| {
            items
                .iter()
                .any(|i| &i.id == id && i.status == DownloadStatus::Completed)
        });
        let mut newly_completed = false;
        for item in &items {
            if item.status == DownloadStatus::Completed && known_completed.insert(item.id.clone()) {
                newly_completed = true;
            }
        }
        if newly_completed {
            restore_native_window(native_hwnd);
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
            ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
            ctx.request_repaint();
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
    fn tray_snapshot_reports_idle_when_no_active_downloads() {
        let paused = sample_item("1", "a.zip", DownloadStatus::Paused, 50, Some(100));
        let snap = compute_tray_progress_snapshot(&[paused], 0.0);
        assert_eq!(snap.active_count, 0);
        assert_eq!(snap.percent, None);
        assert_eq!(snap.tooltip, "Arham Download Manager");
        assert!(snap.menu_status.starts_with("Idle"));
    }

    #[test]
    fn tray_snapshot_computes_single_and_multi_percentages_and_clamps_tooltip() {
        let long_name = format!("{}.zip", "very-long-archive-name-".repeat(8));
        let single = sample_item("1", &long_name, DownloadStatus::Active, 45, Some(100));
        let snap_one = compute_tray_progress_snapshot(&[single], 2.0 * 1024.0 * 1024.0);
        assert_eq!(snap_one.active_count, 1);
        assert_eq!(snap_one.percent, Some(45));
        assert!(snap_one.tooltip.contains("45%"));
        assert!(snap_one.tooltip.chars().count() <= 120);

        let a = sample_item("1", "a.zip", DownloadStatus::Active, 50, Some(100));
        let b = sample_item("2", "b.zip", DownloadStatus::Active, 150, Some(300));
        let snap_multi = compute_tray_progress_snapshot(&[a, b], 4.0 * 1024.0 * 1024.0);
        assert_eq!(snap_multi.active_count, 2);
        assert_eq!(snap_multi.percent, Some(50));
        assert!(snap_multi.tooltip.contains("2 active"));
        assert!(snap_multi.menu_status.contains("50%"));
    }
}
