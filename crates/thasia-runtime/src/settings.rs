//! Persisted user preferences.

use serde::{Deserialize, Serialize};
use std::path::Path;
use thasia_core::{
    BundleMode,
    models::{ColorEnhanceMode, Direction, ImageFormat, OutputFormat, QualityProfile, SharpenMode},
};

const MIN_MAX_WIDTH: u32 = 400;
const MAX_MAX_WIDTH: u32 = 4000;
const MAX_CROP_PADDING: u32 = 200;

/// Format defaults and UI preferences shared by the wizard and settings screen.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UserSettings {
    pub image_format: ImageFormat,
    pub quality_profile: QualityProfile,
    pub container: OutputFormat,
    pub direction: Direction,
    pub bundle: BundleMode,
    pub volume_separator: String,
    pub hide_single_volume: bool,
    pub create_directory: bool,
    pub max_width: Option<u32>,
    pub force_reencode: bool,
    pub clean_tones: bool,
    pub color_enhance: ColorEnhanceMode,
    pub sharpen: SharpenMode,
    pub auto_crop: bool,
    pub crop_padding: u32,
    pub moire_reduction: bool,
    pub eink_dither: bool,
    pub split_double_page: bool,
    /// Leave volumes whose output file already exists untouched.
    pub skip_existing: bool,
    pub show_key_hints: bool,
    /// Look for a newer release on GitHub at startup.
    pub check_for_updates: bool,
    /// Pre-filled in the wizard setup step. Empty = no default.
    pub default_output_dir: String,
}

impl Default for UserSettings {
    fn default() -> Self {
        Self {
            image_format: ImageFormat::Webp,
            quality_profile: QualityProfile::High,
            container: OutputFormat::Cbz,
            direction: Direction::Rtl,
            bundle: BundleMode::Auto,
            volume_separator: " - ".to_string(),
            hide_single_volume: false,
            create_directory: false,
            max_width: None,
            force_reencode: false,
            clean_tones: false,
            color_enhance: ColorEnhanceMode::Off,
            sharpen: SharpenMode::Off,
            auto_crop: false,
            crop_padding: 0,
            moire_reduction: false,
            eink_dither: false,
            split_double_page: false,
            skip_existing: true,
            show_key_hints: true,
            check_for_updates: true,
            default_output_dir: String::new(),
        }
    }
}

impl UserSettings {
    /// Enforce the same invariants as the old TypeScript sanitizer.
    pub fn sanitize(&mut self) {
        self.max_width = self
            .max_width
            .map(|width| width.clamp(MIN_MAX_WIDTH, MAX_MAX_WIDTH));
        self.crop_padding = self.crop_padding.min(MAX_CROP_PADDING);

        let original = self.image_format == ImageFormat::Original;
        if original {
            self.max_width = None;
            self.force_reencode = false;
            self.clean_tones = false;
            self.color_enhance = ColorEnhanceMode::Off;
            self.sharpen = SharpenMode::Off;
            self.auto_crop = false;
            self.crop_padding = 0;
            self.moire_reduction = false;
            self.eink_dither = false;
            self.split_double_page = false;
        }

        if self.eink_dither {
            self.color_enhance = ColorEnhanceMode::Off;
        }
    }

    /// Load settings, falling back to defaults when the file is missing or invalid.
    pub fn load(path: &Path) -> Self {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "could not read user settings");
                return Self::default();
            }
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut settings) => {
                settings.sanitize();
                tracing::debug!(path = %path.display(), "user settings loaded");
                settings
            }
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "ignoring invalid user settings");
                Self::default()
            }
        }
    }

    /// Atomically persist settings as pretty JSON.
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::paths::write_atomic(path, json.as_bytes())
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemePreference {
    Light,
    Dark,
    #[default]
    System,
}

impl ThemePreference {
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::Light => false,
            Self::Dark => true,
            Self::System => system_dark,
        }
    }
}

/// Restorable window geometry, stored in logical pixels in global display space.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SavedWindowBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub maximized: bool,
}

/// Last Discover catalog selection, restored on the next launch.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct DiscoverPreferences {
    pub source_id: String,
    pub query: String,
}

/// Everything persisted to `ui-settings.json`: user conversion defaults plus
/// UI state.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct UiPreferences {
    #[serde(flatten)]
    pub user: UserSettings,
    pub theme: ThemePreference,
    pub window_bounds: Option<SavedWindowBounds>,
    pub sidebar_collapsed: bool,
    pub discover: DiscoverPreferences,
    /// Output folder of the most recent conversion. Empty = none yet.
    pub last_output_dir: String,
}

impl Default for UiPreferences {
    fn default() -> Self {
        Self {
            user: UserSettings::default(),
            theme: ThemePreference::System,
            window_bounds: None,
            sidebar_collapsed: false,
            discover: DiscoverPreferences::default(),
            last_output_dir: String::new(),
        }
    }
}

impl UiPreferences {
    pub fn load(path: &Path) -> Self {
        let raw = match std::fs::read_to_string(path) {
            Ok(raw) => raw,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Self::default(),
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "could not read UI preferences");
                return Self::default();
            }
        };
        match serde_json::from_str::<Self>(&raw) {
            Ok(mut prefs) => {
                prefs.user.sanitize();
                tracing::debug!(path = %path.display(), "UI preferences loaded");
                prefs
            }
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "ignoring invalid UI preferences");
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        crate::paths::write_atomic(path, json.as_bytes())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_wizard_contract() {
        let settings = UserSettings::default();
        assert_eq!(settings.image_format, ImageFormat::Webp);
        assert_eq!(settings.quality_profile, QualityProfile::High);
        assert_eq!(settings.container, OutputFormat::Cbz);
        assert_eq!(settings.direction, Direction::Rtl);
        assert!(settings.skip_existing);
        assert_eq!(settings.volume_separator, " - ");
        assert!(settings.show_key_hints);
        assert!(settings.check_for_updates);
        assert_eq!(settings.max_width, None);
    }

    #[test]
    fn missing_fields_fall_back_to_defaults() {
        let mut settings: UserSettings = serde_json::from_str(r#"{"imageFormat":"Webp"}"#).unwrap();
        settings.sanitize();
        assert_eq!(settings.image_format, ImageFormat::Webp);
        assert_eq!(settings.container, OutputFormat::Cbz);
        assert!(settings.show_key_hints);
    }

    #[test]
    fn original_format_disables_image_pipeline_options() {
        let mut settings = UserSettings {
            image_format: ImageFormat::Original,
            max_width: Some(1200),
            force_reencode: true,
            clean_tones: true,
            color_enhance: ColorEnhanceMode::Strong,
            sharpen: SharpenMode::Mild,
            auto_crop: true,
            crop_padding: 20,
            moire_reduction: true,
            eink_dither: true,
            split_double_page: true,
            ..UserSettings::default()
        };
        settings.sanitize();
        assert_eq!(settings.max_width, None);
        assert!(!settings.force_reencode);
        assert!(!settings.clean_tones);
        assert_eq!(settings.color_enhance, ColorEnhanceMode::Off);
        assert_eq!(settings.sharpen, SharpenMode::Off);
        assert!(!settings.auto_crop);
        assert_eq!(settings.crop_padding, 0);
        assert!(!settings.moire_reduction);
        assert!(!settings.eink_dither);
        assert!(!settings.split_double_page);
    }

    #[test]
    fn eink_dither_disables_color_enhance_and_bounds_are_clamped() {
        let mut settings = UserSettings {
            eink_dither: true,
            color_enhance: ColorEnhanceMode::Balanced,
            max_width: Some(99),
            crop_padding: 999,
            ..UserSettings::default()
        };
        settings.sanitize();
        assert_eq!(settings.color_enhance, ColorEnhanceMode::Off);
        assert_eq!(settings.max_width, Some(MIN_MAX_WIDTH));
        assert_eq!(settings.crop_padding, MAX_CROP_PADDING);
    }

    #[test]
    fn save_and_load_roundtrip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ui-settings.json");
        let settings = UserSettings {
            image_format: ImageFormat::Webp,
            max_width: Some(1600),
            show_key_hints: false,
            default_output_dir: "/tmp/out".into(),
            ..UserSettings::default()
        };
        settings.save(&path).unwrap();
        assert_eq!(UserSettings::load(&path), settings);
    }

    #[test]
    fn invalid_file_loads_defaults() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ui-settings.json");
        std::fs::write(&path, "{not json").unwrap();
        assert_eq!(UserSettings::load(&path), UserSettings::default());
    }

    #[test]
    fn ui_preferences_roundtrip_and_flatten_user_fields() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ui-settings.json");
        let prefs = UiPreferences {
            user: UserSettings {
                image_format: ImageFormat::Webp,
                show_key_hints: false,
                ..UserSettings::default()
            },
            theme: ThemePreference::Dark,
            window_bounds: Some(SavedWindowBounds {
                x: 10.0,
                y: 20.0,
                width: 1120.0,
                height: 760.0,
                maximized: false,
            }),
            sidebar_collapsed: true,
            discover: DiscoverPreferences {
                source_id: "1234".into(),
                query: "dorohedoro".into(),
            },
            last_output_dir: "/tmp/converted".into(),
        };
        prefs.save(&path).unwrap();

        let raw = std::fs::read_to_string(&path).unwrap();
        let json: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(json["imageFormat"], "Webp");
        assert_eq!(json["sidebarCollapsed"], true);
        assert_eq!(json["discover"]["sourceId"], "1234");
        assert_eq!(json["lastOutputDir"], "/tmp/converted");
        assert_eq!(UiPreferences::load(&path), prefs);
    }

    #[test]
    fn legacy_ui_settings_without_new_fields_load_defaults_for_them() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("ui-settings.json");
        std::fs::write(&path, r#"{"imageFormat":"Original","theme":"dark"}"#).unwrap();
        let prefs = UiPreferences::load(&path);
        assert_eq!(prefs.user.image_format, ImageFormat::Original);
        assert_eq!(prefs.theme, ThemePreference::Dark);
        assert!(!prefs.sidebar_collapsed);
        assert!(prefs.window_bounds.is_none());
        assert_eq!(prefs.discover, DiscoverPreferences::default());
        assert_eq!(prefs.last_output_dir, "");
    }

    #[test]
    fn saved_avif_format_survives_the_webp_default() {
        let settings: UserSettings = serde_json::from_str(r#"{"imageFormat":"Avif"}"#).unwrap();
        assert_eq!(settings.image_format, ImageFormat::Avif);
    }
}
