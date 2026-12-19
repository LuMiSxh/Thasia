//! Discover catalog controller methods on `AppRoot`: sources, search, series and extensions.

use crate::app::AppRoot;
use crate::app::backend::settle;
use crate::state::discover::{DiscoverTab, SearchRequest, resolve_selected_source};
use gpui_kit::*;
use std::path::Path;
use thasia_runtime::discovery::ExistingChapters;
use thasia_runtime::events::{DownloadEvent, RuntimeState};
use thasia_runtime::settings::DiscoverPreferences;
use thasia_source::suwayomi::SearchResult;
use tokio::sync::mpsc;

/// Which part of a result list a search request fills.
#[derive(Clone, Copy)]
enum SearchPage {
    First,
    Next,
}

impl AppRoot {
    pub(crate) fn discover_set_tab(&mut self, tab: DiscoverTab, cx: &mut Context<Self>) {
        if self.discover.active_tab != tab {
            self.discover.active_tab = tab;
            if tab == DiscoverTab::Catalog
                && matches!(self.suwayomi, RuntimeState::Ready { .. })
                && self.discover.sources.is_empty()
            {
                self.discover_load_sources(cx);
            }
            cx.notify();
        }
    }

    pub(crate) fn discover_load_sources(&mut self, cx: &mut Context<Self>) {
        self.discover.sources_error = None;
        let services = self.services.clone();
        self.spawn_backend(
            async move { services.discovery().list_installed_sources().await },
            cx,
            |this, res, _| match settle(res) {
                Ok(sources) => {
                    let filtered: Vec<_> = sources
                        .into_iter()
                        .filter(|s| {
                            s.name.to_lowercase() != "local source"
                                && s.lang
                                    .as_deref()
                                    .is_none_or(|l| l.to_lowercase() != "localsourcelang")
                        })
                        .collect();
                    let remembered = if this.discover.selected_source_id.is_empty() {
                        this.prefs.discover.source_id.clone()
                    } else {
                        this.discover.selected_source_id.clone()
                    };
                    let selected = resolve_selected_source(&filtered, &remembered);
                    if selected != this.discover.selected_source_id {
                        this.discover.selected_source_id = selected;
                        this.discover_remember_selection();
                    }
                    this.discover.sources = filtered;
                }
                Err(err) => this.discover.sources_error = Some(err),
            },
        );
    }

    pub(crate) fn discover_search(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.discover.begin_search() else {
            cx.notify();
            return;
        };
        self.discover_remember_selection();
        cx.notify();
        self.spawn_search_page(request, SearchPage::First, cx);
    }

    /// Fetch the next page of the current results; a no-op while one is in
    /// flight, after the last page, or after a failure awaiting retry.
    pub(crate) fn discover_load_more(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.discover.begin_next_page() else {
            return;
        };
        cx.notify();
        self.spawn_search_page(request, SearchPage::Next, cx);
    }

    pub(crate) fn discover_retry_more(&mut self, cx: &mut Context<Self>) {
        self.discover.more_error = None;
        self.discover_load_more(cx);
    }

    fn spawn_search_page(
        &mut self,
        request: SearchRequest,
        page: SearchPage,
        cx: &mut Context<Self>,
    ) {
        let services = self.services.clone();
        let call = request.clone();
        self.spawn_backend(
            async move {
                services
                    .discovery()
                    .search_source(&call.source_id, &call.query, call.page)
                    .await
            },
            cx,
            move |this, res, _| {
                let res = settle(res);
                match page {
                    SearchPage::First => this.discover.apply_search(&request, res),
                    SearchPage::Next => this.discover.apply_next_page(&request, res),
                }
            },
        );
    }

    /// Persist the picked source and typed query so the next launch starts there.
    pub(crate) fn discover_remember_selection(&mut self) {
        let next = DiscoverPreferences {
            source_id: self.discover.selected_source_id.clone(),
            query: self.discover.query.trim().to_string(),
        };
        if self.prefs.discover != next {
            self.prefs.discover = next;
            self.persist();
        }
    }

    /// Close the series drawer and hand focus back to where it came from.
    pub(crate) fn discover_close_series(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.discover.reset_selection();
        self.series_dialog.restore(window, cx);
        cx.notify();
    }

    pub(crate) fn discover_close_extensions(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.discover.extensions_open = false;
        self.extensions_dialog.restore(window, cx);
        cx.notify();
    }

    pub(crate) fn discover_pick_series(&mut self, series: SearchResult, cx: &mut Context<Self>) {
        let manga_id = series.id;
        self.discover.selected_series = Some(series);
        self.discover.chapters.clear();
        self.discover.selected_chapter_ids.clear();
        self.discover.loading_chapters = true;
        self.discover.detail_error = None;
        self.discover.download_error = None;
        if !self.discover.downloading {
            self.discover.download_progress = Default::default();
        }
        cx.notify();

        let services = self.services.clone();
        self.spawn_backend(
            async move { services.discovery().list_chapters(manga_id).await },
            cx,
            |this, res, _| {
                this.discover.loading_chapters = false;
                match settle(res) {
                    Ok(chapters) => this.discover.chapters = chapters,
                    Err(err) => this.discover.detail_error = Some(err),
                }
            },
        );
    }

    pub(crate) fn discover_download(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(series) = self.discover.selected_series.clone() else {
            return;
        };
        let chapters = self.discover.selected_chapters_sorted();
        if chapters.is_empty() || self.discover.downloading {
            return;
        }
        let convert_after = self.discover.convert_after;
        let existing = if self.discover.redownload {
            ExistingChapters::Redownload
        } else {
            ExistingChapters::Skip
        };
        self.discover.downloading = true;
        self.discover.cancelling = false;
        self.discover.download_error = None;
        cx.notify();

        let services = self.services.clone();
        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<DownloadEvent>();
        let done = self.run_on_backend(async move {
            services
                .download_series(series.id, chapters, convert_after, existing, event_tx)
                .await
        });

        cx.spawn_in(window, async move |this, cx| {
            while let Some(ev) = event_rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        this.discover.download_progress.apply(ev);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let res = settle(done.await);
            let _ = this.update_in(cx, |this, window, cx| {
                this.discover.downloading = false;
                this.discover.cancelling = false;
                match res {
                    Ok(()) if convert_after => {
                        let title = series.title.clone();
                        this.discover_close_series(window, cx);
                        this.handoff_discovery_to_convert(title, window, cx);
                    }
                    Ok(()) => {}
                    Err(_) if this.discover.download_progress.cancelled => {}
                    Err(err) => this.discover.download_error = Some(err),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn discover_cancel_download(&mut self, cx: &mut Context<Self>) {
        if !self.discover.downloading || self.discover.cancelling {
            return;
        }
        self.discover.cancelling = true;
        if let Err(err) = self.services.cancel_download() {
            tracing::warn!(error = %err, "could not request download cancel");
            self.discover.cancelling = false;
            self.discover.download_error = Some(err.to_string());
        }
        cx.notify();
    }

    pub(crate) fn discover_open_download_folder(&self, cx: &mut Context<Self>) {
        if let Some(finished) = &self.discover.download_progress.finished {
            cx.open_with_system(Path::new(&finished.dir));
        }
    }

    /// Send the finished raw download through the convert wizard, as
    /// "Continue to convert" does.
    pub(crate) fn discover_convert_downloaded(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let (Some(series), Some(finished)) = (
            self.discover.selected_series.clone(),
            self.discover.download_progress.finished.clone(),
        ) else {
            return;
        };
        if let Err(err) = self.services.use_downloaded_as_source(finished.dir.into()) {
            self.discover.download_error = Some(err.to_string());
            cx.notify();
            return;
        }
        self.discover_close_series(window, cx);
        self.handoff_discovery_to_convert(series.title, window, cx);
    }

    // Extensions manager
    pub(crate) fn discover_open_extensions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.discover.extensions_open = true;
        self.discover.extension_query.clear();
        self.discover_ext_search_input
            .update(cx, |s, cx| s.set_value("", window, cx));
        self.discover_load_extensions(cx);
        cx.notify();
    }

    fn discover_load_extensions(&mut self, cx: &mut Context<Self>) {
        self.discover.extensions_loading = true;
        self.discover.extensions_error = None;
        cx.notify();

        let services = self.services.clone();
        self.spawn_backend(
            async move { services.discovery().list_available_extensions().await },
            cx,
            |this, res, _| {
                this.discover.extensions_loading = false;
                match settle(res) {
                    Ok(list) => this.discover.extensions = list,
                    Err(err) => this.discover.extensions_error = Some(err),
                }
            },
        );
    }

    pub(crate) fn discover_toggle_extension(
        &mut self,
        pkg_name: String,
        installed: bool,
        cx: &mut Context<Self>,
    ) {
        if self.discover.extensions_busy_pkg.is_some() {
            return;
        }
        self.discover.extensions_busy_pkg = Some(pkg_name.clone());
        self.discover.extension_row_error = None;
        cx.notify();

        let services = self.services.clone();
        let failed_pkg = pkg_name.clone();
        self.spawn_backend(
            async move {
                if installed {
                    services.discovery().uninstall_extension(&pkg_name).await
                } else {
                    services.discovery().install_extension(&pkg_name).await
                }
            },
            cx,
            |this, res, cx| {
                this.discover.extensions_busy_pkg = None;
                if let Err(err) = settle(res) {
                    this.discover.extension_row_error = Some((failed_pkg, err));
                }
                this.discover_load_extensions(cx);
                this.discover_load_sources(cx);
            },
        );
    }
}
