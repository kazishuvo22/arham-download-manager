use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use adm_core::{
    CompletedDuplicatePrompt, DownloadConfig, DownloadManager, DuplicateMatch, ProbeResult,
};
use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2, ViewportClass,
    ViewportCommand, ViewportId, WindowLevel,
};

use crate::theme::{input_margin, Palette};
use crate::ui::format::{format_bytes, parse_rate};
use crate::ui::icons::{icon_button, paint_icon, primary_icon_button, IconKind};
use crate::ui::mini_window::{
    apply_popup_surface_step, handle_borderless_resize, titlebar_icon_btn, truncate_middle,
    PopupSurfaceState,
};

/// Default logical size for each independent Start Download window.
pub const INCOMING_WINDOW_SIZE: Vec2 = Vec2::new(540.0, 360.0);

/// Stable viewport ID for an individual incoming download confirmation window.
pub fn incoming_viewport_id_for(prompt_id: u64) -> ViewportId {
    ViewportId::from_hash_of(("adm_incoming_download_window", prompt_id))
}

/// Completion event emitted by an independent Start Download window back to `AdmApp`.
#[derive(Debug, Clone)]
pub enum IncomingCompletedEvent {
    Started(String),
    QueuedLater(String),
    FocusExisting(String),
    ResumedExisting(String),
    PromptAlreadyCompleted(Box<CompletedDuplicatePrompt>),
}

/// Per-link state for one independent Start Download popup viewport.
pub struct IncomingWindowSlot {
    pub slot_index: usize,
    pub rendered_once: bool,
    pub surface: PopupSurfaceState,
    pub last_title: String,
    pub url: String,
    pub filename: String,
    pub dest_dir: String,
    pub connections: usize,
    pub speed_limit: String,
    pub source_label: String,
    pub base_config: DownloadConfig,
    pub error: Option<String>,
    pub probing: bool,
    pub probe_result: Option<ProbeResult>,
    pub probe_rx: Option<mpsc::Receiver<Result<ProbeResult, String>>>,
}

impl IncomingWindowSlot {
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

/// Shared state synchronized between `AdmApp` and independent Start Download viewports.
pub struct IncomingSharedState {
    pub slots: BTreeMap<u64, IncomingWindowSlot>,
    pub palette: Palette,
    pub next_prompt_id: u64,
    pub next_slot_index: usize,
    pub completed_events: Vec<IncomingCompletedEvent>,
}

impl IncomingSharedState {
    pub fn new(palette: Palette) -> Self {
        Self {
            slots: BTreeMap::new(),
            palette,
            next_prompt_id: 1,
            next_slot_index: 0,
            completed_events: Vec::new(),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn open(
        &mut self,
        url: String,
        filename: String,
        dest_dir: String,
        connections: usize,
        speed_limit: String,
        source_label: String,
        base_config: DownloadConfig,
        probe_rx: Option<mpsc::Receiver<Result<ProbeResult, String>>>,
    ) -> (u64, usize) {
        if self.slots.is_empty() {
            self.next_slot_index = 0;
        }
        let prompt_id = self.next_prompt_id;
        self.next_prompt_id = self.next_prompt_id.saturating_add(1);
        let slot_index = self.next_slot_index;
        self.next_slot_index = self.next_slot_index.saturating_add(1);
        let probing = probe_rx.is_some();
        self.slots.insert(
            prompt_id,
            IncomingWindowSlot {
                slot_index,
                rendered_once: false,
                surface: PopupSurfaceState::raised(),
                last_title: String::new(),
                url,
                filename,
                dest_dir,
                connections: connections.clamp(1, 32),
                speed_limit,
                source_label,
                base_config,
                error: None,
                probing,
                probe_result: None,
                probe_rx,
            },
        );
        (prompt_id, slot_index)
    }

    pub fn dismiss(&mut self, prompt_id: u64) {
        self.slots.remove(&prompt_id);
        if self.slots.is_empty() {
            self.next_slot_index = 0;
        }
    }

    pub fn any_probing(&self) -> bool {
        self.slots.values().any(|s| s.probing)
    }
}

/// Computes a staggered, on-screen initial position for a Start Download window.
pub fn incoming_window_position(
    monitor_size: Option<Vec2>,
    window_size: Vec2,
    slot_index: usize,
) -> [f32; 2] {
    let step = (slot_index % 6) as f32 * 32.0;
    if let Some(mon) = monitor_size {
        if mon.x >= window_size.x && mon.y >= window_size.y {
            let margin = 40.0_f32;
            let base_x = ((mon.x - window_size.x) * 0.5).max(margin);
            let base_y = ((mon.y - window_size.y) * 0.5).max(margin);
            let max_x = (mon.x - window_size.x - margin).max(margin);
            let max_y = (mon.y - window_size.y - margin).max(margin);
            let x = (base_x + (step - 48.0)).clamp(margin, max_x).round();
            let y = (base_y + (step - 48.0)).clamp(margin, max_y).round();
            return [x, y];
        }
    }
    [180.0 + step, 120.0 + step]
}

enum IncomingAction {
    StartNow,
    DownloadLater,
    Cancel,
}

#[derive(Clone)]
struct IncomingSnapshot {
    url: String,
    filename: String,
    dest_dir: String,
    connections: usize,
    speed_limit: String,
    source_label: String,
    base_config: DownloadConfig,
    error: Option<String>,
    probing: bool,
    probe_result: Option<ProbeResult>,
    last_title: String,
    palette: Palette,
}

/// Registers (or keeps alive) an independent deferred OS viewport for one incoming download.
///
/// Each incoming link gets its own `ViewportId` and native window with minimize and close
/// controls, without waking or showing a hidden main window.
#[allow(clippy::too_many_arguments)]
pub fn ensure_incoming_viewport_for(
    ctx: &egui::Context,
    prompt_id: u64,
    slot_index: usize,
    monitor_size: Option<Vec2>,
    shared: Arc<Mutex<IncomingSharedState>>,
    manager: DownloadManager,
    app_icon: &Arc<egui::IconData>,
    main_hwnd: Option<isize>,
) {
    let os_title = shared
        .lock()
        .ok()
        .and_then(|s| s.slots.get(&prompt_id).map(|sl| sl.filename.clone()))
        .map(|name| format!("Start Download — {}", truncate_middle(&name, 36)))
        .unwrap_or_else(|| "Start Download".into());

    let init_pos = incoming_window_position(monitor_size, INCOMING_WINDOW_SIZE, slot_index);

    let window_level = shared
        .lock()
        .ok()
        .and_then(|s| s.slots.get(&prompt_id).map(|sl| sl.surface.window_level()))
        .unwrap_or(WindowLevel::AlwaysOnTop);

    let builder = egui::ViewportBuilder::default()
        .with_title(os_title)
        .with_decorations(false)
        .with_position(init_pos)
        .with_inner_size([INCOMING_WINDOW_SIZE.x, INCOMING_WINDOW_SIZE.y])
        .with_min_inner_size([460.0, 310.0])
        .with_resizable(true)
        .with_window_level(window_level)
        .with_icon(Arc::clone(app_icon));

    let vp_id = incoming_viewport_id_for(prompt_id);
    ctx.show_viewport_deferred(vp_id, builder, move |vp_ctx, class| {
        if class == ViewportClass::Embedded {
            render_embedded_incoming(vp_ctx, prompt_id, &shared, &manager, main_hwnd);
            return;
        }

        if vp_ctx.input(|i| i.viewport().close_requested()) {
            vp_ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            if let Ok(mut s) = shared.lock() {
                s.dismiss(prompt_id);
            }
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        let Some(mut snap) = shared.lock().ok().and_then(|mut s| {
            let pal = s.palette;
            let slot = s.slots.get_mut(&prompt_id)?;
            slot.poll_probe();
            Some(IncomingSnapshot {
                url: slot.url.clone(),
                filename: slot.filename.clone(),
                dest_dir: slot.dest_dir.clone(),
                connections: slot.connections,
                speed_limit: slot.speed_limit.clone(),
                source_label: slot.source_label.clone(),
                base_config: slot.base_config.clone(),
                error: slot.error.clone(),
                probing: slot.probing,
                probe_result: slot.probe_result.clone(),
                last_title: slot.last_title.clone(),
                palette: pal,
            })
        }) else {
            vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        };

        let pal = snap.palette;
        let os_title = format!("Start Download — {}", truncate_middle(&snap.filename, 36));
        if os_title != snap.last_title {
            vp_ctx.send_viewport_cmd(ViewportCommand::Title(os_title.clone()));
            if let Ok(mut s) = shared.lock() {
                if let Some(slot) = s.slots.get_mut(&prompt_id) {
                    slot.last_title = os_title;
                }
            }
        }

        handle_borderless_resize(vp_ctx);

        let mut action = None;
        let mut minimize_to_taskbar = false;
        let id_salt = egui::Id::new(("adm_incoming_vp", prompt_id));

        // 1. Custom draggable title bar with Minimize and Close controls.
        egui::TopBottomPanel::top(id_salt.with("titlebar"))
            .exact_height(36.0)
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(egui::Margin {
                        left: 12,
                        right: 4,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(vp_ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let controls_w = 76.0_f32;
                    let drag_w = (ui.available_width() - controls_w).max(60.0);
                    let (drag_rect, drag_resp) =
                        ui.allocate_exact_size(Vec2::new(drag_w, 34.0), Sense::click_and_drag());
                    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                        vp_ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }

                    let logo_rect = Rect::from_center_size(
                        Pos2::new(drag_rect.left() + 9.0, drag_rect.center().y),
                        Vec2::splat(18.0),
                    );
                    paint_icon(ui.painter(), logo_rect, IconKind::Logo, pal.accent);

                    let text_pos = Pos2::new(logo_rect.right() + 8.0, drag_rect.center().y);
                    ui.painter().text(
                        text_pos,
                        egui::Align2::LEFT_CENTER,
                        "Start Download",
                        egui::FontId::proportional(12.5),
                        pal.text_primary,
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if titlebar_icon_btn(ui, IconKind::WindowClose, "Close", true, pal)
                            .clicked()
                        {
                            action = Some(IncomingAction::Cancel);
                        }
                        if titlebar_icon_btn(ui, IconKind::WindowMinimize, "Minimize", false, pal)
                            .clicked()
                        {
                            minimize_to_taskbar = true;
                        }
                    });
                });
            });

        // 2. Pinned bottom footer with Start Download / Download Later / Cancel.
        egui::TopBottomPanel::bottom(id_salt.with("footer"))
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(vp_ctx, |ui| {
                ui.horizontal(|ui| {
                    if primary_icon_button(ui, IconKind::Play, "Start Download", true, pal)
                        .clicked()
                    {
                        action = Some(IncomingAction::StartNow);
                    }
                    if icon_button(ui, IconKind::Clock, "Download Later", true, pal).clicked() {
                        action = Some(IncomingAction::DownloadLater);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Cancel").clicked() {
                            action = Some(IncomingAction::Cancel);
                        }
                    });
                });
            });

        // 3. Scrollable body with summary card and editable URL/destination/options.
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(vp_ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(id_salt.with("body_scroll"))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        render_incoming_body(ui, &mut snap, pal);
                    });
            });

        // Persist user edits back into shared state.
        if let Ok(mut s) = shared.lock() {
            if let Some(slot) = s.slots.get_mut(&prompt_id) {
                slot.url = snap.url.clone();
                slot.dest_dir = snap.dest_dir.clone();
                slot.connections = snap.connections;
                slot.speed_limit = snap.speed_limit.clone();
                slot.error = snap.error.clone();
                slot.rendered_once = true;
            }
        }

        let full_rect = vp_ctx.screen_rect();
        vp_ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                id_salt.with("border"),
            ))
            .rect_stroke(
                full_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0_f32, pal.border),
                egui::StrokeKind::Inside,
            );

        if action.is_none()
            && !vp_ctx.wants_keyboard_input()
            && vp_ctx.input(|i| i.key_pressed(egui::Key::Escape))
        {
            action = Some(IncomingAction::Cancel);
        }

        let mut keep_open = true;
        if let Some(act) = action {
            match act {
                IncomingAction::Cancel => {
                    if let Ok(mut s) = shared.lock() {
                        s.dismiss(prompt_id);
                    }
                    keep_open = false;
                }
                IncomingAction::StartNow | IncomingAction::DownloadLater => {
                    let is_start_now = matches!(act, IncomingAction::StartNow);
                    let url = snap.url.trim().to_string();
                    if !url.starts_with("http://") && !url.starts_with("https://") {
                        if let Ok(mut s) = shared.lock() {
                            if let Some(slot) = s.slots.get_mut(&prompt_id) {
                                slot.error = Some("URL must start with http:// or https://".into());
                            }
                        }
                    } else {
                        match parse_rate(&snap.speed_limit) {
                            Ok(bps) => {
                                let mut cfg = snap.base_config.clone();
                                cfg.max_connections = snap.connections;
                                cfg.speed_limit_bps = bps;
                                let output_dir = PathBuf::from(snap.dest_dir.trim());
                                let filename_hint = (!snap.filename.trim().is_empty())
                                    .then(|| snap.filename.clone());
                                if let Some(dup) = manager.find_duplicate(
                                    &url,
                                    &output_dir,
                                    filename_hint.as_deref(),
                                ) {
                                    match dup {
                                        DuplicateMatch::AlreadyCompleted {
                                            existing_id,
                                            filename,
                                            file_path,
                                            file_size,
                                        } => {
                                            if let Ok(mut s) = shared.lock() {
                                                s.completed_events.push(
                                                    IncomingCompletedEvent::PromptAlreadyCompleted(
                                                        Box::new(CompletedDuplicatePrompt {
                                                            existing_id,
                                                            filename,
                                                            file_path,
                                                            file_size,
                                                            new_url: url,
                                                            output_dir,
                                                            new_config: cfg,
                                                        }),
                                                    ),
                                                );
                                                s.dismiss(prompt_id);
                                            }
                                            keep_open = false;
                                        }
                                        DuplicateMatch::AlreadyActive { existing_id, .. } => {
                                            if let Ok(mut s) = shared.lock() {
                                                s.completed_events.push(
                                                    IncomingCompletedEvent::FocusExisting(
                                                        existing_id,
                                                    ),
                                                );
                                                s.dismiss(prompt_id);
                                            }
                                            keep_open = false;
                                        }
                                        DuplicateMatch::Resumable {
                                            existing_id,
                                            existing_url,
                                            ..
                                        } => {
                                            if is_start_now {
                                                let candidate =
                                                    (url != existing_url).then_some((url, cfg));
                                                let _ = manager
                                                    .try_resume_existing(&existing_id, candidate);
                                                if let Ok(mut s) = shared.lock() {
                                                    s.completed_events.push(
                                                        IncomingCompletedEvent::ResumedExisting(
                                                            existing_id,
                                                        ),
                                                    );
                                                    s.dismiss(prompt_id);
                                                }
                                            } else if let Ok(mut s) = shared.lock() {
                                                s.completed_events.push(
                                                    IncomingCompletedEvent::FocusExisting(
                                                        existing_id,
                                                    ),
                                                );
                                                s.dismiss(prompt_id);
                                            }
                                            keep_open = false;
                                        }
                                    }
                                } else {
                                    let res = if is_start_now {
                                        manager.enqueue_with_filename(
                                            url,
                                            output_dir,
                                            filename_hint,
                                            Some(cfg),
                                        )
                                    } else {
                                        manager.enqueue_paused_with_filename(
                                            url,
                                            output_dir,
                                            filename_hint,
                                            Some(cfg),
                                        )
                                    };
                                    match res {
                                        Ok(id) => {
                                            if let Ok(mut s) = shared.lock() {
                                                s.completed_events.push(if is_start_now {
                                                    IncomingCompletedEvent::Started(id)
                                                } else {
                                                    IncomingCompletedEvent::QueuedLater(id)
                                                });
                                                s.dismiss(prompt_id);
                                            }
                                            keep_open = false;
                                        }
                                        Err(e) => {
                                            if let Ok(mut s) = shared.lock() {
                                                if let Some(slot) = s.slots.get_mut(&prompt_id) {
                                                    slot.error = Some(e.to_string());
                                                }
                                            }
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                if let Ok(mut s) = shared.lock() {
                                    if let Some(slot) = s.slots.get_mut(&prompt_id) {
                                        slot.error = Some(e);
                                    }
                                }
                            }
                        }
                    }
                }
            }
        }

        if !keep_open {
            vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        let os_minimized = vp_ctx.input(|i| i.viewport().minimized) == Some(true);
        if minimize_to_taskbar || os_minimized {
            let was_topmost = shared
                .lock()
                .ok()
                .and_then(|mut s| s.slots.get_mut(&prompt_id).map(|sl| sl.surface.cancel()))
                .unwrap_or(false);
            if was_topmost || minimize_to_taskbar {
                vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            }
            if minimize_to_taskbar {
                vp_ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        } else {
            let surface_step = shared.lock().ok().and_then(|mut s| {
                s.slots
                    .get_mut(&prompt_id)
                    .map(|sl| sl.surface.on_frame_painted(Instant::now()))
            });
            if let Some(step) = surface_step {
                apply_popup_surface_step(vp_ctx, step);
            }
        }

        if snap.probing {
            vp_ctx.request_repaint_after(Duration::from_millis(100));
        }
    });
}

fn render_embedded_incoming(
    ctx: &egui::Context,
    prompt_id: u64,
    shared: &Arc<Mutex<IncomingSharedState>>,
    manager: &DownloadManager,
    main_hwnd: Option<isize>,
) {
    let Some(mut snap) = shared.lock().ok().and_then(|mut s| {
        let pal = s.palette;
        let slot = s.slots.get_mut(&prompt_id)?;
        slot.poll_probe();
        Some(IncomingSnapshot {
            url: slot.url.clone(),
            filename: slot.filename.clone(),
            dest_dir: slot.dest_dir.clone(),
            connections: slot.connections,
            speed_limit: slot.speed_limit.clone(),
            source_label: slot.source_label.clone(),
            base_config: slot.base_config.clone(),
            error: slot.error.clone(),
            probing: slot.probing,
            probe_result: slot.probe_result.clone(),
            last_title: slot.last_title.clone(),
            palette: pal,
        })
    }) else {
        return;
    };

    let pal = snap.palette;
    let mut keep_window = true;
    let mut action = None;

    egui::Window::new(format!(
        "Start Download — {}",
        truncate_middle(&snap.filename, 36)
    ))
    .id(egui::Id::new(("adm_incoming_embedded", prompt_id)))
    .open(&mut keep_window)
    .collapsible(true)
    .resizable(true)
    .default_width(500.0)
    .show(ctx, |ui| {
        render_incoming_body(ui, &mut snap, pal);
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if primary_icon_button(ui, IconKind::Play, "Start Download", true, pal).clicked() {
                action = Some(IncomingAction::StartNow);
            }
            if icon_button(ui, IconKind::Clock, "Download Later", true, pal).clicked() {
                action = Some(IncomingAction::DownloadLater);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Cancel").clicked() {
                    action = Some(IncomingAction::Cancel);
                }
            });
        });
    });

    if let Ok(mut s) = shared.lock() {
        if let Some(slot) = s.slots.get_mut(&prompt_id) {
            slot.url = snap.url.clone();
            slot.dest_dir = snap.dest_dir.clone();
            slot.connections = snap.connections;
            slot.speed_limit = snap.speed_limit.clone();
            slot.error = snap.error.clone();
        }
    }

    if !keep_window && action.is_none() {
        action = Some(IncomingAction::Cancel);
    }

    if let Some(act) = action {
        match act {
            IncomingAction::Cancel => {
                if let Ok(mut s) = shared.lock() {
                    s.dismiss(prompt_id);
                }
                crate::tray::nudge_hidden_window_repaint(main_hwnd);
                ctx.request_repaint_of(ViewportId::ROOT);
            }
            IncomingAction::StartNow | IncomingAction::DownloadLater => {
                let is_start_now = matches!(act, IncomingAction::StartNow);
                let url = snap.url.trim().to_string();
                if !url.starts_with("http://") && !url.starts_with("https://") {
                    if let Ok(mut s) = shared.lock() {
                        if let Some(slot) = s.slots.get_mut(&prompt_id) {
                            slot.error = Some("URL must start with http:// or https://".into());
                        }
                    }
                    return;
                }
                match parse_rate(&snap.speed_limit) {
                    Ok(bps) => {
                        let mut cfg = snap.base_config.clone();
                        cfg.max_connections = snap.connections;
                        cfg.speed_limit_bps = bps;
                        let output_dir = PathBuf::from(snap.dest_dir.trim());
                        let filename_hint =
                            (!snap.filename.trim().is_empty()).then(|| snap.filename.clone());
                        if let Some(dup) =
                            manager.find_duplicate(&url, &output_dir, filename_hint.as_deref())
                        {
                            match dup {
                                DuplicateMatch::AlreadyCompleted {
                                    existing_id,
                                    filename,
                                    file_path,
                                    file_size,
                                } => {
                                    if let Ok(mut s) = shared.lock() {
                                        s.completed_events.push(
                                            IncomingCompletedEvent::PromptAlreadyCompleted(
                                                Box::new(CompletedDuplicatePrompt {
                                                    existing_id,
                                                    filename,
                                                    file_path,
                                                    file_size,
                                                    new_url: url,
                                                    output_dir,
                                                    new_config: cfg,
                                                }),
                                            ),
                                        );
                                        s.dismiss(prompt_id);
                                    }
                                }
                                DuplicateMatch::AlreadyActive { existing_id, .. } => {
                                    if let Ok(mut s) = shared.lock() {
                                        s.completed_events.push(
                                            IncomingCompletedEvent::FocusExisting(existing_id),
                                        );
                                        s.dismiss(prompt_id);
                                    }
                                }
                                DuplicateMatch::Resumable {
                                    existing_id,
                                    existing_url,
                                    ..
                                } => {
                                    if is_start_now {
                                        let candidate = (url != existing_url).then_some((url, cfg));
                                        let _ =
                                            manager.try_resume_existing(&existing_id, candidate);
                                        if let Ok(mut s) = shared.lock() {
                                            s.completed_events.push(
                                                IncomingCompletedEvent::ResumedExisting(
                                                    existing_id,
                                                ),
                                            );
                                            s.dismiss(prompt_id);
                                        }
                                    } else if let Ok(mut s) = shared.lock() {
                                        s.completed_events.push(
                                            IncomingCompletedEvent::FocusExisting(existing_id),
                                        );
                                        s.dismiss(prompt_id);
                                    }
                                }
                            }
                            crate::tray::nudge_hidden_window_repaint(main_hwnd);
                            ctx.request_repaint_of(ViewportId::ROOT);
                        } else {
                            let res = if is_start_now {
                                manager.enqueue_with_filename(
                                    url,
                                    output_dir,
                                    filename_hint,
                                    Some(cfg),
                                )
                            } else {
                                manager.enqueue_paused_with_filename(
                                    url,
                                    output_dir,
                                    filename_hint,
                                    Some(cfg),
                                )
                            };
                            match res {
                                Ok(id) => {
                                    if let Ok(mut s) = shared.lock() {
                                        s.completed_events.push(if is_start_now {
                                            IncomingCompletedEvent::Started(id)
                                        } else {
                                            IncomingCompletedEvent::QueuedLater(id)
                                        });
                                        s.dismiss(prompt_id);
                                    }
                                    crate::tray::nudge_hidden_window_repaint(main_hwnd);
                                    ctx.request_repaint_of(ViewportId::ROOT);
                                }
                                Err(e) => {
                                    if let Ok(mut s) = shared.lock() {
                                        if let Some(slot) = s.slots.get_mut(&prompt_id) {
                                            slot.error = Some(e.to_string());
                                        }
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        if let Ok(mut s) = shared.lock() {
                            if let Some(slot) = s.slots.get_mut(&prompt_id) {
                                slot.error = Some(e);
                            }
                        }
                    }
                }
            }
        }
    }
}

fn render_incoming_body(ui: &mut egui::Ui, item: &mut IncomingSnapshot, pal: Palette) {
    egui::Frame::NONE
        .fill(pal.surface_alt)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (badge, _) = ui.allocate_exact_size(Vec2::splat(34.0), Sense::hover());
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
                    ui.add(
                        egui::Label::new(
                            RichText::new(&item.filename)
                                .strong()
                                .color(pal.text_primary),
                        )
                        .wrap(),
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
                        format!("From {}  |  {size_str}  |  {range_str}", item.source_label)
                    } else {
                        format!("From {}", item.source_label)
                    };
                    ui.label(RichText::new(status_line).small().color(pal.text_muted));
                });
            });
            if !item.base_config.headers.is_empty() {
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Browser session headers (Referer / Cookies) attached")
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

    if let Some(ref err) = item.error {
        ui.add_space(4.0);
        ui.label(RichText::new(err).small().color(pal.failed_seg));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::AppearanceSettings;
    use crate::ui::complete_window::complete_viewport_id_for;
    use crate::ui::mini_window::mini_viewport_id_for;

    #[test]
    fn incoming_viewport_ids_are_distinct_per_prompt_and_from_other_windows() {
        let a = incoming_viewport_id_for(1);
        let b = incoming_viewport_id_for(2);
        let mini = mini_viewport_id_for("1");
        let complete = complete_viewport_id_for("1");
        assert_ne!(a, b);
        assert_ne!(a, mini);
        assert_ne!(a, complete);
        assert_eq!(a, incoming_viewport_id_for(1));
    }

    #[test]
    fn incoming_shared_state_opens_independently_staggers_dismisses_and_resets() {
        let pal = Palette::from_appearance(&AppearanceSettings::default());
        let mut state = IncomingSharedState::new(pal);
        let (id1, slot1) = state.open(
            "https://example.com/a.zip".into(),
            "a.zip".into(),
            "/tmp".into(),
            8,
            "0".into(),
            "Browser Extension".into(),
            DownloadConfig::default(),
            None,
        );
        let (id2, slot2) = state.open(
            "https://example.com/b.zip".into(),
            "b.zip".into(),
            "/tmp".into(),
            4,
            "0".into(),
            "Clipboard".into(),
            DownloadConfig::default(),
            None,
        );
        assert_ne!(id1, id2);
        assert_eq!(slot1, 0);
        assert_eq!(slot2, 1);
        assert_eq!(state.slots.len(), 2);
        assert!(!state.any_probing());

        state.dismiss(id1);
        assert_eq!(state.slots.len(), 1);
        assert!(state.slots.contains_key(&id2));

        state.dismiss(id2);
        assert!(state.slots.is_empty());
        assert_eq!(state.next_slot_index, 0);

        let (id3, slot3) = state.open(
            "https://example.com/c.zip".into(),
            "c.zip".into(),
            "/tmp".into(),
            16,
            "0".into(),
            "Link".into(),
            DownloadConfig::default(),
            None,
        );
        assert_ne!(id3, id2);
        assert_eq!(slot3, 0);
    }

    #[test]
    fn incoming_window_position_staggers_and_stays_on_screen() {
        let mon = Some(Vec2::new(1920.0, 1080.0));
        let p0 = incoming_window_position(mon, INCOMING_WINDOW_SIZE, 0);
        let p1 = incoming_window_position(mon, INCOMING_WINDOW_SIZE, 1);
        assert_ne!(p0, p1);
        for p in [p0, p1] {
            assert!(p[0] >= 40.0);
            assert!(p[1] >= 40.0);
            assert!(p[0] + INCOMING_WINDOW_SIZE.x <= 1920.0);
            assert!(p[1] + INCOMING_WINDOW_SIZE.y <= 1080.0);
        }

        let fallback0 = incoming_window_position(None, INCOMING_WINDOW_SIZE, 0);
        let fallback1 = incoming_window_position(None, INCOMING_WINDOW_SIZE, 1);
        assert_eq!(fallback0, [180.0, 120.0]);
        assert_eq!(fallback1, [212.0, 152.0]);
    }
}
