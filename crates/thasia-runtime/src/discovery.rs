use crate::error::{AppError, AppResult};
use crate::events::{
    ChapterDownloadEvent, ChapterDownloadPhase, DownloadCompleteEvent, DownloadEvent,
    DownloadStartEvent,
};
use crate::state::{ConvState, DiscoverySettings, DiscoveryState};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};
use thasia_core::sanitize_filename_component;
use thasia_source::LocalSource;
use thasia_source::suwayomi::{
    ChapterMeta, ExtensionInfo, InstallProgress, InstalledInfo, RuntimeState, SearchPage,
    SourceInfo, SuwayomiClient, UpdateInfo,
};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;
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

    #[tracing::instrument(level = "debug", skip(self), err(level = tracing::Level::WARN))]
    pub async fn list_chapters(&self, manga_id: i64) -> AppResult<Vec<ChapterMeta>> {
        Ok(client(self).await?.chapters(manga_id).await?)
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

#[tracing::instrument(skip_all, fields(manga_id = manga_id, chapters = chapters.len(), convert_after = convert_after), err(level = tracing::Level::WARN))]
pub(crate) async fn download_series(
    discovery: &DiscoveryState,
    conv: &RwLock<ConvState>,
    manga_id: i64,
    chapters: Vec<ChapterMeta>,
    convert_after: bool,
    events: mpsc::UnboundedSender<DownloadEvent>,
) -> AppResult<()> {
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

    let client = client(discovery).await?;
    let manga = client.manga(manga_id).await?;
    let total = chapters.len() as u32;
    tracing::info!(title = %manga.title, chapters = total, "download started");
    let started = std::time::Instant::now();
    let _ = events.send(DownloadEvent::Start(DownloadStartEvent {
        series_title: manga.title.clone(),
        total_chapters: total,
    }));

    let cancel = {
        let state = conv.read()?;
        state.cancel.clone()
    };
    cancel.store(false, Ordering::SeqCst);

    // Resolve the manga output directory.
    // If the user hasn't configured a download dir, fall back to
    // <suwayomi-data>/manga-downloads so the files are stable and findable.
    let configured_download_dir = {
        let settings = discovery.settings.read().await;
        settings.download_dir.clone()
    };
    let manga_dir = if let Some(dir) = configured_download_dir {
        PathBuf::from(dir).join(sanitize_file_name(&manga.title))
    } else {
        discovery
            .installer
            .data_dir()
            .join("manga-downloads")
            .join(sanitize_file_name(&manga.title))
    };

    // Download raw chapter pages into a Hakuneko-style directory:
    //   <manga_dir>/<vol:03>-<chapter>/<001.ext>, <002.ext>, …
    //
    // This layout is already understood by the parser's HAKUNEKO_RE rule, so
    // the existing scan→parse→encode pipeline works without modification.
    download_chapter_pages(client.clone(), &chapters, cancel, &events, &manga_dir).await?;
    tracing::info!(
        elapsed_ms = started.elapsed().as_millis() as u64,
        dir = %manga_dir.display(),
        "download finished"
    );

    let output_dir = if convert_after {
        // Hand the directory to the convert pipeline via conv state. The UI
        // then calls scan_current_source() to proceed through the wizard.
        let local = Arc::new(LocalSource::new(manga_dir.clone()));
        let mut state = conv.write()?;
        state.source = Some(local);
        state.scan_result = None;
        None
    } else {
        Some(manga_dir.to_string_lossy().to_string())
    };

    let _ = events.send(DownloadEvent::Complete(DownloadCompleteEvent {
        success: true,
        error: None,
        output_dir,
    }));
    Ok(())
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

async fn download_chapter_pages(
    client: Arc<SuwayomiClient>,
    chapters: &[ChapterMeta],
    cancel: Arc<std::sync::atomic::AtomicBool>,
    events: &mpsc::UnboundedSender<DownloadEvent>,
    destination: &std::path::Path,
) -> AppResult<()> {
    let total = chapters.len() as u32;
    let semaphore = Arc::new(Semaphore::new(4));
    let mut tasks = JoinSet::new();
    let mut chapter_directories = HashSet::with_capacity(chapters.len());

    for chapter in chapters {
        let volume = chapter.volume_number.unwrap_or(1).max(1);
        let directory = hakuneko_dir_name(volume, chapter.chapter_number);
        if !chapter_directories.insert(directory) {
            return Err(AppError::Message {
                message: format!(
                    "Multiple selected chapters map to volume {} chapter {}. Select one release for that chapter.",
                    volume, chapter.chapter_number
                ),
            });
        }
    }

    for (index, chapter) in chapters.iter().cloned().enumerate() {
        let client = client.clone();
        let semaphore = semaphore.clone();
        let chapter_dest = destination.join(hakuneko_dir_name(
            chapter.volume_number.unwrap_or(1).max(1),
            chapter.chapter_number,
        ));
        tasks.spawn(async move {
            let _permit = semaphore.acquire_owned().await?;
            client
                .download_chapter_pages(chapter.id, &chapter_dest)
                .await?;
            Ok::<_, AppError>((index, chapter.id))
        });
    }

    let mut completed = 0_u32;
    let mut tick = 0_u32;
    let mut interval = tokio::time::interval(Duration::from_secs(1));
    while completed < total {
        tokio::select! {
            _ = interval.tick() => {
                tick = tick.saturating_add(1);
                if cancel.load(Ordering::SeqCst) {
                    tasks.abort_all();
                    let _ = events.send(DownloadEvent::Complete(DownloadCompleteEvent {
                        success: false,
                        error: Some("Cancelled".into()),
                        output_dir: None,
                    }));
                    return Err(AppError::Cancelled);
                }
                let _ = events.send(DownloadEvent::Chapter(ChapterDownloadEvent {
                    current_chapter: format!("Downloading chapters… {tick}s"),
                    current: completed,
                    total,
                    phase: ChapterDownloadPhase::Downloading,
                    tick,
                }));
            }
            result = tasks.join_next() => {
                let Some(result) = result else { break };
                if cancel.load(Ordering::SeqCst) {
                    tasks.abort_all();
                    let _ = events.send(DownloadEvent::Complete(DownloadCompleteEvent {
                        success: false,
                        error: Some("Cancelled".into()),
                        output_dir: None,
                    }));
                    return Err(AppError::Cancelled);
                }

                let (_index, chapter_id) = result??;
                completed += 1;
                tracing::debug!(chapter_id, completed, total, "chapter downloaded");
                let _ = events.send(DownloadEvent::Chapter(ChapterDownloadEvent {
                    current_chapter: chapter_id.to_string(),
                    current: completed,
                    total,
                    phase: ChapterDownloadPhase::Complete,
                    tick,
                }));
            }
        }
    }

    if completed == total {
        Ok(())
    } else {
        Err(AppError::Message {
            message: format!(
                "Download stopped before all chapters completed ({completed}/{total})."
            ),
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

/// Produces the Hakuneko-style directory name for a chapter, e.g. `"001-10"`
/// or `"001-10.5"`. This matches the classifier's `HAKUNEKO_RE` pattern
/// (`^(\d+)-(\d+(?:\.\d+)?)$`) so the existing parse pipeline handles it.
///
/// We format with one decimal place and strip trailing zeros to avoid f32
/// precision artifacts (e.g. `10.1f32` → `"10.100001"` via Display).
fn hakuneko_dir_name(vol: u32, ch: f32) -> String {
    let ch_str = format!("{ch:.1}");
    let ch_str = ch_str.trim_end_matches('0').trim_end_matches('.');
    format!("{vol:03}-{ch_str}")
}

fn sanitize_file_name(value: &str) -> String {
    sanitize_filename_component(value).unwrap_or_else(|_| "download".to_string())
}

#[cfg(test)]
mod tests {
    use super::{hakuneko_dir_name, unix_seconds_string, validate_extension_stores};
    use std::time::{Duration, UNIX_EPOCH};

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
