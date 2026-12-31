use std::collections::{BTreeSet, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use adm_core::browser::{
    locate_extension_dir, open_browser_extensions_page, register_firefox_extension, scan_browsers,
    BrowserKind,
};
use adm_core::probe::extract_filename;
use adm_core::{
    apply_downloaded_update, check_for_update, default_ipc_endpoint_path,
    download_and_verify_update, probe_url, ApplyOutcome, CompletedDuplicatePrompt, DownloadConfig,
    DownloadEngine, DownloadManager, DuplicateMatch, FileCategory, IncomingDownload, IpcServer,
    ReleaseUpdate, ResumeFailureEvent,
};
use eframe::egui;
use tokio::runtime::Runtime;
use tokio::sync::mpsc as tokio_mpsc;

use crate::clipboard::ClipboardWatcher;
use crate::icon::generate_app_icon_rgba;
use crate::prefs::{AppearanceSettings, GuiPrefs, TableColumnWidths};
use crate::theme::{apply_theme, Palette, ThemeMode};
use crate::tray::{TrayAction, TrayController};
use crate::ui::complete_window::{
    self, complete_viewport_id_for, CompleteSharedState, CompletedNotification,
};
use crate::ui::dashboard::{self, RowAction};
use crate::ui::dialogs::{
    self, AddUrlAction, AddUrlDialog, BatchDialog, ExtensionSetupAction, ExtensionSetupDialog,
    RemoveConfirmAction, RemoveConfirmDialog, UpdateDialog, UpdateDialogAction, UpdateDialogState,
};
use crate::ui::duplicate_window::{
    self, duplicate_viewport_id_for, DuplicateCompletedEvent, DuplicateSharedState,
};
use crate::ui::format::{open_containing_folder, open_file};
use crate::ui::incoming_window::{
    self, incoming_viewport_id_for, IncomingCompletedEvent, IncomingSharedState,
};
use crate::ui::inspector::{self, InspectorAction};
use crate::ui::mini_window::{self, mini_viewport_id_for, MiniSharedState};
use crate::ui::settings::{self, SettingsAction, SettingsDialog, SettingsTab};
use crate::ui::tray_flyout::{self, tray_flyout_viewport_id, TrayFlyoutAction, TrayFlyoutState};
use crate::ui::{sidebar, toolbar};

/// High-level download status filter shown in the left sidebar.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusFilter {
    All,
    Active,
    Queued,
    Paused,
    Completed,
    Failed,
}

type UpdateCheckMsg = (bool, Result<Option<ReleaseUpdate>, String>);

enum UpdateDownloadMsg {
    Progress { downloaded: u64, total: u64 },
    Verifying,
    Applying,
    Applied(ApplyOutcome),
    Failed(String),
}

/// Main native desktop application state.
pub struct AdmApp {
    pub rt: Runtime,
    pub manager: DownloadManager,
    pub system_default_download_dir: PathBuf,
    pub default_download_dir: PathBuf,
    pub selected_ids: BTreeSet<String>,
    pub primary_selected_id: Option<String>,
    known_completed_ids: HashSet<String>,
    known_active_ids: HashSet<String>,
    complete_shared: Arc<Mutex<CompleteSharedState>>,
    flyout_shared: Arc<Mutex<TrayFlyoutState>>,
    incoming_shared: Arc<Mutex<IncomingSharedState>>,
    pending_focus_incoming_ids: Vec<u64>,
    duplicate_shared: Arc<Mutex<DuplicateSharedState>>,
    pending_focus_duplicate_ids: Vec<u64>,
    app_icon: Arc<egui::IconData>,
    main_hwnd: Option<isize>,
    pub mini_shared: Arc<Mutex<MiniSharedState>>,
    mini_slot_order: Vec<String>,
    pub show_mini_progress_window: bool,
    pub status_filter: StatusFilter,
    pub category_filter: FileCategory,
    pub search_query: String,
    pub theme_mode: ThemeMode,
    pub appearance: AppearanceSettings,
    pub table_columns: TableColumnWidths,
    pub add_dialog: AddUrlDialog,
    pub batch_dialog: BatchDialog,
    pub settings_dialog: SettingsDialog,
    pub extension_dialog: ExtensionSetupDialog,
    pub remove_dialog: RemoveConfirmDialog,
    pub dismiss_extension_prompt: bool,
    pub confirm_remove: bool,
    pub remove_delete_file: bool,
    pub prompt_on_incoming_link: bool,
    prompt_on_incoming_flag: Arc<AtomicBool>,
    pub auto_check_updates: bool,
    pub skipped_update_version: Option<String>,
    pub update_dialog: UpdateDialog,
    update_check_rx: Option<mpsc::Receiver<UpdateCheckMsg>>,
    update_progress_rx: Option<mpsc::Receiver<UpdateDownloadMsg>>,
    pub status_toast: Option<String>,
    pub inspector_speed_input: String,
    pub clipboard: ClipboardWatcher,
    pub tray: Option<TrayController>,
    pub minimize_to_tray: bool,
    pub auto_start: bool,
    pub ipc_server: Option<IpcServer>,
    ipc_notify_rx: tokio_mpsc::UnboundedReceiver<String>,
    ipc_incoming_rx: tokio_mpsc::UnboundedReceiver<IncomingDownload>,
    ipc_focus_rx: tokio_mpsc::UnboundedReceiver<()>,
    hidden_kick_pending: Arc<AtomicBool>,
    main_hidden_in_tray: bool,
    startup_hide_frames: u8,
    needs_recenter_on_show: bool,
    quitting: bool,
}

impl AdmApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rt: Runtime,
        manager: DownloadManager,
        default_download_dir: PathBuf,
        initial_url: Option<String>,
        start_minimized: bool,
    ) -> Self {
        let system_default_download_dir = default_download_dir.clone();
        let prefs = GuiPrefs::load_or_default(default_download_dir);
        let default_download_dir = prefs.download_dir.clone();
        let appearance = prefs.appearance.sanitized();
        let theme_mode = appearance.theme_mode;
        apply_theme(&cc.egui_ctx, &appearance);
        manager.set_default_connections(prefs.default_connections);
        manager.set_max_concurrent(prefs.max_concurrent);
        manager.set_global_speed_limit(prefs.global_speed_limit_bps);
        let default_conns = manager.default_connections();
        let max_concurrent = manager.max_concurrent();
        let global_limit = manager.global_speed_limit();
        let ipc_endpoint_path = default_ipc_endpoint_path();
        let native_hwnd = extract_native_hwnd(cc);
        let initial_pal = Palette::from_appearance(&appearance);
        let mini_shared = Arc::new(Mutex::new(MiniSharedState::new(initial_pal)));
        let complete_shared = Arc::new(Mutex::new(CompleteSharedState::new(initial_pal)));
        let flyout_shared = Arc::new(Mutex::new(TrayFlyoutState::new(initial_pal)));
        let incoming_shared = Arc::new(Mutex::new(IncomingSharedState::new(initial_pal)));
        let duplicate_shared = Arc::new(Mutex::new(DuplicateSharedState::new(initial_pal)));
        let tray = TrayController::try_new(
            cc.egui_ctx.clone(),
            manager.clone(),
            Arc::clone(&mini_shared),
            ipc_endpoint_path.clone(),
            native_hwnd,
            start_minimized,
        );
        let minimize_to_tray = prefs.minimize_to_tray && tray.is_some();
        let auto_start = adm_core::is_autostart_enabled();
        if auto_start {
            // Keep the registered executable path fresh after app updates or moves.
            let _ = adm_core::set_autostart(true, None);
        }
        let hidden_on_start = start_minimized && tray.is_some();
        let needs_recenter_on_show = hidden_on_start;
        if start_minimized && tray.is_none() {
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::OuterPosition(egui::pos2(
                    120.0, 80.0,
                )));
            cc.egui_ctx
                .send_viewport_cmd(egui::ViewportCommand::Visible(true));
            crate::tray::restore_native_window(native_hwnd);
        }
        let (icon_rgba, icon_w, icon_h) = generate_app_icon_rgba();
        let app_icon = Arc::new(egui::IconData {
            rgba: icon_rgba,
            width: icon_w,
            height: icon_h,
        });
        let prompt_on_incoming_link = prefs.prompt_on_incoming_link;
        let prompt_on_incoming_flag = Arc::new(AtomicBool::new(prompt_on_incoming_link));
        let settings_prefs = GuiPrefs {
            download_dir: default_download_dir.clone(),
            default_connections: default_conns,
            max_concurrent,
            global_speed_limit_bps: global_limit,
            clipboard_watch: prefs.clipboard_watch,
            minimize_to_tray,
            auto_start,
            dismiss_extension_prompt: prefs.dismiss_extension_prompt,
            confirm_remove: prefs.confirm_remove,
            remove_delete_file: prefs.remove_delete_file,
            prompt_on_incoming_link,
            show_mini_progress_window: prefs.show_mini_progress_window,
            auto_check_updates: prefs.auto_check_updates,
            skipped_update_version: prefs.skipped_update_version.clone(),
            appearance: appearance.clone(),
            table_columns: prefs.table_columns.sanitized(),
        };
        let (ipc_notify_tx, ipc_notify_rx) = tokio_mpsc::unbounded_channel();
        let (ipc_incoming_tx, ipc_incoming_rx) = tokio_mpsc::unbounded_channel();
        let (ipc_focus_tx, ipc_focus_rx) = tokio_mpsc::unbounded_channel();
        let wake_ctx = cc.egui_ctx.clone();
        let on_wake: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            crate::tray::nudge_hidden_window_repaint(native_hwnd);
            wake_ctx.request_repaint();
        });
        let ipc_server = IpcServer::start_with_focus(
            manager.clone(),
            default_download_dir.clone(),
            ipc_endpoint_path,
            rt.handle(),
            Some(ipc_notify_tx),
            Some(ipc_incoming_tx),
            Some(Arc::clone(&prompt_on_incoming_flag)),
            Some(ipc_focus_tx),
            Some(on_wake),
        )
        .ok();

        let browsers = scan_browsers();
        let ext_dir = locate_extension_dir();
        let missing_any = browsers
            .iter()
            .any(|b| b.installed && !b.extension_installed);
        let mut extension_dialog = ExtensionSetupDialog::new(browsers, ext_dir.clone());
        if !hidden_on_start && !prefs.dismiss_extension_prompt && missing_any {
            extension_dialog.open = true;
        }
        sync_native_host_background(ext_dir);

        let known_completed_ids: HashSet<String> = manager
            .list_items()
            .into_iter()
            .filter(|i| i.status == adm_core::DownloadStatus::Completed)
            .map(|i| i.id)
            .collect();

        let mut app = Self {
            rt,
            manager,
            system_default_download_dir,
            default_download_dir: default_download_dir.clone(),
            selected_ids: BTreeSet::new(),
            primary_selected_id: None,
            known_completed_ids,
            complete_shared,
            flyout_shared,
            incoming_shared,
            pending_focus_incoming_ids: Vec::new(),
            duplicate_shared,
            pending_focus_duplicate_ids: Vec::new(),
            status_filter: StatusFilter::All,
            category_filter: FileCategory::All,
            search_query: String::new(),
            theme_mode,
            appearance,
            table_columns: prefs.table_columns.sanitized(),
            add_dialog: AddUrlDialog::new(default_download_dir.clone(), default_conns),
            batch_dialog: BatchDialog::new(default_download_dir, default_conns),
            settings_dialog: SettingsDialog::new(&settings_prefs),
            extension_dialog,
            remove_dialog: RemoveConfirmDialog::default(),
            dismiss_extension_prompt: prefs.dismiss_extension_prompt,
            confirm_remove: prefs.confirm_remove,
            remove_delete_file: prefs.remove_delete_file,
            prompt_on_incoming_link,
            prompt_on_incoming_flag,
            show_mini_progress_window: prefs.show_mini_progress_window,
            known_active_ids: HashSet::new(),
            app_icon,
            main_hwnd: native_hwnd,
            mini_shared,
            mini_slot_order: Vec::new(),
            auto_check_updates: prefs.auto_check_updates,
            skipped_update_version: prefs.skipped_update_version,
            update_dialog: UpdateDialog::default(),
            update_check_rx: None,
            update_progress_rx: None,
            status_toast: None,
            inspector_speed_input: "0".into(),
            clipboard: ClipboardWatcher::new(prefs.clipboard_watch),
            tray,
            minimize_to_tray,
            auto_start,
            ipc_server,
            ipc_notify_rx,
            ipc_incoming_rx,
            ipc_focus_rx,
            hidden_kick_pending: Arc::new(AtomicBool::new(false)),
            main_hidden_in_tray: hidden_on_start,
            startup_hide_frames: if hidden_on_start { 2 } else { 0 },
            needs_recenter_on_show,
            quitting: false,
        };

        if let Some(url) = initial_url {
            let filename = extract_filename(None, &url);
            let cfg = DownloadConfig {
                max_connections: default_conns,
                ..Default::default()
            };
            app.queue_incoming_link(
                &cc.egui_ctx,
                IncomingDownload {
                    url,
                    filename,
                    output_dir: app.default_download_dir.clone(),
                    config: cfg,
                },
                "Link",
            );
        }

        if app.auto_check_updates {
            app.start_update_check(&cc.egui_ctx, false);
        }

        app
    }

    fn start_update_check(&mut self, ctx: &egui::Context, is_manual: bool) {
        if self.update_check_rx.is_some() {
            return;
        }
        let (tx, rx) = mpsc::channel();
        self.update_check_rx = Some(rx);
        let wake_ctx = ctx.clone();
        let hwnd = self.main_hwnd;
        self.rt.spawn(async move {
            let result = check_for_update().await;
            let _ = tx.send((is_manual, result));
            crate::tray::nudge_hidden_window_repaint(hwnd);
            wake_ctx.request_repaint();
        });
    }

    fn start_update_download(&mut self, update: ReleaseUpdate) {
        let total = update.asset_size;
        self.update_dialog.state = UpdateDialogState::Downloading {
            downloaded: 0,
            total,
            status: "Downloading update package...".into(),
        };
        let (tx, rx) = mpsc::channel();
        self.update_progress_rx = Some(rx);
        let update_dir = std::env::temp_dir().join("arham-download-manager-update");
        let current_exe = std::env::current_exe().unwrap_or_else(|_| PathBuf::from("adm-gui.exe"));

        self.rt.spawn(async move {
            let tx_prog = tx.clone();
            let dl_res = download_and_verify_update(&update, &update_dir, move |done, tot| {
                let _ = tx_prog.send(UpdateDownloadMsg::Progress {
                    downloaded: done,
                    total: tot,
                });
            })
            .await;

            match dl_res {
                Ok(path) => {
                    let _ = tx.send(UpdateDownloadMsg::Verifying);
                    let _ = tx.send(UpdateDownloadMsg::Applying);
                    match apply_downloaded_update(&path, &current_exe) {
                        Ok(outcome) => {
                            let _ = tx.send(UpdateDownloadMsg::Applied(outcome));
                        }
                        Err(e) => {
                            let _ = tx.send(UpdateDownloadMsg::Failed(e));
                        }
                    }
                }
                Err(e) => {
                    let _ = tx.send(UpdateDownloadMsg::Failed(e));
                }
            }
        });
    }

    fn queue_incoming_link(
        &mut self,
        ctx: &egui::Context,
        incoming: IncomingDownload,
        source_label: &str,
    ) {
        let (tx, rx) = mpsc::channel();
        let probe_url_str = incoming.url.clone();
        let probe_headers = incoming.config.headers.clone();
        let probe_cfg = incoming.config.clone();
        let speed_limit = if incoming.config.speed_limit_bps == 0 {
            "0".into()
        } else {
            format!("{}", incoming.config.speed_limit_bps)
        };
        let prompt_id = if let Ok(mut s) = self.incoming_shared.lock() {
            let (pid, _slot_idx) = s.open(
                incoming.url,
                incoming.filename,
                incoming.output_dir.to_string_lossy().into_owned(),
                incoming.config.max_connections,
                speed_limit,
                source_label.into(),
                incoming.config,
                Some(rx),
            );
            self.pending_focus_incoming_ids.push(pid);
            Some(pid)
        } else {
            None
        };

        let wake_ctx = ctx.clone();
        let hwnd = self.main_hwnd;
        self.rt.spawn(async move {
            let res = match DownloadEngine::build_client(&probe_cfg) {
                Ok(client) => probe_url(&client, &probe_url_str, &probe_headers)
                    .await
                    .map_err(|e| e.to_string()),
                Err(e) => Err(e.to_string()),
            };
            let _ = tx.send(res);
            crate::tray::nudge_hidden_window_repaint(hwnd);
            if let Some(pid) = prompt_id {
                wake_ctx.request_repaint_of(incoming_viewport_id_for(pid));
            }
            wake_ctx.request_repaint_of(egui::ViewportId::ROOT);
        });
    }

    fn current_prefs(&self) -> GuiPrefs {
        GuiPrefs {
            download_dir: self.default_download_dir.clone(),
            default_connections: self.manager.default_connections(),
            max_concurrent: self.manager.max_concurrent(),
            global_speed_limit_bps: self.manager.global_speed_limit(),
            clipboard_watch: self.clipboard.enabled,
            minimize_to_tray: self.minimize_to_tray,
            auto_start: self.auto_start,
            dismiss_extension_prompt: self.dismiss_extension_prompt,
            confirm_remove: self.confirm_remove,
            remove_delete_file: self.remove_delete_file,
            prompt_on_incoming_link: self.prompt_on_incoming_link,
            show_mini_progress_window: self.show_mini_progress_window,
            auto_check_updates: self.auto_check_updates,
            skipped_update_version: self.skipped_update_version.clone(),
            appearance: self.appearance.sanitized(),
            table_columns: self.table_columns.sanitized(),
        }
    }

    fn persist_prefs(&self) {
        let _ = self.current_prefs().save();
    }

    fn open_settings_tab(&mut self, tab: SettingsTab) {
        self.auto_start = adm_core::is_autostart_enabled();
        let prefs = self.current_prefs();
        self.settings_dialog.sync_from_prefs(&prefs);
        self.settings_dialog.tab = tab;
        self.settings_dialog.open = true;
    }

    fn select_single(&mut self, id: String) {
        self.selected_ids.clear();
        self.selected_ids.insert(id.clone());
        self.primary_selected_id = Some(id);
    }

    fn selected_ids_vec(&self) -> Vec<String> {
        self.selected_ids.iter().cloned().collect()
    }

    fn request_remove_many(&mut self, ids: Vec<String>, items: &[adm_core::ManagedDownload]) {
        if ids.is_empty() {
            return;
        }
        if !self.confirm_remove {
            self.execute_remove_many(&ids, self.remove_delete_file);
            return;
        }
        let mut filenames = Vec::with_capacity(ids.len());
        let mut file_paths = Vec::with_capacity(ids.len());
        for id in &ids {
            if let Some(item) = items.iter().find(|i| &i.id == id) {
                filenames.push(item.filename.clone());
                file_paths.push(item.file_path.clone());
            } else {
                filenames.push(id.clone());
                file_paths.push(PathBuf::new());
            }
        }
        self.remove_dialog
            .open_for_many(ids, filenames, file_paths, self.remove_delete_file);
    }

    fn execute_remove_many(&mut self, ids: &[String], delete_from_disk: bool) {
        for id in ids {
            self.selected_ids.remove(id);
            if self.primary_selected_id.as_deref() == Some(id.as_str()) {
                self.primary_selected_id = self.selected_ids.iter().next().cloned();
            }
            self.known_completed_ids.remove(id);
            if let Ok(mut s) = self.complete_shared.lock() {
                s.dismiss(id);
            }
            let _ = self.manager.remove(id, delete_from_disk);
        }
        let count = ids.len();
        self.status_toast = Some(match (delete_from_disk, count == 1) {
            (true, true) => "Removed download and deleted file from disk".into(),
            (true, false) => format!("Removed {count} downloads and deleted files from disk"),
            (false, true) => "Removed download from list".into(),
            (false, false) => format!("Removed {count} downloads from list"),
        });
    }

    fn copy_to_clipboard(&mut self, text: &str) {
        if let Ok(mut cb) = arboard::Clipboard::new() {
            let _ = cb.set_text(text.to_string());
            self.status_toast = Some("Copied URL to clipboard".into());
        }
    }

    fn open_mini_window(&mut self, ctx: &egui::Context, id: String) {
        let pal = Palette::from_appearance(&self.appearance);
        let mini_hwnd = if let Ok(mut s) = self.mini_shared.lock() {
            s.palette = pal;
            s.open_for(&id);
            s.hwnd_for(&id)
        } else {
            None
        };
        if !self.mini_slot_order.contains(&id) {
            self.mini_slot_order.push(id.clone());
        }
        let slot_index = self
            .mini_slot_order
            .iter()
            .position(|x| x == &id)
            .unwrap_or(0);
        mini_window::ensure_mini_viewport_for(
            ctx,
            id.clone(),
            slot_index,
            Arc::clone(&self.mini_shared),
            self.manager.clone(),
            &self.app_icon,
            self.main_hwnd,
            self.tray.is_some(),
        );
        if let Some(h) = mini_hwnd {
            crate::tray::restore_native_window(Some(h));
        }
        let vp = mini_viewport_id_for(&id);
        ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Minimized(false));
        #[cfg(not(windows))]
        ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Focus);
        ctx.request_repaint_of(vp);
    }

    fn show_main_window(&mut self, ctx: &egui::Context) {
        self.main_hidden_in_tray = false;
        self.startup_hide_frames = 0;
        if self.needs_recenter_on_show {
            self.needs_recenter_on_show = false;
            let pos = if let Some(mon) = ctx.input(|i| i.viewport().monitor_size) {
                egui::pos2(
                    ((mon.x - 1140.0) * 0.5).max(40.0),
                    ((mon.y - 700.0) * 0.5).max(40.0),
                )
            } else {
                egui::pos2(120.0, 80.0)
            };
            ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(pos));
        }
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        crate::tray::restore_native_window(self.main_hwnd);
    }

    fn hide_main_to_tray(&mut self, ctx: &egui::Context) {
        self.main_hidden_in_tray = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
        crate::tray::hide_native_window(self.main_hwnd);
    }

    fn handle_tray_and_close(&mut self, ctx: &egui::Context) {
        if self.tray.as_ref().is_some_and(|t| t.quit_requested()) {
            self.quitting = true;
            self.tray = None;
            self.ipc_server = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            return;
        }

        let mut pending = Vec::new();
        if let Some(ref tray) = self.tray {
            while let Some(action) = tray.poll() {
                pending.push(action);
            }
        }

        for action in pending {
            match action {
                TrayAction::Show => {
                    self.show_main_window(ctx);
                }
                TrayAction::ShowMini(id) => {
                    let exists = self
                        .manager
                        .list_items()
                        .iter()
                        .any(|i| i.id == id && i.status != adm_core::DownloadStatus::Completed);
                    if exists {
                        self.open_mini_window(ctx, id);
                    }
                }
                TrayAction::ShowAllMini => {
                    let active_ids: Vec<String> = self
                        .manager
                        .list_items()
                        .into_iter()
                        .filter(|i| i.status == adm_core::DownloadStatus::Active)
                        .map(|i| i.id)
                        .collect();
                    for id in active_ids {
                        self.open_mini_window(ctx, id);
                    }
                }
                TrayAction::ToggleMiniFlyout(phys_pos) => {
                    let ppp = ctx.pixels_per_point().max(1.0);
                    let click_logical =
                        phys_pos.map(|(x, y)| egui::pos2((x as f32) / ppp, (y as f32) / ppp));
                    if let Ok(mut s) = self.flyout_shared.lock() {
                        s.toggle_at(click_logical, Instant::now());
                    }
                }
                TrayAction::PauseAll => self.manager.pause_all(),
                TrayAction::ResumeAll => self.manager.resume_all(),
                TrayAction::Quit => {
                    self.quitting = true;
                    self.tray = None;
                    self.ipc_server = None;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                    return;
                }
            }
        }

        let quit_requested = self.tray.as_ref().is_some_and(|t| t.quit_requested());
        if !self.quitting && !quit_requested && ctx.input(|i| i.viewport().close_requested()) {
            if self.minimize_to_tray && self.tray.is_some() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.hide_main_to_tray(ctx);
            } else {
                self.quitting = true;
                self.manager.pause_all();
                self.tray = None;
                self.ipc_server = None;
            }
        }
    }
}

impl eframe::App for AdmApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.handle_tray_and_close(ctx);

        // `eframe` 0.31 unconditionally calls `window.set_visible(true)` right after painting
        // frame 1, so re-hide in `handle_viewport_output` during silent tray startup.
        if self.main_hidden_in_tray && self.startup_hide_frames > 0 {
            self.startup_hide_frames -= 1;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(false));
            crate::tray::hide_native_window(self.main_hwnd);
            if self.startup_hide_frames > 0 {
                ctx.request_repaint();
            }
        }

        let mut focus_requested = false;
        while self.ipc_focus_rx.try_recv().is_ok() {
            focus_requested = true;
        }
        if focus_requested {
            self.show_main_window(ctx);
        }

        // Prompt user when a download link is handed off from browser extension via local IPC
        // without waking or showing a hidden main window.
        while let Ok(incoming) = self.ipc_incoming_rx.try_recv() {
            self.queue_incoming_link(ctx, incoming, "Browser Extension");
        }

        // Select and surface downloads handed off directly (when confirmation popup is disabled).
        while let Ok(new_id) = self.ipc_notify_rx.try_recv() {
            self.select_single(new_id);
            self.status_toast = Some("Download received from browser extension".into());
            if !self.main_hidden_in_tray || !self.show_mini_progress_window {
                self.show_main_window(ctx);
            }
        }

        // Opt-in clipboard URL detection.
        if let Some(url) = self.clipboard.poll() {
            if self.prompt_on_incoming_link {
                let filename = extract_filename(None, &url);
                let cfg = DownloadConfig {
                    max_connections: self.manager.default_connections(),
                    ..Default::default()
                };
                self.queue_incoming_link(
                    ctx,
                    IncomingDownload {
                        url,
                        filename,
                        output_dir: self.default_download_dir.clone(),
                        config: cfg,
                    },
                    "Clipboard",
                );
            } else {
                let cfg = DownloadConfig {
                    max_connections: self.manager.default_connections(),
                    ..Default::default()
                };
                let _ =
                    self.submit_download(url, self.default_download_dir.clone(), None, cfg, true);
                if !self.main_hidden_in_tray || !self.show_mini_progress_window {
                    self.show_main_window(ctx);
                }
            }
        }

        let pal = Palette::from_appearance(&self.appearance);
        let all_items = self.manager.list_items();
        let active_count = self.manager.active_count();
        let aggregate_speed = self.manager.aggregate_speed_bps();

        // Sync live percentage, tooltip, and status menu row to the system tray.
        if let Some(ref mut tray) = self.tray {
            tray.sync_progress(&all_items, aggregate_speed, self.appearance.accent_rgb);
        }

        if let Ok(mut s) = self.complete_shared.lock() {
            s.palette = pal;
        }
        let incoming_events = if let Ok(mut s) = self.incoming_shared.lock() {
            s.palette = pal;
            std::mem::take(&mut s.completed_events)
        } else {
            Vec::new()
        };
        for ev in incoming_events {
            match ev {
                IncomingCompletedEvent::Started(id) => {
                    self.select_single(id);
                }
                IncomingCompletedEvent::QueuedLater(id) => {
                    self.select_single(id);
                    self.status_toast = Some("Saved to queue for later".into());
                }
                IncomingCompletedEvent::FocusExisting(id) => {
                    self.select_single(id);
                    self.status_toast = Some("This download is already in the list".into());
                }
                IncomingCompletedEvent::ResumedExisting(id) => {
                    if let Ok(mut s) = self.mini_shared.lock() {
                        s.dismissed_ids.remove(&id);
                    }
                    self.select_single(id);
                    self.status_toast = Some("Resumed existing download".into());
                }
                IncomingCompletedEvent::PromptAlreadyCompleted(prompt) => {
                    if let Ok(mut s) = self.duplicate_shared.lock() {
                        let slot_id = s.open_already_completed(*prompt);
                        self.pending_focus_duplicate_ids.push(slot_id);
                    }
                }
            }
        }

        // Sync duplicate/recovery popup palette & drain core failure/duplicate events.
        let dup_events = if let Ok(mut s) = self.duplicate_shared.lock() {
            s.palette = pal;
            std::mem::take(&mut s.completed_events)
        } else {
            Vec::new()
        };
        for ev in dup_events {
            match ev {
                DuplicateCompletedEvent::Restarted(id) => {
                    self.known_completed_ids.remove(&id);
                    if let Ok(mut s) = self.mini_shared.lock() {
                        s.dismissed_ids.remove(&id);
                    }
                    self.select_single(id);
                }
                DuplicateCompletedEvent::StartedFresh(id) => {
                    self.select_single(id);
                }
                DuplicateCompletedEvent::RefreshedAndResumed(id) => {
                    if let Ok(mut s) = self.mini_shared.lock() {
                        s.dismissed_ids.remove(&id);
                    }
                    self.select_single(id);
                    self.status_toast = Some("Refreshed link and resumed download".into());
                }
            }
        }
        for failure in self.manager.drain_resume_failures() {
            if let Ok(mut s) = self.duplicate_shared.lock() {
                let slot_id = s.open_resume_recovery(failure);
                self.pending_focus_duplicate_ids.push(slot_id);
            }
        }
        for prompt in self.manager.drain_completed_duplicate_prompts() {
            if let Ok(mut s) = self.duplicate_shared.lock() {
                let slot_id = s.open_already_completed(prompt);
                self.pending_focus_duplicate_ids.push(slot_id);
            }
        }
        let flyout_action = if let Ok(mut s) = self.flyout_shared.lock() {
            s.palette = pal;
            if active_count == 0 && s.visible {
                s.close(Instant::now());
            }
            s.pending_action.take()
        } else {
            None
        };
        if let Some(act) = flyout_action {
            match act {
                TrayFlyoutAction::OpenMini(id) => {
                    let exists = all_items
                        .iter()
                        .any(|i| i.id == id && i.status != adm_core::DownloadStatus::Completed);
                    if exists {
                        self.open_mini_window(ctx, id);
                    }
                }
                TrayFlyoutAction::ShowAllMini => {
                    let active_ids: Vec<String> = all_items
                        .iter()
                        .filter(|i| i.status == adm_core::DownloadStatus::Active)
                        .map(|i| i.id.clone())
                        .collect();
                    for id in active_ids {
                        self.open_mini_window(ctx, id);
                    }
                }
                TrayFlyoutAction::ShowMain => self.show_main_window(ctx),
                TrayFlyoutAction::PauseAll => self.manager.pause_all(),
            }
        }
        // Sync palette & drain any restart/refresh-link/show-main triggers emitted by mini windows.
        let mut mini_restarted = Vec::new();
        let mut mini_refresh_link = Vec::new();
        let mut shown_from_mini = false;
        if let Ok(mut s) = self.mini_shared.lock() {
            s.palette = pal;
            if !s.restarted_ids.is_empty() {
                mini_restarted.append(&mut s.restarted_ids);
            }
            if !s.refresh_link_ids.is_empty() {
                mini_refresh_link.append(&mut s.refresh_link_ids);
            }
            if s.main_shown_from_mini {
                s.main_shown_from_mini = false;
                shown_from_mini = true;
            }
        }
        if shown_from_mini {
            self.show_main_window(ctx);
        }
        for id in mini_restarted {
            self.known_completed_ids.remove(&id);
        }
        for id in mini_refresh_link {
            self.open_refresh_link_prompt(&id);
        }

        // Auto-open independent mini progress windows for newly active downloads (unless dismissed).
        self.known_active_ids.retain(|id| {
            all_items
                .iter()
                .any(|i| &i.id == id && i.status == adm_core::DownloadStatus::Active)
        });
        let mut auto_open_ids = Vec::new();
        for item in &all_items {
            if item.status == adm_core::DownloadStatus::Active
                && self.known_active_ids.insert(item.id.clone())
                && self.show_mini_progress_window
            {
                let dismissed = self
                    .mini_shared
                    .lock()
                    .is_ok_and(|s| s.dismissed_ids.contains(&item.id));
                if !dismissed {
                    auto_open_ids.push(item.id.clone());
                }
            }
        }
        for id in auto_open_ids {
            self.open_mini_window(ctx, id);
        }

        // Prune mini window slots for downloads that were removed or completed.
        self.mini_slot_order.retain(|id| {
            all_items
                .iter()
                .any(|i| &i.id == id && i.status != adm_core::DownloadStatus::Completed)
        });
        if let Ok(mut s) = self.mini_shared.lock() {
            s.slots.retain(|id, _| {
                all_items
                    .iter()
                    .any(|i| &i.id == id && i.status != adm_core::DownloadStatus::Completed)
            });
        }

        // Keep selection valid after removals.
        self.selected_ids
            .retain(|id| all_items.iter().any(|i| &i.id == id));
        if let Some(ref pid) = self.primary_selected_id {
            if !all_items.iter().any(|i| &i.id == pid) {
                self.primary_selected_id = self.selected_ids.iter().next().cloned();
            }
        }

        // Detect newly completed downloads (and allow restarted items to notify again).
        self.known_completed_ids.retain(|id| {
            all_items
                .iter()
                .any(|i| &i.id == id && i.status == adm_core::DownloadStatus::Completed)
        });
        if let Ok(mut s) = self.complete_shared.lock() {
            s.retain_completed(|id| {
                all_items
                    .iter()
                    .any(|i| i.id == id && i.status == adm_core::DownloadStatus::Completed)
            });
        }
        let mut newly_opened_complete_ids = Vec::new();
        for item in &all_items {
            if item.status == adm_core::DownloadStatus::Completed
                && self.known_completed_ids.insert(item.id.clone())
            {
                if let Ok(mut s) = self.complete_shared.lock() {
                    s.open(CompletedNotification {
                        id: item.id.clone(),
                        filename: item.filename.clone(),
                        file_path: item.file_path.clone(),
                        total_bytes: item.total_bytes.unwrap_or(item.downloaded_bytes),
                    });
                }
                newly_opened_complete_ids.push(item.id.clone());
            }
        }

        // Compute aggregate selection capabilities for toolbar & batch context menu.
        let mut sel = toolbar::SelectionSummary::default();
        for item in &all_items {
            if self.selected_ids.contains(&item.id) {
                sel.count += 1;
                sel.can_restart = true;
                match item.status {
                    adm_core::DownloadStatus::Active | adm_core::DownloadStatus::Pending => {
                        sel.can_pause = true;
                        sel.can_cancel = true;
                    }
                    adm_core::DownloadStatus::Paused
                    | adm_core::DownloadStatus::Failed
                    | adm_core::DownloadStatus::Cancelled => {
                        sel.can_resume = true;
                    }
                    adm_core::DownloadStatus::Completed => {}
                }
            }
        }

        let tb = toolbar::show(ctx, sel, self.clipboard.enabled, self.theme_mode, pal);
        if tb.open_add_url {
            self.add_dialog.open_with_url(
                String::new(),
                &self.default_download_dir,
                self.manager.default_connections(),
            );
        }
        if tb.open_batch_import {
            self.batch_dialog.dest_dir = self.default_download_dir.to_string_lossy().into_owned();
            self.batch_dialog.connections = self.manager.default_connections();
            self.batch_dialog.open = true;
        }
        if tb.resume_selected {
            self.manager.resume_many(&self.selected_ids_vec());
        }
        if tb.pause_selected {
            self.manager.pause_many(&self.selected_ids_vec());
        }
        if tb.restart_selected {
            let ids = self.selected_ids_vec();
            if let Ok(mut s) = self.mini_shared.lock() {
                for id in &ids {
                    s.dismissed_ids.remove(id);
                }
            }
            for id in &ids {
                self.known_completed_ids.remove(id);
            }
            self.manager.restart_many(&ids);
        }
        if tb.cancel_selected {
            self.manager.cancel_many(&self.selected_ids_vec());
        }
        if tb.remove_selected {
            let ids = self.selected_ids_vec();
            self.request_remove_many(ids, &all_items);
        }
        if tb.pause_all {
            self.manager.pause_all();
        }
        if tb.resume_all {
            self.manager.resume_all();
        }
        if tb.open_settings {
            self.open_settings_tab(SettingsTab::General);
        }
        if tb.open_about {
            self.open_settings_tab(SettingsTab::About);
        }
        if tb.toggle_clipboard {
            self.clipboard.enabled = !self.clipboard.enabled;
            self.persist_prefs();
        }
        if tb.toggle_theme {
            self.theme_mode = match self.theme_mode {
                ThemeMode::Dark => ThemeMode::Light,
                ThemeMode::Light => ThemeMode::Dark,
            };
            self.appearance.theme_mode = self.theme_mode;
            apply_theme(ctx, &self.appearance);
            self.persist_prefs();
        }

        sidebar::show(
            ctx,
            &all_items,
            &mut self.status_filter,
            &mut self.category_filter,
            sidebar::SidebarStats {
                aggregate_speed_bps: aggregate_speed,
                active_count,
                clipboard_enabled: self.clipboard.enabled,
            },
            pal,
        );

        let inspector_id = self
            .primary_selected_id
            .as_deref()
            .or_else(|| self.selected_ids.iter().next().map(|s| s.as_str()));
        if let Some(selected_item) =
            inspector_id.and_then(|id| all_items.iter().find(|i| i.id == id))
        {
            if let Some(insp_action) =
                inspector::show(ctx, selected_item, &mut self.inspector_speed_input, pal)
            {
                match insp_action {
                    InspectorAction::Pause(id) => self.manager.pause(&id),
                    InspectorAction::Resume(id) => {
                        let _ = self.manager.resume(&id);
                    }
                    InspectorAction::Restart(id) => {
                        if let Ok(mut s) = self.mini_shared.lock() {
                            s.dismissed_ids.remove(&id);
                        }
                        self.known_completed_ids.remove(&id);
                        let _ = self.manager.restart(&id);
                    }
                    InspectorAction::RefreshLink(id) => self.open_refresh_link_prompt(&id),
                    InspectorAction::Cancel(id) => self.manager.cancel(&id),
                    InspectorAction::SetSpeedLimit { id, bps } => {
                        self.manager.set_download_speed_limit(&id, bps);
                    }
                    InspectorAction::OpenFile(path) => open_file(&path),
                    InspectorAction::OpenFolder(path) => open_containing_folder(&path),
                    InspectorAction::CopyUrl(url) => self.copy_to_clipboard(&url),
                }
            }
        }

        let query = self.search_query.trim().to_ascii_lowercase();
        let filtered: Vec<_> = all_items
            .iter()
            .filter(|i| match self.status_filter {
                StatusFilter::All => true,
                StatusFilter::Active => i.status == adm_core::DownloadStatus::Active,
                StatusFilter::Queued => i.status == adm_core::DownloadStatus::Pending,
                StatusFilter::Paused => i.status == adm_core::DownloadStatus::Paused,
                StatusFilter::Completed => i.status == adm_core::DownloadStatus::Completed,
                StatusFilter::Failed => matches!(
                    i.status,
                    adm_core::DownloadStatus::Failed | adm_core::DownloadStatus::Cancelled
                ),
            })
            .filter(|i| {
                self.category_filter == FileCategory::All || i.category == self.category_filter
            })
            .filter(|i| {
                query.is_empty()
                    || i.filename.to_ascii_lowercase().contains(&query)
                    || i.url.to_ascii_lowercase().contains(&query)
            })
            .collect();

        // Ctrl+A / Cmd+A selects all visible rows when not typing in an input field.
        if !ctx.wants_keyboard_input()
            && ctx
                .input(|i| (i.modifiers.ctrl || i.modifiers.command) && i.key_pressed(egui::Key::A))
        {
            self.selected_ids.clear();
            for item in &filtered {
                self.selected_ids.insert(item.id.clone());
            }
            self.primary_selected_id = filtered.first().map(|i| i.id.clone());
        }

        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface)
                    .inner_margin(egui::Margin::same(12)),
            )
            .show(ctx, |ui| {
                let (row_action, columns_changed) = dashboard::show(
                    ui,
                    &filtered,
                    &self.selected_ids,
                    sel,
                    &mut self.search_query,
                    &mut self.table_columns,
                    pal,
                );
                if columns_changed {
                    self.persist_prefs();
                }
                if let Some(row_action) = row_action {
                    match row_action {
                        RowAction::SelectSingle(id) => self.select_single(id),
                        RowAction::ToggleSelect(id) => {
                            if !self.selected_ids.insert(id.clone()) {
                                self.selected_ids.remove(&id);
                                if self.primary_selected_id.as_deref() == Some(id.as_str()) {
                                    self.primary_selected_id =
                                        self.selected_ids.iter().next().cloned();
                                }
                            } else {
                                self.primary_selected_id = Some(id);
                            }
                        }
                        RowAction::SelectRange(target_id) => {
                            let anchor_pos = self
                                .primary_selected_id
                                .as_deref()
                                .and_then(|aid| filtered.iter().position(|i| i.id == aid));
                            let target_pos = filtered.iter().position(|i| i.id == target_id);
                            if let (Some(a), Some(b)) = (anchor_pos, target_pos) {
                                let (lo, hi) = if a <= b { (a, b) } else { (b, a) };
                                for item in &filtered[lo..=hi] {
                                    self.selected_ids.insert(item.id.clone());
                                }
                            } else {
                                self.select_single(target_id);
                            }
                        }
                        RowAction::SelectAllVisible => {
                            for item in &filtered {
                                self.selected_ids.insert(item.id.clone());
                            }
                            if self.primary_selected_id.is_none() {
                                self.primary_selected_id = filtered.first().map(|i| i.id.clone());
                            }
                        }
                        RowAction::ClearSelection => {
                            self.selected_ids.clear();
                            self.primary_selected_id = None;
                        }
                        RowAction::DoubleClick(id) => {
                            self.select_single(id.clone());
                            if let Some(item) = all_items.iter().find(|i| i.id == id) {
                                if item.status == adm_core::DownloadStatus::Completed {
                                    open_file(&item.file_path);
                                } else {
                                    self.open_mini_window(ctx, id);
                                }
                            }
                        }
                        RowAction::ShowProgress(id) => {
                            self.select_single(id.clone());
                            self.open_mini_window(ctx, id);
                        }
                        RowAction::Resume(id) => {
                            let _ = self.manager.resume(&id);
                        }
                        RowAction::Pause(id) => self.manager.pause(&id),
                        RowAction::Restart(id) => {
                            if let Ok(mut s) = self.mini_shared.lock() {
                                s.dismissed_ids.remove(&id);
                            }
                            self.known_completed_ids.remove(&id);
                            let _ = self.manager.restart(&id);
                        }
                        RowAction::RefreshLink(id) => self.open_refresh_link_prompt(&id),
                        RowAction::Cancel(id) => self.manager.cancel(&id),
                        RowAction::Remove(id) => {
                            self.request_remove_many(vec![id], &all_items);
                        }
                        RowAction::ResumeSelected => {
                            self.manager.resume_many(&self.selected_ids_vec());
                        }
                        RowAction::PauseSelected => {
                            self.manager.pause_many(&self.selected_ids_vec());
                        }
                        RowAction::RestartSelected => {
                            let ids = self.selected_ids_vec();
                            if let Ok(mut s) = self.mini_shared.lock() {
                                for id in &ids {
                                    s.dismissed_ids.remove(id);
                                }
                            }
                            for id in &ids {
                                self.known_completed_ids.remove(id);
                            }
                            self.manager.restart_many(&ids);
                        }
                        RowAction::CancelSelected => {
                            self.manager.cancel_many(&self.selected_ids_vec());
                        }
                        RowAction::RemoveSelected => {
                            let ids = self.selected_ids_vec();
                            self.request_remove_many(ids, &all_items);
                        }
                        RowAction::OpenFile(path) => open_file(&path),
                        RowAction::OpenFolder(path) => open_containing_folder(&path),
                        RowAction::CopyUrl(url) => self.copy_to_clipboard(&url),
                        RowAction::OpenAddUrl => {
                            self.add_dialog.open_with_url(
                                String::new(),
                                &self.default_download_dir,
                                self.manager.default_connections(),
                            );
                        }
                    }
                }
            });

        if let Some(add_action) = dialogs::show_add_url(ctx, &mut self.add_dialog, pal) {
            match add_action {
                AddUrlAction::Inspect(url) => {
                    let (tx, rx) = mpsc::channel();
                    self.add_dialog.probe_rx = Some(rx);
                    self.rt.spawn(async move {
                        let cfg = DownloadConfig::default();
                        let res = match DownloadEngine::build_client(&cfg) {
                            Ok(client) => probe_url(&client, &url, &[])
                                .await
                                .map_err(|e| e.to_string()),
                            Err(e) => Err(e.to_string()),
                        };
                        let _ = tx.send(res);
                    });
                }
                AddUrlAction::Start {
                    url,
                    output_dir,
                    config,
                } => {
                    let hint = self
                        .add_dialog
                        .probe_result
                        .as_ref()
                        .map(|p| p.filename.clone());
                    match self.submit_download(url, output_dir, hint, *config, true) {
                        Ok(()) => self.add_dialog.open = false,
                        Err(e) => self.add_dialog.error = Some(e),
                    }
                }
                AddUrlAction::DownloadLater {
                    url,
                    output_dir,
                    config,
                } => {
                    let hint = self
                        .add_dialog
                        .probe_result
                        .as_ref()
                        .map(|p| p.filename.clone());
                    match self.submit_download(url, output_dir, hint, *config, false) {
                        Ok(()) => self.add_dialog.open = false,
                        Err(e) => self.add_dialog.error = Some(e),
                    }
                }
            }
        }

        if let Some((urls, dir, conns)) = dialogs::show_batch(ctx, &mut self.batch_dialog, pal) {
            let cfg = DownloadConfig {
                max_connections: conns,
                ..Default::default()
            };
            let _ = self.manager.enqueue_batch(urls, dir, Some(cfg));
        }

        let ipc_port = self.ipc_server.as_ref().map(|s| s.port());
        if let Some(settings_action) = settings::show_settings(
            ctx,
            &mut self.settings_dialog,
            ipc_port,
            &self.extension_dialog.browsers,
            pal,
        ) {
            match settings_action {
                SettingsAction::PreviewAppearance(preview) => {
                    self.appearance = preview.sanitized();
                    self.theme_mode = self.appearance.theme_mode;
                    apply_theme(ctx, &self.appearance);
                }
                SettingsAction::Save(saved) => {
                    self.default_download_dir = saved.download_dir;
                    self.manager
                        .set_default_connections(saved.default_connections);
                    self.manager.set_max_concurrent(saved.max_concurrent);
                    self.manager
                        .set_global_speed_limit(saved.global_speed_limit_bps);
                    self.clipboard.enabled = saved.clipboard_watch;
                    self.minimize_to_tray = saved.minimize_to_tray && self.tray.is_some();
                    match adm_core::set_autostart(saved.auto_start, None) {
                        Ok(()) => self.auto_start = saved.auto_start,
                        Err(e) => {
                            self.auto_start = adm_core::is_autostart_enabled();
                            self.status_toast = Some(format!("Auto-start update failed: {e}"));
                        }
                    }
                    self.confirm_remove = saved.confirm_remove;
                    self.remove_delete_file = saved.remove_delete_file;
                    self.prompt_on_incoming_link = saved.prompt_on_incoming_link;
                    self.prompt_on_incoming_flag
                        .store(saved.prompt_on_incoming_link, Ordering::Relaxed);
                    self.show_mini_progress_window = saved.show_mini_progress_window;
                    self.auto_check_updates = saved.auto_check_updates;
                    self.dismiss_extension_prompt = saved.dismiss_extension_prompt;
                    self.appearance = saved.appearance.sanitized();
                    self.theme_mode = self.appearance.theme_mode;
                    apply_theme(ctx, &self.appearance);
                    self.persist_prefs();
                }
                SettingsAction::Cancel(original) => {
                    self.appearance = original.sanitized();
                    self.theme_mode = self.appearance.theme_mode;
                    apply_theme(ctx, &self.appearance);
                }
                SettingsAction::ResetDefaults => {
                    let defaults = GuiPrefs::defaults_for(self.system_default_download_dir.clone());
                    self.default_download_dir = defaults.download_dir.clone();
                    self.manager
                        .set_default_connections(defaults.default_connections);
                    self.manager.set_max_concurrent(defaults.max_concurrent);
                    self.manager
                        .set_global_speed_limit(defaults.global_speed_limit_bps);
                    self.clipboard.enabled = defaults.clipboard_watch;
                    self.minimize_to_tray = defaults.minimize_to_tray && self.tray.is_some();
                    let _ = adm_core::set_autostart(defaults.auto_start, None);
                    self.auto_start = adm_core::is_autostart_enabled();
                    self.dismiss_extension_prompt = defaults.dismiss_extension_prompt;
                    self.confirm_remove = defaults.confirm_remove;
                    self.remove_delete_file = defaults.remove_delete_file;
                    self.prompt_on_incoming_link = defaults.prompt_on_incoming_link;
                    self.prompt_on_incoming_flag
                        .store(defaults.prompt_on_incoming_link, Ordering::Relaxed);
                    self.show_mini_progress_window = defaults.show_mini_progress_window;
                    self.auto_check_updates = defaults.auto_check_updates;
                    self.skipped_update_version = defaults.skipped_update_version;
                    self.appearance = defaults.appearance.sanitized();
                    self.theme_mode = self.appearance.theme_mode;
                    self.table_columns = defaults.table_columns.sanitized();
                    apply_theme(ctx, &self.appearance);
                    self.persist_prefs();
                    let synced = self.current_prefs();
                    self.settings_dialog.sync_from_prefs(&synced);
                    self.status_toast = Some("All settings reset to defaults".into());
                }
                SettingsAction::InstallNativeHost(ext_id) => {
                    self.settings_dialog.native_host_status = Some(install_native_host_bin(ext_id));
                }
                SettingsAction::OpenExtensionSetup => {
                    self.extension_dialog.browsers = scan_browsers();
                    self.extension_dialog.extension_dir = locate_extension_dir();
                    self.extension_dialog.last_scan = Instant::now();
                    self.extension_dialog.open = true;
                }
                SettingsAction::CheckForUpdates => {
                    self.start_update_check(ctx, true);
                }
                SettingsAction::CopyUrl(url) => {
                    self.copy_to_clipboard(&url);
                }
            }
        }

        // Auto-rescan installed browsers while the extension setup dialog is open.
        if self.extension_dialog.open
            && self.extension_dialog.last_scan.elapsed() >= Duration::from_millis(2500)
        {
            let prev_missing = self.extension_dialog.missing_count();
            self.extension_dialog.browsers = scan_browsers();
            self.extension_dialog.last_scan = Instant::now();
            let now_missing = self.extension_dialog.missing_count();
            if now_missing < prev_missing {
                sync_native_host_background(self.extension_dialog.extension_dir.clone());
                self.extension_dialog.status_message =
                    Some("Detected newly installed extension and connected native host!".into());
            }
        }

        if let Some(ext_action) =
            dialogs::show_extension_setup(ctx, &mut self.extension_dialog, pal)
        {
            match ext_action {
                ExtensionSetupAction::AddToBrowser(status) => {
                    let ext_dir = self
                        .extension_dialog
                        .extension_dir
                        .clone()
                        .or_else(locate_extension_dir);
                    if status.browser == BrowserKind::Firefox {
                        if let Some(ref dir) = ext_dir {
                            match register_firefox_extension(dir) {
                                Ok(Some(xpi)) => {
                                    self.extension_dialog.status_message = Some(format!(
                                        "Registered Firefox extension ({}). Restart Firefox to enable.",
                                        xpi.display()
                                    ));
                                    self.extension_dialog.browsers = scan_browsers();
                                }
                                Ok(None) => {
                                    let _ = open_browser_extensions_page(&status);
                                    open_containing_folder(dir);
                                    self.copy_to_clipboard(&dir.to_string_lossy());
                                    self.extension_dialog.status_message = Some(
                                        "Opened Firefox Add-ons & copied extension folder path."
                                            .into(),
                                    );
                                }
                                Err(e) => {
                                    self.extension_dialog.status_message = Some(e);
                                }
                            }
                        } else {
                            let _ = open_browser_extensions_page(&status);
                        }
                    } else {
                        let _ = open_browser_extensions_page(&status);
                        if let Some(ref dir) = ext_dir {
                            open_containing_folder(dir);
                            self.copy_to_clipboard(&dir.to_string_lossy());
                        }
                        self.extension_dialog.status_message = Some(format!(
                            "Opened {}. Enable Developer mode -> Load unpacked -> select the opened folder.",
                            status.browser.extensions_page_url()
                        ));
                    }
                }
                ExtensionSetupAction::OpenExtensionFolder(dir) => {
                    open_containing_folder(&dir);
                }
                ExtensionSetupAction::CopyExtensionPath(path) => {
                    self.copy_to_clipboard(&path);
                    self.extension_dialog.status_message =
                        Some("Copied extension folder path to clipboard.".into());
                }
                ExtensionSetupAction::RescanAndSync => {
                    self.extension_dialog.browsers = scan_browsers();
                    self.extension_dialog.last_scan = Instant::now();
                    sync_native_host_background(self.extension_dialog.extension_dir.clone());
                    self.extension_dialog.status_message =
                        Some("Re-scanned browsers and synced native host.".into());
                }
                ExtensionSetupAction::DismissForever => {
                    self.dismiss_extension_prompt = true;
                    self.persist_prefs();
                }
            }
        }

        if let Some(rm_action) = dialogs::show_remove_confirm(ctx, &mut self.remove_dialog, pal) {
            match rm_action {
                RemoveConfirmAction::Confirm {
                    ids,
                    delete_from_disk,
                    dont_ask_again,
                } => {
                    if dont_ask_again {
                        self.confirm_remove = false;
                        self.remove_delete_file = delete_from_disk;
                        self.persist_prefs();
                    }
                    self.execute_remove_many(&ids, delete_from_disk);
                }
                RemoveConfirmAction::Cancel => {}
            }
        }

        // Poll background update check result.
        let check_done = self
            .update_check_rx
            .as_ref()
            .and_then(|rx| rx.try_recv().ok());
        if let Some((is_manual, result)) = check_done {
            self.update_check_rx = None;
            match result {
                Ok(Some(update)) => {
                    let is_skipped = self.skipped_update_version.as_deref()
                        == Some(update.latest_version.as_str());
                    if is_manual || !is_skipped {
                        self.settings_dialog.update_check_status =
                            Some(format!("Update available: v{}", update.latest_version));
                        self.update_dialog.show_release(update);
                        if is_manual || !self.main_hidden_in_tray {
                            self.show_main_window(ctx);
                        }
                    }
                }
                Ok(None) => {
                    if is_manual {
                        self.settings_dialog.update_check_status =
                            Some(format!("You are up to date (v{}).", adm_core::VERSION));
                    }
                }
                Err(e) => {
                    if is_manual {
                        self.settings_dialog.update_check_status =
                            Some(format!("Update check failed: {e}"));
                    }
                }
            }
        }

        // Poll active update download / verification / apply progress.
        let mut restart_for_update = false;
        let mut finish_update_rx = false;
        if let Some(ref rx) = self.update_progress_rx {
            while let Ok(msg) = rx.try_recv() {
                match msg {
                    UpdateDownloadMsg::Progress { downloaded, total } => {
                        self.update_dialog.state = UpdateDialogState::Downloading {
                            downloaded,
                            total,
                            status: "Downloading update package...".into(),
                        };
                    }
                    UpdateDownloadMsg::Verifying => {
                        if let UpdateDialogState::Downloading {
                            downloaded, total, ..
                        } = self.update_dialog.state
                        {
                            self.update_dialog.state = UpdateDialogState::Downloading {
                                downloaded,
                                total,
                                status: "Verifying SHA-256 checksum...".into(),
                            };
                        }
                    }
                    UpdateDownloadMsg::Applying => {
                        if let UpdateDialogState::Downloading {
                            downloaded, total, ..
                        } = self.update_dialog.state
                        {
                            self.update_dialog.state = UpdateDialogState::Downloading {
                                downloaded,
                                total,
                                status: "Installing update & restarting...".into(),
                            };
                        }
                    }
                    UpdateDownloadMsg::Applied(ApplyOutcome::RestartRequired) => {
                        finish_update_rx = true;
                        restart_for_update = true;
                    }
                    UpdateDownloadMsg::Applied(ApplyOutcome::OpenedInstaller(path)) => {
                        finish_update_rx = true;
                        self.update_dialog.state = UpdateDialogState::InstalledNotice(format!(
                            "Update verified and opened: {}",
                            path.display()
                        ));
                    }
                    UpdateDownloadMsg::Failed(err) => {
                        finish_update_rx = true;
                        self.update_dialog.state = UpdateDialogState::Error(err);
                    }
                }
            }
        }
        if finish_update_rx {
            self.update_progress_rx = None;
        }
        if restart_for_update {
            self.quitting = true;
            self.manager.pause_all();
            self.tray = None;
            self.ipc_server = None;
            ctx.send_viewport_cmd(egui::ViewportCommand::Visible(true));
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            ctx.request_repaint();
            std::thread::spawn(|| {
                std::thread::sleep(Duration::from_millis(350));
                std::process::exit(0);
            });
            return;
        }

        if let Some(upd_action) = dialogs::show_update_dialog(ctx, &mut self.update_dialog, pal) {
            match upd_action {
                UpdateDialogAction::StartUpdate => {
                    if let Some(update) = self.update_dialog.update.clone() {
                        self.start_update_download(update);
                    }
                }
                UpdateDialogAction::RemindLater => {}
                UpdateDialogAction::SkipVersion(ver) => {
                    self.skipped_update_version = Some(ver);
                    self.persist_prefs();
                }
                UpdateDialogAction::OpenReleasePage(url) => {
                    open_file(std::path::Path::new(&url));
                }
            }
        }

        // Only register currently-visible mini viewports so hidden downloads are destroyed by
        // `eframe::remove_viewports_not_in` instead of remaining alive as blank windows.
        let mut visible_mini_ids = Vec::new();
        if let Ok(mut s) = self.mini_shared.lock() {
            for (id, slot) in &mut s.slots {
                if slot.visible {
                    visible_mini_ids.push((id.clone(), slot.rendered_once));
                } else {
                    slot.hwnd = None;
                    slot.rendered_once = false;
                }
            }
        }
        let mut any_mini_unrendered = false;
        for (id, rendered_once) in &visible_mini_ids {
            let idx = self
                .mini_slot_order
                .iter()
                .position(|x| x == id)
                .unwrap_or(0);
            mini_window::ensure_mini_viewport_for(
                ctx,
                id.clone(),
                idx,
                Arc::clone(&self.mini_shared),
                self.manager.clone(),
                &self.app_icon,
                self.main_hwnd,
                self.tray.is_some(),
            );
            // `eframe::run::UserEvent::RequestRepaint` drops the initial repaint request sent
            // before `initialize_all_windows` registers the new Win32 window. Keep requesting
            // repaint until the deferred viewport has actually painted its first frame.
            if !rendered_once {
                any_mini_unrendered = true;
                ctx.request_repaint_of(mini_viewport_id_for(id));
            }
        }

        // Register independent per-file completion popups as deferred OS viewports so each
        // completed file opens its own box without showing or waking the main window.
        let visible_complete_ids: Vec<(String, usize, bool)> = self
            .complete_shared
            .lock()
            .map(|s| {
                s.slots
                    .iter()
                    .map(|(id, slot)| (id.clone(), slot.slot_index, slot.rendered_once))
                    .collect()
            })
            .unwrap_or_default();
        let monitor_size = ctx.input(|i| i.viewport().monitor_size);
        let mut any_complete_unrendered = false;
        for (id, slot_index, rendered_once) in &visible_complete_ids {
            complete_window::ensure_complete_viewport_for(
                ctx,
                id.clone(),
                *slot_index,
                monitor_size,
                Arc::clone(&self.complete_shared),
                &self.app_icon,
                self.main_hwnd,
            );
            let vp = complete_viewport_id_for(id);
            if newly_opened_complete_ids.contains(id) {
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Minimized(false));
                #[cfg(not(windows))]
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Focus);
            }
            if !rendered_once {
                any_complete_unrendered = true;
                ctx.request_repaint_of(vp);
            }
        }

        // Register the live-updating Active Downloads tray flyout when open.
        let (flyout_visible, flyout_rendered_once, flyout_just_opened) = self
            .flyout_shared
            .lock()
            .map(|mut s| {
                let jo = s.just_opened;
                s.just_opened = false;
                (s.visible, s.rendered_once, jo)
            })
            .unwrap_or((false, false, false));
        let mut any_flyout_unrendered = false;
        if flyout_visible {
            tray_flyout::ensure_tray_flyout_viewport(
                ctx,
                active_count,
                monitor_size,
                Arc::clone(&self.flyout_shared),
                self.manager.clone(),
                &self.app_icon,
                self.main_hwnd,
            );
            let fvp = tray_flyout_viewport_id();
            if flyout_just_opened {
                ctx.send_viewport_cmd_to(fvp, egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd_to(fvp, egui::ViewportCommand::Minimized(false));
                ctx.send_viewport_cmd_to(fvp, egui::ViewportCommand::Focus);
            }
            if !flyout_rendered_once {
                any_flyout_unrendered = true;
                ctx.request_repaint_of(fvp);
            }
        }

        // Register independent per-link Start Download prompts as deferred OS viewports so each
        // incoming link opens its own window with minimize/close without showing the main window.
        let visible_incoming_ids: Vec<(u64, usize, bool)> = self
            .incoming_shared
            .lock()
            .map(|s| {
                s.slots
                    .iter()
                    .map(|(&id, slot)| (id, slot.slot_index, slot.rendered_once))
                    .collect()
            })
            .unwrap_or_default();
        let focus_incoming_ids = std::mem::take(&mut self.pending_focus_incoming_ids);
        let mut any_incoming_unrendered = false;
        for (prompt_id, slot_index, rendered_once) in &visible_incoming_ids {
            incoming_window::ensure_incoming_viewport_for(
                ctx,
                *prompt_id,
                *slot_index,
                monitor_size,
                Arc::clone(&self.incoming_shared),
                self.manager.clone(),
                &self.app_icon,
                self.main_hwnd,
            );
            let vp = incoming_viewport_id_for(*prompt_id);
            if focus_incoming_ids.contains(prompt_id) {
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Minimized(false));
                #[cfg(not(windows))]
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Focus);
            }
            if !rendered_once {
                any_incoming_unrendered = true;
                ctx.request_repaint_of(vp);
            }
        }

        // Register independent duplicate / refresh-link prompts as deferred OS viewports.
        let visible_duplicate_ids: Vec<(u64, usize, bool)> = self
            .duplicate_shared
            .lock()
            .map(|s| {
                s.slots
                    .iter()
                    .map(|(&id, slot)| (id, slot.slot_index, slot.rendered_once))
                    .collect()
            })
            .unwrap_or_default();
        let focus_duplicate_ids = std::mem::take(&mut self.pending_focus_duplicate_ids);
        let mut any_duplicate_unrendered = false;
        for (slot_id, slot_index, rendered_once) in &visible_duplicate_ids {
            duplicate_window::ensure_duplicate_viewport_for(
                ctx,
                *slot_id,
                *slot_index,
                monitor_size,
                Arc::clone(&self.duplicate_shared),
                self.manager.clone(),
                self.rt.handle().clone(),
                &self.app_icon,
                self.main_hwnd,
            );
            let vp = duplicate_viewport_id_for(*slot_id);
            if focus_duplicate_ids.contains(slot_id) {
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Visible(true));
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Minimized(false));
                #[cfg(not(windows))]
                ctx.send_viewport_cmd_to(vp, egui::ViewportCommand::Focus);
            }
            if !rendered_once {
                any_duplicate_unrendered = true;
                ctx.request_repaint_of(vp);
            }
        }

        let any_secondary_unrendered = any_mini_unrendered
            || any_complete_unrendered
            || any_flyout_unrendered
            || any_incoming_unrendered
            || any_duplicate_unrendered;
        if any_secondary_unrendered
            && (self.main_hidden_in_tray || !crate::tray::is_native_window_visible(self.main_hwnd))
            && !self.hidden_kick_pending.swap(true, Ordering::SeqCst)
        {
            let flag = Arc::clone(&self.hidden_kick_pending);
            let hwnd = self.main_hwnd;
            let wake_ctx = ctx.clone();
            self.rt.spawn(async move {
                tokio::time::sleep(Duration::from_millis(25)).await;
                flag.store(false, Ordering::SeqCst);
                crate::tray::nudge_hidden_window_repaint(hwnd);
                wake_ctx.request_repaint_of(egui::ViewportId::ROOT);
            });
        }

        let mini_visible = !visible_mini_ids.is_empty();
        let incoming_probing = self.incoming_shared.lock().is_ok_and(|s| s.any_probing());
        let duplicate_validating = self
            .duplicate_shared
            .lock()
            .is_ok_and(|s| s.any_validating());
        let updating = self.update_progress_rx.is_some() || self.update_check_rx.is_some();
        let interval = if any_secondary_unrendered {
            Duration::from_millis(33)
        } else if active_count > 0
            || mini_visible
            || flyout_visible
            || self.add_dialog.probing
            || incoming_probing
            || duplicate_validating
            || updating
        {
            Duration::from_millis(66)
        } else {
            Duration::from_millis(250)
        };
        ctx.request_repaint_after(interval);
    }

    fn clear_color(&self, _visuals: &egui::Visuals) -> [f32; 4] {
        egui::Rgba::from(Palette::from_appearance(&self.appearance).surface).to_array()
    }

    fn on_exit(&mut self, _gl: Option<&eframe::glow::Context>) {
        self.manager.pause_all();
        self.tray = None;
        self.ipc_server = None;
    }
}

impl AdmApp {
    fn open_refresh_link_prompt(&mut self, id: &str) {
        let Some(item) = self.manager.get_item(id) else {
            return;
        };
        let reason = item
            .error_message
            .clone()
            .unwrap_or_else(|| "Paste a refreshed download link to resume this download.".into());
        let ev = ResumeFailureEvent {
            download_id: item.id,
            filename: item.filename,
            file_path: item.file_path,
            current_url: item.url,
            candidate_url: None,
            downloaded_bytes: item.downloaded_bytes,
            total_bytes: item.total_bytes,
            reason,
        };
        if let Ok(mut s) = self.duplicate_shared.lock() {
            let slot_id = s.open_resume_recovery(ev);
            self.pending_focus_duplicate_ids.push(slot_id);
        }
    }

    fn submit_download(
        &mut self,
        url: String,
        output_dir: PathBuf,
        filename_hint: Option<String>,
        config: DownloadConfig,
        start_immediately: bool,
    ) -> Result<(), String> {
        if let Some(dup) = self
            .manager
            .find_duplicate(&url, &output_dir, filename_hint.as_deref())
        {
            match dup {
                DuplicateMatch::AlreadyCompleted {
                    existing_id,
                    filename,
                    file_path,
                    file_size,
                } => {
                    if let Ok(mut s) = self.duplicate_shared.lock() {
                        let slot_id = s.open_already_completed(CompletedDuplicatePrompt {
                            existing_id,
                            filename,
                            file_path,
                            file_size,
                            new_url: url,
                            output_dir,
                            new_config: config,
                        });
                        self.pending_focus_duplicate_ids.push(slot_id);
                    }
                    return Ok(());
                }
                DuplicateMatch::AlreadyActive { existing_id, .. } => {
                    self.select_single(existing_id);
                    self.status_toast = Some("This download is already active".into());
                    return Ok(());
                }
                DuplicateMatch::Resumable {
                    existing_id,
                    existing_url,
                    ..
                } => {
                    if start_immediately {
                        let candidate = (url != existing_url).then_some((url, config));
                        self.manager
                            .try_resume_existing(&existing_id, candidate)
                            .map_err(|e| e.to_string())?;
                        if let Ok(mut s) = self.mini_shared.lock() {
                            s.dismissed_ids.remove(&existing_id);
                        }
                        self.select_single(existing_id);
                        self.status_toast = Some("Resumed existing download".into());
                    } else {
                        self.select_single(existing_id);
                        self.status_toast = Some("This download is already in the queue".into());
                    }
                    return Ok(());
                }
            }
        }

        let res = if start_immediately {
            self.manager
                .enqueue_with_filename(url, output_dir, filename_hint, Some(config))
        } else {
            self.manager
                .enqueue_paused_with_filename(url, output_dir, filename_hint, Some(config))
        };
        match res {
            Ok(id) => {
                self.select_single(id);
                if !start_immediately {
                    self.status_toast = Some("Saved to queue for later".into());
                }
                Ok(())
            }
            Err(e) => Err(e.to_string()),
        }
    }
}

fn extract_native_hwnd(cc: &eframe::CreationContext<'_>) -> Option<isize> {
    #[cfg(windows)]
    {
        use raw_window_handle::{HasWindowHandle, RawWindowHandle};
        match cc.window_handle().ok()?.as_raw() {
            RawWindowHandle::Win32(handle) => Some(handle.hwnd.get()),
            _ => None,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = cc;
        None
    }
}

fn sync_native_host_background(ext_dir: Option<PathBuf>) {
    std::thread::spawn(move || {
        let Ok(exe) = std::env::current_exe() else {
            return;
        };
        let host_name = if cfg!(windows) {
            "adm-native-host.exe"
        } else {
            "adm-native-host"
        };
        let host_path = exe.with_file_name(host_name);
        if !host_path.exists() {
            return;
        }
        let mut cmd = std::process::Command::new(host_path);
        cmd.arg("--setup-browsers");
        if let Some(dir) = ext_dir {
            cmd.args(["--extension-dir", &dir.to_string_lossy()]);
        }
        let _ = cmd.output();
    });
}

fn install_native_host_bin(ext_id: Option<String>) -> String {
    let Ok(exe) = std::env::current_exe() else {
        return "Failed to resolve current executable path.".into();
    };
    let host_name = if cfg!(windows) {
        "adm-native-host.exe"
    } else {
        "adm-native-host"
    };
    let host_path = exe.with_file_name(host_name);
    if !host_path.exists() {
        return format!("Not found next to GUI: {}", host_path.display());
    }
    let mut cmd = std::process::Command::new(host_path);
    cmd.arg("--setup-browsers");
    if let Some(id) = ext_id {
        cmd.args(["--extension-id", &id]);
    }
    match cmd.output() {
        Ok(out) if out.status.success() => "Native messaging host registered.".into(),
        Ok(out) => format!(
            "Install failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ),
        Err(e) => format!("Failed to run installer: {e}"),
    }
}
