use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use adm_core::{DownloadManager, DownloadStatus, ManagedDownload};
use eframe::egui::{
    self, CornerRadius, FontFamily, FontId, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2,
    ViewportClass, ViewportCommand, ViewportId,
};

use crate::theme::Palette;
use crate::ui::format::{format_bytes, format_eta, format_speed};
use crate::ui::icons::{paint_icon, IconKind};
use crate::ui::mini_window::{titlebar_icon_btn, truncate_middle};

/// Logical width for the live Active Downloads tray flyout.
pub const FLYOUT_WIDTH: f32 = 360.0;

/// Stable viewport ID for the live Active Downloads tray flyout.
pub fn tray_flyout_viewport_id() -> ViewportId {
    ViewportId::from_hash_of("adm_tray_active_flyout")
}

/// Action emitted by the Active Downloads tray flyout back to the main app loop.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TrayFlyoutAction {
    OpenMini(String),
    ShowAllMini,
    ShowMain,
    PauseAll,
}

/// Shared state synchronized between the tray controller, main loop, and flyout viewport.
#[derive(Debug)]
pub struct TrayFlyoutState {
    pub visible: bool,
    pub rendered_once: bool,
    pub just_opened: bool,
    pub saw_focus: bool,
    pub click_logical: Option<Pos2>,
    pub last_closed_at: Option<Instant>,
    pub palette: Palette,
    pub pending_action: Option<TrayFlyoutAction>,
}

impl TrayFlyoutState {
    pub fn new(palette: Palette) -> Self {
        Self {
            visible: false,
            rendered_once: false,
            just_opened: false,
            saw_focus: false,
            click_logical: None,
            last_closed_at: None,
            palette,
            pending_action: None,
        }
    }

    /// Toggles the flyout open or closed, debouncing quick focus-loss + tray-click bounces.
    pub fn toggle_at(&mut self, click_logical: Option<Pos2>, now: Instant) -> bool {
        if self.visible {
            self.close(now);
            return false;
        }
        if self
            .last_closed_at
            .is_some_and(|t| now.saturating_duration_since(t) < Duration::from_millis(300))
        {
            return false;
        }
        self.visible = true;
        self.rendered_once = false;
        self.just_opened = true;
        self.saw_focus = false;
        self.click_logical = click_logical;
        self.pending_action = None;
        true
    }

    pub fn close(&mut self, now: Instant) {
        self.visible = false;
        self.rendered_once = false;
        self.just_opened = false;
        self.saw_focus = false;
        self.last_closed_at = Some(now);
    }

    /// Dismisses only after the flyout has actually held focus at least once so background-
    /// spawned windows never disappear before the user can interact with them.
    pub fn should_dismiss_on_focus(&mut self, focused: Option<bool>) -> bool {
        if focused == Some(true) {
            self.saw_focus = true;
            return false;
        }
        focused == Some(false) && self.saw_focus
    }
}

/// Computes the flyout size for the current active download count.
pub fn flyout_size_for_count(active_count: usize) -> Vec2 {
    let rows = active_count.clamp(1, 5) as f32;
    Vec2::new(FLYOUT_WIDTH, (92.0 + rows * 58.0).clamp(154.0, 400.0))
}

/// Computes an anchored logical screen position near the tray click point.
pub fn flyout_position(
    click_logical: Option<Pos2>,
    monitor_size: Option<Vec2>,
    size: Vec2,
) -> [f32; 2] {
    if let Some(pt) = click_logical {
        let raw_x = pt.x - size.x + 28.0;
        let raw_y = if pt.y > size.y + 24.0 {
            pt.y - size.y - 14.0
        } else {
            pt.y + 16.0
        };
        if let Some(mon) = monitor_size {
            if mon.x >= size.x
                && mon.y >= size.y
                && pt.x >= 0.0
                && pt.x <= mon.x
                && pt.y >= 0.0
                && pt.y <= mon.y
            {
                let max_x = (mon.x - size.x - 12.0).max(12.0);
                let max_y = (mon.y - size.y - 12.0).max(12.0);
                return [
                    raw_x.clamp(12.0, max_x).round(),
                    raw_y.clamp(12.0, max_y).round(),
                ];
            }
        }
        return [raw_x.round(), raw_y.round()];
    }
    if let Some(mon) = monitor_size {
        if mon.x >= size.x && mon.y >= size.y {
            let x = (mon.x - size.x - 16.0).max(12.0).round();
            let y = (mon.y - size.y - 56.0).max(12.0).round();
            return [x, y];
        }
    }
    [200.0, 140.0]
}

/// Registers the live-updating borderless Active Downloads tray flyout deferred viewport.
pub fn ensure_tray_flyout_viewport(
    ctx: &egui::Context,
    active_count: usize,
    monitor_size: Option<Vec2>,
    shared: Arc<Mutex<TrayFlyoutState>>,
    manager: DownloadManager,
    app_icon: &Arc<egui::IconData>,
    main_hwnd: Option<isize>,
) {
    let click_logical = shared.lock().ok().and_then(|s| s.click_logical);
    let size = flyout_size_for_count(active_count);
    let init_pos = flyout_position(click_logical, monitor_size, size);

    let builder = egui::ViewportBuilder::default()
        .with_title("Active Downloads")
        .with_decorations(false)
        .with_always_on_top()
        .with_taskbar(false)
        .with_position(init_pos)
        .with_inner_size([size.x, size.y])
        .with_resizable(false)
        .with_icon(Arc::clone(app_icon));

    ctx.show_viewport_deferred(tray_flyout_viewport_id(), builder, move |vp_ctx, class| {
        if class == ViewportClass::Embedded {
            render_embedded_flyout(vp_ctx, &shared, &manager, main_hwnd);
            return;
        }

        if vp_ctx.input(|i| i.viewport().close_requested()) {
            vp_ctx.send_viewport_cmd(ViewportCommand::CancelClose);
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            if let Ok(mut s) = shared.lock() {
                s.close(Instant::now());
            }
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        let focused = vp_ctx.input(|i| i.viewport().focused);
        let (visible, pal) = match shared.lock() {
            Ok(mut s) => {
                if !s.visible || s.should_dismiss_on_focus(focused) {
                    s.close(Instant::now());
                    vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
                    crate::tray::nudge_hidden_window_repaint(main_hwnd);
                    vp_ctx.request_repaint_of(ViewportId::ROOT);
                    return;
                }
                (s.visible, s.palette)
            }
            Err(_) => return,
        };
        if !visible {
            return;
        }

        let active: Vec<ManagedDownload> = manager
            .list_items()
            .into_iter()
            .filter(|i| i.status == DownloadStatus::Active)
            .collect();
        if active.is_empty() {
            if let Ok(mut s) = shared.lock() {
                s.close(Instant::now());
            }
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }
        let aggregate_speed = manager.aggregate_speed_bps();

        let mut close_now = false;
        let mut emitted: Option<TrayFlyoutAction> = None;
        let id_salt = egui::Id::new("adm_tray_flyout_vp");

        // 1. Header bar.
        egui::TopBottomPanel::top(id_salt.with("header"))
            .exact_height(36.0)
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin {
                        left: 10,
                        right: 4,
                        top: 0,
                        bottom: 0,
                    }),
            )
            .show(vp_ctx, |ui| {
                ui.horizontal_centered(|ui| {
                    let (logo_rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    paint_icon(ui.painter(), logo_rect, IconKind::Logo, pal.accent);
                    ui.add_space(6.0);
                    ui.label(
                        RichText::new(format!("Active Downloads ({})", active.len()))
                            .font(FontId::new(12.5, crate::fonts::semibold_family()))
                            .color(pal.text_primary),
                    );
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if titlebar_icon_btn(ui, IconKind::WindowClose, "Close", true, pal)
                            .clicked()
                        {
                            close_now = true;
                        }
                        if aggregate_speed > 0.0 {
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new(format_speed(aggregate_speed))
                                    .font(FontId::new(11.0, FontFamily::Monospace))
                                    .color(pal.accent),
                            );
                        }
                    });
                });
            });

        // 2. Action footer.
        egui::TopBottomPanel::bottom(id_salt.with("footer"))
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface_alt)
                    .stroke(Stroke::new(1.0_f32, pal.border))
                    .inner_margin(Margin::symmetric(10, 8)),
            )
            .show(vp_ctx, |ui| {
                ui.horizontal(|ui| {
                    if active.len() > 1 && ui.small_button("Show All").clicked() {
                        emitted = Some(TrayFlyoutAction::ShowAllMini);
                    }
                    if ui.small_button("Pause All").clicked() {
                        emitted = Some(TrayFlyoutAction::PauseAll);
                    }
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        if ui.small_button("Main Window").clicked() {
                            emitted = Some(TrayFlyoutAction::ShowMain);
                        }
                    });
                });
            });

        // 3. Live per-file download rows.
        egui::CentralPanel::default()
            .frame(
                egui::Frame::NONE
                    .fill(pal.surface)
                    .inner_margin(Margin::same(8)),
            )
            .show(vp_ctx, |ui| {
                egui::ScrollArea::vertical()
                    .id_salt(id_salt.with("rows"))
                    .auto_shrink([false, false])
                    .show(ui, |ui| {
                        for item in &active {
                            if render_flyout_row(ui, item, pal) {
                                emitted = Some(TrayFlyoutAction::OpenMini(item.id.clone()));
                            }
                            ui.add_space(6.0);
                        }
                    });
            });

        if let Ok(mut s) = shared.lock() {
            s.rendered_once = true;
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

        if !close_now && emitted.is_none() && vp_ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            close_now = true;
        }

        if close_now || emitted.is_some() {
            if let Ok(mut s) = shared.lock() {
                if let Some(act) = emitted {
                    s.pending_action = Some(act);
                }
                s.close(Instant::now());
            }
            vp_ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            crate::tray::nudge_hidden_window_repaint(main_hwnd);
            vp_ctx.request_repaint_of(ViewportId::ROOT);
            return;
        }

        vp_ctx.request_repaint_after(Duration::from_millis(100));
    });
}

fn render_flyout_row(ui: &mut egui::Ui, item: &ManagedDownload, pal: Palette) -> bool {
    let pct_f32 = item
        .total_bytes
        .filter(|&t| t > 0)
        .map(|t| (item.downloaded_bytes as f64 / t as f64).clamp(0.0, 1.0) as f32)
        .unwrap_or(0.0);
    let pct_text = if item.total_bytes.is_some_and(|t| t > 0) {
        format!("{:.1}%", pct_f32 * 100.0)
    } else {
        "—".into()
    };

    let size_text = if let Some(total) = item.total_bytes.filter(|&t| t > 0) {
        format!(
            "{} / {}",
            format_bytes(item.downloaded_bytes),
            format_bytes(total)
        )
    } else {
        format_bytes(item.downloaded_bytes)
    };
    let speed_eta = match item.eta_secs {
        Some(eta) if item.speed_bps > 0.0 => {
            format!(
                "{} · {}",
                format_speed(item.speed_bps),
                format_eta(Some(eta))
            )
        }
        _ => format_speed(item.speed_bps),
    };

    let desired = Vec2::new(ui.available_width(), 52.0);
    let (rect, resp) = ui.allocate_exact_size(desired, Sense::click());
    let hovered = resp.hovered();
    let bg = if hovered {
        pal.surface_hover
    } else {
        pal.surface_alt
    };
    let border = if hovered { pal.accent } else { pal.border };

    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(6), bg);
    painter.rect_stroke(
        rect,
        CornerRadius::same(6),
        Stroke::new(1.0_f32, border),
        egui::StrokeKind::Inside,
    );

    let pad_x = 10.0_f32;
    let left = rect.left() + pad_x;
    let right = rect.right() - pad_x;

    // Top row: filename on left, live percentage on right.
    let top_y = rect.top() + 13.0;
    painter.text(
        Pos2::new(left, top_y),
        egui::Align2::LEFT_CENTER,
        truncate_middle(&item.filename, 30),
        FontId::new(12.0, crate::fonts::semibold_family()),
        pal.text_primary,
    );
    painter.text(
        Pos2::new(right, top_y),
        egui::Align2::RIGHT_CENTER,
        pct_text,
        FontId::new(12.0, FontFamily::Monospace),
        pal.accent,
    );

    // Middle row: sleek 5px progress bar.
    let bar_rect = Rect::from_min_max(
        Pos2::new(left, rect.top() + 25.0),
        Pos2::new(right, rect.top() + 30.0),
    );
    painter.rect_filled(bar_rect, CornerRadius::same(3), pal.bar_bg);
    if pct_f32 > 0.0 {
        let fill_w = (bar_rect.width() * pct_f32).max(3.0).min(bar_rect.width());
        let fill_rect = Rect::from_min_size(bar_rect.min, Vec2::new(fill_w, bar_rect.height()));
        painter.rect_filled(fill_rect, CornerRadius::same(3), pal.active_seg);
    }

    // Bottom row: bytes on left, speed & ETA on right.
    let bot_y = rect.top() + 41.0;
    painter.text(
        Pos2::new(left, bot_y),
        egui::Align2::LEFT_CENTER,
        size_text,
        FontId::new(10.5, FontFamily::Monospace),
        pal.text_muted,
    );
    painter.text(
        Pos2::new(right, bot_y),
        egui::Align2::RIGHT_CENTER,
        speed_eta,
        FontId::new(10.5, FontFamily::Monospace),
        pal.text_muted,
    );

    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
        .clicked()
}

fn render_embedded_flyout(
    ctx: &egui::Context,
    shared: &Arc<Mutex<TrayFlyoutState>>,
    manager: &DownloadManager,
    main_hwnd: Option<isize>,
) {
    let pal = match shared.lock() {
        Ok(s) if s.visible => s.palette,
        _ => return,
    };
    let active: Vec<ManagedDownload> = manager
        .list_items()
        .into_iter()
        .filter(|i| i.status == DownloadStatus::Active)
        .collect();
    if active.is_empty() {
        if let Ok(mut s) = shared.lock() {
            s.close(Instant::now());
        }
        return;
    }

    let mut keep_open = true;
    let mut emitted = None;
    egui::Window::new(format!("Active Downloads ({})", active.len()))
        .id(egui::Id::new("adm_tray_flyout_embedded"))
        .open(&mut keep_open)
        .collapsible(false)
        .resizable(false)
        .default_width(FLYOUT_WIDTH)
        .show(ctx, |ui| {
            for item in &active {
                if render_flyout_row(ui, item, pal) {
                    emitted = Some(TrayFlyoutAction::OpenMini(item.id.clone()));
                }
                ui.add_space(4.0);
            }
            ui.separator();
            ui.horizontal(|ui| {
                if active.len() > 1 && ui.small_button("Show All").clicked() {
                    emitted = Some(TrayFlyoutAction::ShowAllMini);
                }
                if ui.small_button("Pause All").clicked() {
                    emitted = Some(TrayFlyoutAction::PauseAll);
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.small_button("Main Window").clicked() {
                        emitted = Some(TrayFlyoutAction::ShowMain);
                    }
                });
            });
        });

    if !keep_open || emitted.is_some() {
        if let Ok(mut s) = shared.lock() {
            if let Some(act) = emitted {
                s.pending_action = Some(act);
            }
            s.close(Instant::now());
        }
        crate::tray::nudge_hidden_window_repaint(main_hwnd);
        ctx.request_repaint_of(ViewportId::ROOT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prefs::AppearanceSettings;
    use crate::ui::complete_window::complete_viewport_id_for;
    use crate::ui::mini_window::mini_viewport_id_for;

    #[test]
    fn flyout_viewport_id_is_distinct_from_mini_and_complete() {
        let f = tray_flyout_viewport_id();
        assert_ne!(f, mini_viewport_id_for("alpha"));
        assert_ne!(f, complete_viewport_id_for("alpha"));
    }

    #[test]
    fn flyout_state_toggle_debounce_and_focus_dismiss() {
        let pal = Palette::from_appearance(&AppearanceSettings::default());
        let mut s = TrayFlyoutState::new(pal);
        let t0 = Instant::now();

        assert!(s.toggle_at(Some(Pos2::new(1000.0, 1000.0)), t0));
        assert!(s.visible);
        assert!(s.just_opened);
        assert!(!s.should_dismiss_on_focus(Some(false)));
        assert!(!s.should_dismiss_on_focus(Some(true)));
        assert!(s.should_dismiss_on_focus(Some(false)));

        s.close(t0 + Duration::from_millis(50));
        assert!(!s.visible);
        assert!(!s.toggle_at(None, t0 + Duration::from_millis(120)));
        assert!(s.toggle_at(None, t0 + Duration::from_millis(400)));
        assert!(s.visible);
        assert!(!s.toggle_at(None, t0 + Duration::from_millis(410)));
        assert!(!s.visible);
    }

    #[test]
    fn flyout_position_places_above_bottom_taskbar_below_top_bar_and_handles_multimonitor() {
        let mon = Some(Vec2::new(1920.0, 1080.0));
        let size = flyout_size_for_count(2);

        let bottom = flyout_position(Some(Pos2::new(1800.0, 1060.0)), mon, size);
        assert!(bottom[1] < 1060.0 - size.y);
        assert!(bottom[0] >= 12.0 && bottom[0] + size.x <= 1920.0);

        let top = flyout_position(Some(Pos2::new(1800.0, 20.0)), mon, size);
        assert!(top[1] > 20.0);

        let secondary = flyout_position(Some(Pos2::new(2600.0, 1040.0)), mon, size);
        assert!(secondary[0] > 1920.0);
    }
}
