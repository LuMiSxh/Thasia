//! Chapter download controller methods on `AppRoot`.

use crate::app::AppRoot;
use crate::app::backend::settle;
use crate::state::download::{Download, DownloadRequest, DownloadStatus};
use gpui_kit::*;
use std::path::PathBuf;
use thasia_runtime::events::DownloadEvent;
use tokio::sync::mpsc;

impl AppRoot {
    /// Download the chapters selected on the series page.
    pub(crate) fn discover_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (Some(page), Some(series)) = (&self.discover.series, self.discover.loaded_series())
        else {
            return;
        };
        let request = DownloadRequest {
            manga_id: page.result.id,
            title: series.manga.title.clone(),
            chapters: series.selected_sorted(),
            convert_after: self.discover.convert_after,
            existing: series.existing(),
        };
        self.start_download(request, window, cx);
    }

    pub(crate) fn discover_retry_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(request) = self.discover.download.as_ref().and_then(Download::retry) {
            self.start_download(request, window, cx);
        }
    }

    fn start_download(
        &mut self,
        request: DownloadRequest,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if request.chapters.is_empty() || self.discover.is_downloading() {
            return;
        }
        self.discover.download = Some(Download::new(request.clone()));
        cx.notify();

        let services = self.services.clone();
        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<DownloadEvent>();
        let done = self.run_on_backend(async move {
            services
                .download_series(
                    request.manga_id,
                    request.chapters,
                    request.convert_after,
                    request.existing,
                    event_tx,
                )
                .await
        });

        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = event_rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        if let Some(download) = &mut this.discover.download {
                            download.apply(event);
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    return;
                }
            }
            let result = settle(done.await);
            let _ = this.update_in(cx, |this, window, cx| {
                this.finish_download(result, window, cx);
            });
        })
        .detach();
    }

    fn finish_download(
        &mut self,
        result: Result<(), String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(download) = &mut self.discover.download else {
            return;
        };
        download.settle(result);
        // A running conversion must not be reset by a finished download.
        if download.hands_off_to_convert() && !self.wizard.converting {
            let manga_id = download.request.manga_id;
            let title = download.request.title.clone();
            self.leave_series_for_convert(manga_id, title, window, cx);
        } else {
            self.discover_refresh_on_disk(cx);
        }
        cx.notify();
    }

    /// Close the series page if it shows the downloaded series, then open Convert.
    fn leave_series_for_convert(
        &mut self,
        manga_id: i64,
        title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self
            .discover
            .series
            .as_ref()
            .is_some_and(|p| p.result.id == manga_id)
        {
            self.discover.series = None;
        } else {
            self.discover_refresh_on_disk(cx);
        }
        self.handoff_discovery_to_convert(title, window, cx);
    }

    pub(crate) fn discover_cancel_download(&mut self, cx: &mut Context<Self>) {
        let Some(download) = &mut self.discover.download else {
            return;
        };
        if download.status != DownloadStatus::Running {
            return;
        }
        download.status = DownloadStatus::Cancelling;
        if let Err(err) = self.services.cancel_download() {
            tracing::warn!(error = %err, "could not request download cancel");
            download.status = DownloadStatus::Running;
            download.error = Some(err.to_string());
        }
        cx.notify();
    }

    pub(crate) fn discover_dismiss_download(&mut self, cx: &mut Context<Self>) {
        if !self.discover.is_downloading() {
            self.discover.download = None;
            cx.notify();
        }
    }

    pub(crate) fn discover_open_download_folder(&self, cx: &mut Context<Self>) {
        if let Some(dir) = self
            .discover
            .download
            .as_ref()
            .and_then(Download::output_dir)
        {
            cx.open_with_system(&PathBuf::from(dir));
        }
    }

    /// Send the finished download through the convert wizard.
    pub(crate) fn discover_convert_downloaded(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(download) = &mut self.discover.download else {
            return;
        };
        let Some(dir) = download.output_dir().map(PathBuf::from) else {
            return;
        };
        if self.wizard.converting {
            download.error = Some("Wait for the running conversion to finish.".into());
            cx.notify();
            return;
        }
        if let Err(err) = self.services.use_downloaded_as_source(dir) {
            download.error = Some(err.to_string());
            cx.notify();
            return;
        }
        let manga_id = download.request.manga_id;
        let title = download.request.title.clone();
        self.leave_series_for_convert(manga_id, title, window, cx);
    }
}
