//! Discover search and series page controller methods on `AppRoot`.

use crate::app::AppRoot;
use crate::app::backend::settle;
use crate::state::discover::{DiscoverTab, SearchRequest, resolve_selected_source};
use gpui_kit::*;
use thasia_runtime::events::RuntimeState;
use thasia_runtime::settings::DiscoverPreferences;
use thasia_source::suwayomi::SearchResult;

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
            self.discover_load_tab(cx);
            cx.notify();
        }
    }

    /// Fetch what the shown tab lists from a ready server.
    pub(crate) fn discover_load_tab(&mut self, cx: &mut Context<Self>) {
        if !matches!(self.suwayomi, RuntimeState::Ready { .. }) {
            return;
        }
        match self.discover.active_tab {
            DiscoverTab::Search => self.discover_load_sources(cx),
            DiscoverTab::Extensions => self.discover_load_extensions(cx),
            DiscoverTab::Server => {}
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
                        this.discover.reset_results();
                        this.discover_remember_selection();
                    }
                    this.discover.sources = filtered;
                }
                Err(err) => this.discover.sources_error = Some(err),
            },
        );
    }

    pub(crate) fn discover_pick_source(&mut self, id: String, cx: &mut Context<Self>) {
        self.discover.selected_source_id = id;
        self.discover.search_error = None;
        self.discover.reset_results();
        self.discover_remember_selection();
        cx.notify();
    }

    pub(crate) fn discover_search(&mut self, cx: &mut Context<Self>) {
        let Some(request) = self.discover.begin_search() else {
            cx.notify();
            return;
        };
        self.discover_grid_scroll.set_offset(point(px(0.), px(0.)));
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

    pub(crate) fn discover_open_series(
        &mut self,
        result: SearchResult,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let manga_id = result.id;
        self.discover.open_series(result);
        // Escape is handled on the root, so it must hold the focus.
        window.focus(&self.focus_handle, cx);
        cx.notify();

        let services = self.services.clone();
        self.spawn_backend(
            async move { services.discovery().open_series(manga_id).await },
            cx,
            move |this, res, _| this.discover.apply_series(manga_id, settle(res)),
        );
    }

    /// Go back from the series page to the results.
    pub(crate) fn discover_close_series(&mut self, cx: &mut Context<Self>) {
        self.discover.series = None;
        cx.notify();
    }

    /// Look again at which chapters of the open series are on disk.
    pub(crate) fn discover_refresh_on_disk(&mut self, cx: &mut Context<Self>) {
        let (Some(page), Some(series)) = (&self.discover.series, self.discover.loaded_series())
        else {
            return;
        };
        let manga_id = page.result.id;
        let title = series.manga.title.clone();
        let chapters = series.chapters.clone();
        let services = self.services.clone();
        self.spawn_backend(
            async move {
                services
                    .discovery()
                    .chapters_on_disk(&title, &chapters)
                    .await
            },
            cx,
            move |this, res, _| {
                let same = this
                    .discover
                    .series
                    .as_ref()
                    .is_some_and(|p| p.result.id == manga_id);
                if let (true, Ok(on_disk), Some(series)) =
                    (same, res, this.discover.loaded_series_mut())
                {
                    series.on_disk = on_disk;
                }
            },
        );
    }
}
