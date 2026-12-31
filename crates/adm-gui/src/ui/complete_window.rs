use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use eframe::egui::{
    self, Color32, CornerRadius, Pos2, Rect, RichText, Sense, Stroke, Vec2, ViewportClass,
    ViewportCommand, ViewportId, WindowLevel,
};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, open_containing_folder, open_file};
use crate::ui::icons::{icon_button, paint_icon, primary_icon_button, IconKind};
use crate::ui::mini_window::{
    apply_popup_surface_step, handle_borderless_resize, titlebar_icon_btn, truncate_middle,
    PopupSurfaceState,
};

/// Default logical size for each independent Download Complete window.
pub const COMPLETE_WINDOW_SIZE: Vec2 = Vec2::new(500.0, 240.0);

/// Stable viewport ID for an individual download's completion popup window.
pub fn complete_viewport_id_for(id: &str) -> ViewportId {
    ViewportId::from_hash_of(("adm_download_complete_window", id))
}

/// Completed download entry shown in its own completion popup window.
#[derive(Debug, Clone)]
pub struct CompletedNotification {
    pub id: String,
    pub filename: String,
    pub file_path: PathBuf,
    pub total_bytes: u64,
}

/// Per-download state for one independent completion popup viewport.
#[derive(Debug, Clone)]
pub struct CompleteWindowSlot {
    pub notification: CompletedNotification,
    pub slot_index: usize,
    pub rendered_once: bool,
    pub surface: PopupSurfaceState,
}

/// Shared state synchronized between the main app loop and per-file completion viewports.
#[derive(Debug)]
pub struct CompleteSharedState {
    pub slots: BTreeMap<String, CompleteWindowSlot>,
    pub palette: Palette,
    pub next_slot_index: usize,
}

impl CompleteSharedState {
    pub fn new(palette: Palette) -> Self {
        Self {
            slots: BTreeMap::new(),
            palette,
            next_slot_index: 0,
        }
    }

    pub fn open(&mut self, notification: CompletedNotification) -> usize {
        if self.slots.is_empty() {
            self.next_slot_index = 0;
        }
        let slot_index = self.next_slot_index;
        self.next_slot_index = self.next_slot_index.saturating_add(1);
        let id = notification.id.clone();
        self.slots.insert(
            id,
            CompleteWindowSlot {
                notification,
                slot_index,
                rendered_once: false,
                surface: PopupSurfaceState::raised(),
            },
        );
        slot_index
    }

    pub fn dismiss(&mut self, id: &str) {
        self.slots.remove(id);
        if self.slots.is_empty() {
            self.next_slot_index = 0;
        }
    }

    pub fn retain_completed<F: Fn(&str) -> bool>(&mut self, keep: F) {
        self.slots.retain(|id, _| keep(id));
        if self.slots.is_empty() {
            self.next_slot_index = 0;
        }
    }
}

/// Computes a staggered, on-screen initial position for a completion window.
pub fn complete_window_position(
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
    [200.0 + step, 140.0 + step]
}

enum CompleteAction {
    OpenFile,
    OpenInExplorer,
    Dismiss,
}

/// Registers (or keeps alive) an independent deferred OS viewport for one completed download.
///
/// Each completed file gets its own `ViewportId` and native window so completion popups appear
/// separately per file without waking or showing a hidden main window.
pub fn ensure_complete_viewport_for(
    ctx: &egui::Context,
    download_id: String,
    slot_index: usize,
    monitor_size: Option<Vec2>,
    shared: Arc<Mutex<CompleteSharedState>>,
    app_icon: &Arc<egui::IconData>,
    main_hwnd: Option<isize>,
) {
    let os_title = shared
        .lock()
        .ok()
        .and_then(|s| {
            s.slots
                .get(&download_id)
                .map(|sl| sl.notification.filename.clone())
        })
        .map(|name| format!("Download Complete — {}", truncate_middle(&name, 36)))
        .unwrap_or_else(|| "Download Complete".into());

    let init_pos = complete_window_position(monitor_size, COMPLETE_WINDOW_SIZE, slot_index);

    let window_level = shared
        .lock()
        .ok()
        .and_then(|s| {
            s.slots
                .get(&download_id)
                .map(|sl| sl.surface.window_level())
        })
        .unwrap_or(WindowLevel::AlwaysOnTop);

    let builder = egui::ViewportBuilder::default()
        .with_title(os_title)
        .with_decorations(false)
        .with_position(init_pos)
        .with_inner_size([COMPLETE_WINDOW_SIZE.x, COMPLETE_WINDOW_SIZE.y])
        .with_min_inner_size([440.0, 210.0])
        .with_resizable(true)
        .with_window_level(window_level)
        .with_icon(Arc::clone(app_icon));

    let vp_id = complete_viewport_id_for(&download_id);
    ctx.show_viewport_deferred(vp_id, builder, move |vp_ctx, class| {
        if class == ViewportClass::Embedded {
            render_embedded_complete(vp_ctx, &download_id, &shared, main_hwnd);
            return;
        }

        if vp_ctx.input(|i| i.viewport().close_requested()) {
            vp_ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            if let Ok(mut s) = shared.lock() {
                s.dismiss(&download_id);
            }
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        let (item, pal) = match shared.lock() {
            Ok(s) => match s.slots.get(&download_id) {
                Some(slot) => (slot.notification.clone(), s.palette),
                None => {
                    vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
                    vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                    crate::tray::nudge_hidden_window_repaint(main_hwnd);
                    vp_ctx.request_repaint_of(ViewportId::ROOT);
                    return;
                }
            },
            Err(_) => return,
        };

        handle_borderless_resize(vp_ctx);

        let mut action = None;
        let mut minimize_to_taskbar = false;
        let id_salt = egui::Id::new(("adm_complete_vp", &download_id));

        // 1. Custom draggable title bar.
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
                        "Download Complete",
                        egui::FontId::proportional(12.5),
                        pal.text_primary,
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;
                        if titlebar_icon_btn(ui, IconKind::WindowClose, "Close", true, pal)
                            .clicked()
                        {
                            action = Some(CompleteAction::Dismiss);
                        }
                        if titlebar_icon_btn(ui, IconKind::WindowMinimize, "Minimize", false, pal)
                            .clicked()
                        {
                            minimize_to_taskbar = true;
                        }
                    });
                });
            });

        // 2. Pinned footer with Open File / Open Folder / Close.
        egui::TopBottomPanel::bottom(id_salt.with("footer"))
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(vp_ctx, |ui| {
                ui.horizontal(|ui| {
                    if primary_icon_button(ui, IconKind::External, "Open File", true, pal).clicked()
                    {
                        action = Some(CompleteAction::OpenFile);
                    }
                    let explorer_label = if cfg!(windows) {
                        "Open in Explorer"
                    } else if cfg!(target_os = "macos") {
                        "Reveal in Finder"
                    } else {
                        "Open Folder"
                    };
                    if icon_button(ui, IconKind::Folder, explorer_label, true, pal).clicked() {
                        action = Some(CompleteAction::OpenInExplorer);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Close").clicked() {
                            action = Some(CompleteAction::Dismiss);
                        }
                    });
                });
            });

        // 3. Body card with completion badge, filename, size, and full path.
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
                        render_complete_card(ui, &item, pal);
                    });
            });

        if let Ok(mut s) = shared.lock() {
            if let Some(slot) = s.slots.get_mut(&download_id) {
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

        if action.is_none() && vp_ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            action = Some(CompleteAction::Dismiss);
        }

        let os_minimized = vp_ctx.input(|i| i.viewport().minimized) == Some(true);
        let mut surface_step = None;
        if let Ok(mut s) = shared.lock() {
            if let Some(slot) = s.slots.get_mut(&download_id) {
                slot.rendered_once = true;
                if action.is_none() && !minimize_to_taskbar && !os_minimized {
                    surface_step = Some(slot.surface.on_frame_painted(Instant::now()));
                }
            }
        }
        if let Some(step) = surface_step {
            apply_popup_surface_step(vp_ctx, step);
        }

        if minimize_to_taskbar || os_minimized {
            let was_topmost = shared
                .lock()
                .ok()
                .and_then(|mut s| s.slots.get_mut(&download_id).map(|sl| sl.surface.cancel()))
                .unwrap_or(false);
            if was_topmost || minimize_to_taskbar {
                vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            }
            if minimize_to_taskbar {
                vp_ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
            }
        }

        if let Some(act) = action {
            match act {
                CompleteAction::OpenFile => open_file(&item.file_path),
                CompleteAction::OpenInExplorer => open_containing_folder(&item.file_path),
                CompleteAction::Dismiss => {}
            }
            if let Ok(mut s) = shared.lock() {
                s.dismiss(&download_id);
            }
            vp_ctx.send_viewport_cmd(ViewportCommand::WindowLevel(WindowLevel::Normal));
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
        }
    });
}

fn render_embedded_complete(
    ctx: &egui::Context,
    download_id: &str,
    shared: &Arc<Mutex<CompleteSharedState>>,
    main_hwnd: Option<isize>,
) {
    let (item, pal) = match shared.lock() {
        Ok(s) => match s.slots.get(download_id) {
            Some(slot) => (slot.notification.clone(), s.palette),
            None => return,
        },
        Err(_) => return,
    };

    let mut keep_open = true;
    let mut action = None;

    egui::Window::new(format!(
        "Download Complete — {}",
        truncate_middle(&item.filename, 36)
    ))
    .id(egui::Id::new(("adm_complete_embedded", download_id)))
    .open(&mut keep_open)
    .collapsible(true)
    .resizable(false)
    .default_width(450.0)
    .show(ctx, |ui| {
        render_complete_card(ui, &item, pal);
        ui.add_space(12.0);
        ui.separator();
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            if primary_icon_button(ui, IconKind::External, "Open File", true, pal).clicked() {
                action = Some(CompleteAction::OpenFile);
            }
            let explorer_label = if cfg!(windows) {
                "Open in Explorer"
            } else if cfg!(target_os = "macos") {
                "Reveal in Finder"
            } else {
                "Open Folder"
            };
            if icon_button(ui, IconKind::Folder, explorer_label, true, pal).clicked() {
                action = Some(CompleteAction::OpenInExplorer);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Close").clicked() {
                    action = Some(CompleteAction::Dismiss);
                }
            });
        });
    });

    if !keep_open && action.is_none() {
        action = Some(CompleteAction::Dismiss);
    }

    if let Some(act) = action {
        match act {
            CompleteAction::OpenFile => open_file(&item.file_path),
            CompleteAction::OpenInExplorer => open_containing_folder(&item.file_path),
            CompleteAction::Dismiss => {}
        }
        if let Ok(mut s) = shared.lock() {
            s.dismiss(download_id);
        }
        crate::tray::nudge_hidden_window_repaint(main_hwnd);
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

fn render_complete_card(ui: &mut egui::Ui, item: &CompletedNotification, pal: Palette) {
    egui::Frame::NONE
        .fill(pal.surface_alt)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let (badge, _) = ui.allocate_exact_size(Vec2::splat(36.0), Sense::hover());
                let tint = Color32::from_rgba_unmultiplied(
                    pal.completed_seg.r(),
                    pal.completed_seg.g(),
                    pal.completed_seg.b(),
                    42,
                );
                ui.painter()
                    .rect_filled(badge, CornerRadius::same(10), tint);
                paint_icon(
                    ui.painter(),
                    badge.shrink(8.0),
                    IconKind::Check,
                    pal.completed_seg,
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
                    ui.label(
                        RichText::new(format!("Size: {}", format_bytes(item.total_bytes)))
                            .small()
                            .color(pal.completed_seg),
                    );
                });
            });
            ui.add_space(8.0);
            ui.add(
                egui::Label::new(
                    RichText::new(item.file_path.display().to_string())
                        .small()
                        .color(pal.text_muted),
                )
                .wrap(),
            );
        });
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::AppearanceSettings;
    use crate::ui::mini_window::mini_viewport_id_for;

    fn sample_notification(id: &str) -> CompletedNotification {
        CompletedNotification {
            id: id.into(),
            filename: format!("file-{id}.zip"),
            file_path: PathBuf::from(format!("/tmp/file-{id}.zip")),
            total_bytes: 1024,
        }
    }

    #[test]
    fn complete_viewport_ids_are_distinct_per_download_and_from_mini() {
        let a = complete_viewport_id_for("alpha");
        let b = complete_viewport_id_for("beta");
        let mini_a = mini_viewport_id_for("alpha");
        assert_ne!(a, b);
        assert_ne!(a, mini_a);
        assert_eq!(a, complete_viewport_id_for("alpha"));
    }

    #[test]
    fn complete_shared_state_opens_staggers_dismisses_and_resets() {
        let pal = Palette::from_appearance(&AppearanceSettings::default());
        let mut state = CompleteSharedState::new(pal);
        assert_eq!(state.open(sample_notification("1")), 0);
        assert_eq!(state.open(sample_notification("2")), 1);
        assert_eq!(state.slots.len(), 2);
        assert_eq!(
            state.slots["1"].surface.window_level(),
            WindowLevel::AlwaysOnTop
        );

        state.dismiss("1");
        assert_eq!(state.slots.len(), 1);
        assert!(state.slots.contains_key("2"));

        state.retain_completed(|id| id == "2");
        assert_eq!(state.slots.len(), 1);

        state.dismiss("2");
        assert!(state.slots.is_empty());
        assert_eq!(state.next_slot_index, 0);
        assert_eq!(state.open(sample_notification("3")), 0);
    }

    #[test]
    fn complete_window_position_staggers_and_stays_on_screen() {
        let mon = Some(Vec2::new(1920.0, 1080.0));
        let p0 = complete_window_position(mon, COMPLETE_WINDOW_SIZE, 0);
        let p1 = complete_window_position(mon, COMPLETE_WINDOW_SIZE, 1);
        assert_ne!(p0, p1);
        for p in [p0, p1] {
            assert!(p[0] >= 40.0);
            assert!(p[1] >= 40.0);
            assert!(p[0] + COMPLETE_WINDOW_SIZE.x <= 1920.0);
            assert!(p[1] + COMPLETE_WINDOW_SIZE.y <= 1080.0);
        }

        let fallback0 = complete_window_position(None, COMPLETE_WINDOW_SIZE, 0);
        let fallback1 = complete_window_position(None, COMPLETE_WINDOW_SIZE, 1);
        assert_eq!(fallback0, [200.0, 140.0]);
        assert_eq!(fallback1, [232.0, 172.0]);
    }
}
