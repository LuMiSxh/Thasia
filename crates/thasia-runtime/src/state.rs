use crate::paths::write_atomic;
use serde::{Deserialize, Serialize};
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
    suwayomi::{RuntimeState, SuwayomiClient, SuwayomiInstaller, SuwayomiManager},
};
use thiserror::Error;
use tokio::sync::{Mutex, RwLock as AsyncRwLock, watch};
use tokio::task::JoinHandle;

pub const DEFAULT_EXTENSION_STORE: &str =
    "https://github.com/keiyoushi/extensions/raw/repo/index.pb";

const LEGACY_KEIYOUSHI_REPOS: [&str; 2] = [
    "https://raw.githubusercontent.com/keiyoushi/extensions/repo/index.min.json",
    "https://github.com/keiyoushi/extensions/raw/repo/index.min.json",
];

/// One scan-volume group: (sequential scan index, ordered pages).
pub type ScanGroups = Vec<(u32, Vec<ParsedImage>)>;

/// Shared conversion state for scans, cancellation and the last output path.
#[derive(Debug, Default)]
pub struct ConvState {
    /// Grouped scan result keyed by sequential scan index. Populated by scan.
    pub(crate) scan_result: Option<ScanGroups>,
    /// Keeps the TempDir alive for ZIP/CBZ extractions.
    pub(crate) source: Option<Arc<thasia_source::LocalSource>>,
    /// Cooperative cancellation flag — set by `cancel_conversion`, polled
    /// between volumes (and at safe checkpoints) by `convert`.
    pub(crate) cancel: Arc<AtomicBool>,
    /// Stops the running chapter download. Separate from `cancel` so a download
    /// and a conversion never end each other.
    pub(crate) download_cancel: Arc<AtomicBool>,
    /// Stops the running archive extraction of a scan.
    pub(crate) scan_cancel: Arc<AtomicBool>,
    /// Output directory from the most recent conversion that wrote a volume.
    pub(crate) last_output_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiscoverySettings {
    pub enabled: bool,
    pub installed_version: Option<String>,
    pub auto_start: bool,
    pub last_update_check: Option<String>,
    #[serde(default)]
    pub download_dir: Option<String>,
    #[serde(default = "default_extension_stores")]
    pub extension_stores: Vec<String>,
}

impl Default for DiscoverySettings {
    fn default() -> Self {
        Self {
            enabled: false,
            installed_version: None,
            auto_start: false,
            last_update_check: None,
            download_dir: None,
            extension_stores: default_extension_stores(),
        }
    }
}

pub struct DiscoveryState {
    pub(crate) settings_path: PathBuf,
    pub(crate) settings: AsyncRwLock<DiscoverySettings>,
    pub(crate) installer: Arc<SuwayomiInstaller>,
    pub(crate) manager: Arc<SuwayomiManager>,
    pub(crate) client: Arc<AsyncRwLock<Option<Arc<SuwayomiClient>>>>,
    pub(crate) install_lock: Mutex<()>,
    pub(crate) monitor: Mutex<Option<JoinHandle<()>>>,
    pub(crate) runtime_tx: watch::Sender<RuntimeState>,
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
        let (runtime_tx, _) = watch::channel(RuntimeState::NotRunning);
        Ok(Self {
            settings_path,
            settings: AsyncRwLock::new(settings),
            installer,
            manager,
            client: Arc::new(AsyncRwLock::new(None)),
            install_lock: Mutex::new(()),
            monitor: Mutex::new(None),
            runtime_tx,
        })
    }

    /// Subscribe to Suwayomi runtime state transitions.
    pub fn runtime(&self) -> watch::Receiver<RuntimeState> {
        self.runtime_tx.subscribe()
    }

    pub(crate) fn announce(&self, state: RuntimeState) {
        if matches!(state, RuntimeState::Error { .. }) {
            tracing::warn!(?state, "Suwayomi state changed");
        } else {
            tracing::info!(?state, "Suwayomi state changed");
        }
        let _ = self.runtime_tx.send(state);
    }

    pub async fn persist_settings(&self, settings: &DiscoverySettings) -> Result<(), StateError> {
        let json = serde_json::to_string_pretty(settings)?;
        let path = self.settings_path.clone();
        tokio::task::spawn_blocking(move || write_atomic(&path, json.as_bytes())).await??;
        Ok(())
    }

    pub async fn refresh_installed_version(&self) -> Result<DiscoverySettings, StateError> {
        let installed_version = self.installer.installed_version().await;
        let mut settings = self.settings.write().await;
        settings.installed_version = installed_version;
        if settings.installed_version.is_none() {
            settings.enabled = false;
        }
        let out = settings.clone();
        drop(settings);
        self.persist_settings(&out).await?;
        Ok(out)
    }

    pub async fn prepare_suwayomi_config(&self) -> Result<(), StateError> {
        let stores = {
            let settings = self.settings.read().await;
            settings.extension_stores.clone()
        };
        write_server_conf(self.installer.data_dir().join("server.conf"), &stores).await
    }
}

pub(crate) fn load_discovery_settings_file(path: &std::path::Path) -> DiscoverySettings {
    match std::fs::read_to_string(path) {
        Ok(raw) => match parse_discovery_settings(&raw) {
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

fn default_extension_stores() -> Vec<String> {
    vec![DEFAULT_EXTENSION_STORE.to_string()]
}

/// Parses persisted settings, upgrading the pre-v2.4 `extensionRepos` key and
/// swapping legacy Keiyoushi `index.min.json` URLs for the current store.
fn parse_discovery_settings(raw: &str) -> serde_json::Result<DiscoverySettings> {
    let mut value: serde_json::Value = serde_json::from_str(raw)?;
    if let Some(object) = value.as_object_mut()
        && !object.contains_key("extensionStores")
        && let Some(legacy) = object.remove("extensionRepos")
    {
        object.insert("extensionStores".into(), legacy);
    }
    let mut settings: DiscoverySettings = serde_json::from_value(value)?;
    let mut migrated: Vec<String> = Vec::with_capacity(settings.extension_stores.len());
    for url in settings.extension_stores {
        let url = if LEGACY_KEIYOUSHI_REPOS.contains(&url.trim()) {
            DEFAULT_EXTENSION_STORE.to_string()
        } else {
            url
        };
        if !migrated.contains(&url) {
            migrated.push(url);
        }
    }
    settings.extension_stores = migrated;
    Ok(settings)
}

async fn write_server_conf(path: PathBuf, stores: &[String]) -> Result<(), StateError> {
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let stores = stores
        .iter()
        .map(|store| store.trim())
        .filter(|store| !store.is_empty())
        .map(|store| format!("\"{}\"", store.replace('\\', "\\\\").replace('"', "\\\"")))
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
  extensionStores = [{stores}]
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

/// Options that drive a conversion run.
#[derive(Debug, Clone, Serialize, Deserialize)]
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
    /// Leave volumes whose output already exists untouched.
    #[serde(default)]
    pub skip_existing: bool,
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

/// Metadata for a single scanned page. No image bytes.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageMeta {
    pub volume_num: u32,
    pub page_index: u32,
    pub path: PathBuf,
    pub file_name: String,
}

/// One volume's page metadata — returned by scan.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeMeta {
    /// Sequential scan index — unique key used for page lookup in convert.
    pub volume_num: u32,
    /// Actual parsed volume number from the source folder names — used by the
    /// UI to compute the default chapter→volume grouping.
    pub source_volume_num: u32,
    pub pages: Vec<PageMeta>,
}

/// Where a single page in the editor comes from.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PageEditSource {
    Original {
        /// Index into the scan_result pages for `source_volume_num`.
        page_index: u32,
        /// Which scan volume to look up `page_index` in. None = parent VolumeEdit's volume.
        source_volume_num: Option<u32>,
    },
    Custom {
        path: PathBuf,
    },
}

/// One page entry from the page editor.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageEditEntry {
    pub source: PageEditSource,
    pub excluded: bool,
}

/// The page editor's output for one volume.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeEdit {
    pub volume_num: u32,
    /// Pages in final display order (after drag reorder + excludes + additions).
    pub pages: Vec<PageEditEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PipelineCostClass {
    Cheap,
    Medium,
    Expensive,
    Experimental,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
#[serde(rename_all = "camelCase")]
pub struct PipelineStepEffects {
    pub dimensions: bool,
    pub pixels: bool,
    pub alpha: bool,
    pub metadata: bool,
    pub passthrough: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PipelineStage {
    pub id: String,
    pub label: String,
    pub enabled: bool,
    pub steps: Vec<PipelineStep>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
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
    fn legacy_keiyoushi_repos_migrate_to_the_index_pb_store() {
        let raw = r#"{
            "enabled": false,
            "installedVersion": null,
            "autoStart": false,
            "lastUpdateCheck": null,
            "extensionRepos": [
                "https://raw.githubusercontent.com/keiyoushi/extensions/repo/index.min.json",
                "https://example.test/other/index.pb",
                "https://github.com/keiyoushi/extensions/raw/repo/index.min.json"
            ]
        }"#;
        let settings = parse_discovery_settings(raw).unwrap();
        assert_eq!(
            settings.extension_stores,
            [
                "https://github.com/keiyoushi/extensions/raw/repo/index.pb",
                "https://example.test/other/index.pb"
            ]
        );
    }

    #[tokio::test]
    async fn server_conf_configures_extension_stores_only() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("server.conf");
        write_server_conf(path.clone(), &default_extension_stores())
            .await
            .unwrap();
        let conf = std::fs::read_to_string(path).unwrap();
        assert!(conf.contains(
            r#"extensionStores = ["https://github.com/keiyoushi/extensions/raw/repo/index.pb"]"#
        ));
        assert!(!conf.contains("extensionRepos"));
    }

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
