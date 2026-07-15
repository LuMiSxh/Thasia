use serde::{Deserialize, Serialize};
use specta::Type;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use thasia_core::{
    BundleMode,
    models::{ColorEnhanceMode, Direction, ImageFormat, OutputFormat, ParsedImage, SharpenMode},
    prelude::ThasiaError,
};
use thasia_processor::TransformOptions;
use thasia_source::{
    SourceError,
    suwayomi::{SuwayomiClient, SuwayomiInstaller, SuwayomiManager},
};
use thiserror::Error;
use tokio::sync::{Mutex, RwLock as AsyncRwLock};
use tokio::task::JoinHandle;

pub const DEFAULT_EXTENSION_REPO: &str =
    "https://raw.githubusercontent.com/keiyoushi/extensions/repo/index.min.json";

/// One scan-volume group: (sequential scan index, ordered pages).
pub type ScanGroups = Vec<(u32, Vec<ParsedImage>)>;

/// Full runtime state — held in Tauri managed state, never serialized to frontend.
#[derive(Debug, Default)]
pub struct ConvState {
    /// Grouped scan result keyed by sequential scan index. Populated by scan_source.
    pub scan_result: Option<ScanGroups>,
    /// Keeps the TempDir alive for ZIP/CBZ extractions.
    pub source: Option<Arc<thasia_source::LocalSource>>,
    /// Cooperative cancellation flag — set by `cancel_conversion`, polled
    /// between volumes (and at safe checkpoints) by `convert`.
    pub cancel: Arc<AtomicBool>,
    /// Output directory from the most recent conversion that wrote a volume.
    pub last_output_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverySettings {
    pub enabled: bool,
    pub installed_version: Option<String>,
    pub auto_start: bool,
    pub last_update_check: Option<String>,
    #[serde(default)]
    pub download_dir: Option<String>,
    #[serde(default = "default_extension_repos")]
    pub extension_repos: Vec<String>,
}

impl Default for DiscoverySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            installed_version: None,
            auto_start: false,
            last_update_check: None,
            download_dir: None,
            extension_repos: default_extension_repos(),
        }
    }
}

pub struct DiscoveryState {
    pub settings_path: PathBuf,
    pub settings: AsyncRwLock<DiscoverySettings>,
    pub installer: Arc<SuwayomiInstaller>,
    pub manager: Arc<SuwayomiManager>,
    pub client: Arc<AsyncRwLock<Option<Arc<SuwayomiClient>>>>,
    pub install_lock: Mutex<()>,
    pub monitor: Mutex<Option<JoinHandle<()>>>,
}

#[derive(Debug, Error)]
pub enum StateError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error(transparent)]
    Core(#[from] ThasiaError),
    #[error(transparent)]
    Source(#[from] SourceError),
    #[error(transparent)]
    Join(#[from] tokio::task::JoinError),
}

impl DiscoveryState {
    pub fn new(app_data_dir: PathBuf) -> Result<Self, StateError> {
        std::fs::create_dir_all(&app_data_dir)?;
        let settings_path = app_data_dir.join("discovery.json");
        let settings = load_discovery_settings_file(&settings_path);
        let installer = Arc::new(SuwayomiInstaller::new(app_data_dir)?);
        let manager = Arc::new(SuwayomiManager::new(installer.clone()));
        Ok(Self {
            settings_path,
            settings: AsyncRwLock::new(settings),
            installer,
            manager,
            client: Arc::new(AsyncRwLock::new(None)),
            install_lock: Mutex::new(()),
            monitor: Mutex::new(None),
        })
    }

    pub async fn persist_settings(&self, settings: &DiscoverySettings) -> Result<(), StateError> {
        let json = serde_json::to_string_pretty(settings)?;
        if let Some(parent) = self.settings_path.parent() {
            tokio::fs::create_dir_all(parent).await?;
        }
        let path = self.settings_path.clone();
        tokio::task::spawn_blocking(move || -> Result<(), StateError> {
            use std::io::Write;

            let parent = path.parent().ok_or_else(|| {
                std::io::Error::new(
                    std::io::ErrorKind::InvalidInput,
                    "discovery settings path has no parent",
                )
            })?;
            let mut staged = tempfile::NamedTempFile::new_in(parent)?;
            staged.write_all(json.as_bytes())?;
            staged.as_file_mut().sync_all()?;
            staged.persist(path).map_err(|error| error.error)?;
            Ok(())
        })
        .await?
    }

    pub async fn refresh_installed_version(&self) -> Result<DiscoverySettings, StateError> {
        let installed_version = self.installer.installed_version().await;
        let mut settings = self.settings.write().await;
        settings.installed_version = installed_version;
        if settings.installed_version.is_none() {
            settings.enabled = false;
        }
        let out = settings.clone();
        self.persist_settings(&out).await?;
        Ok(out)
    }

    pub async fn prepare_suwayomi_config(&self) -> Result<(), StateError> {
        let repos = {
            let settings = self.settings.read().await;
            settings.extension_repos.clone()
        };
        write_server_conf(self.installer.data_dir().join("server.conf"), &repos).await
    }
}

fn load_discovery_settings_file(path: &std::path::Path) -> DiscoverySettings {
    match std::fs::read_to_string(path) {
        Ok(raw) => match serde_json::from_str(&raw) {
            Ok(settings) => settings,
            Err(error) => {
                tracing::warn!(%error, path = %path.display(), "ignoring invalid discovery settings");
                DiscoverySettings::default()
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => DiscoverySettings::default(),
        Err(error) => {
            tracing::warn!(%error, path = %path.display(), "could not read discovery settings");
            DiscoverySettings::default()
        }
    }
}

fn default_extension_repos() -> Vec<String> {
    vec![DEFAULT_EXTENSION_REPO.to_string()]
}

async fn write_server_conf(path: PathBuf, repos: &[String]) -> Result<(), StateError> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let repos = repos
        .iter()
        .map(|repo| repo.trim())
        .filter(|repo| !repo.is_empty())
        .map(|repo| format!("\"{}\"", repo.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(", ");
    // KCEF (Chromium-based Cloudflare bypass) is enabled. Suwayomi initializes
    // it on first source request either way; explicitly enabling it lets it
    // download at startup and gives Cloudflare-protected sources a chance to
    // work. The dock icon stays hidden via `apple.awt.UIElement=true` in the
    // JVM args (see manager.rs).
    let content = format!(
        r#"server {{
  ip = "127.0.0.1"
  webUIEnabled = false
  initialOpenInBrowserEnabled = false
  systemTrayEnabled = false
  downloadAsCbz = true
  autoDownloadNewChapters = false
  updateMangas = false
  globalUpdateInterval = 0
  extensionRepos = [{repos}]
}}

suwayomi {{
  server {{
    kcefEnabled = true
    downloadKcefAtStartup = true
  }}
}}
"#
    );
    tokio::fs::write(path, content).await?;
    Ok(())
}

/// Sent from frontend to the convert command.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct ConvertOptions {
    pub output_dir: String,
    pub output_name: String,
    pub create_directory: bool,
    pub image_format: ImageFormat,
    #[serde(default)]
    pub quality_profile: thasia_core::QualityProfile,
    pub max_width: Option<u32>,
    pub force_reencode: bool,
    pub clean_tones: bool,
    #[serde(default)]
    pub color_enhance: ColorEnhanceMode,
    #[serde(default)]
    pub sharpen: SharpenMode,
    #[serde(default)]
    pub auto_crop: bool,
    #[serde(default)]
    pub crop_padding: u32,
    #[serde(default)]
    pub moire_reduction: bool,
    #[serde(default)]
    pub eink_dither: bool,
    #[serde(default)]
    pub split_double_page: bool,
    pub output_format: OutputFormat,
    pub direction: Direction,
    pub bundle: BundleMode,
    pub volume_separator: String,
    pub hide_single_volume: bool,
}

impl ConvertOptions {
    pub(crate) fn transform_options(&self) -> TransformOptions {
        TransformOptions {
            max_width: self.max_width,
            clean_tones: self.clean_tones,
            color_enhance: self.color_enhance,
            sharpen: self.sharpen,
            direction: self.direction,
            auto_crop: self.auto_crop,
            crop_padding: self.crop_padding,
            moire_reduction: self.moire_reduction,
            eink_dither: self.eink_dither,
            split_double_page: self.split_double_page,
        }
    }
}

/// Metadata for a single scanned page — sent to JS. No image bytes.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct PageMeta {
    pub volume_num: u32,
    pub page_index: u32,
    /// `thasia://image?path={url_encoded_absolute_path}`
    pub url: String,
    pub file_name: String,
}

/// One volume's page metadata — returned by scan_source.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct VolumeMeta {
    /// Sequential scan index — unique key used for page lookup in convert.
    pub volume_num: u32,
    /// Actual parsed volume number from the source folder names — used by the
    /// frontend to compute the default chapter→volume grouping.
    pub source_volume_num: u32,
    pub pages: Vec<PageMeta>,
}

/// Where a single page in the editor comes from. Tagged enum on the wire:
/// `{ "kind": "original", "page_index": 3, "source_volume_num": 1 }` or
/// `{ "kind": "custom",   "path": "/abs/path.png" }`.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PageEditSource {
    Original {
        /// Index into the scan_result pages for `source_volume_num`.
        page_index: u32,
        /// Which scan volume to look up `page_index` in. None = parent VolumeEdit's volume.
        source_volume_num: Option<u32>,
    },
    Custom {
        path: String,
    },
}

/// One page entry from the page editor — sent from JS to convert.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct PageEditEntry {
    pub source: PageEditSource,
    pub excluded: bool,
}

/// The page editor's output for one volume — sent to convert.
#[derive(Debug, Clone, Serialize, Deserialize, Type)]
pub struct VolumeEdit {
    pub volume_num: u32,
    /// Pages in final display order (after drag reorder + excludes + additions).
    pub pages: Vec<PageEditEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum PipelineCostClass {
    Cheap,
    Medium,
    Expensive,
    Experimental,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type, Default)]
#[serde(rename_all = "camelCase")]
pub struct PipelineStepEffects {
    pub dimensions: bool,
    pub pixels: bool,
    pub alpha: bool,
    pub metadata: bool,
    pub passthrough: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineStep {
    pub id: String,
    pub label: String,
    pub category: String,
    pub enabled: bool,
    pub default_enabled: bool,
    pub exclusive_group: Option<String>,
    pub conflicts: Vec<String>,
    pub effects: PipelineStepEffects,
    pub cost: PipelineCostClass,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelineStage {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub steps: Vec<PipelineStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Type)]
#[serde(rename_all = "camelCase")]
pub struct PipelinePlan {
    pub total_pages: u32,
    pub included_pages: u32,
    pub excluded_pages: u32,
    pub added_pages: u32,
    pub volumes: u32,
    pub image_format: ImageFormat,
    pub output_format: OutputFormat,
    pub stages: Vec<PipelineStage>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_edit_entry_original_serializes_tagged() {
        let entry = PageEditEntry {
            source: PageEditSource::Original {
                page_index: 3,
                source_volume_num: Some(2),
            },
            excluded: false,
        };
        let json = serde_json::to_string(&entry).unwrap();
        assert!(json.contains(r#""kind":"original""#));
        assert!(json.contains(r#""page_index":3"#));
    }

    #[test]
    fn page_edit_entry_custom_serializes_tagged() {
        let entry = PageEditEntry {
            source: PageEditSource::Custom {
                path: "/tmp/cover.png".into(),
            },
            excluded: false,
        };
        let json = serde_json::to_string(&entry).unwrap();
        assert!(json.contains(r#""kind":"custom""#));
        assert!(json.contains(r#""path":"/tmp/cover.png""#));
    }

    #[test]
    fn conv_state_default_is_empty() {
        let state = ConvState::default();
        assert!(state.scan_result.is_none());
        assert!(state.source.is_none());
    }
}
