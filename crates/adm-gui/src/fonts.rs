use std::collections::HashSet;
use std::sync::{Arc, OnceLock};

use eframe::egui::{self, FontData, FontDefinitions, FontFamily};
use serde::{Deserialize, Serialize};

pub const SEMIBOLD_FAMILY: &str = "semibold";

const MAX_SYSTEM_FONT_BYTES: u64 = 8 * 1024 * 1024;

const INTER_REGULAR: &[u8] = include_bytes!("../../../assets/fonts/Inter-Light.ttf");
const INTER_SEMIBOLD: &[u8] = include_bytes!("../../../assets/fonts/Inter-Regular.ttf");
const JETBRAINS_MONO: &[u8] = include_bytes!("../../../assets/fonts/JetBrainsMono-Light.ttf");

const INTER_REGULAR_KEY: &str = "inter_regular";
const INTER_SEMIBOLD_KEY: &str = "inter_semibold";
const JETBRAINS_MONO_KEY: &str = "jetbrains_mono";
const SYSTEM_REGULAR_KEY: &str = "system_regular";
const SYSTEM_SEMIBOLD_KEY: &str = "system_semibold";

/// Returns the custom `FontFamily` backed by a real SemiBold weight.
pub fn semibold_family() -> FontFamily {
    FontFamily::Name(Arc::from(SEMIBOLD_FAMILY))
}

/// User-selectable typography preset persisted in `gui_settings.json`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FontPreset {
    #[default]
    Modern,
    System,
    Classic,
}

impl FontPreset {
    pub const ALL: [FontPreset; 3] = [FontPreset::Modern, FontPreset::System, FontPreset::Classic];

    pub fn label(self) -> &'static str {
        match self {
            FontPreset::Modern => "Inter (Modern)",
            FontPreset::System => "System Native",
            FontPreset::Classic => "Classic",
        }
    }
}

fn is_valid_sfnt_header(bytes: &[u8]) -> bool {
    if bytes.len() < 4 {
        return false;
    }
    matches!(
        &bytes[..4],
        [0x00, 0x01, 0x00, 0x00] | b"OTTO" | b"ttcf" | b"true"
    )
}

fn read_font_file_bounded(path: &str, max_bytes: u64) -> Option<Arc<FontData>> {
    let meta = std::fs::metadata(path).ok()?;
    if meta.len() == 0 || meta.len() > max_bytes || !meta.is_file() {
        return None;
    }
    let bytes = std::fs::read(path).ok()?;
    if !is_valid_sfnt_header(&bytes) {
        return None;
    }
    Some(Arc::new(FontData::from_owned(bytes)))
}

fn load_first_font(candidates: &[String], max_bytes: u64) -> Option<Arc<FontData>> {
    for path in candidates {
        if let Some(font) = read_font_file_bounded(path, max_bytes) {
            return Some(font);
        }
    }
    None
}

#[cfg(target_os = "windows")]
fn windows_fonts_dir() -> String {
    let root = std::env::var("WINDIR").unwrap_or_else(|_| "C:\\Windows".to_string());
    format!("{}\\Fonts", root.trim_end_matches(['\\', '/']))
}

type SystemFontPair = (Option<Arc<FontData>>, Option<Arc<FontData>>);

fn probe_system_ui_fonts() -> SystemFontPair {
    #[cfg(target_os = "windows")]
    {
        let dir = windows_fonts_dir();
        let regular_candidates = vec![
            format!("{dir}\\segoeuisl.ttf"),
            format!("{dir}\\segoeui.ttf"),
        ];
        let semibold_candidates =
            vec![format!("{dir}\\segoeui.ttf"), format!("{dir}\\seguisb.ttf")];
        (
            load_first_font(&regular_candidates, MAX_SYSTEM_FONT_BYTES),
            load_first_font(&semibold_candidates, MAX_SYSTEM_FONT_BYTES),
        )
    }

    #[cfg(target_os = "macos")]
    {
        let regular_candidates = vec![
            "/System/Library/Fonts/SFNS.ttf".to_string(),
            "/System/Library/Fonts/HelveticaNeue.ttc".to_string(),
            "/System/Library/Fonts/Supplemental/Arial.ttf".to_string(),
        ];
        let semibold_candidates = vec![
            "/System/Library/Fonts/Supplemental/Arial Bold.ttf".to_string(),
            "/System/Library/Fonts/SFNS.ttf".to_string(),
        ];
        (
            load_first_font(&regular_candidates, MAX_SYSTEM_FONT_BYTES),
            load_first_font(&semibold_candidates, MAX_SYSTEM_FONT_BYTES),
        )
    }

    #[cfg(all(unix, not(target_os = "macos")))]
    {
        let regular_candidates = vec![
            "/usr/share/fonts/truetype/noto/NotoSans-Light.ttf".to_string(),
            "/usr/share/fonts/noto/NotoSans-Light.ttf".to_string(),
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-L.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf".to_string(),
            "/usr/share/fonts/noto/NotoSans-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf".to_string(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string(),
            "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf".to_string(),
        ];
        let semibold_candidates = vec![
            "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf".to_string(),
            "/usr/share/fonts/noto/NotoSans-Regular.ttf".to_string(),
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSans-Medium.ttf".to_string(),
            "/usr/share/fonts/noto/NotoSans-Medium.ttf".to_string(),
            "/usr/share/fonts/truetype/ubuntu/Ubuntu-M.ttf".to_string(),
            "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf".to_string(),
            "/usr/share/fonts/noto/NotoSans-SemiBold.ttf".to_string(),
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf".to_string(),
            "/usr/share/fonts/liberation-sans/LiberationSans-Bold.ttf".to_string(),
        ];
        (
            load_first_font(&regular_candidates, MAX_SYSTEM_FONT_BYTES),
            load_first_font(&semibold_candidates, MAX_SYSTEM_FONT_BYTES),
        )
    }

    #[cfg(not(any(target_os = "windows", unix)))]
    {
        let _ = load_first_font;
        (None, None)
    }
}

fn system_ui_fonts() -> &'static SystemFontPair {
    static CACHE: OnceLock<SystemFontPair> = OnceLock::new();
    CACHE.get_or_init(probe_system_ui_fonts)
}

fn probe_unicode_fallbacks() -> Vec<(String, Arc<FontData>)> {
    let mut fallbacks = Vec::new();

    #[cfg(target_os = "windows")]
    let groups: Vec<(&str, Vec<String>)> = {
        let dir = windows_fonts_dir();
        vec![
            (
                "os_fb_indic",
                vec![
                    format!("{dir}\\Nirmala.ttf"),
                    format!("{dir}\\NirmalaUI.ttf"),
                ],
            ),
            ("os_fb_ui", vec![format!("{dir}\\segoeui.ttf")]),
            ("os_fb_sym", vec![format!("{dir}\\seguisym.ttf")]),
        ]
    };

    #[cfg(target_os = "macos")]
    let groups: Vec<(&str, Vec<String>)> = vec![
        (
            "os_fb_bangla",
            vec!["/System/Library/Fonts/Supplemental/Bangla Sangam MN.ttc".to_string()],
        ),
        (
            "os_fb_arabic",
            vec!["/System/Library/Fonts/GeezaPro.ttc".to_string()],
        ),
        (
            "os_fb_indic",
            vec!["/System/Library/Fonts/Kohinoor.ttc".to_string()],
        ),
    ];

    #[cfg(all(unix, not(target_os = "macos")))]
    let groups: Vec<(&str, Vec<String>)> = vec![
        (
            "os_fb_bengali",
            vec![
                "/usr/share/fonts/truetype/noto/NotoSansBengali-Regular.ttf".to_string(),
                "/usr/share/fonts/noto/NotoSansBengali-Regular.ttf".to_string(),
            ],
        ),
        (
            "os_fb_noto",
            vec![
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf".to_string(),
                "/usr/share/fonts/noto/NotoSans-Regular.ttf".to_string(),
            ],
        ),
        (
            "os_fb_dejavu",
            vec!["/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf".to_string()],
        ),
    ];

    #[cfg(not(any(target_os = "windows", unix)))]
    let groups: Vec<(&str, Vec<String>)> = Vec::new();

    for (key, candidates) in groups {
        if let Some(font) = load_first_font(&candidates, MAX_SYSTEM_FONT_BYTES) {
            fallbacks.push((key.to_string(), font));
        }
    }
    fallbacks
}

fn unicode_fallback_fonts() -> &'static Vec<(String, Arc<FontData>)> {
    static CACHE: OnceLock<Vec<(String, Arc<FontData>)>> = OnceLock::new();
    CACHE.get_or_init(probe_unicode_fallbacks)
}

fn dedup_preserve_order(items: Vec<String>) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(items.len());
    for item in items {
        if seen.insert(item.clone()) {
            out.push(item);
        }
    }
    out
}

/// Builds `egui::FontDefinitions` for the selected preset while preserving
/// emoji/symbol defaults and adding OS Unicode fallbacks for international filenames.
pub fn build_font_definitions(preset: FontPreset) -> FontDefinitions {
    let mut defs = FontDefinitions::default();

    let default_prop = defs
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();
    let default_mono = defs
        .families
        .get(&FontFamily::Monospace)
        .cloned()
        .unwrap_or_default();

    defs.font_data.insert(
        INTER_REGULAR_KEY.to_owned(),
        Arc::new(FontData::from_static(INTER_REGULAR)),
    );
    defs.font_data.insert(
        INTER_SEMIBOLD_KEY.to_owned(),
        Arc::new(FontData::from_static(INTER_SEMIBOLD)),
    );
    defs.font_data.insert(
        JETBRAINS_MONO_KEY.to_owned(),
        Arc::new(FontData::from_static(JETBRAINS_MONO)),
    );

    let fallbacks = unicode_fallback_fonts();
    let mut fallback_keys = Vec::with_capacity(fallbacks.len());
    for (key, data) in fallbacks {
        defs.font_data.insert(key.clone(), Arc::clone(data));
        fallback_keys.push(key.clone());
    }

    let (prop_chain, semibold_chain, mono_chain) = match preset {
        FontPreset::Modern => {
            let mut prop = vec![INTER_REGULAR_KEY.to_owned()];
            prop.extend(fallback_keys.iter().cloned());
            prop.extend(default_prop.iter().cloned());

            let mut semi = vec![INTER_SEMIBOLD_KEY.to_owned(), INTER_REGULAR_KEY.to_owned()];
            semi.extend(fallback_keys.iter().cloned());
            semi.extend(default_prop.iter().cloned());

            let mut mono = vec![JETBRAINS_MONO_KEY.to_owned()];
            mono.extend(default_mono.iter().cloned());
            mono.push(INTER_REGULAR_KEY.to_owned());

            (prop, semi, mono)
        }
        FontPreset::System => {
            let (sys_reg, sys_semi) = system_ui_fonts();
            let mut prop = Vec::new();
            let mut semi = Vec::new();

            if let Some(ref reg) = sys_reg {
                defs.font_data
                    .insert(SYSTEM_REGULAR_KEY.to_owned(), Arc::clone(reg));
                prop.push(SYSTEM_REGULAR_KEY.to_owned());
            }
            if let Some(ref sb) = sys_semi {
                defs.font_data
                    .insert(SYSTEM_SEMIBOLD_KEY.to_owned(), Arc::clone(sb));
                semi.push(SYSTEM_SEMIBOLD_KEY.to_owned());
            }
            if sys_reg.is_some() {
                semi.push(SYSTEM_REGULAR_KEY.to_owned());
            }

            prop.push(INTER_REGULAR_KEY.to_owned());
            prop.extend(fallback_keys.iter().cloned());
            prop.extend(default_prop.iter().cloned());

            semi.push(INTER_SEMIBOLD_KEY.to_owned());
            semi.push(INTER_REGULAR_KEY.to_owned());
            semi.extend(fallback_keys.iter().cloned());
            semi.extend(default_prop.iter().cloned());

            let mut mono = vec![JETBRAINS_MONO_KEY.to_owned()];
            mono.extend(default_mono.iter().cloned());

            (prop, semi, mono)
        }
        FontPreset::Classic => {
            let mut prop = default_prop.clone();
            prop.extend(fallback_keys.iter().cloned());

            let semi = prop.clone();

            let mut mono = default_mono.clone();
            mono.extend(fallback_keys.iter().cloned());

            (prop, semi, mono)
        }
    };

    defs.families
        .insert(FontFamily::Proportional, dedup_preserve_order(prop_chain));
    defs.families
        .insert(semibold_family(), dedup_preserve_order(semibold_chain));
    defs.families
        .insert(FontFamily::Monospace, dedup_preserve_order(mono_chain));

    defs
}

/// Applies fonts to `ctx` only when the active `FontPreset` changes, avoiding
/// redundant GPU font-atlas rebuilds on theme or slider updates.
pub fn apply_fonts_if_changed(ctx: &egui::Context, preset: FontPreset) {
    let state_id = egui::Id::new("adm_applied_font_preset");
    let applied = ctx.data(|d| d.get_temp::<FontPreset>(state_id));
    if applied != Some(preset) {
        ctx.set_fonts(build_font_definitions(preset));
        ctx.data_mut(|d| d.insert_temp(state_id, preset));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_fonts_have_valid_sfnt_headers() {
        assert!(is_valid_sfnt_header(INTER_REGULAR));
        assert!(is_valid_sfnt_header(INTER_SEMIBOLD));
        assert!(is_valid_sfnt_header(JETBRAINS_MONO));
    }

    #[test]
    fn font_definitions_register_all_families_and_keys() {
        for preset in FontPreset::ALL {
            let defs = build_font_definitions(preset);
            for family in [
                FontFamily::Proportional,
                FontFamily::Monospace,
                semibold_family(),
            ] {
                let chain = defs
                    .families
                    .get(&family)
                    .unwrap_or_else(|| panic!("{preset:?} missing family {family:?}"));
                assert!(!chain.is_empty(), "{preset:?} empty chain for {family:?}");
                for name in chain {
                    assert!(
                        defs.font_data.contains_key(name),
                        "{preset:?} family {family:?} references unknown font '{name}'"
                    );
                }
            }
        }
    }
}
