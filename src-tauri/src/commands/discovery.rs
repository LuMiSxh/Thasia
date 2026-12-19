use crate::app_error::{AppError, CommandResult};
use crate::events::{
    ChapterDownloadEvent, ChapterDownloadPhase, DownloadCompleteEvent, DownloadStartEvent,
    SuwayomiInstallProgressEvent, SuwayomiStateChangedEvent,
};
use crate::state::{ConvState, DiscoverySettings, DiscoveryState};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::RwLock;
use std::sync::atomic::Ordering;
use std::time::{SystemTime, UNIX_EPOCH};
use tauri::{AppHandle, State};
use tauri_plugin_opener::OpenerExt;
use tauri_specta::Event;
use thasia_core::sanitize_filename_component;
use thasia_source::LocalSource;
use thasia_source::suwayomi::{
    ChapterMeta, ExtensionInfo, InstalledInfo, RuntimeState, SearchPage, SourceInfo,
    SuwayomiClient, UpdateInfo,
};
use tokio::sync::{Semaphore, mpsc};
use tokio::task::JoinSet;
use tokio::time::{Duration, sleep};

#[tauri::command]
#[specta::specta]
pub async fn get_discovery_settings(
    state: State<'_, DiscoveryState>,
) -> CommandResult<DiscoverySettings> {
    Ok(state.settings.read().await.clone())
}

#[tauri::command]
#[specta::specta]
pub async fn set_discovery_settings(
    mut settings: DiscoverySettings,
    state: State<'_, DiscoveryState>,
) -> CommandResult<()> {
    settings.extension_stores = validate_extension_stores(settings.extension_stores)?;
    settings.download_dir = settings
        .download_dir
        .map(|path| path.trim().to_string())
        .filter(|path| !path.is_empty());
    {
        let mut current = state.settings.write().await;
        settings.installed_version = current.installed_version.clone();
        settings.last_update_check = current.last_update_check.clone();
        if settings.installed_version.is_none() {
            settings.enabled = false;
        }
        *current = settings.clone();
    }
    state.persist_settings(&settings).await?;
    Ok(())
}

fn validate_extension_stores(stores: Vec<String>) -> CommandResult<Vec<String>> {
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

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_status(state: State<'_, DiscoveryState>) -> CommandResult<RuntimeState> {
    let snapshot = state.manager.snapshot().await;
    if matches!(snapshot, RuntimeState::NotRunning)
        && state.installer.installed_version().await.is_none()
    {
        Ok(RuntimeState::NotInstalled)
    } else {
        Ok(snapshot)
    }
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_installed_info(
    state: State<'_, DiscoveryState>,
) -> CommandResult<Option<InstalledInfo>> {
    Ok(state.installer.installed_info().await?)
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_install(
    version: Option<String>,
    state: State<'_, DiscoveryState>,
    app: AppHandle,
) -> CommandResult<()> {
    let _guard = state.install_lock.lock().await;
    let (tx, mut rx) = mpsc::channel(64);
    let app_for_events = app.clone();
    tokio::spawn(async move {
        while let Some(progress) = rx.recv().await {
            let _ = SuwayomiInstallProgressEvent { progress }.emit(&app_for_events);
        }
    });

    state
        .installer
        .install(version.as_deref().unwrap_or("latest"), tx)
        .await?;
    let settings = state.refresh_installed_version().await?;
    let _ = SuwayomiStateChangedEvent {
        state: RuntimeState::NotRunning,
    }
    .emit(&app);
    if settings.enabled && settings.auto_start {
        state.prepare_suwayomi_config().await?;
        let port = state.manager.start().await?;
        *state.client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
        start_monitor(&state, app.clone()).await;
        let _ = SuwayomiStateChangedEvent {
            state: RuntimeState::Ready { port },
        }
        .emit(&app);
    }
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_uninstall(
    state: State<'_, DiscoveryState>,
    app: AppHandle,
) -> CommandResult<()> {
    stop_monitor(&state).await;
    let _ = state.manager.stop().await;
    *state.client.write().await = None;
    state.installer.uninstall().await?;
    state.refresh_installed_version().await?;
    let _ = SuwayomiStateChangedEvent {
        state: RuntimeState::NotInstalled,
    }
    .emit(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_check_update(state: State<'_, DiscoveryState>) -> CommandResult<UpdateInfo> {
    let latest = state.installer.latest_release().await?;
    let current = state.installer.installed_version().await;
    {
        let mut settings = state.settings.write().await;
        settings.last_update_check = Some(unix_seconds_string(SystemTime::now()));
        let out = settings.clone();
        drop(settings);
        state.persist_settings(&out).await?;
    }
    Ok(UpdateInfo {
        available: current.as_ref() != Some(&latest.version),
        current_version: current,
        latest_version: latest.version,
    })
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_start(
    state: State<'_, DiscoveryState>,
    app: AppHandle,
) -> CommandResult<u16> {
    let _ = SuwayomiStateChangedEvent {
        state: RuntimeState::Starting,
    }
    .emit(&app);
    state.prepare_suwayomi_config().await?;
    let port = state.manager.start().await?;
    *state.client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
    start_monitor(&state, app.clone()).await;
    let _ = SuwayomiStateChangedEvent {
        state: RuntimeState::Ready { port },
    }
    .emit(&app);
    Ok(port)
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_stop(state: State<'_, DiscoveryState>, app: AppHandle) -> CommandResult<()> {
    stop_monitor(&state).await;
    state.manager.stop().await?;
    *state.client.write().await = None;
    let runtime = state.manager.snapshot().await;
    let _ = SuwayomiStateChangedEvent { state: runtime }.emit(&app);
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_restart(
    state: State<'_, DiscoveryState>,
    app: AppHandle,
) -> CommandResult<u16> {
    let _ = SuwayomiStateChangedEvent {
        state: RuntimeState::Starting,
    }
    .emit(&app);
    stop_monitor(&state).await;
    state.prepare_suwayomi_config().await?;
    let port = state.manager.restart().await?;
    *state.client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
    start_monitor(&state, app.clone()).await;
    let _ = SuwayomiStateChangedEvent {
        state: RuntimeState::Ready { port },
    }
    .emit(&app);
    Ok(port)
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_reset_data(state: State<'_, DiscoveryState>) -> CommandResult<()> {
    state.installer.reset_data().await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn suwayomi_open_data_folder(
    state: State<'_, DiscoveryState>,
    app: AppHandle,
) -> CommandResult<()> {
    tokio::fs::create_dir_all(state.installer.data_dir()).await?;
    app.opener()
        .open_path(state.installer.data_dir().to_string_lossy(), None::<&str>)?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn list_installed_sources(
    state: State<'_, DiscoveryState>,
) -> CommandResult<Vec<SourceInfo>> {
    Ok(client(&state).await?.list_sources().await?)
}

#[tauri::command]
#[specta::specta]
pub async fn list_available_extensions(
    state: State<'_, DiscoveryState>,
) -> CommandResult<Vec<ExtensionInfo>> {
    Ok(client(&state).await?.list_extensions().await?)
}

#[tauri::command]
#[specta::specta]
pub async fn install_extension(pkg: String, state: State<'_, DiscoveryState>) -> CommandResult<()> {
    client(&state).await?.install_extension(&pkg).await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn uninstall_extension(
    pkg: String,
    state: State<'_, DiscoveryState>,
) -> CommandResult<()> {
    client(&state).await?.uninstall_extension(&pkg).await?;
    Ok(())
}

#[tauri::command]
#[specta::specta]
pub async fn search_source(
    source_id: String,
    query: String,
    page: u32,
    state: State<'_, DiscoveryState>,
) -> CommandResult<SearchPage> {
    Ok(client(&state)
        .await?
        .search(&source_id, &query, page)
        .await?)
}

#[tauri::command]
#[specta::specta]
pub async fn list_chapters(
    manga_id: i64,
    state: State<'_, DiscoveryState>,
) -> CommandResult<Vec<ChapterMeta>> {
    Ok(client(&state).await?.chapters(manga_id).await?)
}

#[tauri::command]
#[specta::specta]
pub async fn download_series(
    manga_id: i64,
    chapters: Vec<ChapterMeta>,
    convert_after: bool,
    state: State<'_, DiscoveryState>,
    conv_state: State<'_, RwLock<ConvState>>,
    app: AppHandle,
) -> CommandResult<()> {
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

    let client = client(&state).await?;
    let manga = client.manga(manga_id).await?;
    let total = chapters.len() as u32;
    let _ = DownloadStartEvent {
        series_title: manga.title.clone(),
        total_chapters: total,
    }
    .emit(&app);

    let cancel = {
        let s = conv_state.read()?;
        s.cancel.clone()
    };
    cancel.store(false, Ordering::SeqCst);

    // Resolve the manga output directory.
    // If the user hasn't configured a download dir, fall back to
    // <suwayomi-data>/manga-downloads so the files are stable and findable.
    let configured_download_dir = {
        let settings = state.settings.read().await;
        settings.download_dir.clone()
    };
    let manga_dir = if let Some(dir) = configured_download_dir {
        PathBuf::from(dir).join(sanitize_file_name(&manga.title))
    } else {
        state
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
    download_chapter_pages(client.clone(), &chapters, cancel, &app, &manga_dir).await?;

    let output_dir = if convert_after {
        // Hand the directory to the convert pipeline via conv_state.
        // applyDiscoverySource() on the frontend will call scanCurrentSource()
        // which reads this source and proceeds through the wizard.
        let local = Arc::new(LocalSource::new(manga_dir.clone()));
        let mut s = conv_state.write()?;
        s.source = Some(local);
        s.scan_result = None;
        None
    } else {
        Some(manga_dir.to_string_lossy().to_string())
    };

    let _ = DownloadCompleteEvent {
        success: true,
        error: None,
        output_dir,
    }
    .emit(&app);
    Ok(())
}

async fn client(state: &DiscoveryState) -> CommandResult<Arc<SuwayomiClient>> {
    let runtime = state.manager.snapshot().await;
    if let RuntimeState::Ready { .. } = runtime {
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
    app: &AppHandle,
    destination: &std::path::Path,
) -> CommandResult<()> {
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
                    let _ = DownloadCompleteEvent {
                        success: false,
                        error: Some("Cancelled".into()),
                        output_dir: None,
                    }
                    .emit(app);
                    return Err(AppError::Cancelled);
                }
                let _ = ChapterDownloadEvent {
                    current_chapter: format!("Downloading chapters… {tick}s"),
                    current: completed,
                    total,
                    phase: ChapterDownloadPhase::Downloading,
                    tick,
                }
                .emit(app);
            }
            result = tasks.join_next() => {
                let result = match result {
                    Some(result) => result,
                    None => break,
                };
                if cancel.load(Ordering::SeqCst) {
                    tasks.abort_all();
                    let _ = DownloadCompleteEvent {
                        success: false,
                        error: Some("Cancelled".into()),
                        output_dir: None,
                    }
                    .emit(app);
                    return Err(AppError::Cancelled);
                }

                let (_index, chapter_id) = result??;
                completed += 1;
                let _ = ChapterDownloadEvent {
                    current_chapter: chapter_id.to_string(),
                    current: completed,
                    total,
                    phase: ChapterDownloadPhase::Complete,
                    tick,
                }
                .emit(app);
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

pub(crate) async fn start_monitor(state: &DiscoveryState, app: AppHandle) {
    stop_monitor(state).await;

    let manager = state.manager.clone();
    let client = state.client.clone();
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
                        *client.write().await = None;
                        let _ = SuwayomiStateChangedEvent {
                            state: RuntimeState::Error {
                                message: format!(
                                    "Suwayomi-Server keeps crashing after automatic restarts: {message}"
                                ),
                            },
                        }
                        .emit(&app);
                        break;
                    }

                    restarts += 1;
                    *client.write().await = None;
                    let _ = SuwayomiStateChangedEvent {
                        state: RuntimeState::Starting,
                    }
                    .emit(&app);

                    sleep(Duration::from_secs(restarts.min(3) as u64)).await;
                    match manager.start().await {
                        Ok(port) => {
                            *client.write().await = Some(Arc::new(SuwayomiClient::new(port)));
                            let _ = SuwayomiStateChangedEvent {
                                state: RuntimeState::Ready { port },
                            }
                            .emit(&app);
                        }
                        Err(err) => {
                            *client.write().await = None;
                            let _ = SuwayomiStateChangedEvent {
                                state: RuntimeState::Error {
                                    message: err.to_string(),
                                },
                            }
                            .emit(&app);
                        }
                    }
                }
                RuntimeState::NotRunning | RuntimeState::NotInstalled => break,
                RuntimeState::Error { .. } => {}
            }
        }
    });
    *state.monitor.lock().await = Some(handle);
}

pub(crate) async fn stop_monitor(state: &DiscoveryState) {
    if let Some(handle) = state.monitor.lock().await.take() {
        handle.abort();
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
        .map(|d| d.as_secs().to_string())
        .unwrap_or_else(|_| "0".into())
}

/// Produces the Hakuneko-style directory name for a chapter, e.g. `"001-10"`
/// or `"001-10.5"`. This matches the classifier's `HAKUNEKO_RE` pattern
/// (`^(\d+)-(\d+(?:\.\d+)?)$`) so the existing parse pipeline handles it.
///
/// We format with one decimal place and strip trailing zeros to avoid f32
/// precision artifacts (e.g. `10.1f32` → `"10.100001"` via Display).
fn hakuneko_dir_name(vol: u32, ch: f32) -> String {
    let ch_str = format!("{:.1}", ch);
    let ch_str = ch_str.trim_end_matches('0').trim_end_matches('.');
    format!("{vol:03}-{ch_str}")
}

fn sanitize_file_name(value: &str) -> String {
    sanitize_filename_component(value).unwrap_or_else(|_| "download".to_string())
}

#[cfg(test)]
mod tests {
    use super::validate_extension_stores;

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
}
