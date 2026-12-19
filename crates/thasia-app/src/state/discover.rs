//! Pure state for Discover (catalog search, series detail, downloads, and Suwayomi server).

use std::collections::HashSet;
use thasia_runtime::discovery::chapter_dir_name;
use thasia_runtime::events::{ChapterDownloadPhase, DownloadEvent, DownloadOutcome};
use thasia_runtime::state::DiscoverySettings;
use thasia_source::suwayomi::{
    ChapterMeta, ExtensionInfo, InstallProgress, InstalledInfo, SearchPage, SearchResult,
    SourceInfo,
};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum DiscoverTab {
    #[default]
    Catalog,
    Server,
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DownloadProgressState {
    pub(crate) current: u32,
    pub(crate) total: u32,
    pub(crate) label: String,
    pub(crate) finished: Option<FinishedDownload>,
    pub(crate) cancelled: bool,
    /// Chapters of the current batch that were already on disk.
    pub(crate) skipped: u32,
    pub(crate) phase: Option<ChapterDownloadPhase>,
    pub(crate) tick: u32,
}

/// A download batch that ran to the end.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct FinishedDownload {
    pub(crate) dir: String,
    pub(crate) skipped: u32,
}

impl FinishedDownload {
    /// One-line result, e.g. `Downloaded 3 chapters · 2 already on disk`.
    pub(crate) fn summary(&self, downloaded: u32) -> String {
        let plural = |n: u32| if n == 1 { "chapter" } else { "chapters" };
        match (downloaded, self.skipped) {
            (0, skipped) => format!(
                "Nothing to download: {skipped} {} already on disk",
                plural(skipped)
            ),
            (n, 0) => format!("Downloaded {n} {}", plural(n)),
            (n, skipped) => format!("Downloaded {n} {} · {skipped} already on disk", plural(n)),
        }
    }
}

impl DownloadProgressState {
    pub(crate) fn apply(&mut self, event: DownloadEvent) {
        match event {
            DownloadEvent::Start(start) => {
                self.total = start.total_chapters;
                self.current = 0;
                self.label = start.series_title;
                self.finished = None;
                self.cancelled = false;
                self.skipped = start.skipped_chapters;
                self.phase = Some(ChapterDownloadPhase::Downloading);
                self.tick = 0;
            }
            DownloadEvent::Chapter(ch) => {
                self.current = ch.current;
                self.total = ch.total;
                self.label = ch.current_chapter;
                self.phase = Some(ch.phase);
                self.tick = ch.tick;
            }
            DownloadEvent::Complete(done) => match done.outcome {
                DownloadOutcome::Finished {
                    output_dir,
                    skipped_chapters,
                } => {
                    self.finished = Some(FinishedDownload {
                        dir: output_dir,
                        skipped: skipped_chapters,
                    });
                }
                DownloadOutcome::Cancelled => self.cancelled = true,
            },
        }
    }

    pub(crate) fn is_visible(&self) -> bool {
        self.total > 0 || self.finished.is_some() || self.cancelled
    }

    pub(crate) fn progress_percent(&self) -> f32 {
        if self.finished.is_some() {
            return 100.0;
        }
        if self.total == 0 {
            return 0.0;
        }
        if self.current > 0 {
            (self.current as f32 / self.total as f32) * 100.0
        } else if self.phase == Some(ChapterDownloadPhase::Downloading) {
            (0.08 + ((self.tick % 18) as f32 / 18.0) * 0.22) * 100.0
        } else {
            0.0
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ServerPanelState {
    pub(crate) settings: DiscoverySettings,
    pub(crate) installed: Option<InstalledInfo>,
    pub(crate) busy: Option<&'static str>,
    pub(crate) error: Option<String>,
    pub(crate) install_progress: f32,
    pub(crate) install_label: String,
    pub(crate) update_info: Option<String>,
    pub(crate) loaded: bool,
    /// Set by a failed save so the store inputs show their errors live while the user fixes them.
    pub(crate) show_store_errors: bool,
    /// The delete confirmation dialog is showing.
    pub(crate) confirm_uninstall: bool,
}

impl ServerPanelState {
    /// Record an install lookup. Success clears an earlier lookup error.
    pub(crate) fn apply_installed_lookup(&mut self, lookup: Result<Option<InstalledInfo>, String>) {
        match lookup {
            Ok(info) => {
                self.installed = info;
                self.error = None;
            }
            Err(message) => {
                self.installed = None;
                self.error = Some(message);
            }
        }
    }

    /// End an uninstall. A failure keeps the install on record, since it is
    /// still on disk.
    pub(crate) fn finish_uninstall(&mut self, result: Result<(), String>) {
        self.busy = None;
        match result {
            Ok(()) => self.installed = None,
            Err(message) => self.error = Some(message),
        }
    }

    pub(crate) fn apply_install_progress(&mut self, progress: InstallProgress) {
        match progress {
            InstallProgress::Downloading { bytes, total } => {
                self.install_progress = match total {
                    Some(t) if t > 0 => (bytes as f32 / t as f32) * 100.0,
                    _ => 8.0,
                };
                self.install_label = match total {
                    Some(t) => format!("Downloading {} / {}", format_bytes(bytes), format_bytes(t)),
                    None => format!("Downloading {}", format_bytes(bytes)),
                };
            }
            InstallProgress::Verifying => {
                self.install_progress = self.install_progress.max(99.0);
                self.install_label = "Verifying checksum".into();
            }
            InstallProgress::Extracting => {
                self.install_progress = self.install_progress.max(99.5);
                self.install_label = "Extracting archive".into();
            }
            InstallProgress::Complete { version } => {
                self.install_progress = 100.0;
                self.install_label = format!("Installed {version}");
            }
        }
    }
}

#[derive(Debug, Clone, Default)]
pub(crate) struct DiscoverState {
    pub(crate) active_tab: DiscoverTab,
    pub(crate) sources: Vec<SourceInfo>,
    pub(crate) selected_source_id: String,
    pub(crate) query: String,
    pub(crate) results: Vec<SearchResult>,
    /// Index in `results` of the first item the latest fetch added, so only
    /// newly arrived cards play their entrance.
    pub(crate) batch_start: usize,
    pub(crate) selected_series: Option<SearchResult>,
    pub(crate) chapters: Vec<ChapterMeta>,
    pub(crate) selected_chapter_ids: HashSet<i64>,
    pub(crate) searching: bool,
    pub(crate) loading_more: bool,
    pub(crate) page: u32,
    pub(crate) has_next_page: bool,
    pub(crate) loading_chapters: bool,
    pub(crate) downloading: bool,
    pub(crate) convert_after: bool,
    /// Fetch selected chapters again even when their folder already exists.
    pub(crate) redownload: bool,
    /// A cancel was requested for the running download.
    pub(crate) cancelling: bool,
    /// Query the current `results` were fetched with; later pages reuse it even if the input changed.
    pub(crate) searched_query: String,
    /// Bumped whenever `results` are reset; a response from an older generation is stale.
    pub(crate) generation: u64,
    pub(crate) sources_error: Option<String>,
    pub(crate) search_error: Option<String>,
    pub(crate) more_error: Option<String>,
    pub(crate) download_error: Option<String>,
    pub(crate) detail_error: Option<String>,
    pub(crate) download_progress: DownloadProgressState,

    // Extensions manager modal
    pub(crate) extensions_open: bool,
    pub(crate) extensions: Vec<ExtensionInfo>,
    pub(crate) extensions_loading: bool,
    pub(crate) extensions_busy_pkg: Option<String>,
    pub(crate) extensions_error: Option<String>,
    /// Package name and message of the last failed install or removal, shown under that row.
    pub(crate) extension_row_error: Option<(String, String)>,
    pub(crate) extension_query: String,

    // Server panel
    pub(crate) server: ServerPanelState,
}

impl DiscoverState {
    pub(crate) fn reset_selection(&mut self) {
        self.selected_series = None;
        self.chapters.clear();
        self.selected_chapter_ids.clear();
        self.detail_error = None;
    }

    pub(crate) fn reset_results(&mut self) {
        self.results.clear();
        self.page = 1;
        self.has_next_page = false;
        self.more_error = None;
        self.loading_more = false;
        self.generation += 1;
        self.reset_selection();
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

    /// Select or deselect a chapter. Only one release of a chapter number can
    /// be downloaded, so selecting one replaces any other selected release of
    /// the same number.
    pub(crate) fn toggle_chapter(&mut self, id: i64) {
        if self.selected_chapter_ids.remove(&id) {
            return;
        }
        let Some(chosen) = self.chapters.iter().find(|c| c.id == id) else {
            return;
        };
        let number = chapter_dir_name(chosen);
        let rivals: Vec<i64> = self
            .chapters
            .iter()
            .filter(|c| c.id != id && chapter_dir_name(c) == number)
            .map(|c| c.id)
            .collect();
        for rival in rivals {
            self.selected_chapter_ids.remove(&rival);
        }
        self.selected_chapter_ids.insert(id);
    }

    /// Select one release per chapter number: the first one in list order.
    pub(crate) fn select_all_chapters(&mut self) {
        self.selected_chapter_ids = self.one_release_per_number();
    }

    /// Whether Select all would change nothing.
    pub(crate) fn all_numbers_selected(&self) -> bool {
        self.selected_chapter_ids == self.one_release_per_number()
    }

    fn one_release_per_number(&self) -> HashSet<i64> {
        let mut seen = HashSet::new();
        self.chapters
            .iter()
            .filter(|c| seen.insert(chapter_dir_name(c)))
            .map(|c| c.id)
            .collect()
    }

    /// Chapter numbers (as folder names) that more than one listed release shares.
    pub(crate) fn duplicated_numbers(&self) -> HashSet<String> {
        let mut seen = HashSet::new();
        self.chapters
            .iter()
            .map(chapter_dir_name)
            .filter(|number| !seen.insert(number.clone()))
            .collect()
    }

    pub(crate) fn clear_chapter_selection(&mut self) {
        self.selected_chapter_ids.clear();
    }

    pub(crate) fn selected_chapters_sorted(&self) -> Vec<ChapterMeta> {
        let mut selected: Vec<ChapterMeta> = self
            .chapters
            .iter()
            .filter(|ch| self.selected_chapter_ids.contains(&ch.id))
            .cloned()
            .collect();
        selected.sort_by(|a, b| a.chapter_number.total_cmp(&b.chapter_number));
        selected
    }

    pub(crate) fn filtered_extensions(&self) -> Vec<&ExtensionInfo> {
        let query = self.extension_query.trim().to_lowercase();
        if query.is_empty() {
            return self.extensions.iter().collect();
        }
        self.extensions
            .iter()
            .filter(|ext| {
                ext.name.to_lowercase().contains(&query)
                    || ext.pkg_name.to_lowercase().contains(&query)
                    || ext
                        .lang
                        .as_deref()
                        .is_some_and(|l| l.to_lowercase().contains(&query))
                    || ext
                        .version_name
                        .as_deref()
                        .is_some_and(|v| v.to_lowercase().contains(&query))
            })
            .collect()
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

/// Why an extension store URL cannot be saved, or `None` when it is fine.
pub(crate) fn store_url_error(url: &str) -> Option<&'static str> {
    let url = url.trim();
    if url.is_empty() {
        return Some("Enter a store URL or remove this row.");
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    match rest {
        Some(rest) if !rest.is_empty() && !rest.contains(char::is_whitespace) => None,
        _ => Some("Use an http:// or https:// URL."),
    }
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    if bytes == 0 {
        return "0 B".into();
    }
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 10.0 || unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thasia_runtime::events::{ChapterDownloadEvent, DownloadCompleteEvent, DownloadStartEvent};

    #[test]
    fn download_progress_transitions() {
        let mut dp = DownloadProgressState::default();
        assert!(!dp.is_visible());

        dp.apply(DownloadEvent::Start(DownloadStartEvent {
            series_title: "Dorohedoro".into(),
            total_chapters: 4,
            skipped_chapters: 1,
        }));
        assert!(dp.is_visible());
        assert_eq!(dp.progress_percent(), 8.0);

        dp.apply(DownloadEvent::Chapter(ChapterDownloadEvent {
            current_chapter: "Ch 2".into(),
            current: 2,
            total: 4,
            phase: ChapterDownloadPhase::Complete,
            tick: 1,
        }));
        assert_eq!(dp.progress_percent(), 50.0);

        dp.apply(DownloadEvent::Complete(DownloadCompleteEvent {
            outcome: DownloadOutcome::Finished {
                output_dir: "/tmp/dorohedoro".into(),
                skipped_chapters: 1,
            },
        }));
        assert_eq!(dp.progress_percent(), 100.0);
        let finished = dp.finished.unwrap();
        assert_eq!(finished.dir, "/tmp/dorohedoro");
        assert_eq!(
            finished.summary(4),
            "Downloaded 4 chapters · 1 already on disk"
        );
    }

    #[test]
    fn cancelled_download_keeps_its_progress_and_restart_clears_it() {
        let mut dp = DownloadProgressState::default();
        dp.apply(DownloadEvent::Start(DownloadStartEvent {
            series_title: "Dorohedoro".into(),
            total_chapters: 4,
            skipped_chapters: 0,
        }));
        dp.apply(DownloadEvent::Chapter(ChapterDownloadEvent {
            current_chapter: "Chapter 1".into(),
            current: 1,
            total: 4,
            phase: ChapterDownloadPhase::Complete,
            tick: 1,
        }));
        dp.apply(DownloadEvent::Complete(DownloadCompleteEvent {
            outcome: DownloadOutcome::Cancelled,
        }));
        assert!(dp.cancelled && dp.finished.is_none());
        assert_eq!(dp.progress_percent(), 25.0);

        dp.apply(DownloadEvent::Start(DownloadStartEvent {
            series_title: "Dorohedoro".into(),
            total_chapters: 2,
            skipped_chapters: 0,
        }));
        assert!(!dp.cancelled);
    }

    #[test]
    fn finished_summary_reports_skips() {
        let finished = |skipped| FinishedDownload {
            dir: String::new(),
            skipped,
        };
        assert_eq!(finished(0).summary(1), "Downloaded 1 chapter");
        assert_eq!(
            finished(3).summary(0),
            "Nothing to download: 3 chapters already on disk"
        );
    }

    fn release(id: i64, number: f32, scanlator: &str) -> ChapterMeta {
        ChapterMeta {
            id,
            name: format!("Ch {number}"),
            chapter_number: number,
            volume_number: None,
            scanlator: Some(scanlator.into()),
            downloaded: false,
        }
    }

    fn with_duplicates() -> DiscoverState {
        DiscoverState {
            chapters: vec![
                release(10, 2.0, "A"),
                release(11, 2.0, "B"),
                release(12, 1.0, "A"),
                release(13, 1.5, "A"),
                release(14, 1.0, "C"),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn select_all_picks_the_first_listed_release_of_each_number() {
        let mut d = with_duplicates();
        d.select_all_chapters();
        let mut ids: Vec<i64> = d.selected_chapter_ids.iter().copied().collect();
        ids.sort_unstable();
        assert_eq!(ids, vec![10, 12, 13]);
        assert!(d.all_numbers_selected());
    }

    #[test]
    fn selecting_a_release_replaces_a_rival_of_the_same_number() {
        let mut d = with_duplicates();
        d.toggle_chapter(10);
        d.toggle_chapter(11);
        assert_eq!(d.selected_chapter_ids, HashSet::from([11]));
        d.toggle_chapter(11);
        assert!(d.selected_chapter_ids.is_empty());
    }

    #[test]
    fn duplicated_numbers_lists_shared_folder_names() {
        let d = with_duplicates();
        assert_eq!(
            d.duplicated_numbers(),
            HashSet::from(["001-2".to_string(), "001-1".to_string()])
        );
    }

    #[test]
    fn selected_chapters_are_sorted_by_number() {
        let mut d = DiscoverState {
            chapters: vec![
                ChapterMeta {
                    id: 2,
                    name: "Ch 10".into(),
                    chapter_number: 10.0,
                    volume_number: None,
                    scanlator: None,
                    downloaded: false,
                },
                ChapterMeta {
                    id: 1,
                    name: "Ch 2".into(),
                    chapter_number: 2.0,
                    volume_number: None,
                    scanlator: Some("Scan".into()),
                    downloaded: true,
                },
            ],
            ..Default::default()
        };
        d.select_all_chapters();
        let sorted = d.selected_chapters_sorted();
        assert_eq!(sorted.iter().map(|c| c.id).collect::<Vec<_>>(), vec![1, 2]);
    }

    fn result(id: i64) -> SearchResult {
        SearchResult {
            id,
            title: format!("Title {id}"),
            thumbnail_url: None,
            initialized: false,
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

    fn installed(version: &str) -> Option<InstalledInfo> {
        Some(InstalledInfo {
            version: version.into(),
            size: 1,
        })
    }

    fn installed_version(panel: &ServerPanelState) -> Option<&str> {
        panel.installed.as_ref().map(|i| i.version.as_str())
    }

    #[test]
    fn failed_uninstall_keeps_the_install_on_record() {
        let mut panel = ServerPanelState {
            installed: installed("v2.4"),
            busy: Some("delete"),
            ..Default::default()
        };
        panel.finish_uninstall(Err("permission denied".into()));
        assert_eq!(installed_version(&panel), Some("v2.4"));
        assert_eq!(panel.busy, None);
        assert_eq!(panel.error.as_deref(), Some("permission denied"));

        panel.busy = Some("delete");
        panel.finish_uninstall(Ok(()));
        assert_eq!(installed_version(&panel), None);
    }

    #[test]
    fn successful_lookup_clears_an_earlier_lookup_error() {
        let mut panel = ServerPanelState::default();
        panel.apply_installed_lookup(Err("disk unreadable".into()));
        assert_eq!(panel.error.as_deref(), Some("disk unreadable"));

        panel.apply_installed_lookup(Ok(installed("v2.4")));
        assert_eq!(panel.error, None);
        assert_eq!(installed_version(&panel), Some("v2.4"));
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

    #[test]
    fn store_urls_must_be_http() {
        assert_eq!(store_url_error("https://x.dev/index.pb"), None);
        assert_eq!(store_url_error("  http://x.dev/index.json "), None);
        assert_eq!(
            store_url_error(""),
            Some("Enter a store URL or remove this row.")
        );
        for bad in ["ftp://x.dev", "x.dev/index.pb", "https://", "https://a b"] {
            assert_eq!(
                store_url_error(bad),
                Some("Use an http:// or https:// URL."),
                "{bad}"
            );
        }
    }
}
