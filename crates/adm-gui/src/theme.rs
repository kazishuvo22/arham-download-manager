use eframe::egui::{self, Color32, CornerRadius, FontFamily, FontId, Margin, Stroke, TextStyle};
use serde::{Deserialize, Serialize};

use crate::prefs::AppearanceSettings;

/// Active visual theme mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ThemeMode {
    Dark,
    Light,
}

/// Curated accent color swatches offered in Appearance Settings.
pub const ACCENT_PRESETS: &[(&str, [u8; 3])] = &[
    ("Cyan", [56, 189, 248]),
    ("Cobalt", [59, 130, 246]),
    ("Indigo", [129, 140, 248]),
    ("Emerald", [16, 185, 129]),
    ("Amber", [245, 158, 11]),
    ("Rose", [244, 63, 94]),
];

/// Curated color palette matching both Dark and Light native desktop styles.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub accent_soft: Color32,
    pub accent_text: Color32,
    pub active_seg: Color32,
    pub completed_seg: Color32,
    pub retrying_seg: Color32,
    pub paused_seg: Color32,
    pub failed_seg: Color32,
    pub surface: Color32,
    pub surface_alt: Color32,
    pub surface_card: Color32,
    pub surface_hover: Color32,
    pub border: Color32,
    pub text_primary: Color32,
    pub text_muted: Color32,
    pub bar_bg: Color32,
}

impl Palette {
    pub fn from_appearance(app: &AppearanceSettings) -> Self {
        let [ar, ag, ab] = app.accent_rgb;
        let accent = Color32::from_rgb(ar, ag, ab);
        let accent_text = readable_on(accent);

        match app.theme_mode {
            ThemeMode::Dark => {
                let surface = Color32::from_rgb(15, 19, 26);
                let surface_alt = Color32::from_rgb(21, 26, 35);
                let surface_card = Color32::from_rgb(27, 34, 48);
                let surface_hover = Color32::from_rgb(35, 44, 61);
                Self {
                    accent,
                    accent_soft: blend(surface_alt, accent, 0.22),
                    accent_text,
                    active_seg: accent,
                    completed_seg: Color32::from_rgb(34, 197, 94),
                    retrying_seg: Color32::from_rgb(245, 158, 11),
                    paused_seg: Color32::from_rgb(100, 116, 139),
                    failed_seg: Color32::from_rgb(244, 63, 94),
                    surface,
                    surface_alt,
                    surface_card,
                    surface_hover,
                    border: Color32::from_rgb(51, 65, 85),
                    text_primary: Color32::from_rgb(241, 245, 249),
                    text_muted: Color32::from_rgb(148, 163, 184),
                    bar_bg: Color32::from_rgb(13, 17, 24),
                }
            }
            ThemeMode::Light => {
                let surface = Color32::from_rgb(244, 246, 250);
                let surface_alt = Color32::from_rgb(255, 255, 255);
                let surface_card = Color32::from_rgb(248, 250, 252);
                let surface_hover = Color32::from_rgb(232, 238, 247);
                Self {
                    accent,
                    accent_soft: blend(surface_alt, accent, 0.16),
                    accent_text,
                    active_seg: accent,
                    completed_seg: Color32::from_rgb(22, 163, 74),
                    retrying_seg: Color32::from_rgb(217, 119, 6),
                    paused_seg: Color32::from_rgb(100, 116, 139),
                    failed_seg: Color32::from_rgb(225, 29, 72),
                    surface,
                    surface_alt,
                    surface_card,
                    surface_hover,
                    border: Color32::from_rgb(203, 213, 225),
                    text_primary: Color32::from_rgb(15, 23, 42),
                    text_muted: Color32::from_rgb(71, 85, 105),
                    bar_bg: Color32::from_rgb(220, 227, 238),
                }
            }
        }
    }
}

/// Consistent inner padding for text input fields across all panels and dialogs.
pub fn input_margin() -> Margin {
    Margin::symmetric(10, 6)
}

/// Returns `RichText` styled with the active true SemiBold font family.
pub fn semibold_text(text: impl Into<String>) -> egui::RichText {
    egui::RichText::new(text).family(crate::fonts::semibold_family())
}

/// Applies font preset, font sizes, button padding, corner radii, and palette colors to the `egui::Context`.
pub fn apply_theme(ctx: &egui::Context, raw_app: &AppearanceSettings) {
    let app = raw_app.sanitized();
    crate::fonts::apply_fonts_if_changed(ctx, app.font_preset);
    let pal = Palette::from_appearance(&app);
    let mut style = (*ctx.style()).clone();

    let mut visuals = match app.theme_mode {
        ThemeMode::Dark => egui::Visuals::dark(),
        ThemeMode::Light => egui::Visuals::light(),
    };

    let (control_bg, control_btn_bg, control_border, hover_bg, input_bg, win_fill) =
        match app.theme_mode {
            ThemeMode::Dark => (
                Color32::from_rgb(45, 58, 79),
                Color32::from_rgb(34, 44, 61),
                Color32::from_rgb(82, 98, 122),
                Color32::from_rgb(59, 75, 102),
                Color32::from_rgb(13, 17, 24),
                Color32::from_rgb(24, 31, 44),
            ),
            ThemeMode::Light => (
                Color32::from_rgb(212, 221, 234),
                Color32::from_rgb(238, 242, 248),
                Color32::from_rgb(148, 163, 184),
                Color32::from_rgb(203, 213, 225),
                Color32::from_rgb(238, 242, 248),
                Color32::WHITE,
            ),
        };

    visuals.panel_fill = pal.surface;
    visuals.window_fill = win_fill;
    visuals.extreme_bg_color = input_bg;
    visuals.faint_bg_color = pal.surface_alt;
    visuals.slider_trailing_fill = true;
    visuals.selection.bg_fill = blend(
        pal.surface_alt,
        pal.accent,
        if matches!(app.theme_mode, ThemeMode::Light) {
            0.30
        } else {
            0.35
        },
    );
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);
    visuals.hyperlink_color = pal.accent;
    visuals.window_corner_radius = CornerRadius::same(10);
    visuals.menu_corner_radius = CornerRadius::same(8);
    visuals.window_stroke = Stroke::new(1.0_f32, pal.border);

    visuals.widgets.noninteractive.bg_fill = pal.surface_alt;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, pal.border);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, pal.text_primary);
    visuals.widgets.noninteractive.corner_radius = CornerRadius::same(7);

    visuals.widgets.inactive.bg_fill = control_bg;
    visuals.widgets.inactive.weak_bg_fill = control_btn_bg;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, control_border);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.5_f32, pal.text_primary);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(7);

    visuals.widgets.hovered.bg_fill = hover_bg;
    visuals.widgets.hovered.weak_bg_fill = pal.surface_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.2_f32, pal.accent);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5_f32, pal.text_primary);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(7);

    visuals.widgets.open.bg_fill = control_bg;
    visuals.widgets.open.weak_bg_fill = pal.surface_hover;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0_f32, pal.accent);
    visuals.widgets.open.fg_stroke = Stroke::new(1.5_f32, pal.text_primary);
    visuals.widgets.open.corner_radius = CornerRadius::same(7);

    visuals.widgets.active.bg_fill = pal.accent_soft;
    visuals.widgets.active.weak_bg_fill = pal.accent_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.5_f32, pal.accent);
    visuals.widgets.active.fg_stroke = Stroke::new(1.5_f32, pal.accent);
    visuals.widgets.active.corner_radius = CornerRadius::same(7);

    let fs = app.font_size.round();
    style.text_styles.insert(
        TextStyle::Small,
        FontId::new((fs * 0.85).round().max(11.0), FontFamily::Proportional),
    );
    style
        .text_styles
        .insert(TextStyle::Body, FontId::new(fs, FontFamily::Proportional));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::new(fs, FontFamily::Proportional));
    style.text_styles.insert(
        TextStyle::Heading,
        FontId::new((fs * 1.28).round(), crate::fonts::semibold_family()),
    );
    style.text_styles.insert(
        TextStyle::Monospace,
        FontId::new((fs - 1.0).round().max(11.0), FontFamily::Monospace),
    );

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 8.0);
    style.spacing.button_padding = egui::vec2(app.button_padding_x, app.button_padding_y);
    style.spacing.interact_size.y = (fs + app.button_padding_y * 2.0).max(26.0);
    style.spacing.window_margin = Margin::same(16);
    style.spacing.menu_margin = Margin::same(8);
    let mut scroll = egui::style::ScrollStyle::solid();
    scroll.bar_width = 8.0;
    scroll.handle_min_length = 24.0;
    scroll.bar_inner_margin = 4.0;
    scroll.bar_outer_margin = 2.0;
    style.spacing.scroll = scroll;
    let egui_theme = match app.theme_mode {
        ThemeMode::Dark => egui::Theme::Dark,
        ThemeMode::Light => egui::Theme::Light,
    };
    ctx.set_theme(egui_theme);
    ctx.set_style_of(egui_theme, style);
}

fn blend(base: Color32, tint: Color32, alpha: f32) -> Color32 {
    let inv = 1.0 - alpha;
    Color32::from_rgb(
        (base.r() as f32 * inv + tint.r() as f32 * alpha) as u8,
        (base.g() as f32 * inv + tint.g() as f32 * alpha) as u8,
        (base.b() as f32 * inv + tint.b() as f32 * alpha) as u8,
    )
}

fn readable_on(bg: Color32) -> Color32 {
    // Perceived luminance (Rec. 601) for crisp contrast on primary accent buttons.
    let lum = 0.299 * (bg.r() as f32) + 0.587 * (bg.g() as f32) + 0.114 * (bg.b() as f32);
    if lum > 155.0 {
        Color32::from_rgb(10, 15, 24)
    } else {
        Color32::from_rgb(255, 255, 255)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color32) -> f32 {
        0.299 * c.r() as f32 + 0.587 * c.g() as f32 + 0.114 * c.b() as f32
    }

    #[test]
    fn theme_slider_and_text_contrast_both_modes() {
        for mode in [ThemeMode::Dark, ThemeMode::Light] {
            let ctx = egui::Context::default();
            let app = AppearanceSettings {
                theme_mode: mode,
                ..Default::default()
            };
            apply_theme(&ctx, &app);
            let style = ctx.style();
            let v = &style.visuals;
            assert!(v.slider_trailing_fill, "{mode:?}: slider fill must be on");
            assert_ne!(
                v.widgets.inactive.bg_fill, v.window_fill,
                "{mode:?}: slider rail must contrast against window background"
            );
            let diff =
                (luminance(v.widgets.inactive.fg_stroke.color) - luminance(v.window_fill)).abs();
            assert!(
                diff > 150.0,
                "{mode:?}: text luminance contrast too low ({diff})"
            );
            assert!(
                !style.spacing.scroll.floating,
                "{mode:?}: scrollbars must be solid and visible"
            );
            assert!(
                style.spacing.scroll.bar_width >= 8.0,
                "{mode:?}: scrollbar width must be >= 8.0"
            );
        }
    }
}
