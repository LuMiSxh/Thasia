//! UI-agnostic application services.
//!
//! Everything in this crate is async and Tokio-based. Callers on another
//! executor (such as GPUI) run these methods on the application's Tokio
//! runtime and exchange results over channels or `watch` receivers.

pub mod chapter_batch;
mod conversion;
pub mod discovery;
pub mod error;
pub mod events;
pub mod paths;
pub mod pipeline_plan;
pub mod scan;
pub mod settings;
pub mod state;
pub mod updates;

use crate::discovery::{ExistingChapters, download_series};
use crate::error::AppResult;
use crate::events::{ConversionEvent, ConversionSummary, DownloadEvent};
use crate::scan::ScanReport;
use crate::state::{ConvState, ConvertOptions, DiscoveryState, StateError, VolumeEdit};
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
pub use thasia_source::ExtractProgress;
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

    /// Scan a folder or archive. Extracting an archive reports its progress to
    /// `progress` and can be stopped with [`Self::cancel_scan`], which fails the
    /// scan with `AppError::Cancelled`.
    pub async fn scan_source(
        &self,
        source_path: PathBuf,
        progress: mpsc::UnboundedSender<ExtractProgress>,
    ) -> AppResult<ScanReport> {
        scan::scan_source(&self.conv, source_path, move |update| {
            let _ = progress.send(update);
        })
        .await
    }

    pub async fn scan_current_source(&self) -> AppResult<ScanReport> {
        scan::scan_current_source(&self.conv).await
    }

    /// Stop the archive extraction of the running scan.
    pub fn cancel_scan(&self) -> AppResult<()> {
        tracing::info!("scan cancel requested");
        self.request_cancel(|state| &state.scan_cancel)
    }

    pub fn cancel_conversion(&self) -> AppResult<()> {
        tracing::info!("conversion cancel requested");
        self.request_cancel(|state| &state.cancel)
    }

    /// Stop the running chapter download; it reports `DownloadOutcome::Cancelled`.
    /// A running conversion is not affected.
    pub fn cancel_download(&self) -> AppResult<()> {
        tracing::info!("download cancel requested");
        self.request_cancel(|state| &state.download_cancel)
    }

    fn request_cancel(&self, token: impl Fn(&ConvState) -> &Arc<AtomicBool>) -> AppResult<()> {
        let state = self.conv.read()?;
        token(&state).store(true, Ordering::SeqCst);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn flags(services: &AppServices) -> [bool; 3] {
        let state = services.conv.read().unwrap();
        [&state.cancel, &state.download_cancel, &state.scan_cancel]
            .map(|flag| flag.load(Ordering::SeqCst))
    }

    #[test]
    fn each_cancel_stops_only_its_own_work() {
        let dir = tempfile::tempdir().unwrap();
        let services = AppServices::new(dir.path().to_path_buf()).unwrap();
        assert_eq!(flags(&services), [false, false, false]);

        services.cancel_download().unwrap();
        assert_eq!(flags(&services), [false, true, false]);

        services.cancel_conversion().unwrap();
        assert_eq!(flags(&services), [true, true, false]);

        services.cancel_scan().unwrap();
        assert_eq!(flags(&services), [true, true, true]);
    }
}
