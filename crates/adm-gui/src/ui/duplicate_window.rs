use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration, Instant};

use adm_core::{CompletedDuplicatePrompt, DownloadConfig, DownloadManager, ResumeFailureEvent};
use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2, ViewportClass,
    ViewportCommand, ViewportId, WindowLevel,
};
use tokio::runtime::Handle;

use crate::theme::{input_margin, Palette};
use crate::ui::format::{format_bytes, open_file};
use crate::ui::icons::{icon_button, paint_icon, primary_icon_button, IconKind};
use crate::ui::mini_window::{
    apply_popup_surface_step, handle_borderless_resize, titlebar_icon_btn, truncate_middle,
    PopupSurfaceState,
};

/// Default logical size for each independent Duplicate / Refresh Link popup window.
pub const DUPLICATE_WINDOW_SIZE: Vec2 = Vec2::new(540.0, 290.0);

/// Stable viewport ID for an individual duplicate or resume-recovery prompt window.
pub fn duplicate_viewport_id_for(slot_id: u64) -> ViewportId {
    ViewportId::from_hash_of(("adm_duplicate_recovery_window", slot_id))
}

/// Event emitted back to `AdmApp` when a duplicate or link-refresh action succeeds.
#[derive(Debug, Clone)]
pub enum DuplicateCompletedEvent {
    Restarted(String),
    StartedFresh(String),
    RefreshedAndResumed(String),
}

/// Payload for an independent Duplicate / Resume-Recovery popup window.
pub enum DuplicateSlotKind {
    AlreadyCompleted {
        existing_id: Option<String>,
        filename: String,
        file_path: PathBuf,
        file_size: u64,
        new_url: String,
        output_dir: PathBuf,
        new_config: Box<DownloadConfig>,
    },
    ResumeRecovery {
        download_id: String,
        filename: String,
        current_url: String,
        new_url_input: String,
        downloaded_bytes: u64,
        total_bytes: Option<u64>,
        reason: String,
        validating: bool,
        validate_rx: Option<mpsc::Receiver<Result<(), String>>>,
        error: Option<String>,
    },
}

/// Per-slot state for one independent duplicate / refresh-link viewport.
pub struct DuplicateWindowSlot {
    pub slot_index: usize,
    pub rendered_once: bool,
    pub surface: PopupSurfaceState,
    pub kind: DuplicateSlotKind,
}

impl DuplicateWindowSlot {
    pub fn title(&self) -> String {
        match &self.kind {
            DuplicateSlotKind::AlreadyCompleted { filename, .. } => {
                format!("File Already Exists — {}", truncate_middle(filename, 32))
            }
            DuplicateSlotKind::ResumeRecovery { filename, .. } => {
                format!("Refresh Link — {}", truncate_middle(filename, 36))
            }
        }
    }

    pub fn header_label(&self) -> &'static str {
        match &self.kind {
            DuplicateSlotKind::AlreadyCompleted { .. } => "File Already Downloaded",
            DuplicateSlotKind::ResumeRecovery { .. } => "Resume Failed — Refresh Link",
        }
    }

    pub fn poll_validate(&mut self) -> Option<Result<String, String>> {
        if let DuplicateSlotKind::ResumeRecovery {
            download_id,
            validating,
            validate_rx,
            error,
            ..
        } = &mut self.kind
        {
            if let Some(rx) = validate_rx.as_ref() {
                if let Ok(res) = rx.try_recv() {
                    *validating = false;
                    *validate_rx = None;
                    return match res {
                        Ok(()) => Some(Ok(download_id.clone())),
                        Err(e) => {
                            *error = Some(e.clone());
                            Some(Err(e))
                        }
                    };
                }
            }
        }
        None
    }
}

/// Shared state synchronized between `AdmApp` and duplicate / refresh-link viewports.
pub struct DuplicateSharedState {
    pub slots: BTreeMap<u64, DuplicateWindowSlot>,
    pub palette: Palette,
    pub next_id: u64,
    pub next_slot_index: usize,
    pub completed_events: Vec<DuplicateCompletedEvent>,
}

impl DuplicateSharedState {
    pub fn new(palette: Palette) -> Self {
        Self {
            slots: BTreeMap::new(),
            palette,
            next_id: 1,
            next_slot_index: 0,
            completed_events: Vec::new(),
        }
    }

    pub fn open_already_completed(&mut self, prompt: CompletedDuplicatePrompt) -> u64 {
        // Deduplicate if an AlreadyCompleted popup for the same path is already open.
        for (&id, slot) in &mut self.slots {
            if let DuplicateSlotKind::AlreadyCompleted {
                file_path,
                new_url,
                new_config,
                ..
            } = &mut slot.kind
            {
                if same_path(file_path, &prompt.file_path) {
                    *new_url = prompt.new_url;
                    **new_config = prompt.new_config;
                    slot.surface.request_raise();
                    return id;
                }
            }
        }
        if self.slots.is_empty() {
            self.next_slot_index = 0;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let slot_index = self.next_slot_index;
        self.next_slot_index = self.next_slot_index.saturating_add(1);
        self.slots.insert(
            id,
            DuplicateWindowSlot {
                slot_index,
                rendered_once: false,
                surface: PopupSurfaceState::raised(),
                kind: DuplicateSlotKind::AlreadyCompleted {
                    existing_id: prompt.existing_id,
                    filename: prompt.filename,
                    file_path: prompt.file_path,
                    file_size: prompt.file_size,
                    new_url: prompt.new_url,
                    output_dir: prompt.output_dir,
                    new_config: Box::new(prompt.new_config),
                },
            },
        );
        id
    }

    pub fn open_resume_recovery(&mut self, ev: ResumeFailureEvent) -> u64 {
        let initial_input = ev
            .candidate_url
            .clone()
            .unwrap_or_else(|| ev.current_url.clone());

        // Deduplicate if a ResumeRecovery popup for the same download is already open.
        for (&id, slot) in &mut self.slots {
            if let DuplicateSlotKind::ResumeRecovery {
                download_id,
                reason,
                new_url_input,
                downloaded_bytes,
                total_bytes,
                ..
            } = &mut slot.kind
            {
                if download_id == &ev.download_id {
                    *reason = ev.reason;
                    *downloaded_bytes = ev.downloaded_bytes;
                    *total_bytes = ev.total_bytes;
                    if let Some(cand) = ev.candidate_url {
                        *new_url_input = cand;
                    }
                    slot.surface.request_raise();
                    return id;
                }
            }
        }

        if self.slots.is_empty() {
            self.next_slot_index = 0;
        }
        let id = self.next_id;
        self.next_id = self.next_id.saturating_add(1);
        let slot_index = self.next_slot_index;
        self.next_slot_index = self.next_slot_index.saturating_add(1);
        self.slots.insert(
            id,
            DuplicateWindowSlot {
                slot_index,
                rendered_once: false,
                surface: PopupSurfaceState::raised(),
                kind: DuplicateSlotKind::ResumeRecovery {
                    download_id: ev.download_id,
                    filename: ev.filename,
                    current_url: ev.current_url,
                    new_url_input: initial_input,
                    downloaded_bytes: ev.downloaded_bytes,
                    total_bytes: ev.total_bytes,
                    reason: ev.reason,
                    validating: false,
                    validate_rx: None,
                    error: None,
                },
            },
        );
        id
    }

    pub fn dismiss(&mut self, slot_id: u64) {
        self.slots.remove(&slot_id);
        if self.slots.is_empty() {
            self.next_slot_index = 0;
        }
    }

    pub fn any_validating(&self) -> bool {
        self.slots.values().any(|s| {
            matches!(
                s.kind,
                DuplicateSlotKind::ResumeRecovery {
                    validating: true,
                    ..
                }
            )
        })
    }
}

fn same_path(a: &std::path::Path, b: &std::path::Path) -> bool {
    let norm = |p: &std::path::Path| {
        let s = p.to_string_lossy().replace('\\', "/");
        if cfg!(any(windows, target_os = "macos")) {
            s.to_ascii_lowercase()
        } else {
            s
        }
    };
    norm(a) == norm(b)
}

/// Computes a staggered, on-screen initial position for a duplicate/recovery window.
pub fn duplicate_window_position(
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
    [210.0 + step, 150.0 + step]
}

enum DupAction {
    RestartCompleted,
    OpenExistingFile(PathBuf),
    RefreshLink(String),
    RestartFromRecovery,
    Cancel,
}

#[allow(clippy::too_many_arguments)]
pub fn ensure_duplicate_viewport_for(
    ctx: &egui::Context,
    slot_id: u64,
    slot_index: usize,
    monitor_size: Option<Vec2>,
    shared: Arc<Mutex<DuplicateSharedState>>,
    manager: DownloadManager,
    rt_handle: Handle,
    app_icon: &Arc<egui::IconData>,
    main_hwnd: Option<isize>,
) {
    let os_title = shared
        .lock()
        .ok()
        .and_then(|s| s.slots.get(&slot_id).map(|sl| sl.title()))
        .unwrap_or_else(|| "Arham Download Manager".into());
    let init_pos = duplicate_window_position(monitor_size, DUPLICATE_WINDOW_SIZE, slot_index);

    let window_level = shared
        .lock()
        .ok()
        .and_then(|s| s.slots.get(&slot_id).map(|sl| sl.surface.window_level()))
        .unwrap_or(WindowLevel::AlwaysOnTop);

    let builder = egui::ViewportBuilder::default()
        .with_title(os_title)
        .with_decorations(false)
        .with_position(init_pos)
        .with_inner_size([DUPLICATE_WINDOW_SIZE.x, DUPLICATE_WINDOW_SIZE.y])
        .with_min_inner_size([460.0, 250.0])
        .with_resizable(true)
        .with_window_level(window_level)
        .with_icon(Arc::clone(app_icon));

    let vp_id = duplicate_viewport_id_for(slot_id);
    ctx.show_viewport_deferred(vp_id, builder, move |vp_ctx, class| {
        if class == ViewportClass::Embedded {
            return;
        }

        if vp_ctx.input(|i| i.viewport().close_requested()) {
            vp_ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            if let Ok(mut s) = shared.lock() {
                s.dismiss(slot_id);
            }
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        // Poll async refresh-link validation result first.
        let validated_ok = shared.lock().ok().and_then(|mut s| {
            let slot = s.slots.get_mut(&slot_id)?;
            match slot.poll_validate() {
                Some(Ok(dl_id)) => {
                    s.completed_events
                        .push(DuplicateCompletedEvent::RefreshedAndResumed(dl_id));
                    s.dismiss(slot_id);
                    Some(true)
                }
                _ => None,
            }
        });
        if validated_ok == Some(true) {
            vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        let (pal, header_label, is_completed_kind, is_validating, mut new_url_edit) = {
            let Ok(s) = shared.lock() else { return };
            let Some(slot) = s.slots.get(&slot_id) else {
                vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
                vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                crate::tray::nudge_hidden_window_repaint(main_hwnd);
                vp_ctx.request_repaint_of(ViewportId::ROOT);
                return;
            };
            match &slot.kind {
                DuplicateSlotKind::AlreadyCompleted { .. } => {
                    (s.palette, slot.header_label(), true, false, String::new())
                }
                DuplicateSlotKind::ResumeRecovery {
                    validating,
                    new_url_input,
                    ..
                } => (
                    s.palette,
                    slot.header_label(),
                    false,
                    *validating,
                    new_url_input.clone(),
                ),
            }
        };

        handle_borderless_resize(vp_ctx);

        let mut action = None;
        let mut minimize_to_taskbar = false;
        let id_salt = egui::Id::new(("adm_dup_vp", slot_id));

        // 1. Custom draggable title bar with Minimize beside Close.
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
                        header_label,
                        egui::FontId::proportional(12.5),
                        pal.text_primary,
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if titlebar_icon_btn(ui, IconKind::WindowClose, "Close", true, pal)
                            .clicked()
                        {
                            action = Some(DupAction::Cancel);
                        }
                        if titlebar_icon_btn(ui, IconKind::WindowMinimize, "Minimize", false, pal)
                            .clicked()
                        {
                            minimize_to_taskbar = true;
                        }
                    });
                });
            });

        // 2. Pinned footer.
        egui::TopBottomPanel::bottom(id_salt.with("footer"))
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(vp_ctx, |ui| {
                ui.horizontal(|ui| {
                    if is_completed_kind {
                        if primary_icon_button(
                            ui,
                            IconKind::Restart,
                            "Restart from Beginning",
                            true,
                            pal,
                        )
                        .clicked()
                        {
                            action = Some(DupAction::RestartCompleted);
                        }
                        let fp_opt = shared.lock().ok().and_then(|s| match &s.slots.get(&slot_id)?.kind {
                            DuplicateSlotKind::AlreadyCompleted { file_path, .. } => {
                                Some(file_path.clone())
                            }
                            _ => None,
                        });
                        if let Some(fp) = fp_opt {
                            if icon_button(ui, IconKind::External, "Open File", true, pal).clicked()
                            {
                                action = Some(DupAction::OpenExistingFile(fp));
                            }
                        }
                    } else {
                        let label = if is_validating {
                            "Checking Link..."
                        } else {
                            "Refresh Link & Resume"
                        };
                        if primary_icon_button(
                            ui,
                            IconKind::Play,
                            label,
                            !is_validating,
                            pal,
                        )
                        .clicked()
                        {
                            action = Some(DupAction::RefreshLink(new_url_edit.clone()));
                        }
                        if icon_button(
                            ui,
                            IconKind::Restart,
                            "Restart from Beginning",
                            !is_validating,
                            pal,
                        )
                        .clicked()
                        {
                            action = Some(DupAction::RestartFromRecovery);
                        }
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Cancel").clicked() {
                            action = Some(DupAction::Cancel);
                        }
                    });
                });
            });

        // 3. Body.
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
                        let Ok(mut s) = shared.lock() else { return };
                        let Some(slot) = s.slots.get_mut(&slot_id) else {
                            return;
                        };
                        slot.rendered_once = true;
                        match &mut slot.kind {
                            DuplicateSlotKind::AlreadyCompleted {
                                filename,
                                file_path,
                                file_size,
                                ..
                            } => {
                                egui::Frame::NONE
                                    .fill(pal.surface_alt)
                                    .stroke(Stroke::new(1.0_f32, pal.border))
                                    .corner_radius(8)
                                    .inner_margin(egui::Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.horizontal(|ui| {
                                            let (badge, _) = ui.allocate_exact_size(
                                                Vec2::splat(36.0),
                                                Sense::hover(),
                                            );
                                            let tint = Color32::from_rgba_unmultiplied(
                                                pal.retrying_seg.r(),
                                                pal.retrying_seg.g(),
                                                pal.retrying_seg.b(),
                                                42,
                                            );
                                            ui.painter().rect_filled(
                                                badge,
                                                CornerRadius::same(10),
                                                tint,
                                            );
                                            paint_icon(
                                                ui.painter(),
                                                badge.shrink(8.0),
                                                IconKind::Alert,
                                                pal.retrying_seg,
                                            );
                                            ui.add_space(8.0);
                                            ui.vertical(|ui| {
                                                ui.add(
                                                    egui::Label::new(
                                                        RichText::new(filename.as_str())
                                                            .strong()
                                                            .color(pal.text_primary),
                                                    )
                                                    .wrap(),
                                                );
                                                ui.label(
                                                    RichText::new(format!(
                                                        "Size: {}",
                                                        format_bytes(*file_size)
                                                    ))
                                                    .small()
                                                    .color(pal.text_muted),
                                                );
                                            });
                                        });
                                        ui.add_space(8.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(file_path.display().to_string())
                                                    .small()
                                                    .color(pal.text_muted),
                                            )
                                            .wrap(),
                                        );
                                    });
                                ui.add_space(10.0);
                                ui.add(
                                    egui::Label::new(
                                        RichText::new(
                                            "This file has already been downloaded in this folder. Would you like to restart the download from the beginning?",
                                        )
                                        .color(pal.text_primary),
                                    )
                                    .wrap(),
                                );
                            }
                            DuplicateSlotKind::ResumeRecovery {
                                filename,
                                downloaded_bytes,
                                total_bytes,
                                reason,
                                new_url_input,
                                error,
                                ..
                            } => {
                                egui::Frame::NONE
                                    .fill(pal.surface_alt)
                                    .stroke(Stroke::new(1.0_f32, pal.border))
                                    .corner_radius(8)
                                    .inner_margin(egui::Margin::same(12))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(filename.as_str())
                                                    .strong()
                                                    .color(pal.text_primary),
                                            )
                                            .wrap(),
                                        );
                                        let progress_txt = match total_bytes {
                                            Some(t) => format!(
                                                "Saved progress: {} / {}",
                                                format_bytes(*downloaded_bytes),
                                                format_bytes(*t)
                                            ),
                                            None => format!(
                                                "Saved progress: {}",
                                                format_bytes(*downloaded_bytes)
                                            ),
                                        };
                                        ui.label(
                                            RichText::new(progress_txt)
                                                .small()
                                                .color(pal.accent),
                                        );
                                        ui.add_space(4.0);
                                        ui.add(
                                            egui::Label::new(
                                                RichText::new(reason.as_str())
                                                    .small()
                                                    .color(pal.failed_seg),
                                            )
                                            .wrap(),
                                        );
                                    });

                                ui.add_space(10.0);
                                ui.label(
                                    RichText::new("Refreshed Download URL:")
                                        .color(pal.text_primary),
                                );
                                ui.horizontal(|ui| {
                                    let edit_w = (ui.available_width() - 72.0).max(160.0);
                                    ui.add(
                                        egui::TextEdit::singleline(new_url_input)
                                            .desired_width(edit_w)
                                            .margin(input_margin()),
                                    );
                                    if ui.button("Paste").clicked() {
                                        if let Ok(mut cb) = arboard::Clipboard::new() {
                                            if let Ok(text) = cb.get_text() {
                                                let t = text.trim();
                                                if !t.is_empty() {
                                                    *new_url_input = t.to_string();
                                                }
                                            }
                                        }
                                    }
                                });
                                new_url_edit = new_url_input.clone();

                                if let Some(ref err) = error {
                                    ui.add_space(6.0);
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(err).small().color(pal.failed_seg),
                                        )
                                        .wrap(),
                                    );
                                }
                            }
                        }
                    });
            });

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
            action = Some(DupAction::Cancel);
        }

        let mut keep_open = true;
        if let Some(act) = action {
            match act {
                DupAction::Cancel => {
                    if let Ok(mut s) = shared.lock() {
                        s.dismiss(slot_id);
                    }
                    keep_open = false;
                }
                DupAction::OpenExistingFile(fp) => {
                    open_file(&fp);
                    if let Ok(mut s) = shared.lock() {
                        s.dismiss(slot_id);
                    }
                    keep_open = false;
                }
                DupAction::RestartCompleted => {
                    let payload = shared.lock().ok().and_then(|s| match &s.slots.get(&slot_id)?.kind {
                        DuplicateSlotKind::AlreadyCompleted {
                            existing_id,
                            filename,
                            file_path,
                            new_url,
                            output_dir,
                            new_config,
                            ..
                        } => Some((
                            existing_id.clone(),
                            filename.clone(),
                            file_path.clone(),
                            new_url.clone(),
                            output_dir.clone(),
                            (**new_config).clone(),
                        )),
                        _ => None,
                    });
                    if let Some((existing_id, filename, file_path, new_url, output_dir, new_cfg)) =
                        payload
                    {
                        if let Some(id) = existing_id {
                            if manager
                                .restart_with_url(&id, Some(new_url), Some(new_cfg))
                                .is_ok()
                            {
                                if let Ok(mut s) = shared.lock() {
                                    s.completed_events
                                        .push(DuplicateCompletedEvent::Restarted(id));
                                    s.dismiss(slot_id);
                                }
                                keep_open = false;
                            }
                        } else {
                            let _ = std::fs::remove_file(&file_path);
                            if let Ok(new_id) = manager.enqueue_with_filename(
                                new_url,
                                output_dir,
                                Some(filename),
                                Some(new_cfg),
                            ) {
                                if let Ok(mut s) = shared.lock() {
                                    s.completed_events
                                        .push(DuplicateCompletedEvent::StartedFresh(new_id));
                                    s.dismiss(slot_id);
                                }
                                keep_open = false;
                            }
                        }
                    }
                }
                DupAction::RefreshLink(candidate_url) => {
                    let trimmed = candidate_url.trim().to_string();
                    if !trimmed.starts_with("http://") && !trimmed.starts_with("https://") {
                        if let Ok(mut s) = shared.lock() {
                            if let Some(slot) = s.slots.get_mut(&slot_id) {
                                if let DuplicateSlotKind::ResumeRecovery { error, .. } =
                                    &mut slot.kind
                                {
                                    *error = Some("URL must start with http:// or https://".into());
                                }
                            }
                        }
                    } else {
                        let dl_id = shared.lock().ok().and_then(|mut s| {
                            let slot = s.slots.get_mut(&slot_id)?;
                            if let DuplicateSlotKind::ResumeRecovery {
                                download_id,
                                validating,
                                validate_rx,
                                error,
                                ..
                            } = &mut slot.kind
                            {
                                let (tx, rx) = mpsc::channel();
                                *validating = true;
                                *validate_rx = Some(rx);
                                *error = None;
                                Some((download_id.clone(), tx))
                            } else {
                                None
                            }
                        });
                        if let Some((download_id, tx)) = dl_id {
                            let mgr = manager.clone();
                            let wake_ctx = vp_ctx.clone();
                            rt_handle.spawn(async move {
                                let res = mgr
                                    .apply_refreshed_link(&download_id, trimmed, None)
                                    .await
                                    .map_err(|e| e.to_string());
                                let _ = tx.send(res);
                                crate::tray::nudge_hidden_window_repaint(main_hwnd);
                                wake_ctx.request_repaint_of(vp_id);
                                wake_ctx.request_repaint_of(ViewportId::ROOT);
                            });
                        }
                    }
                }
                DupAction::RestartFromRecovery => {
                    let info = shared.lock().ok().and_then(|s| match &s.slots.get(&slot_id)?.kind {
                        DuplicateSlotKind::ResumeRecovery {
                            download_id,
                            current_url,
                            new_url_input,
                            ..
                        } => {
                            let best = new_url_input.trim();
                            let url = if best.starts_with("http://") || best.starts_with("https://")
                            {
                                best.to_string()
                            } else {
                                current_url.clone()
                            };
                            Some((download_id.clone(), url))
                        }
                        _ => None,
                    });
                    if let Some((download_id, url)) = info {
                        if manager
                            .restart_with_url(&download_id, Some(url), None)
                            .is_ok()
                        {
                            if let Ok(mut s) = shared.lock() {
                                s.completed_events
                                    .push(DuplicateCompletedEvent::Restarted(download_id));
                                s.dismiss(slot_id);
                            }
                            keep_open = false;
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
                .and_then(|mut s| s.slots.get_mut(&slot_id).map(|sl| sl.surface.cancel()))
                .unwrap_or(false);
            if was_topmost || minimize_to_taskbar {
                vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            }
            if minimize_to_taskbar {
                vp_ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        } else {
            let surface_step = shared
                .lock()
                .ok()
                .and_then(|mut s| {
                    s.slots
                        .get_mut(&slot_id)
                        .map(|sl| sl.surface.on_frame_painted(Instant::now()))
                });
            if let Some(step) = surface_step {
                apply_popup_surface_step(vp_ctx, step);
            }
        }

        if is_validating {
            vp_ctx.request_repaint_after(Duration::from_millis(80));
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::AppearanceSettings;
    use crate::ui::complete_window::complete_viewport_id_for;
    use crate::ui::incoming_window::incoming_viewport_id_for;
    use crate::ui::mini_window::mini_viewport_id_for;

    #[test]
    fn duplicate_viewport_ids_are_distinct() {
        let a = duplicate_viewport_id_for(1);
        let b = duplicate_viewport_id_for(2);
        assert_ne!(a, b);
        assert_ne!(a, mini_viewport_id_for("1"));
        assert_ne!(a, complete_viewport_id_for("1"));
        assert_ne!(a, incoming_viewport_id_for(1));
    }

    #[test]
    fn duplicate_shared_state_deduplicates_and_resets() {
        let pal = Palette::from_appearance(&AppearanceSettings::default());
        let mut state = DuplicateSharedState::new(pal);

        let p1 = CompletedDuplicatePrompt {
            existing_id: Some("d1".into()),
            filename: "file.mp4".into(),
            file_path: PathBuf::from("/tmp/file.mp4"),
            file_size: 1024,
            new_url: "https://example.com/1".into(),
            output_dir: PathBuf::from("/tmp"),
            new_config: DownloadConfig::default(),
        };
        let p2 = CompletedDuplicatePrompt {
            new_url: "https://example.com/2".into(),
            ..p1.clone()
        };
        let id1 = state.open_already_completed(p1);
        let id2 = state.open_already_completed(p2);
        assert_eq!(id1, id2);
        assert_eq!(state.slots.len(), 1);

        let r1 = ResumeFailureEvent {
            download_id: "r1".into(),
            filename: "a.bin".into(),
            file_path: PathBuf::from("/tmp/a.bin"),
            current_url: "https://example.com/old".into(),
            candidate_url: Some("https://example.com/new".into()),
            downloaded_bytes: 512,
            total_bytes: Some(1024),
            reason: "403 Forbidden".into(),
        };
        let rid1 = state.open_resume_recovery(r1.clone());
        let rid2 = state.open_resume_recovery(r1);
        assert_eq!(rid1, rid2);
        assert_eq!(state.slots.len(), 2);

        state.dismiss(id1);
        state.dismiss(rid1);
        assert!(state.slots.is_empty());
        assert_eq!(state.next_slot_index, 0);
    }
}
