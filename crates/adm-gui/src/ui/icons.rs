use adm_core::{DownloadStatus, FileCategory};
use eframe::egui::{self, Color32, CornerRadius, Pos2, Rect, Sense, Shape, Stroke, Vec2};

use crate::theme::Palette;

/// Resolution-independent vector icon glyphs painted directly via `egui::Painter`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    Logo,
    Plus,
    Batch,
    Play,
    Pause,
    Restart,
    Stop,
    Trash,
    Clipboard,
    Settings,
    Sun,
    Moon,
    Folder,
    External,
    Copy,
    Search,
    Check,
    Clock,
    Alert,
    Download,
    Archive,
    Document,
    Music,
    Program,
    Video,
    File,
    FilterAll,
    Info,
    TrayMinimize,
    WindowMinimize,
    WindowClose,
}

impl IconKind {
    pub fn for_category(cat: FileCategory) -> Self {
        match cat {
            FileCategory::All => Self::FilterAll,
            FileCategory::Compressed => Self::Archive,
            FileCategory::Documents => Self::Document,
            FileCategory::Music => Self::Music,
            FileCategory::Programs => Self::Program,
            FileCategory::Video => Self::Video,
            FileCategory::Other => Self::File,
        }
    }
}

/// Paints a crisp vector icon centered inside `rect`.
pub fn paint_icon(painter: &egui::Painter, rect: Rect, kind: IconKind, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let st = Stroke::new((s * 0.11).clamp(1.2, 2.2), color);
    let p = |fx: f32, fy: f32| Pos2::new(c.x + fx * s, c.y + fy * s);

    match kind {
        IconKind::Logo => {
            let rounding = CornerRadius::same((s * 0.22).round().clamp(2.0, 255.0) as u8);
            painter.rect_filled(rect, rounding, Color32::from_rgb(245, 247, 250));
            painter.rect_stroke(
                rect,
                rounding,
                Stroke::new(1.0_f32, Color32::from_rgb(203, 213, 225)),
                egui::StrokeKind::Inside,
            );
            let ink = Color32::from_rgb(11, 13, 18);
            // Exact measured "A" with negative-space downward download arrow (7 convex polygons).
            let polys: &[&[(f32, f32)]] = &[
                // Left-Top (triangle)
                &[(-0.147, -0.186), (-0.055, 0.006), (-0.240, 0.006)],
                // Left-Bevel (parallelogram)
                &[
                    (-0.2395, 0.005),
                    (-0.0555, 0.005),
                    (-0.081, 0.059),
                    (-0.266, 0.059),
                ],
                // Left-Mid (trapezoid)
                &[
                    (-0.2655, 0.058),
                    (-0.167, 0.058),
                    (-0.034, 0.236),
                    (-0.351, 0.236),
                ],
                // Left-Foot (parallelogram)
                &[
                    (-0.3505, 0.235),
                    (-0.166, 0.235),
                    (-0.194, 0.295),
                    (-0.380, 0.295),
                ],
                // Right-Top (parallelogram)
                &[
                    (-0.095, -0.295),
                    (0.095, -0.295),
                    (0.266, 0.059),
                    (0.076, 0.059),
                ],
                // Right-Mid (trapezoid)
                &[
                    (0.167, 0.058),
                    (0.2655, 0.058),
                    (0.351, 0.236),
                    (0.034, 0.236),
                ],
                // Right-Foot (parallelogram)
                &[
                    (0.166, 0.235),
                    (0.3505, 0.235),
                    (0.380, 0.295),
                    (0.194, 0.295),
                ],
            ];
            for poly in polys {
                painter.add(Shape::convex_polygon(
                    poly.iter().map(|&(fx, fy)| p(fx, fy)).collect(),
                    ink,
                    Stroke::NONE,
                ));
            }
        }
        IconKind::Plus => {
            painter.line_segment([p(-0.32, 0.0), p(0.32, 0.0)], st);
            painter.line_segment([p(0.0, -0.32), p(0.0, 0.32)], st);
        }
        IconKind::Batch => {
            for dy in [-0.24_f32, 0.0, 0.24] {
                painter.line_segment([p(-0.32, dy), p(0.32, dy)], st);
            }
        }
        IconKind::Play => {
            painter.add(Shape::convex_polygon(
                vec![p(-0.22, -0.32), p(0.32, 0.0), p(-0.22, 0.32)],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::Pause => {
            let bw = s * 0.18;
            let h = s * 0.60;
            painter.rect_filled(
                Rect::from_center_size(p(-0.18, 0.0), Vec2::new(bw, h)),
                CornerRadius::same(1),
                color,
            );
            painter.rect_filled(
                Rect::from_center_size(p(0.18, 0.0), Vec2::new(bw, h)),
                CornerRadius::same(1),
                color,
            );
        }
        IconKind::Restart => {
            // Crisp open circular arc (~290 deg) with a directional arrowhead.
            let r = s * 0.30;
            let start = -0.35_f32;
            let end = std::f32::consts::TAU - 1.35;
            let steps = 16usize;
            let mut pts = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let a = start + (end - start) * (i as f32 / steps as f32);
                pts.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            painter.add(Shape::line(pts, st));
            let tip = Pos2::new(c.x + start.cos() * r, c.y + start.sin() * r);
            painter.add(Shape::convex_polygon(
                vec![
                    tip + Vec2::new(s * 0.11, -s * 0.03),
                    tip + Vec2::new(-s * 0.04, -s * 0.17),
                    tip + Vec2::new(-s * 0.08, s * 0.05),
                ],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::Stop => {
            painter.rect_filled(
                Rect::from_center_size(c, Vec2::splat(s * 0.56)),
                CornerRadius::same(2),
                color,
            );
        }
        IconKind::Trash => {
            painter.line_segment([p(-0.32, -0.22), p(0.32, -0.22)], st);
            painter.line_segment([p(-0.14, -0.34), p(0.14, -0.34)], st);
            let body = Rect::from_min_max(p(-0.24, -0.20), p(0.24, 0.34));
            painter.rect_stroke(body, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.line_segment([p(-0.08, -0.06), p(-0.08, 0.20)], st);
            painter.line_segment([p(0.08, -0.06), p(0.08, 0.20)], st);
        }
        IconKind::Clipboard => {
            let body = Rect::from_min_max(p(-0.26, -0.24), p(0.26, 0.34));
            painter.rect_stroke(body, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            let clip = Rect::from_center_size(p(0.0, -0.28), Vec2::new(s * 0.26, s * 0.14));
            painter.rect_filled(clip, CornerRadius::same(1), color);
        }
        IconKind::Settings => {
            painter.circle_stroke(c, s * 0.18, st);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = Vec2::new(ang.cos(), ang.sin());
                painter.line_segment([c + dir * (s * 0.24), c + dir * (s * 0.37)], st);
            }
        }
        IconKind::Sun => {
            painter.circle_filled(c, s * 0.17, color);
            for i in 0..8 {
                let ang = (i as f32) * std::f32::consts::FRAC_PI_4;
                let dir = Vec2::new(ang.cos(), ang.sin());
                painter.line_segment([c + dir * (s * 0.25), c + dir * (s * 0.38)], st);
            }
        }
        IconKind::Moon => {
            // Transparent-background crescent moon that reads crisply in both Light and Dark modes.
            let r = s * 0.30;
            let steps = 16usize;
            let mut outer = Vec::with_capacity(steps + 1);
            let a0 = -0.35_f32 * std::f32::consts::PI;
            let a1 = 0.85_f32 * std::f32::consts::PI;
            for i in 0..=steps {
                let a = a0 + (a1 - a0) * (i as f32 / steps as f32);
                outer.push(Pos2::new(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            let tip_a = *outer.first().unwrap();
            let tip_b = *outer.last().unwrap();
            let inner_center = Pos2::new(c.x + s * 0.14, c.y - s * 0.12);
            let ir = r * 0.82;
            let b0 = (tip_b.y - inner_center.y).atan2(tip_b.x - inner_center.x);
            let b1 = (tip_a.y - inner_center.y).atan2(tip_a.x - inner_center.x);
            let mut span = b1 - b0;
            while span > std::f32::consts::PI {
                span -= std::f32::consts::TAU;
            }
            while span < -std::f32::consts::PI {
                span += std::f32::consts::TAU;
            }
            let mut inner = Vec::with_capacity(steps + 1);
            for i in 0..=steps {
                let a = b0 + span * (i as f32 / steps as f32);
                inner.push(Pos2::new(
                    inner_center.x + a.cos() * ir,
                    inner_center.y + a.sin() * ir,
                ));
            }
            painter.add(Shape::line(outer, st));
            painter.add(Shape::line(inner, st));
        }
        IconKind::Folder => {
            let body = Rect::from_min_max(p(-0.34, -0.18), p(0.34, 0.28));
            painter.rect_stroke(body, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.line_segment([p(-0.34, -0.18), p(-0.22, -0.30)], st);
            painter.line_segment([p(-0.22, -0.30), p(0.0, -0.30)], st);
            painter.line_segment([p(0.0, -0.30), p(0.08, -0.18)], st);
        }
        IconKind::External => {
            painter.line_segment([p(-0.28, -0.18), p(-0.28, 0.30)], st);
            painter.line_segment([p(-0.28, 0.30), p(0.24, 0.30)], st);
            painter.line_segment([p(0.24, 0.30), p(0.24, 0.04)], st);
            painter.line_segment([p(-0.28, -0.18), p(-0.02, -0.18)], st);
            painter.line_segment([p(-0.04, 0.06), p(0.30, -0.28)], st);
            painter.line_segment([p(0.10, -0.28), p(0.30, -0.28)], st);
            painter.line_segment([p(0.30, -0.28), p(0.30, -0.08)], st);
        }
        IconKind::Copy => {
            let back = Rect::from_min_max(p(-0.28, -0.30), p(0.14, 0.14));
            let front = Rect::from_min_max(p(-0.12, -0.12), p(0.30, 0.32));
            painter.rect_stroke(back, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.rect_stroke(front, CornerRadius::same(2), st, egui::StrokeKind::Inside);
        }
        IconKind::Search => {
            painter.circle_stroke(p(-0.06, -0.06), s * 0.22, st);
            painter.line_segment([p(0.11, 0.11), p(0.34, 0.34)], st);
        }
        IconKind::Check => {
            painter.line_segment([p(-0.30, 0.02), p(-0.06, 0.26)], st);
            painter.line_segment([p(-0.06, 0.26), p(0.34, -0.24)], st);
        }
        IconKind::Clock => {
            painter.circle_stroke(c, s * 0.32, st);
            painter.line_segment([p(0.0, 0.0), p(0.0, -0.18)], st);
            painter.line_segment([p(0.0, 0.0), p(0.16, 0.08)], st);
        }
        IconKind::Alert => {
            painter.add(Shape::line(
                vec![p(0.0, -0.32), p(0.34, 0.30), p(-0.34, 0.30), p(0.0, -0.32)],
                st,
            ));
            painter.line_segment([p(0.0, -0.10), p(0.0, 0.10)], st);
            painter.circle_filled(p(0.0, 0.21), (s * 0.06).max(1.2), color);
        }
        IconKind::Download => {
            painter.line_segment([p(0.0, -0.32), p(0.0, 0.14)], st);
            painter.line_segment([p(-0.20, -0.04), p(0.0, 0.16)], st);
            painter.line_segment([p(0.20, -0.04), p(0.0, 0.16)], st);
            painter.line_segment([p(-0.30, 0.30), p(0.30, 0.30)], st);
        }
        IconKind::Archive => {
            let box_r = Rect::from_min_max(p(-0.30, -0.26), p(0.30, 0.30));
            painter.rect_stroke(box_r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.line_segment([p(0.0, -0.26), p(0.0, 0.08)], st);
            painter.rect_filled(
                Rect::from_center_size(p(0.0, 0.10), Vec2::new(s * 0.18, s * 0.14)),
                CornerRadius::same(1),
                color,
            );
        }
        IconKind::Document | IconKind::File => {
            let doc = Rect::from_min_max(p(-0.24, -0.32), p(0.24, 0.32));
            painter.rect_stroke(doc, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            if kind == IconKind::Document {
                painter.line_segment([p(-0.12, -0.10), p(0.12, -0.10)], st);
                painter.line_segment([p(-0.12, 0.06), p(0.12, 0.06)], st);
                painter.line_segment([p(-0.12, 0.20), p(0.04, 0.20)], st);
            }
        }
        IconKind::Music => {
            painter.line_segment([p(-0.08, -0.28), p(-0.08, 0.20)], st);
            painter.line_segment([p(-0.08, -0.28), p(0.22, -0.18)], st);
            painter.circle_filled(p(-0.18, 0.22), s * 0.13, color);
        }
        IconKind::Program => {
            let win = Rect::from_min_max(p(-0.32, -0.26), p(0.32, 0.26));
            painter.rect_stroke(win, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.line_segment([p(-0.32, -0.08), p(0.32, -0.08)], st);
        }
        IconKind::Video => {
            let box_r = Rect::from_min_max(p(-0.32, -0.24), p(0.32, 0.24));
            painter.rect_stroke(box_r, CornerRadius::same(2), st, egui::StrokeKind::Inside);
            painter.add(Shape::convex_polygon(
                vec![p(-0.08, -0.12), p(0.14, 0.0), p(-0.08, 0.12)],
                color,
                Stroke::NONE,
            ));
        }
        IconKind::FilterAll => {
            for (fx, fy) in [(-0.18, -0.18), (0.18, -0.18), (-0.18, 0.18), (0.18, 0.18)] {
                painter.rect_filled(
                    Rect::from_center_size(p(fx, fy), Vec2::splat(s * 0.24)),
                    CornerRadius::same(2),
                    color,
                );
            }
        }
        IconKind::Info => {
            painter.circle_stroke(c, s * 0.34, st);
            painter.circle_filled(p(0.0, -0.16), (s * 0.06).max(1.2), color);
            painter.line_segment([p(0.0, -0.02), p(0.0, 0.20)], st);
        }
        IconKind::TrayMinimize => {
            painter.line_segment([p(0.0, -0.30), p(0.0, 0.10)], st);
            painter.line_segment([p(-0.18, -0.06), p(0.0, 0.12)], st);
            painter.line_segment([p(0.18, -0.06), p(0.0, 0.12)], st);
            painter.line_segment([p(-0.30, 0.28), p(0.30, 0.28)], st);
            painter.line_segment([p(-0.30, 0.18), p(-0.30, 0.28)], st);
            painter.line_segment([p(0.30, 0.18), p(0.30, 0.28)], st);
        }
        IconKind::WindowMinimize => {
            painter.line_segment([p(-0.28, 0.06), p(0.28, 0.06)], st);
        }
        IconKind::WindowClose => {
            painter.line_segment([p(-0.24, -0.24), p(0.24, 0.24)], st);
            painter.line_segment([p(0.24, -0.24), p(-0.24, 0.24)], st);
        }
    }
}

/// Interactive button with a painted vector icon that honors `button_padding` and font size.
pub fn icon_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    label: &str,
    enabled: bool,
    pal: Palette,
) -> egui::Response {
    styled_icon_button(ui, icon, label, enabled, false, pal)
}

/// Primary accent-filled CTA button with a painted vector icon.
pub fn primary_icon_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    label: &str,
    enabled: bool,
    pal: Palette,
) -> egui::Response {
    styled_icon_button(ui, icon, label, enabled, true, pal)
}

fn styled_icon_button(
    ui: &mut egui::Ui,
    icon: IconKind,
    label: &str,
    enabled: bool,
    primary: bool,
    pal: Palette,
) -> egui::Response {
    let pad = ui.spacing().button_padding;
    let mut font_id = egui::TextStyle::Button.resolve(ui.style());
    if primary {
        font_id.family = crate::fonts::semibold_family();
    }
    let icon_sz = (font_id.size * 1.05).clamp(13.0, 18.0);
    let gap = if label.is_empty() { 0.0 } else { 6.0 };

    // Use PLACEHOLDER so `painter.galley(..., fg)` applies the actual button foreground color
    // in both Light and Dark mode instead of baking white text into the galley.
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, Color32::PLACEHOLDER);
    let w = pad.x * 2.0 + icon_sz + gap + galley.size().x;
    let h = (pad.y * 2.0 + galley.size().y.max(icon_sz)).max(26.0);

    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), sense);

    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let active = enabled && resp.is_pointer_button_down_on();

        let (bg, fg, border) = if primary {
            let bg = if !enabled {
                pal.surface_hover
            } else if active {
                pal.accent.gamma_multiply(0.85)
            } else if hovered {
                pal.accent.gamma_multiply(1.12)
            } else {
                pal.accent
            };
            (
                bg,
                if enabled {
                    pal.accent_text
                } else {
                    pal.text_muted
                },
                Stroke::NONE,
            )
        } else {
            let bg = if !enabled {
                pal.surface_alt
            } else if active {
                pal.accent_soft
            } else if hovered {
                pal.surface_hover
            } else {
                pal.surface_card
            };
            let fg = if !enabled {
                pal.text_muted.gamma_multiply(0.60)
            } else if active {
                pal.accent
            } else {
                pal.text_primary
            };
            let border_col = if hovered { pal.accent } else { pal.border };
            (bg, fg, Stroke::new(1.0_f32, border_col))
        };

        let painter = ui.painter();
        painter.rect_filled(rect, CornerRadius::same(7), bg);
        if border != Stroke::NONE {
            painter.rect_stroke(
                rect,
                CornerRadius::same(7),
                border,
                egui::StrokeKind::Inside,
            );
        }

        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + pad.x + icon_sz * 0.5, rect.center().y),
            Vec2::splat(icon_sz),
        );
        paint_icon(painter, icon_rect, icon, fg);

        if !label.is_empty() {
            let text_pos = Pos2::new(
                icon_rect.right() + gap,
                rect.center().y - galley.size().y * 0.5,
            );
            painter.galley(text_pos, galley, fg);
        }
    }

    resp
}

/// Full-width rounded sidebar navigation row with vector icon and right-aligned pill counter.
pub fn nav_row(
    ui: &mut egui::Ui,
    icon: IconKind,
    label: &str,
    count: usize,
    selected: bool,
    pal: Palette,
) -> egui::Response {
    let font_id = egui::TextStyle::Body.resolve(ui.style());
    let small_font = egui::TextStyle::Small.resolve(ui.style());
    let icon_sz = (font_id.size * 1.05).clamp(13.0, 17.0);
    let label_galley = ui.painter().layout_no_wrap(
        label.to_string(),
        font_id.clone(),
        if selected {
            pal.accent
        } else {
            pal.text_primary
        },
    );
    let cnt_color = if selected { pal.accent } else { pal.text_muted };
    let cnt_galley = ui
        .painter()
        .layout_no_wrap(count.to_string(), small_font, cnt_color);
    let pill_w = (cnt_galley.size().x + 12.0).max(22.0);
    let pill_h = (cnt_galley.size().y + 4.0).max(18.0);
    let min_row_w = 16.0 + icon_sz + 8.0 + label_galley.size().x + 12.0 + pill_w + 8.0;
    let h = (font_id.size + 16.0).max(30.0);
    let w = ui.available_width().max(min_row_w);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());

    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let bg = if selected {
            pal.accent_soft
        } else if hovered {
            pal.surface_hover
        } else {
            Color32::TRANSPARENT
        };
        let fg = if selected {
            pal.accent
        } else {
            pal.text_primary
        };

        let painter = ui.painter();
        if bg != Color32::TRANSPARENT {
            painter.rect_filled(rect, CornerRadius::same(7), bg);
        }
        if selected {
            let bar = Rect::from_min_max(
                Pos2::new(rect.left(), rect.top() + 5.0),
                Pos2::new(rect.left() + 3.0, rect.bottom() - 5.0),
            );
            painter.rect_filled(bar, CornerRadius::same(2), pal.accent);
        }

        let icon_rect = Rect::from_center_size(
            Pos2::new(rect.left() + 16.0, rect.center().y),
            Vec2::splat(icon_sz),
        );
        paint_icon(
            painter,
            icon_rect,
            icon,
            if selected { pal.accent } else { pal.text_muted },
        );

        painter.galley(
            Pos2::new(
                icon_rect.right() + 8.0,
                rect.center().y - label_galley.size().y * 0.5,
            ),
            label_galley,
            fg,
        );

        let pill_rect = Rect::from_center_size(
            Pos2::new(rect.right() - pill_w * 0.5 - 8.0, rect.center().y),
            Vec2::new(pill_w, pill_h),
        );
        painter.rect_filled(
            pill_rect,
            CornerRadius::same((pill_h * 0.5) as u8),
            if selected {
                pal.surface_card
            } else {
                pal.bar_bg
            },
        );
        painter.galley(
            Pos2::new(
                pill_rect.center().x - cnt_galley.size().x * 0.5,
                pill_rect.center().y - cnt_galley.size().y * 0.5,
            ),
            cnt_galley,
            cnt_color,
        );
    }

    resp
}

/// Tinted rounded status pill with a colored indicator dot.
pub fn status_pill(ui: &mut egui::Ui, status: DownloadStatus, pal: Palette) {
    let (label, color) = match status {
        DownloadStatus::Pending => ("Queued", pal.text_muted),
        DownloadStatus::Active => ("Active", pal.active_seg),
        DownloadStatus::Paused => ("Paused", pal.paused_seg),
        DownloadStatus::Completed => ("Done", pal.completed_seg),
        DownloadStatus::Failed => ("Failed", pal.failed_seg),
        DownloadStatus::Cancelled => ("Cancelled", pal.failed_seg),
    };
    let font_id = egui::TextStyle::Small.resolve(ui.style());
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font_id, color);
    let w = galley.size().x + 22.0;
    let h = galley.size().y + 6.0;
    let (rect, _) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    let painter = ui.painter();
    let tint = Color32::from_rgba_unmultiplied(color.r(), color.g(), color.b(), 36);
    painter.rect_filled(rect, CornerRadius::same((h * 0.5) as u8), tint);
    painter.circle_filled(Pos2::new(rect.left() + 8.0, rect.center().y), 3.0, color);
    painter.galley(
        Pos2::new(rect.left() + 14.0, rect.center().y - galley.size().y * 0.5),
        galley,
        color,
    );
}
