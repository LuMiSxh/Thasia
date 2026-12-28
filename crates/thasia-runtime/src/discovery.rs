use crate::chapter_batch::download_chapters;
use crate::error::{AppError, AppResult};
use crate::events::{DownloadCompleteEvent, DownloadEvent, DownloadOutcome, DownloadStartEvent};
use crate::state::{ConvState, DiscoverySettings, DiscoveryState};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};
use thasia_core::sanitize_filename_component;
use thasia_source::LocalSource;
use thasia_source::suwayomi::{
    ChapterMeta, ExtensionInfo, InstallProgress, InstalledInfo, MangaDetail, RuntimeState,
    SearchPage, SourceInfo, SuwayomiClient, UpdateInfo,
};
use tokio::sync::mpsc;
use tokio::time::{Duration, sleep};

impl DiscoveryState {
    pub async fn settings(&self) -> DiscoverySettings {
        self.settings.read().await.clone()
    }

    #[tracing::instrument(skip_all, err(level = tracing::Level::WARN))]
    pub async fn set_settings(&self, mut settings: DiscoverySettings) -> AppResult<()> {
        settings.extension_stores = validate_extension_stores(settings.extension_stores)?;
        settings.download_dir = settings
            .download_dir
            .map(|path| path.trim().to_string())
            .filter(|path| !path.is_empty());
        {
            let mut current = self.settings.write().await;
            settings.installed_version = current.installed_version.clone();
            settings.last_update_check = current.last_update_check.clone();
            if settings.installed_version.is_none() {
                settings.enabled = false;
            }
            *current = settings.clone();
        }
        self.persist_settings(&settings).await?;
        tracing::debug!(
            enabled = settings.enabled,
            auto_start = settings.auto_start,
            extension_stores = settings.extension_stores.len(),
            "discovery settings saved"
        );
        Ok(())
    }

    /// Current runtime state, reporting `NotInstalled` when the jar/runtime is absent.
    pub async fn status(&self) -> AppResult<RuntimeState> {
        let snapshot = self.manager.snapshot().await;
        if matches!(snapshot, RuntimeState::NotRunning)
            && self.installer.installed_version().await.is_none()
        {
            Ok(RuntimeState::NotInstalled)
        } else {
            Ok(snapshot)
        }
    }

    pub async fn installed_info(&self) -> AppResult<Option<InstalledInfo>> {
        Ok(self.installer.installed_info().await?)
    }

    #[tracing::instrument(skip(self, progress), err(level = tracing::Level::WARN))]
    pub async fn install(
        &self,
        version: Option<&str>,
        progress: mpsc::UnboundedSender<InstallProgress>,
    ) -> AppResult<()> {
        let _guard = self.install_lock.lock().await;
        tracing::info!("installing Suwayomi");
        let (tx, mut rx) = mpsc::channel(64);
        let forward = tokio::spawn(async move {
            while let Some(update) = rx.recv().await {
                let _ = progress.send(update);
            }
        });

        let result = self
            .installer
            .install(version.unwrap_or("latest"), tx)
            .await;
        let _ = forward.await;
        result?;
        let settings = self.refresh_installed_version().await?;
        tracing::info!(version = ?settings.installed_version, "Suwayomi installed");
        self.announce(RuntimeState::NotRunning);
        if settings.enabled && settings.auto_start {
            self.prepare_suwayomi_config().await?;
            let port = self.manager.start().await?;
            *self.client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
            self.start_monitor().await;
            self.announce(RuntimeState::Ready { port });
        }
        Ok(())
    }

    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn uninstall(&self) -> AppResult<()> {
        tracing::info!("uninstalling Suwayomi");
        self.stop_monitor().await;
        let _ = self.manager.stop().await;
        *self.client.write().await = None;
        self.installer.uninstall().await?;
        self.refresh_installed_version().await?;
        self.announce(RuntimeState::NotInstalled);
        Ok(())
    }

    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn check_update(&self) -> AppResult<UpdateInfo> {
        let latest = self.installer.latest_release().await?;
        let current = self.installer.installed_version().await;
        {
            let mut settings = self.settings.write().await;
            settings.last_update_check = Some(unix_seconds_string(SystemTime::now()));
            let out = settings.clone();
            drop(settings);
            self.persist_settings(&out).await?;
        }
        Ok(UpdateInfo {
            available: current.as_ref() != Some(&latest.version),
            current_version: current,
            latest_version: latest.version,
        })
    }

    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn start(&self) -> AppResult<u16> {
        self.announce(RuntimeState::Starting);
        if let Err(error) = self.prepare_suwayomi_config().await {
            self.announce(RuntimeState::Error {
                message: error.to_string(),
            });
            return Err(error.into());
        }
        match self.manager.start().await {
            Ok(port) => {
                *self.client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
                self.start_monitor().await;
                self.announce(RuntimeState::Ready { port });
                Ok(port)
            }
            Err(error) => {
                let snapshot = self.manager.snapshot().await;
                self.announce(snapshot);
                Err(error.into())
            }
        }
    }

    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn stop(&self) -> AppResult<()> {
        tracing::info!("stopping Suwayomi");
        self.stop_monitor().await;
        self.manager.stop().await?;
        *self.client.write().await = None;
        let runtime = self.manager.snapshot().await;
        self.announce(runtime);
        Ok(())
    }

    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn restart(&self) -> AppResult<u16> {
        self.announce(RuntimeState::Starting);
        self.stop_monitor().await;
        if let Err(error) = self.prepare_suwayomi_config().await {
            self.announce(RuntimeState::Error {
                message: error.to_string(),
            });
            return Err(error.into());
        }
        match self.manager.restart().await {
            Ok(port) => {
                *self.client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
                self.start_monitor().await;
                self.announce(RuntimeState::Ready { port });
                Ok(port)
            }
            Err(error) => {
                let snapshot = self.manager.snapshot().await;
                self.announce(snapshot);
                Err(error.into())
            }
        }
    }

    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn reset_data(&self) -> AppResult<()> {
        tracing::info!("resetting Suwayomi data");
        self.installer.reset_data().await?;
        Ok(())
    }

    /// Directory holding Suwayomi install/runtime data; the UI opens it.
    pub fn data_dir(&self) -> PathBuf {
        self.installer.data_dir()
    }

    #[tracing::instrument(level = "debug", skip(self), err(level = tracing::Level::WARN))]
    pub async fn list_installed_sources(&self) -> AppResult<Vec<SourceInfo>> {
        Ok(client(self).await?.list_sources().await?)
    }

    #[tracing::instrument(level = "debug", skip(self), err(level = tracing::Level::WARN))]
    pub async fn list_available_extensions(&self) -> AppResult<Vec<ExtensionInfo>> {
        Ok(client(self).await?.list_extensions().await?)
    }

    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn install_extension(&self, pkg: &str) -> AppResult<()> {
        tracing::info!("installing extension");
        client(self).await?.install_extension(pkg).await?;
        Ok(())
    }

    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn uninstall_extension(&self, pkg: &str) -> AppResult<()> {
        tracing::info!("uninstalling extension");
        client(self).await?.uninstall_extension(pkg).await?;
        Ok(())
    }

    #[tracing::instrument(level = "debug", skip(self), err(level = tracing::Level::WARN))]
    pub async fn search_source(
        &self,
        source_id: &str,
        query: &str,
        page: u32,
    ) -> AppResult<SearchPage> {
        Ok(client(self).await?.search(source_id, query, page).await?)
    }

    /// Details, chapters (ascending by number) and local state of one series.
    #[tracing::instrument(level = "debug", skip(self), err(level = tracing::Level::WARN))]
    pub async fn open_series(&self, manga_id: i64) -> AppResult<SeriesDetail> {
        let client = client(self).await?;
        let manga = client.manga(manga_id).await?;
        let mut chapters = client.chapters(manga_id).await?;
        chapters.sort_by(|a, b| a.chapter_number.total_cmp(&b.chapter_number));
        fill_volumes_from_other_releases(&mut chapters);
        let on_disk = self.chapters_on_disk(&manga.title, &chapters).await;
        Ok(SeriesDetail {
            manga,
            chapters,
            on_disk,
        })
    }

    /// Ids of the `chapters` whose folder in the series folder of `title` is populated.
    pub async fn chapters_on_disk(&self, title: &str, chapters: &[ChapterMeta]) -> HashSet<i64> {
        let series_dir = self.download_root().await.join(sanitize_file_name(title));
        let mut on_disk = HashSet::new();
        for chapter in chapters {
            if chapter_on_disk(&series_dir, chapter).await {
                on_disk.insert(chapter.id);
            }
        }
        on_disk
    }

    /// Folder that receives one subfolder per downloaded series: the configured
    /// one, or `manga-downloads` in the Suwayomi data directory.
    pub async fn download_root(&self) -> PathBuf {
        let configured = self.settings.read().await.download_dir.clone();
        configured.map_or_else(
            || self.installer.data_dir().join("manga-downloads"),
            PathBuf::from,
        )
    }

    /// Refresh the installed version and auto-start Suwayomi when configured to.
    #[tracing::instrument(skip(self), err(level = tracing::Level::WARN))]
    pub async fn startup(&self) -> AppResult<()> {
        let settings = self.refresh_installed_version().await?;
        tracing::info!(
            installed_version = ?settings.installed_version,
            enabled = settings.enabled,
            auto_start = settings.auto_start,
            "discovery startup"
        );
        if settings.installed_version.is_none() {
            self.announce(RuntimeState::NotInstalled);
        }
        if settings.enabled && settings.auto_start && settings.installed_version.is_some() {
            self.announce(RuntimeState::Starting);
            if let Err(error) = self.prepare_suwayomi_config().await {
                self.announce(RuntimeState::Error {
                    message: error.to_string(),
                });
                return Err(error.into());
            }
            match self.manager.start().await {
                Ok(port) => {
                    *self.client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
                    self.start_monitor().await;
                    self.announce(RuntimeState::Ready { port });
                }
                Err(error) => {
                    self.announce(RuntimeState::Error {
                        message: error.to_string(),
                    });
                    return Err(error.into());
                }
            }
        }
        Ok(())
    }

    /// Stop the health monitor and Suwayomi process before exit.
    pub async fn shutdown(&self) {
        tracing::info!("shutting down Suwayomi");
        self.stop_monitor().await;
        let _ = tokio::time::timeout(Duration::from_secs(3), self.manager.stop()).await;
    }

    async fn start_monitor(&self) {
        self.stop_monitor().await;

        let manager = self.manager.clone();
        let client = self.client.clone();
        let runtime_tx = self.runtime_tx.clone();
        let handle = tokio::spawn(async move {
            let mut restarts = 0_u32;
            loop {
                sleep(Duration::from_secs(2)).await;
                match manager.snapshot().await {
                    RuntimeState::Ready { .. } | RuntimeState::Starting => {
                        restarts = 0;
                    }
                    RuntimeState::Error { message } if is_recoverable_exit(&message) => {
                        if restarts >= 3 {
                            tracing::error!(%message, "Suwayomi keeps crashing; giving up on automatic restarts");
                            *client.write().await = None;
                            let _ = runtime_tx.send(RuntimeState::Error {
                                message: format!(
                                    "Suwayomi-Server keeps crashing after automatic restarts: {message}"
                                ),
                            });
                            break;
                        }

                        restarts += 1;
                        tracing::warn!(%message, attempt = restarts, "Suwayomi exited unexpectedly; restarting");
                        *client.write().await = None;
                        let _ = runtime_tx.send(RuntimeState::Starting);

                        sleep(Duration::from_secs(u64::from(restarts.min(3)))).await;
                        match manager.start().await {
                            Ok(port) => {
                                *client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
                                let _ = runtime_tx.send(RuntimeState::Ready { port });
                            }
                            Err(err) => {
                                tracing::error!(error = %err, attempt = restarts, "Suwayomi restart failed");
                                *client.write().await = None;
                                let _ = runtime_tx.send(RuntimeState::Error {
                                    message: err.to_string(),
                                });
                            }
                        }
                    }
                    RuntimeState::NotRunning | RuntimeState::NotInstalled => break,
                    RuntimeState::Error { message } => {
                        tracing::error!(%message, "Suwayomi stopped with an error");
                        *client.write().await = None;
                        let _ = runtime_tx.send(RuntimeState::Error { message });
                        break;
                    }
                }
            }
        });
        *self.monitor.lock().await = Some(handle);
    }

    async fn stop_monitor(&self) {
        if let Some(handle) = self.monitor.lock().await.take() {
            handle.abort();
        }
    }
}

fn validate_extension_stores(stores: Vec<String>) -> AppResult<Vec<String>> {
    if stores.len() > 20 {
        return Err(AppError::Message {
            message: "At most 20 extension stores can be configured".into(),
        });
    }

    let mut normalized = Vec::with_capacity(stores.len());
    for store in stores {
        let store = store.trim();
        if store.is_empty() {
            continue;
        }
        let parsed = url::Url::parse(store).map_err(|_| AppError::Message {
            message: format!("Invalid extension store URL: {store}"),
        })?;
        if !matches!(parsed.scheme(), "http" | "https") {
            return Err(AppError::Message {
                message: format!("Extension store must use HTTP or HTTPS: {store}"),
            });
        }
        if parsed.path().ends_with("index.min.json") {
            return Err(AppError::Message {
                message: format!(
                    "Legacy extension repositories are not supported by Suwayomi-Server v2.4+; use the store's index.pb or index.json instead: {store}"
                ),
            });
        }
        if !normalized.iter().any(|existing| existing == store) {
            normalized.push(store.to_string());
        }
    }
    Ok(normalized)
}

/// Everything the series page shows.
#[derive(Debug, Clone)]
pub struct SeriesDetail {
    pub manga: MangaDetail,
    pub chapters: Vec<ChapterMeta>,
    /// Ids of the chapters already downloaded to the series folder.
    pub on_disk: HashSet<i64>,
}

/// What to do with a selected chapter whose folder already exists on disk.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ExistingChapters {
    Skip,
    Redownload,
}

#[tracing::instrument(skip_all, fields(manga_id = manga_id, chapters = chapters.len(), convert_after = convert_after, existing = ?existing), err(level = tracing::Level::WARN))]
pub(crate) async fn download_series(
    discovery: &DiscoveryState,
    conv: &RwLock<ConvState>,
    manga_id: i64,
    chapters: Vec<ChapterMeta>,
    convert_after: bool,
    existing: ExistingChapters,
    events: mpsc::UnboundedSender<DownloadEvent>,
) -> AppResult<()> {
    // Cleared before the first request, so a cancel during it is kept.
    let cancel = {
        let state = conv.read()?;
        state.download_cancel.clone()
    };
    cancel.store(false, Ordering::SeqCst);

    if chapters.is_empty() {
        return Err(AppError::Message {
            message: "Select at least one chapter to download.".to_string(),
        });
    }
    for chapter in &chapters {
        if !chapter.chapter_number.is_finite() || chapter.chapter_number < 0.0 {
            return Err(AppError::Message {
                message: format!("Chapter {} has an invalid chapter number.", chapter.name),
            });
        }
    }

    reject_duplicate_chapters(&chapters)?;

    let client = client(discovery).await?;
    let manga = client.manga(manga_id).await?;
    let manga_dir = discovery
        .download_root()
        .await
        .join(sanitize_file_name(&manga.title));

    rename_folders_of_older_versions(&chapters, &manga_dir).await?;

    let selected = chapters.len();
    let chapters = match existing {
        ExistingChapters::Redownload => chapters,
        ExistingChapters::Skip => chapters_missing_on_disk(chapters, &manga_dir).await,
    };
    let skipped_chapters = (selected - chapters.len()) as u32;
    let total = chapters.len() as u32;
    tracing::info!(title = %manga.title, chapters = total, skipped_chapters, "download started");
    let started = std::time::Instant::now();
    let _ = events.send(DownloadEvent::Start(DownloadStartEvent {
        series_title: manga.title.clone(),
        total_chapters: total,
        skipped_chapters,
    }));

    // Each chapter gets `<manga_dir>/<chapter_dir_name>/<001.ext>, <002.ext>, …`,
    // a layout the parser's classifier reads without further hints.
    let failed = download_chapters(&chapters, &manga_dir, &cancel, &events, |id, dir| {
        let client = client.clone();
        async move { client.download_chapter_pages(id, &dir).await }
    })
    .await?;
    tracing::info!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        failed = failed.len(),
        dir = %manga_dir.display(),
        "download finished"
    );

    // An incomplete series is left for the user to retry or convert as it is.
    if convert_after && failed.is_empty() {
        // The UI then calls scan_current_source() to proceed through the wizard.
        adopt_as_source(conv, manga_dir.clone())?;
    }

    let _ = events.send(DownloadEvent::Complete(DownloadCompleteEvent {
        outcome: DownloadOutcome::Finished {
            output_dir: manga_dir.to_string_lossy().to_string(),
            skipped_chapters,
            failed,
        },
    }));
    Ok(())
}

/// Hand a downloaded series folder to the convert pipeline via conv state.
pub(crate) fn adopt_as_source(conv: &RwLock<ConvState>, dir: PathBuf) -> AppResult<()> {
    let mut state = conv.write()?;
    state.source = Some(Arc::new(LocalSource::new(dir)));
    state.scan_result = None;
    Ok(())
}

/// Rejects a selection where several releases share one volume and chapter
/// number, since they would write to the same folder.
fn reject_duplicate_chapters(chapters: &[ChapterMeta]) -> AppResult<()> {
    let mut seen = HashSet::with_capacity(chapters.len());
    for chapter in chapters {
        if !seen.insert(chapter_dir_name(chapter)) {
            return Err(AppError::Message {
                message: format!(
                    "Several selected releases are the same chapter ({}). Select one release for that chapter.",
                    chapter_label(chapter)
                ),
            });
        }
    }
    Ok(())
}

/// Gives a chapter without a volume the volume that the other releases of its
/// number agree on, so that all releases of one chapter share a folder.
fn fill_volumes_from_other_releases(chapters: &mut [ChapterMeta]) {
    let mut volumes: HashMap<String, HashSet<u32>> = HashMap::new();
    for chapter in chapters.iter() {
        if let Some(volume) = chapter.volume_number {
            volumes
                .entry(format_chapter_number(chapter.chapter_number))
                .or_default()
                .insert(volume);
        }
    }
    for chapter in chapters.iter_mut().filter(|c| c.volume_number.is_none()) {
        let known = volumes.get(&format_chapter_number(chapter.chapter_number));
        if let Some(known) = known.filter(|known| known.len() == 1) {
            chapter.volume_number = known.iter().next().copied();
        }
    }
}

/// Folder that Thasia 0.7.0 and older used for a chapter without a volume,
/// which it filed under volume 1.
fn older_dir_name(chapter: &ChapterMeta) -> Option<String> {
    chapter
        .volume_number
        .is_none()
        .then(|| hakuneko_dir_name(1, chapter.chapter_number))
}

/// Moves folders of older versions to their current name. Otherwise a repeated
/// download would leave the chapter in the series folder twice.
async fn rename_folders_of_older_versions(
    chapters: &[ChapterMeta],
    manga_dir: &std::path::Path,
) -> AppResult<()> {
    for chapter in chapters {
        let Some(older) = older_dir_name(chapter).map(|name| manga_dir.join(name)) else {
            continue;
        };
        let current = manga_dir.join(chapter_dir_name(chapter));
        if is_populated(&older).await && !tokio::fs::try_exists(&current).await? {
            tokio::fs::rename(&older, &current).await?;
        }
    }
    Ok(())
}

/// Keeps the chapters whose folder under `manga_dir` is missing or empty.
/// Chapter folders are swapped in atomically, so a non-empty one is complete.
async fn chapters_missing_on_disk(
    chapters: Vec<ChapterMeta>,
    manga_dir: &std::path::Path,
) -> Vec<ChapterMeta> {
    let mut missing = Vec::with_capacity(chapters.len());
    for chapter in chapters {
        if chapter_on_disk(manga_dir, &chapter).await {
            tracing::debug!(chapter_id = chapter.id, "chapter already on disk, skipping");
        } else {
            missing.push(chapter);
        }
    }
    missing
}

async fn chapter_on_disk(series_dir: &std::path::Path, chapter: &ChapterMeta) -> bool {
    if is_populated(&series_dir.join(chapter_dir_name(chapter))).await {
        return true;
    }
    match older_dir_name(chapter) {
        Some(older) => is_populated(&series_dir.join(older)).await,
        None => false,
    }
}

async fn is_populated(dir: &std::path::Path) -> bool {
    match tokio::fs::read_dir(dir).await {
        Ok(mut entries) => matches!(entries.next_entry().await, Ok(Some(_))),
        Err(_) => false,
    }
}

async fn client(state: &DiscoveryState) -> AppResult<Arc<SuwayomiClient>> {
    let runtime = state.manager.snapshot().await;
    if matches!(runtime, RuntimeState::Ready { .. }) {
        state
            .client
            .read()
            .await
            .clone()
            .ok_or(AppError::SuwayomiNotReady)
    } else {
        *state.client.write().await = None;
        Err(match runtime {
            RuntimeState::NotInstalled => AppError::SuwayomiNotInstalled,
            RuntimeState::NotRunning => AppError::SuwayomiNotRunning,
            RuntimeState::Starting => AppError::SuwayomiStarting,
            RuntimeState::Error { message } => AppError::SuwayomiRuntime { message },
            RuntimeState::Ready { .. } => AppError::SuwayomiNotReady,
        })
    }
}

fn is_recoverable_exit(message: &str) -> bool {
    message.contains("exited unexpectedly")
        || message.contains("SIGABRT")
        || message.contains("signal: 6")
        || message.contains("SIGSEGV")
        || message.contains("signal: 11")
}

fn unix_seconds_string(now: SystemTime) -> String {
    now.duration_since(UNIX_EPOCH)
        .map_or_else(|_| "0".into(), |d| d.as_secs().to_string())
}

/// Folder name of a chapter within its series folder: Hakuneko-style, or
/// `Chapter 12` when the source names no volume, so that a scan can tell the
/// two apart. Two chapters with the same name would overwrite each other.
pub fn chapter_dir_name(chapter: &ChapterMeta) -> String {
    match chapter.volume_number {
        Some(volume) => hakuneko_dir_name(volume.max(1), chapter.chapter_number),
        None => format!("Chapter {}", format_chapter_number(chapter.chapter_number)),
    }
}

/// Progress label such as `Chapter 12 · Title`. A name that already carries
/// the chapter number is used as is.
pub(crate) fn chapter_label(chapter: &ChapterMeta) -> String {
    let number = format_chapter_number(chapter.chapter_number);
    let name = chapter.name.trim();
    if name.is_empty() {
        format!("Chapter {number}")
    } else if name.contains(&number) {
        name.to_string()
    } else {
        format!("Chapter {number} · {name}")
    }
}

/// One decimal place with trailing zeros stripped, so `10.1f32` stays `10.1`.
pub(crate) fn format_chapter_number(ch: f32) -> String {
    let formatted = format!("{ch:.1}");
    formatted
        .trim_end_matches('0')
        .trim_end_matches('.')
        .to_string()
}

/// Produces the Hakuneko-style directory name for a chapter, e.g. `"001-10"`
/// or `"001-10.5"`. This matches the classifier's `HAKUNEKO_RE` pattern
/// (`^(\d+)-(\d+(?:\.\d+)?)$`) so the existing parse pipeline handles it.
///
/// We format with one decimal place and strip trailing zeros to avoid f32
/// precision artifacts (e.g. `10.1f32` → `"10.100001"` via Display).
fn hakuneko_dir_name(vol: u32, ch: f32) -> String {
    format!("{vol:03}-{}", format_chapter_number(ch))
}

fn sanitize_file_name(value: &str) -> String {
    sanitize_filename_component(value).unwrap_or_else(|_| "download".to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        chapter_dir_name, chapter_label, chapters_missing_on_disk,
        fill_volumes_from_other_releases, hakuneko_dir_name, reject_duplicate_chapters,
        rename_folders_of_older_versions, unix_seconds_string, validate_extension_stores,
    };
    use std::time::{Duration, UNIX_EPOCH};
    use thasia_source::suwayomi::ChapterMeta;

    fn chapter(id: i64, name: &str, number: f32, volume: Option<u32>) -> ChapterMeta {
        ChapterMeta {
            id,
            name: name.into(),
            chapter_number: number,
            volume_number: volume,
            scanlator: None,
            downloaded: false,
        }
    }

    #[test]
    fn chapter_labels_show_number_and_title_without_repeating_the_number() {
        assert_eq!(
            chapter_label(&chapter(1, "Prologue", 0.0, None)),
            "Chapter 0 · Prologue"
        );
        assert_eq!(
            chapter_label(&chapter(2, "Chapter 12", 12.0, None)),
            "Chapter 12"
        );
        assert_eq!(chapter_label(&chapter(3, "  ", 10.5, None)), "Chapter 10.5");
    }

    #[test]
    fn duplicate_numbers_are_rejected_before_any_download() {
        let same_number = [chapter(1, "a", 3.0, Some(1)), chapter(2, "b", 3.0, Some(1))];
        let error = reject_duplicate_chapters(&same_number).unwrap_err();
        assert_eq!(
            error.to_string(),
            "Several selected releases are the same chapter (Chapter 3 · b). Select one release for that chapter."
        );
        let distinct = [chapter(1, "a", 3.0, None), chapter(2, "b", 3.0, Some(2))];
        assert!(reject_duplicate_chapters(&distinct).is_ok());
    }

    #[tokio::test]
    async fn only_chapters_without_a_populated_folder_are_queued() {
        let dir = tempfile::tempdir().unwrap();
        for populated in ["001-1", "Chapter 4", "001-5"] {
            std::fs::create_dir_all(dir.path().join(populated)).unwrap();
            std::fs::write(dir.path().join(populated).join("001.jpg"), b"x").unwrap();
        }
        std::fs::create_dir_all(dir.path().join("001-2")).unwrap();

        let chapters = vec![
            chapter(1, "one", 1.0, Some(1)),
            chapter(2, "two", 2.0, Some(1)),
            chapter(3, "three", 3.0, Some(1)),
            chapter(4, "no volume", 4.0, None),
            chapter(5, "no volume, stored by 0.7.0", 5.0, None),
            chapter(6, "same number, other volume", 5.0, Some(2)),
        ];
        let missing = chapters_missing_on_disk(chapters, dir.path()).await;
        assert_eq!(missing.iter().map(|c| c.id).collect::<Vec<_>>(), [2, 3, 6]);
    }

    #[tokio::test]
    async fn folders_of_older_versions_move_to_the_current_name() {
        let dir = tempfile::tempdir().unwrap();
        for name in ["001-1", "001-153"] {
            std::fs::create_dir_all(dir.path().join(name)).unwrap();
            std::fs::write(dir.path().join(name).join("001.jpg"), b"x").unwrap();
        }
        let chapters = [
            chapter(1, "one", 1.0, Some(1)),
            chapter(2, "no volume", 153.0, None),
        ];
        rename_folders_of_older_versions(&chapters, dir.path())
            .await
            .unwrap();
        let mut names: Vec<_> = std::fs::read_dir(dir.path())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        assert_eq!(names, ["001-1", "Chapter 153"]);
        assert!(dir.path().join("Chapter 153/001.jpg").is_file());
    }

    #[test]
    fn a_missing_volume_is_taken_from_other_releases_that_agree() {
        let mut chapters = [
            chapter(1, "a", 30.0, Some(4)),
            chapter(2, "b", 30.0, None),
            chapter(3, "restarts per volume", 1.0, Some(1)),
            chapter(4, "restarts per volume", 1.0, Some(2)),
            chapter(5, "c", 1.0, None),
            chapter(6, "d", 153.0, None),
        ];
        fill_volumes_from_other_releases(&mut chapters);
        assert_eq!(
            chapters.map(|c| c.volume_number),
            [Some(4), Some(4), Some(1), Some(2), None, None]
        );
    }

    #[test]
    fn a_chapter_without_a_volume_is_not_filed_under_volume_one() {
        assert_eq!(
            chapter_dir_name(&chapter(1, "a", 152.5, Some(4))),
            "004-152.5"
        );
        assert_eq!(
            chapter_dir_name(&chapter(2, "b", 153.5, None)),
            "Chapter 153.5"
        );
    }

    #[test]
    fn unix_seconds_are_whole_seconds_since_the_epoch() {
        let now = UNIX_EPOCH + Duration::from_millis(1_700_000_000_999);
        assert_eq!(unix_seconds_string(now), "1700000000");
        assert_eq!(unix_seconds_string(UNIX_EPOCH), "0");
    }

    #[test]
    fn unix_seconds_before_the_epoch_fall_back_to_zero() {
        let before = UNIX_EPOCH - Duration::from_secs(5);
        assert_eq!(unix_seconds_string(before), "0");
    }

    #[test]
    fn legacy_index_min_json_is_rejected() {
        let error = validate_extension_stores(vec![
            "https://raw.githubusercontent.com/user/repo/index.min.json".into(),
        ])
        .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("not supported by Suwayomi-Server v2.4+")
        );
    }

    #[test]
    fn pb_and_json_stores_are_accepted_and_deduplicated() {
        let stores = validate_extension_stores(vec![
            " https://example.test/a/index.pb ".into(),
            "https://example.test/b/index.json".into(),
            "https://example.test/a/index.pb".into(),
        ])
        .unwrap();
        assert_eq!(
            stores,
            [
                "https://example.test/a/index.pb",
                "https://example.test/b/index.json"
            ]
        );
    }

    #[test]
    fn hakuneko_dir_names_keep_decimal_chapters() {
        assert_eq!(hakuneko_dir_name(1, 10.0), "001-10");
        assert_eq!(hakuneko_dir_name(1, 10.5), "001-10.5");
    }
}
