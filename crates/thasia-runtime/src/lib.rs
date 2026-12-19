//! UI-agnostic application services.
//!
//! Everything in this crate is async and Tokio-based. Callers on another
//! executor (such as GPUI) run these methods on the application's Tokio
//! runtime and exchange results over channels or `watch` receivers.

pub mod conversion;
pub mod discovery;
pub mod error;
pub mod events;
pub mod paths;
pub mod pipeline_plan;
pub mod scan;
pub mod settings;
pub mod state;

use crate::discovery::{ExistingChapters, download_series};
use crate::error::AppResult;
use crate::events::{ConversionEvent, ConversionSummary, DownloadEvent};
use crate::state::{ConvState, ConvertOptions, DiscoveryState, StateError, VolumeEdit, VolumeMeta};
use std::path::PathBuf;
use std::sync::{Arc, RwLock};
use tokio::sync::mpsc;

/// Shared handle to the Thasia backend services.
#[derive(Clone)]
pub struct AppServices {
    conv: Arc<RwLock<ConvState>>,
    discovery: Arc<DiscoveryState>,
}

impl AppServices {
    /// Create services rooted at the platform app data directory.
    pub fn new(app_data_dir: PathBuf) -> Result<Self, StateError> {
        Ok(Self {
            conv: Arc::new(RwLock::new(ConvState::default())),
            discovery: Arc::new(DiscoveryState::new(app_data_dir)?),
        })
    }

    pub fn discovery(&self) -> &DiscoveryState {
        &self.discovery
    }

    pub async fn scan_source(&self, source_path: PathBuf) -> AppResult<Vec<VolumeMeta>> {
        scan::scan_source(&self.conv, source_path).await
    }

    pub async fn scan_current_source(&self) -> AppResult<Vec<VolumeMeta>> {
        scan::scan_current_source(&self.conv).await
    }

    pub fn cancel_conversion(&self) -> AppResult<()> {
        tracing::info!("conversion cancel requested");
        self.request_cancel()
    }

    /// Stop the running chapter download; it reports `DownloadOutcome::Cancelled`.
    pub fn cancel_download(&self) -> AppResult<()> {
        tracing::info!("download cancel requested");
        self.request_cancel()
    }

    fn request_cancel(&self) -> AppResult<()> {
        let state = self.conv.read()?;
        state
            .cancel
            .store(true, std::sync::atomic::Ordering::SeqCst);
        Ok(())
    }

    /// Make a downloaded series folder the convert source, as `convert_after` does.
    pub fn use_downloaded_as_source(&self, dir: PathBuf) -> AppResult<()> {
        discovery::adopt_as_source(&self.conv, dir)
    }

    pub fn last_output_dir(&self) -> AppResult<Option<PathBuf>> {
        Ok(self.conv.read()?.last_output_dir.clone())
    }

    /// Convert the current scan, streaming progress to `events`.
    pub async fn convert(
        &self,
        options: ConvertOptions,
        edits: Vec<VolumeEdit>,
        events: mpsc::UnboundedSender<ConversionEvent>,
    ) -> AppResult<ConversionSummary> {
        let sink = crate::conversion::ConversionEvents::new(events);
        Ok(crate::conversion::run_conversion(options, edits, &self.conv, &sink).await?)
    }

    /// Display names of the volumes in `edits` whose output already exists at the destination.
    pub async fn existing_outputs(
        &self,
        options: ConvertOptions,
        edits: Vec<VolumeEdit>,
    ) -> AppResult<Vec<String>> {
        let volumes: Vec<u32> = edits.iter().map(|edit| edit.volume_num).collect();
        Ok(crate::conversion::existing_outputs(&options, &volumes).await?)
    }

    /// Download selected chapters, streaming progress to `events`.
    pub async fn download_series(
        &self,
        manga_id: i64,
        chapters: Vec<thasia_source::suwayomi::ChapterMeta>,
        convert_after: bool,
        existing: ExistingChapters,
        events: mpsc::UnboundedSender<DownloadEvent>,
    ) -> AppResult<()> {
        download_series(
            &self.discovery,
            &self.conv,
            manga_id,
            chapters,
            convert_after,
            existing,
            events,
        )
        .await
    }
}
