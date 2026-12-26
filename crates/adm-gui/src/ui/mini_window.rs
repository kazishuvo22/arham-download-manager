use std::collections::HashSet;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use adm_core::{DownloadManager, DownloadStatus, ManagedDownload, SegmentState};
use eframe::egui::{
    self, Color32, CornerRadius, CursorIcon, Pos2, Rect, ResizeDirection, RichText, Sense, Stroke,
    Vec2, ViewportClass, ViewportCommand, ViewportId,
};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, format_eta, format_speed};
use crate::ui::icons::{icon_button, paint_icon, status_pill, IconKind};

/// Stable viewport ID for the independent mini download progress window.
pub fn mini_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("adm_mini_progress_window")
}

/// Shared state synchronized between the main window, the deferred mini progress viewport,
/// and the system tray controller.
#[derive(Debug)]
pub struct MiniSharedState {
    pub visible: bool,
    pub tracked_id: Option<String>,
    pub dismissed_ids: HashSet<String>,
    pub palette: Palette,
    pub last_title: String,
    pub mini_hwnd: Option<isize>,
    pub restarted_ids: Vec<String>,
}

impl MiniSharedState {
    pub fn new(palette: Palette) -> Self {
        Self {
            visible: false,
            tracked_id: None,
            dismissed_ids: HashSet::new(),
            palette,
            last_title: String::new(),
            mini_hwnd: None,
            restarted_ids: Vec::new(),
        }
    }

    pub fn open_for(&mut self, id: String) {
        self.dismissed_ids.remove(&id);
        self.tracked_id = Some(id);
        self.visible = true;
    }
}

/// Registers (or keeps alive) the independent deferred OS viewport for the mini progress window.
///
/// Using `show_viewport_deferred` keeps the mini window responsive and repainting on its own
/// loop even while the main window is hidden in the system tray.
pub fn ensure_mini_viewport(
    ctx: &egui::Context,
    shared: Arc<Mutex<MiniSharedState>>,
    manager: DownloadManager,
    app_icon: &Arc<egui::IconData>,
    main_hwnd: Option<isize>,
    has_tray: bool,
) {
    let builder = egui::ViewportBuilder::default()
        .with_title("Arham — Download Progress")
        .with_decorations(false)
        .with_inner_size([540.0, 440.0])
        .with_min_inner_size([460.0, 360.0])
        .with_resizable(true)
        .with_icon(Arc::clone(app_icon));

    ctx.show_viewport_deferred(mini_viewport_id(), builder, move |mini_ctx, class| {
        if class == ViewportClass::Embedded {
            render_embedded_mini(mini_ctx, &shared, &manager, main_hwnd, has_tray);
            return;
        }

        // Capture the native Win32 HWND once so the tray thread can restore the mini window
        // directly without waking a hidden main window.
        #[cfg(windows)]
        {
            let needs_hwnd = shared.lock().is_ok_and(|s| s.mini_hwnd.is_none());
            if needs_hwnd {
                if let Some(h) = capture_mini_hwnd(main_hwnd) {
                    if let Ok(mut s) = shared.lock() {
                        s.mini_hwnd = Some(h);
                    }
                }
            }
        }

        // Always intercept OS close requests and hide the mini window instead of destroying
        // the viewport or pausing/canceling the download.
        if mini_ctx.input(|i| i.viewport().close_requested()) {
            mini_ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            mini_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            if let Ok(mut s) = shared.lock() {
                if let Some(tid) = s.tracked_id.clone() {
                    s.dismissed_ids.insert(tid);
                }
                s.visible = false;
            }
            return;
        }

        let (visible, tracked_id, pal, last_title) = match shared.lock() {
            Ok(s) => (
                s.visible,
                s.tracked_id.clone(),
                s.palette,
                s.last_title.clone(),
            ),
            Err(_) => return,
        };

        if !visible {
            return;
        }

        let items = manager.list_items();
        let unfinished: Vec<&ManagedDownload> = items
            .iter()
            .filter(|i| i.status != DownloadStatus::Completed)
            .collect();

        let Some(selected_item) = tracked_id
            .as_deref()
            .and_then(|id| {
                items
                    .iter()
                    .find(|i| i.id == id && i.status != DownloadStatus::Completed)
            })
            .or_else(|| {
                unfinished
                    .iter()
                    .copied()
                    .find(|i| i.status == DownloadStatus::Active)
            })
            .or_else(|| unfinished.first().copied())
        else {
            if let Ok(mut s) = shared.lock() {
                s.visible = false;
                s.tracked_id = None;
            }
            mini_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            return;
        };

        if tracked_id.as_deref() != Some(selected_item.id.as_str()) {
            if let Ok(mut s) = shared.lock() {
                s.tracked_id = Some(selected_item.id.clone());
            }
        }

        let pct_f32 = selected_item
            .total_bytes
            .filter(|&t| t > 0)
            .map(|t| (selected_item.downloaded_bytes as f64 / t as f64).clamp(0.0, 1.0) as f32)
            .unwrap_or(0.0);
        let pct_text = if selected_item.total_bytes.is_some_and(|t| t > 0) {
            format!("{:.1}%", pct_f32 * 100.0)
        } else {
            "—".into()
        };

        let short_name = truncate_middle(&selected_item.filename, 36);
        let os_title = format!("{pct_text} — {short_name} | Arham");
        if os_title != last_title {
            mini_ctx.send_viewport_cmd(ViewportCommand::Title(os_title.clone()));
            if let Ok(mut s) = shared.lock() {
                s.last_title = os_title;
            }
        }

        // Enable resizing on all edges and corners of the borderless window.
        handle_borderless_resize(mini_ctx);

        let mut hide_mini_only = false;
        let mut hide_and_dismiss_active = false;
        let mut show_main_window = false;
        let mut minimize_to_taskbar = false;
        let mut body_action = None;

        // 1. Custom draggable title bar with [Minimize to Tray] directly beside [_] and [X].
        egui::TopBottomPanel::top("adm_mini_titlebar")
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
            .show(mini_ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let btn_w = 34.0_f32;
                    let btn_count = if has_tray { 3.0 } else { 2.0 };
                    let controls_w = btn_w * btn_count + 8.0;
                    let drag_w = (ui.available_width() - controls_w).max(60.0);

                    let (drag_rect, drag_resp) =
                        ui.allocate_exact_size(Vec2::new(drag_w, 34.0), Sense::click_and_drag());
                    if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                        mini_ctx.send_viewport_cmd(ViewportCommand::StartDrag);
                    }

                    let logo_rect = Rect::from_center_size(
                        Pos2::new(drag_rect.left() + 9.0, drag_rect.center().y),
                        Vec2::splat(18.0),
                    );
                    paint_icon(ui.painter(), logo_rect, IconKind::Logo, pal.accent);

                    let title_label = format!(
                        "{pct_text} — {}",
                        truncate_middle(&selected_item.filename, 34)
                    );
                    let text_pos = Pos2::new(logo_rect.right() + 8.0, drag_rect.center().y);
                    ui.painter().text(
                        text_pos,
                        egui::Align2::LEFT_CENTER,
                        title_label,
                        egui::FontId::proportional(12.5),
                        pal.text_primary,
                    );

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 2.0;

                        if titlebar_icon_btn(ui, IconKind::WindowClose, "Close", true, pal)
                            .clicked()
                        {
                            hide_mini_only = true;
                        }
                        if titlebar_icon_btn(ui, IconKind::WindowMinimize, "Minimize", false, pal)
                            .clicked()
                        {
                            minimize_to_taskbar = true;
                        }
                        if has_tray
                            && titlebar_icon_btn(
                                ui,
                                IconKind::TrayMinimize,
                                "Minimize to tray",
                                false,
                                pal,
                            )
                            .clicked()
                        {
                            hide_and_dismiss_active = true;
                        }
                    });
                });
            });

        // 2. Pinned bottom footer so buttons are never clipped at any window size.
        egui::TopBottomPanel::bottom("adm_mini_footer")
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(egui::Margin::symmetric(14, 10)),
            )
            .show(mini_ctx, |ui| {
                ui.horizontal(|ui| {
                    let can_pause = matches!(
                        selected_item.status,
                        DownloadStatus::Active | DownloadStatus::Pending
                    );
                    let can_resume = matches!(
                        selected_item.status,
                        DownloadStatus::Paused | DownloadStatus::Failed | DownloadStatus::Cancelled
                    );

                    if can_pause {
                        if icon_button(ui, IconKind::Pause, "Pause", true, pal).clicked() {
                            body_action = Some(MiniAction::Pause(selected_item.id.clone()));
                        }
                        if icon_button(ui, IconKind::Stop, "Cancel", true, pal).clicked() {
                            body_action = Some(MiniAction::Cancel(selected_item.id.clone()));
                        }
                    } else if can_resume {
                        if icon_button(ui, IconKind::Play, "Resume", true, pal).clicked() {
                            body_action = Some(MiniAction::Resume(selected_item.id.clone()));
                        }
                        if icon_button(ui, IconKind::Restart, "Restart", true, pal).clicked() {
                            body_action = Some(MiniAction::Restart(selected_item.id.clone()));
                        }
                    }

                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.button("Main Window").clicked() {
                            show_main_window = true;
                        }
                    });
                });
            });

        // 3. Scrollable body with progress card, transfer grid, and SEGMENTS table.
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface)
                    .inner_margin(egui::Margin::same(14)),
            )
            .show(mini_ctx, |ui| {
                if let Some(a) = render_mini_body(ui, selected_item, &unfinished, pct_f32, pal) {
                    body_action = Some(a);
                }
            });

        // Subtle crisp 1px outer frame border for the borderless window.
        let full_rect = mini_ctx.screen_rect();
        mini_ctx
            .layer_painter(egui::LayerId::new(
                egui::Order::Foreground,
                egui::Id::new("adm_mini_border"),
            ))
            .rect_stroke(
                full_rect,
                CornerRadius::ZERO,
                Stroke::new(1.0_f32, pal.border),
                egui::StrokeKind::Inside,
            );

        if let Some(a) = body_action {
            match a {
                MiniAction::Pause(id) => manager.pause(&id),
                MiniAction::Resume(id) => {
                    let _ = manager.resume(&id);
                }
                MiniAction::Cancel(id) => manager.cancel(&id),
                MiniAction::Restart(id) => {
                    if let Ok(mut s) = shared.lock() {
                        s.restarted_ids.push(id.clone());
                    }
                    let _ = manager.restart(&id);
                }
                MiniAction::SelectTracked(id) => {
                    if let Ok(mut s) = shared.lock() {
                        s.tracked_id = Some(id);
                    }
                }
            }
        }

        if minimize_to_taskbar {
            mini_ctx.send_viewport_cmd(ViewportCommand::Minimized(true));
        }

        if hide_mini_only {
            if let Ok(mut s) = shared.lock() {
                if let Some(tid) = s.tracked_id.clone() {
                    s.dismissed_ids.insert(tid);
                }
                s.visible = false;
            }
            mini_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            return;
        }

        if hide_and_dismiss_active {
            if let Ok(mut s) = shared.lock() {
                if let Some(tid) = s.tracked_id.clone() {
                    s.dismissed_ids.insert(tid);
                }
                for item in &items {
                    if item.status == DownloadStatus::Active {
                        s.dismissed_ids.insert(item.id.clone());
                    }
                }
                s.visible = false;
            }
            mini_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            return;
        }

        if show_main_window {
            if let Ok(mut s) = shared.lock() {
                if let Some(tid) = s.tracked_id.clone() {
                    s.dismissed_ids.insert(tid);
                }
                for item in &items {
                    if item.status == DownloadStatus::Active {
                        s.dismissed_ids.insert(item.id.clone());
                    }
                }
                s.visible = false;
            }
            mini_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            crate::tray::restore_native_window(main_hwnd);
            mini_ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Visible(true));
            mini_ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Minimized(false));
            mini_ctx.send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            mini_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        let interval = if selected_item.status == DownloadStatus::Active {
            Duration::from_millis(66)
        } else {
            Duration::from_millis(250)
        };
        mini_ctx.request_repaint_after(interval);
    });
}

enum MiniAction {
    Pause(String),
    Resume(String),
    Cancel(String),
    Restart(String),
    SelectTracked(String),
}

fn render_embedded_mini(
    ctx: &egui::Context,
    shared: &Arc<Mutex<MiniSharedState>>,
    manager: &DownloadManager,
    main_hwnd: Option<isize>,
    has_tray: bool,
) {
    let (visible, tracked_id, pal) = match shared.lock() {
        Ok(s) => (s.visible, s.tracked_id.clone(), s.palette),
        Err(_) => return,
    };
    if !visible {
        return;
    }
    let items = manager.list_items();
    let unfinished: Vec<&ManagedDownload> = items
        .iter()
        .filter(|i| i.status != DownloadStatus::Completed)
        .collect();
    let Some(selected_item) = tracked_id
        .as_deref()
        .and_then(|id| {
            items
                .iter()
                .find(|i| i.id == id && i.status != DownloadStatus::Completed)
        })
        .or_else(|| {
            unfinished
                .iter()
                .copied()
                .find(|i| i.status == DownloadStatus::Active)
        })
        .or_else(|| unfinished.first().copied())
    else {
        return;
    };

    let pct_f32 = selected_item
        .total_bytes
        .filter(|&t| t > 0)
        .map(|t| (selected_item.downloaded_bytes as f64 / t as f64).clamp(0.0, 1.0) as f32)
        .unwrap_or(0.0);
    let pct_text = if selected_item.total_bytes.is_some_and(|t| t > 0) {
        format!("{:.1}%", pct_f32 * 100.0)
    } else {
        "—".into()
    };

    let mut keep_open = true;
    let mut body_action = None;
    let mut hide_for_tray = false;
    let mut focus_main = false;

    egui::Window::new(format!(
        "{pct_text} — {}",
        truncate_middle(&selected_item.filename, 34)
    ))
    .id(egui::Id::new("adm_mini_progress_embedded"))
    .open(&mut keep_open)
    .collapsible(false)
    .resizable(true)
    .default_size([520.0, 420.0])
    .show(ctx, |ui| {
        if let Some(a) = render_mini_body(ui, selected_item, &unfinished, pct_f32, pal) {
            body_action = Some(a);
        }
        ui.add_space(8.0);
        ui.separator();
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            let can_pause = matches!(
                selected_item.status,
                DownloadStatus::Active | DownloadStatus::Pending
            );
            let can_resume = matches!(
                selected_item.status,
                DownloadStatus::Paused | DownloadStatus::Failed | DownloadStatus::Cancelled
            );
            if can_pause {
                if icon_button(ui, IconKind::Pause, "Pause", true, pal).clicked() {
                    body_action = Some(MiniAction::Pause(selected_item.id.clone()));
                }
                if icon_button(ui, IconKind::Stop, "Cancel", true, pal).clicked() {
                    body_action = Some(MiniAction::Cancel(selected_item.id.clone()));
                }
            } else if can_resume {
                if icon_button(ui, IconKind::Play, "Resume", true, pal).clicked() {
                    body_action = Some(MiniAction::Resume(selected_item.id.clone()));
                }
                if icon_button(ui, IconKind::Restart, "Restart", true, pal).clicked() {
                    body_action = Some(MiniAction::Restart(selected_item.id.clone()));
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Main Window").clicked() {
                    focus_main = true;
                }
                if has_tray && ui.button("Minimize to Tray").clicked() {
                    hide_for_tray = true;
                }
            });
        });
    });

    if let Some(a) = body_action {
        match a {
            MiniAction::Pause(id) => manager.pause(&id),
            MiniAction::Resume(id) => {
                let _ = manager.resume(&id);
            }
            MiniAction::Cancel(id) => manager.cancel(&id),
            MiniAction::Restart(id) => {
                if let Ok(mut s) = shared.lock() {
                    s.restarted_ids.push(id.clone());
                }
                let _ = manager.restart(&id);
            }
            MiniAction::SelectTracked(id) => {
                if let Ok(mut s) = shared.lock() {
                    s.tracked_id = Some(id);
                }
            }
        }
    }

    if !keep_open || hide_for_tray || focus_main {
        if let Ok(mut s) = shared.lock() {
            if let Some(tid) = s.tracked_id.clone() {
                s.dismissed_ids.insert(tid);
            }
            if hide_for_tray || focus_main {
                for item in &items {
                    if item.status == DownloadStatus::Active {
                        s.dismissed_ids.insert(item.id.clone());
                    }
                }
            }
            s.visible = false;
        }
        if focus_main {
            crate::tray::restore_native_window(main_hwnd);
        }
    }
}

fn titlebar_icon_btn(
    ui: &mut egui::Ui,
    icon: IconKind,
    tooltip: &str,
    is_close: bool,
    pal: Palette,
) -> egui::Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(34.0, 28.0), Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();
    if hovered || pressed {
        let bg = if is_close {
            if pressed {
                Color32::from_rgb(190, 18, 60)
            } else {
                Color32::from_rgb(225, 29, 72)
            }
        } else if pressed {
            pal.border
        } else {
            pal.surface_card
        };
        ui.painter().rect_filled(rect, CornerRadius::same(4), bg);
    }
    let fg = if is_close && (hovered || pressed) {
        Color32::WHITE
    } else if hovered {
        pal.text_primary
    } else {
        pal.text_muted
    };
    let icon_rect = Rect::from_center_size(rect.center(), Vec2::splat(13.0));
    paint_icon(ui.painter(), icon_rect, icon, fg);
    resp.on_hover_text(tooltip)
}

fn handle_borderless_resize(ctx: &egui::Context) {
    let screen = ctx.screen_rect();
    let Some(pos) = ctx.input(|i| i.pointer.hover_pos()) else {
        return;
    };
    let edge = 5.0_f32;
    let corner = 12.0_f32;
    let left = pos.x - screen.left() <= edge;
    let right = screen.right() - pos.x <= edge;
    let top = pos.y - screen.top() <= edge;
    let bottom = screen.bottom() - pos.y <= edge;
    let near_left = pos.x - screen.left() <= corner;
    let near_right = screen.right() - pos.x <= corner;
    let near_top = pos.y - screen.top() <= corner;
    let near_bottom = screen.bottom() - pos.y <= corner;

    let hit = if (top && near_left) || (left && near_top) {
        Some((ResizeDirection::NorthWest, CursorIcon::ResizeNwSe))
    } else if (top && near_right) || (right && near_top) {
        Some((ResizeDirection::NorthEast, CursorIcon::ResizeNeSw))
    } else if (bottom && near_left) || (left && near_bottom) {
        Some((ResizeDirection::SouthWest, CursorIcon::ResizeNeSw))
    } else if (bottom && near_right) || (right && near_bottom) {
        Some((ResizeDirection::SouthEast, CursorIcon::ResizeNwSe))
    } else if left {
        Some((ResizeDirection::West, CursorIcon::ResizeHorizontal))
    } else if right {
        Some((ResizeDirection::East, CursorIcon::ResizeHorizontal))
    } else if top {
        Some((ResizeDirection::North, CursorIcon::ResizeVertical))
    } else if bottom {
        Some((ResizeDirection::South, CursorIcon::ResizeVertical))
    } else {
        None
    };

    if let Some((dir, cursor)) = hit {
        ctx.set_cursor_icon(cursor);
        if ctx.input(|i| i.pointer.primary_pressed()) {
            ctx.send_viewport_cmd(ViewportCommand::BeginResize(dir));
        }
    }
}

fn render_mini_body(
    ui: &mut egui::Ui,
    item: &ManagedDownload,
    unfinished: &[&ManagedDownload],
    pct: f32,
    pal: Palette,
) -> Option<MiniAction> {
    let mut action = None;

    // Header: category icon, filename, status pill, and multi-download switcher.
    ui.horizontal(|ui| {
        let (ic_rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
        paint_icon(
            ui.painter(),
            ic_rect,
            IconKind::for_category(item.category),
            pal.accent,
        );
        ui.add_space(4.0);
        let display = truncate_middle(&item.filename, 36);
        ui.label(
            RichText::new(display)
                .strong()
                .size(14.0)
                .color(pal.text_primary),
        )
        .on_hover_text(format!("{}\n{}", item.filename, item.url));

        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            status_pill(ui, item.status, pal);
            if unfinished.len() > 1 {
                let idx = unfinished.iter().position(|u| u.id == item.id).unwrap_or(0);
                if ui
                    .small_button(">")
                    .on_hover_text("Next unfinished")
                    .clicked()
                {
                    let next = &unfinished[(idx + 1) % unfinished.len()];
                    action = Some(MiniAction::SelectTracked(next.id.clone()));
                }
                ui.label(
                    RichText::new(format!("{}/{}", idx + 1, unfinished.len()))
                        .small()
                        .color(pal.text_muted),
                );
                if ui
                    .small_button("<")
                    .on_hover_text("Previous unfinished")
                    .clicked()
                {
                    let prev = &unfinished[(idx + unfinished.len() - 1) % unfinished.len()];
                    action = Some(MiniAction::SelectTracked(prev.id.clone()));
                }
            }
        });
    });

    ui.add_space(10.0);

    // Progress card with large percentage, bar, and proportional segment strip.
    egui::Frame::NONE
        .fill(pal.surface_alt)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(10)
        .inner_margin(egui::Margin::same(12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let pct_label = if item.total_bytes.is_some_and(|t| t > 0) {
                    format!("{:.1}%", pct * 100.0)
                } else {
                    "Active".into()
                };
                ui.label(
                    RichText::new(pct_label)
                        .size(26.0)
                        .strong()
                        .color(pal.accent),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.vertical(|ui| {
                        ui.label(
                            RichText::new(format_speed(item.speed_bps))
                                .strong()
                                .color(pal.text_primary),
                        );
                        ui.label(
                            RichText::new(format!("ETA: {}", format_eta(item.eta_secs)))
                                .small()
                                .color(pal.text_muted),
                        );
                    });
                });
            });

            ui.add_space(8.0);
            let bar_color = match item.status {
                DownloadStatus::Completed => pal.completed_seg,
                DownloadStatus::Failed | DownloadStatus::Cancelled => pal.failed_seg,
                DownloadStatus::Paused => pal.paused_seg,
                _ => pal.accent,
            };
            ui.add(
                egui::ProgressBar::new(pct)
                    .desired_height(13.0)
                    .corner_radius(CornerRadius::same(6))
                    .fill(bar_color),
            );

            ui.add_space(6.0);
            paint_compact_segments(ui, item, pal);
        });

    ui.add_space(8.0);

    // Compact transfer details grid.
    let size_text = match item.total_bytes {
        Some(t) => format!(
            "{} / {}",
            format_bytes(item.downloaded_bytes),
            format_bytes(t)
        ),
        None => format!("{} / Unknown", format_bytes(item.downloaded_bytes)),
    };
    egui::Grid::new("mini_window_stats_grid")
        .num_columns(4)
        .spacing([14.0, 5.0])
        .show(ui, |ui| {
            ui.label(RichText::new("Downloaded:").small().color(pal.text_muted));
            ui.label(RichText::new(size_text).small().color(pal.text_primary));
            ui.label(RichText::new("Connections:").small().color(pal.text_muted));
            ui.label(
                RichText::new(format!("{}", item.active_connections))
                    .small()
                    .color(pal.text_primary),
            );
            ui.end_row();

            ui.label(RichText::new("Save to:").small().color(pal.text_muted));
            let dir_str = item
                .file_path
                .parent()
                .map(|p| p.to_string_lossy().into_owned())
                .unwrap_or_else(|| item.file_path.to_string_lossy().into_owned());
            ui.label(
                RichText::new(truncate_middle(&dir_str, 26))
                    .small()
                    .color(pal.text_primary),
            )
            .on_hover_text(item.file_path.to_string_lossy());
            ui.label(RichText::new("Segments:").small().color(pal.text_muted));
            ui.label(
                RichText::new(format!("{}", item.segments.len()))
                    .small()
                    .color(pal.text_primary),
            );
            ui.end_row();
        });

    if let Some(ref err) = item.error_message {
        ui.add_space(4.0);
        ui.label(RichText::new(err).small().color(pal.failed_seg));
    }

    ui.add_space(8.0);

    // Detailed SEGMENTS table card.
    let seg_card_h = ui.available_height().max(90.0);
    egui::Frame::NONE
        .fill(pal.surface_card)
        .stroke(Stroke::new(1.0_f32, pal.border))
        .corner_radius(8)
        .inner_margin(egui::Margin::same(10))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.label(
                RichText::new(format!("SEGMENTS ({})", item.segments.len()))
                    .small()
                    .strong()
                    .color(pal.text_muted),
            );
            ui.add_space(4.0);

            if item.segments.is_empty() {
                ui.label(
                    RichText::new("Single stream / initializing segments...")
                        .small()
                        .color(pal.text_muted),
                );
            } else {
                let scroll_h = (seg_card_h - 42.0).max(56.0);
                egui::ScrollArea::both()
                    .id_salt("mini_segments_scroll")
                    .max_height(scroll_h)
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        egui::Grid::new("mini_segment_detail_grid")
                            .num_columns(4)
                            .striped(true)
                            .spacing([14.0, 4.0])
                            .show(ui, |ui| {
                                for h in ["#", "Range", "Done", "State"] {
                                    ui.label(
                                        RichText::new(h).small().strong().color(pal.text_muted),
                                    );
                                }
                                ui.end_row();

                                for seg in &item.segments {
                                    let color = segment_color(seg.state, pal);
                                    ui.label(RichText::new(format!("#{}", seg.id)).small());
                                    ui.label(
                                        RichText::new(format!(
                                            "{}-{}",
                                            format_bytes(seg.start),
                                            format_bytes(seg.end)
                                        ))
                                        .small()
                                        .color(pal.text_muted),
                                    );
                                    ui.label(
                                        RichText::new(format!(
                                            "{} ({:.0}%)",
                                            format_bytes(seg.downloaded),
                                            seg.progress_ratio() * 100.0
                                        ))
                                        .small(),
                                    );
                                    ui.label(
                                        RichText::new(seg.state.as_str()).small().color(color),
                                    );
                                    ui.end_row();
                                }
                            });
                    });
            }
        });

    action
}

fn paint_compact_segments(ui: &mut egui::Ui, item: &ManagedDownload, pal: Palette) {
    let w = ui.available_width().max(80.0);
    let h = 10.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, CornerRadius::same(4), pal.bar_bg);

    let Some(total) = item.total_bytes.filter(|&t| t > 0) else {
        painter.rect_stroke(
            rect,
            CornerRadius::same(4),
            Stroke::new(1.0_f32, pal.border),
            egui::StrokeKind::Inside,
        );
        return;
    };

    if item.segments.is_empty() {
        let ratio = item.progress_ratio() as f32;
        let fill_rect =
            Rect::from_min_size(rect.min, Vec2::new(rect.width() * ratio, rect.height()));
        let color = if item.status == DownloadStatus::Completed {
            pal.completed_seg
        } else {
            pal.active_seg
        };
        painter.rect_filled(fill_rect, CornerRadius::same(4), color);
    } else {
        for seg in &item.segments {
            let x0 = rect.left() + (seg.start as f32 / total as f32) * rect.width();
            let seg_end_x =
                rect.left() + (seg.end.saturating_add(1) as f32 / total as f32) * rect.width();
            let done_bytes = seg.downloaded.min(seg.total_len());
            let fill_x = rect.left()
                + (seg.start.saturating_add(done_bytes) as f32 / total as f32) * rect.width();
            let color = segment_color(seg.state, pal);
            if fill_x > x0 {
                let fill =
                    Rect::from_min_max(Pos2::new(x0, rect.top()), Pos2::new(fill_x, rect.bottom()));
                painter.rect_filled(fill, CornerRadius::ZERO, color);
            }
            if seg_end_x < rect.right() - 0.5 {
                painter.line_segment(
                    [
                        Pos2::new(seg_end_x, rect.top()),
                        Pos2::new(seg_end_x, rect.bottom()),
                    ],
                    Stroke::new(1.0_f32, pal.bar_bg),
                );
            }
        }
    }
    painter.rect_stroke(
        rect,
        CornerRadius::same(4),
        Stroke::new(1.0_f32, pal.border),
        egui::StrokeKind::Inside,
    );
}

fn segment_color(state: SegmentState, pal: Palette) -> Color32 {
    match state {
        SegmentState::Completed => pal.completed_seg,
        SegmentState::Active => pal.active_seg,
        SegmentState::Retrying => pal.retrying_seg,
        SegmentState::Paused | SegmentState::Pending => pal.paused_seg,
        SegmentState::Failed => pal.failed_seg,
    }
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

#[cfg(windows)]
fn capture_mini_hwnd(main_hwnd: Option<isize>) -> Option<isize> {
    struct SearchCtx {
        main_hwnd: isize,
        found: isize,
    }

    extern "system" {
        fn GetCurrentThreadId() -> u32;
        fn EnumThreadWindows(
            thread_id: u32,
            cb: extern "system" fn(hwnd: isize, lparam: isize) -> i32,
            lparam: isize,
        ) -> i32;
        fn GetWindowTextW(hwnd: isize, buf: *mut u16, max_count: i32) -> i32;
    }

    extern "system" fn enum_cb(hwnd: isize, lparam: isize) -> i32 {
        // Safety: `lparam` points to stack-allocated `SearchCtx` for the duration of `EnumThreadWindows`.
        unsafe {
            let ctx = &mut *(lparam as *mut SearchCtx);
            if hwnd == ctx.main_hwnd {
                return 1;
            }
            let mut buf = [0u16; 256];
            let len = GetWindowTextW(hwnd, buf.as_mut_ptr(), buf.len() as i32);
            if len > 0 {
                let title = String::from_utf16_lossy(&buf[..len as usize]);
                if title.contains("Arham") {
                    ctx.found = hwnd;
                    return 0;
                }
            }
            1
        }
    }

    let mut ctx = SearchCtx {
        main_hwnd: main_hwnd.unwrap_or(0),
        found: 0,
    };
    unsafe {
        EnumThreadWindows(
            GetCurrentThreadId(),
            enum_cb,
            (&mut ctx as *mut SearchCtx) as isize,
        );
    }
    (ctx.found != 0).then_some(ctx.found)
}
