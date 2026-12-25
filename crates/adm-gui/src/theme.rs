use eframe::egui::{self, Color32, CornerRadius, Margin, Stroke};

/// Active visual theme mode.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThemeMode {
    Dark,
    Light,
}

/// Curated color palette matching both Dark and Light native desktop styles.
#[derive(Debug, Clone, Copy)]
pub struct Palette {
    pub accent: Color32,
    pub accent_soft: Color32,
    pub active_seg: Color32,
    pub completed_seg: Color32,
    pub retrying_seg: Color32,
    pub paused_seg: Color32,
    pub failed_seg: Color32,
    pub surface_alt: Color32,
    pub border: Color32,
    pub text_muted: Color32,
    pub bar_bg: Color32,
}

impl Palette {
    pub fn for_mode(mode: ThemeMode) -> Self {
        match mode {
            ThemeMode::Dark => Self {
                accent: Color32::from_rgb(56, 189, 248),
                accent_soft: Color32::from_rgb(20, 52, 74),
                active_seg: Color32::from_rgb(34, 211, 238),
                completed_seg: Color32::from_rgb(34, 197, 94),
                retrying_seg: Color32::from_rgb(245, 158, 11),
                paused_seg: Color32::from_rgb(100, 116, 139),
                failed_seg: Color32::from_rgb(244, 63, 94),
                surface_alt: Color32::from_rgb(24, 28, 36),
                border: Color32::from_rgb(48, 56, 70),
                text_muted: Color32::from_rgb(148, 163, 184),
                bar_bg: Color32::from_rgb(15, 20, 28),
            },
            ThemeMode::Light => Self {
                accent: Color32::from_rgb(2, 132, 199),
                accent_soft: Color32::from_rgb(224, 242, 254),
                active_seg: Color32::from_rgb(14, 165, 233),
                completed_seg: Color32::from_rgb(22, 163, 74),
                retrying_seg: Color32::from_rgb(217, 119, 6),
                paused_seg: Color32::from_rgb(100, 116, 139),
                failed_seg: Color32::from_rgb(225, 29, 72),
                surface_alt: Color32::from_rgb(241, 245, 249),
                border: Color32::from_rgb(203, 213, 225),
                text_muted: Color32::from_rgb(71, 85, 105),
                bar_bg: Color32::from_rgb(226, 232, 240),
            },
        }
    }
}

/// Applies crisp native spacing, rounding, and palette colors to the `egui::Context`.
pub fn apply_theme(ctx: &egui::Context, mode: ThemeMode) {
    let pal = Palette::for_mode(mode);
    let mut style = (*ctx.style()).clone();

    let mut visuals = match mode {
        ThemeMode::Dark => egui::Visuals::dark(),
        ThemeMode::Light => egui::Visuals::light(),
    };

    visuals.selection.bg_fill = pal.accent_soft;
    visuals.selection.stroke = Stroke::new(1.0_f32, pal.accent);
    visuals.hyperlink_color = pal.accent;
    visuals.window_corner_radius = CornerRadius::same(8);
    visuals.menu_corner_radius = CornerRadius::same(6);
    visuals.widgets.inactive.corner_radius = CornerRadius::same(5);
    visuals.widgets.hovered.corner_radius = CornerRadius::same(5);
    visuals.widgets.active.corner_radius = CornerRadius::same(5);

    if mode == ThemeMode::Dark {
        visuals.panel_fill = Color32::from_rgb(17, 21, 28);
        visuals.window_fill = Color32::from_rgb(22, 27, 35);
    }

    style.visuals = visuals;
    style.spacing.item_spacing = egui::vec2(8.0, 6.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.window_margin = Margin::same(12);
    ctx.set_style(style);
}
