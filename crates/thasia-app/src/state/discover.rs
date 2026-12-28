//! Pure state for Discover: tabs, source search and the open series.

use crate::state::download::Download;
use crate::state::extensions::ExtensionsState;
use crate::state::series::{LoadedSeries, SeriesLoad, SeriesPage};
use crate::state::server::ServerPanelState;
use std::collections::HashSet;
use thasia_runtime::discovery::SeriesDetail;
use thasia_source::suwayomi::{SearchPage, SearchResult, SourceInfo};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DiscoverTab {
    #[default]
    Search,
    Extensions,
    Server,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DiscoverState {
    pub(crate) active_tab: DiscoverTab,
    pub(crate) sources: Vec<SourceInfo>,
    pub(crate) sources_error: Option<String>,
    pub(crate) selected_source_id: String,
    pub(crate) query: String,
    pub(crate) results: Vec<SearchResult>,
    /// Index in `results` of the first item the latest fetch added, so only
    /// newly arrived cards play their entrance.
    pub(crate) batch_start: usize,
    pub(crate) searching: bool,
    pub(crate) loading_more: bool,
    pub(crate) page: u32,
    pub(crate) has_next_page: bool,
    /// A search for the current `results` came back.
    completed: bool,
    /// Query the current `results` were fetched with; later pages reuse it even if the input changed.
    pub(crate) searched_query: String,
    /// Bumped whenever `results` are reset; a response from an older generation is stale.
    pub(crate) generation: u64,
    pub(crate) search_error: Option<String>,
    pub(crate) more_error: Option<String>,
    /// The series page covering the results.
    pub(crate) series: Option<SeriesPage>,
    /// Pick CBZ output for downloads instead of raw images.
    pub(crate) convert_after: bool,
    pub(crate) download: Option<Download>,
    pub(crate) extensions: ExtensionsState,
    pub(crate) server: ServerPanelState,
}

impl DiscoverState {
    /// The state for a new window, with the last used source and query.
    pub(crate) fn remembered(source_id: String, query: String) -> Self {
        Self {
            selected_source_id: source_id,
            query,
            ..Self::default()
        }
    }

    pub(crate) fn open_series(&mut self, result: SearchResult) {
        self.series = Some(SeriesPage {
            result,
            load: SeriesLoad::Loading,
        });
    }

    /// Fill the open series page, unless another series was opened meanwhile
    /// or an earlier request for the same one already did.
    pub(crate) fn apply_series(&mut self, manga_id: i64, detail: Result<SeriesDetail, String>) {
        let Some(page) = self
            .series
            .as_mut()
            .filter(|p| p.result.id == manga_id && matches!(p.load, SeriesLoad::Loading))
        else {
            return;
        };
        page.load = match detail {
            Ok(detail) => SeriesLoad::Loaded(Box::new(LoadedSeries::new(detail))),
            Err(message) => SeriesLoad::Failed(message),
        };
    }

    /// The open series once its chapters are in.
    pub(crate) fn loaded_series(&self) -> Option<&LoadedSeries> {
        match &self.series.as_ref()?.load {
            SeriesLoad::Loaded(series) => Some(series),
            _ => None,
        }
    }

    pub(crate) fn loaded_series_mut(&mut self) -> Option<&mut LoadedSeries> {
        match &mut self.series.as_mut()?.load {
            SeriesLoad::Loaded(series) => Some(series),
            _ => None,
        }
    }

    pub(crate) fn has_no_results(&self) -> bool {
        self.completed && self.results.is_empty()
    }

    pub(crate) fn is_downloading(&self) -> bool {
        self.download.as_ref().is_some_and(Download::is_running)
    }

    pub(crate) fn reset_results(&mut self) {
        self.results.clear();
        self.page = 1;
        self.has_next_page = false;
        self.more_error = None;
        self.loading_more = false;
        self.generation += 1;
        self.completed = false;
        self.series = None;
    }

    /// Start a search for the current source and query. A missing source or
    /// query becomes `search_error`; a search already in flight is ignored.
    pub(crate) fn begin_search(&mut self) -> Option<SearchRequest> {
        if self.searching {
            return None;
        }
        let query = self.query.trim().to_string();
        if self.selected_source_id.is_empty() {
            self.search_error = Some("Choose a source to search.".into());
            return None;
        }
        if query.is_empty() {
            self.search_error = Some("Enter a title to search.".into());
            return None;
        }
        self.searching = true;
        self.search_error = None;
        self.reset_results();
        self.searched_query.clone_from(&query);
        Some(SearchRequest {
            source_id: self.selected_source_id.clone(),
            query,
            page: 1,
            generation: self.generation,
        })
    }

    pub(crate) fn apply_search(
        &mut self,
        request: &SearchRequest,
        result: Result<SearchPage, String>,
    ) {
        self.searching = false;
        if request.generation != self.generation || request.source_id != self.selected_source_id {
            return;
        }
        match result {
            Ok(page) => {
                self.results = page.results;
                self.batch_start = 0;
                self.page = 1;
                self.has_next_page = page.has_next_page;
                self.completed = true;
            }
            Err(message) => self.search_error = Some(message),
        }
    }

    /// Whether scrolling near the end should fetch another page: results exist,
    /// the last page was not reached, and nothing is loading or has just failed
    /// (a failed page waits for an explicit retry instead of looping).
    pub(crate) fn can_load_more(&self) -> bool {
        self.has_next_page
            && !self.results.is_empty()
            && !self.searching
            && !self.loading_more
            && self.more_error.is_none()
            && !self.selected_source_id.is_empty()
    }

    pub(crate) fn begin_next_page(&mut self) -> Option<SearchRequest> {
        if !self.can_load_more() {
            return None;
        }
        self.loading_more = true;
        Some(SearchRequest {
            source_id: self.selected_source_id.clone(),
            query: self.searched_query.clone(),
            page: self.page + 1,
            generation: self.generation,
        })
    }

    pub(crate) fn apply_next_page(
        &mut self,
        request: &SearchRequest,
        result: Result<SearchPage, String>,
    ) {
        if request.generation != self.generation {
            return;
        }
        self.loading_more = false;
        if request.source_id != self.selected_source_id {
            return;
        }
        match result {
            Ok(page) => {
                let known: HashSet<i64> = self.results.iter().map(|r| r.id).collect();
                self.batch_start = self.results.len();
                self.results
                    .extend(page.results.into_iter().filter(|r| !known.contains(&r.id)));
                self.page = request.page;
                self.has_next_page = page.has_next_page;
            }
            Err(message) => self.more_error = Some(message),
        }
    }
}

/// One page of a catalog search, as sent to the backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct SearchRequest {
    pub(crate) source_id: String,
    pub(crate) query: String,
    pub(crate) page: u32,
    generation: u64,
}

/// The source to select once the installed `sources` are known: the remembered
/// one while it is still installed, otherwise the only source if there is
/// exactly one, otherwise none.
pub(crate) fn resolve_selected_source(sources: &[SourceInfo], remembered: &str) -> String {
    match sources {
        _ if sources.iter().any(|s| s.id == remembered) => remembered.to_string(),
        [only] => only.id.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thasia_source::suwayomi::MangaDetail;

    fn result(id: i64) -> SearchResult {
        SearchResult {
            id,
            title: format!("Title {id}"),
            thumbnail_url: None,
        }
    }

    fn page(ids: &[i64], has_next_page: bool) -> SearchPage {
        SearchPage {
            results: ids.iter().copied().map(result).collect(),
            has_next_page,
        }
    }

    fn searched(has_next_page: bool) -> DiscoverState {
        let mut d = DiscoverState {
            selected_source_id: "src".into(),
            query: " berserk ".into(),
            ..Default::default()
        };
        let request = d.begin_search().unwrap();
        d.apply_search(&request, Ok(page(&[1, 2], has_next_page)));
        d
    }

    #[test]
    fn search_reports_missing_input_inline() {
        let mut d = DiscoverState::default();
        assert_eq!(d.begin_search(), None);
        assert_eq!(
            d.search_error.as_deref(),
            Some("Choose a source to search.")
        );
        d.selected_source_id = "src".into();
        assert_eq!(d.begin_search(), None);
        assert_eq!(d.search_error.as_deref(), Some("Enter a title to search."));
    }

    #[test]
    fn next_page_appends_deduplicated_and_stops_at_last_page() {
        let mut d = searched(true);
        d.query = "something else".into();

        let request = d.begin_next_page().unwrap();
        assert_eq!(
            request,
            SearchRequest {
                source_id: "src".into(),
                query: "berserk".into(),
                page: 2,
                generation: request.generation,
            }
        );
        assert_eq!(d.begin_next_page(), None, "a request is already in flight");

        d.apply_next_page(&request, Ok(page(&[2, 3], false)));
        let ids: Vec<i64> = d.results.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
        assert_eq!(d.page, 2);
        assert!(!d.can_load_more());
        assert_eq!(d.begin_next_page(), None);
    }

    #[test]
    fn failed_page_waits_for_retry() {
        let mut d = searched(true);
        let request = d.begin_next_page().unwrap();
        d.apply_next_page(&request, Err("timeout".into()));
        assert_eq!(d.page, 1);
        assert_eq!(d.more_error.as_deref(), Some("timeout"));
        assert!(!d.can_load_more());

        d.more_error = None;
        assert_eq!(d.begin_next_page().unwrap().page, 2);
    }

    #[test]
    fn page_for_a_replaced_source_is_dropped() {
        let mut d = searched(true);
        let request = d.begin_next_page().unwrap();
        d.selected_source_id = "other".into();
        d.reset_results();
        d.apply_next_page(&request, Ok(page(&[9], true)));
        assert!(d.results.is_empty());
        assert!(!d.loading_more);
    }

    #[test]
    fn page_in_flight_during_a_rerun_of_the_same_query_is_dropped() {
        let mut d = searched(true);
        let stale = d.begin_next_page().unwrap();

        let rerun = d.begin_search().unwrap();
        assert!(!d.loading_more);
        d.apply_search(&rerun, Ok(page(&[1, 2], true)));
        d.apply_next_page(&stale, Ok(page(&[3, 4], false)));

        let ids: Vec<i64> = d.results.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![1, 2]);
        assert_eq!(d.page, 1);
        assert!(d.has_next_page);

        let fresh = d.begin_next_page().unwrap();
        d.apply_next_page(&stale, Ok(page(&[7], false)));
        assert!(
            d.loading_more,
            "a stale response must not end a newer fetch"
        );
        d.apply_next_page(&fresh, Ok(page(&[3], false)));
        let ids: Vec<i64> = d.results.iter().map(|r| r.id).collect();
        assert_eq!(ids, vec![1, 2, 3]);
    }

    #[test]
    fn no_results_shows_only_after_a_completed_empty_search() {
        let mut d = DiscoverState {
            selected_source_id: "src".into(),
            query: "berserk".into(),
            ..Default::default()
        };
        assert!(!d.has_no_results(), "a remembered query is not a search");
        let request = d.begin_search().unwrap();
        assert!(!d.has_no_results());
        d.apply_search(&request, Ok(page(&[], false)));
        assert!(d.has_no_results());
        d.reset_results();
        assert!(!d.has_no_results());
    }

    fn detail(title: &str) -> SeriesDetail {
        SeriesDetail {
            manga: MangaDetail {
                id: 0,
                title: title.into(),
                author: None,
                artist: None,
                description: None,
                thumbnail_url: None,
            },
            chapters: Vec::new(),
            on_disk: HashSet::new(),
        }
    }

    fn open_title(d: &DiscoverState) -> Option<&str> {
        d.loaded_series().map(|s| s.manga.title.as_str())
    }

    #[test]
    fn late_chapters_of_a_previous_series_are_dropped() {
        let mut d = DiscoverState::default();
        d.open_series(result(1));
        d.open_series(result(2));
        d.apply_series(1, Ok(detail("first")));
        assert_eq!(open_title(&d), None);
        d.apply_series(2, Ok(detail("second")));
        d.apply_series(1, Err("late failure".into()));
        assert_eq!(open_title(&d), Some("second"));
        d.apply_series(2, Ok(detail("answer to an earlier opening")));
        assert_eq!(open_title(&d), Some("second"));
    }

    fn source(id: &str) -> SourceInfo {
        SourceInfo {
            id: id.into(),
            name: id.into(),
            lang: None,
        }
    }

    #[test]
    fn source_selection_prefers_remembered_then_the_only_source() {
        let two = [source("a"), source("b")];
        assert_eq!(resolve_selected_source(&two, "b"), "b");
        assert_eq!(resolve_selected_source(&two, "gone"), "");
        assert_eq!(resolve_selected_source(&[source("a")], "gone"), "a");
        assert_eq!(resolve_selected_source(&[], "a"), "");
    }
}
