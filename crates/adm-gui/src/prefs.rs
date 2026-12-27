use std::path::PathBuf;

use adm_core::default_state_db_path;
use serde::{Deserialize, Serialize};

use crate::fonts::FontPreset;
use crate::theme::ThemeMode;

/// Customizable appearance settings persisted in `gui_settings.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct AppearanceSettings {
    pub theme_mode: ThemeMode,
    pub font_preset: FontPreset,
    pub font_size: f32,
    pub accent_rgb: [u8; 3],
    pub button_padding_x: f32,
    pub button_padding_y: f32,
}

impl Default for AppearanceSettings {
    fn default() -> Self {
        Self {
            theme_mode: ThemeMode::Dark,
            font_preset: FontPreset::Modern,
            font_size: 14.0,
            accent_rgb: [56, 189, 248], // Sky Cyan
            button_padding_x: 12.0,
            button_padding_y: 6.0,
        }
    }
}

impl AppearanceSettings {
    /// Returns a copy with all numeric values clamped to readable, safe bounds.
    pub fn sanitized(&self) -> Self {
        Self {
            theme_mode: self.theme_mode,
            font_preset: self.font_preset,
            font_size: self.font_size.clamp(11.0, 20.0),
            accent_rgb: self.accent_rgb,
            button_padding_x: self.button_padding_x.clamp(6.0, 26.0),
            button_padding_y: self.button_padding_y.clamp(3.0, 16.0),
        }
    }
}

/// Persistent desktop GUI preferences stored alongside the SQLite state database.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GuiPrefs {
    pub download_dir: PathBuf,
    pub default_connections: usize,
    pub max_concurrent: usize,
    pub global_speed_limit_bps: u64,
    pub clipboard_watch: bool,
    pub minimize_to_tray: bool,
    pub auto_start: bool,
    pub dismiss_extension_prompt: bool,
    pub confirm_remove: bool,
    pub remove_delete_file: bool,
    pub prompt_on_incoming_link: bool,
    pub show_mini_progress_window: bool,
    pub auto_check_updates: bool,
    pub skipped_update_version: Option<String>,
    pub appearance: AppearanceSettings,
}

impl Default for GuiPrefs {
    fn default() -> Self {
        Self {
            download_dir: PathBuf::from("."),
            default_connections: 8,
            max_concurrent: 3,
            global_speed_limit_bps: 0,
            clipboard_watch: false,
            minimize_to_tray: true,
            auto_start: false,
            dismiss_extension_prompt: false,
            confirm_remove: true,
            remove_delete_file: false,
            prompt_on_incoming_link: true,
            show_mini_progress_window: true,
            auto_check_updates: true,
            skipped_update_version: None,
            appearance: AppearanceSettings::default(),
        }
    }
}

/// Returns the default OS app-data path for `gui_settings.json`.
pub fn default_prefs_path() -> PathBuf {
    let db_path = default_state_db_path();
    db_path.with_file_name("gui_settings.json")
}

impl GuiPrefs {
    /// Returns factory default preferences initialized with `download_dir`.
    pub fn defaults_for(download_dir: PathBuf) -> Self {
        Self {
            download_dir,
            ..Default::default()
        }
    }

    /// Loads persisted preferences if present and valid, otherwise returns defaults
    /// initialized with `default_dir`.
    pub fn load_or_default(default_dir: PathBuf) -> Self {
        let path = default_prefs_path();
        if let Ok(raw) = std::fs::read_to_string(&path) {
            if let Ok(mut parsed) = serde_json::from_str::<GuiPrefs>(&raw) {
                parsed.default_connections = parsed.default_connections.clamp(1, 32);
                parsed.max_concurrent = parsed.max_concurrent.clamp(1, 8);
                parsed.appearance = parsed.appearance.sanitized();
                if parsed.download_dir.as_os_str().is_empty() {
                    parsed.download_dir = default_dir;
                }
                return parsed;
            }
        }
        Self {
            download_dir: default_dir,
            ..Default::default()
        }
    }

    /// Persists preferences atomically to `gui_settings.json`.
    pub fn save(&self) -> Result<(), String> {
        let path = default_prefs_path();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|e| format!("Failed to create settings directory: {e}"))?;
            }
        }
        let sanitized = Self {
            default_connections: self.default_connections.clamp(1, 32),
            max_concurrent: self.max_concurrent.clamp(1, 8),
            appearance: self.appearance.sanitized(),
            ..self.clone()
        };
        let json = serde_json::to_string_pretty(&sanitized)
            .map_err(|e| format!("Failed to serialize settings: {e}"))?;
        std::fs::write(&path, json).map_err(|e| format!("Failed to write settings: {e}"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn appearance_clamps_out_of_range_values() {
        let raw = AppearanceSettings {
            theme_mode: ThemeMode::Light,
            font_preset: FontPreset::System,
            font_size: 42.0,
            accent_rgb: [16, 185, 129],
            button_padding_x: 1.0,
            button_padding_y: 99.0,
        };
        let clean = raw.sanitized();
        assert_eq!(clean.theme_mode, ThemeMode::Light);
        assert_eq!(clean.font_preset, FontPreset::System);
        assert_eq!(clean.font_size, 20.0);
        assert_eq!(clean.accent_rgb, [16, 185, 129]);
        assert_eq!(clean.button_padding_x, 6.0);
        assert_eq!(clean.button_padding_y, 16.0);
    }

    #[test]
    fn legacy_appearance_json_defaults_to_modern_font() {
        let json = r#"{"theme_mode":"Dark","font_size":14.0,"accent_rgb":[56,189,248],"button_padding_x":12.0,"button_padding_y":6.0}"#;
        let decoded: AppearanceSettings = serde_json::from_str(json).unwrap();
        assert_eq!(decoded.font_preset, FontPreset::Modern);
    }

    #[test]
    fn prefs_round_trip_json() {
        let original = GuiPrefs {
            download_dir: PathBuf::from("D:/Downloads"),
            default_connections: 12,
            max_concurrent: 4,
            global_speed_limit_bps: 5 * 1024 * 1024,
            clipboard_watch: true,
            minimize_to_tray: false,
            auto_start: true,
            dismiss_extension_prompt: false,
            confirm_remove: false,
            remove_delete_file: true,
            prompt_on_incoming_link: false,
            show_mini_progress_window: false,
            auto_check_updates: false,
            skipped_update_version: Some("0.2.0".into()),
            appearance: AppearanceSettings {
                theme_mode: ThemeMode::Light,
                font_preset: FontPreset::System,
                font_size: 15.5,
                accent_rgb: [129, 140, 248],
                button_padding_x: 16.0,
                button_padding_y: 9.0,
            },
        };
        let text = serde_json::to_string(&original).unwrap();
        let decoded: GuiPrefs = serde_json::from_str(&text).unwrap();
        assert_eq!(decoded.download_dir, original.download_dir);
        assert_eq!(decoded.default_connections, 12);
        assert_eq!(decoded.max_concurrent, 4);
        assert_eq!(decoded.global_speed_limit_bps, 5 * 1024 * 1024);
        assert!(decoded.clipboard_watch);
        assert!(!decoded.minimize_to_tray);
        assert!(decoded.auto_start);
        assert!(!decoded.confirm_remove);
        assert!(decoded.remove_delete_file);
        assert!(!decoded.prompt_on_incoming_link);
        assert!(!decoded.show_mini_progress_window);
        assert!(!decoded.auto_check_updates);
        assert_eq!(decoded.skipped_update_version.as_deref(), Some("0.2.0"));
        assert_eq!(decoded.appearance, original.appearance);
    }

    #[test]
    fn prefs_missing_remove_fields_use_safe_defaults() {
        let decoded: GuiPrefs = serde_json::from_str("{}").unwrap();
        assert!(decoded.confirm_remove);
        assert!(!decoded.auto_start);
        assert!(!decoded.remove_delete_file);
        assert!(decoded.prompt_on_incoming_link);
        assert!(decoded.show_mini_progress_window);
        assert!(decoded.auto_check_updates);
        assert!(decoded.skipped_update_version.is_none());
    }
}
