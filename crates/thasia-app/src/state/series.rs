//! Pure state for the series page: what is loaded and which chapters are picked.

use std::collections::{HashMap, HashSet};
use thasia_runtime::discovery::{ExistingChapters, SeriesDetail, chapter_dir_name};
use thasia_source::suwayomi::{ChapterMeta, MangaDetail, SearchResult};

/// The series opened from the results.
#[derive(Debug, Clone)]
pub(crate) struct SeriesPage {
    pub(crate) result: SearchResult,
    pub(crate) load: SeriesLoad,
}

#[derive(Debug, Clone)]
pub(crate) enum SeriesLoad {
    Loading,
    Failed(String),
    Loaded(Box<LoadedSeries>),
}

#[derive(Debug, Clone)]
pub(crate) struct LoadedSeries {
    pub(crate) manga: MangaDetail,
    pub(crate) chapters: Vec<ChapterMeta>,
    /// Chapters whose folder is already on disk.
    pub(crate) on_disk: HashSet<i64>,
    pub(crate) selected: HashSet<i64>,
    /// The scanlator group the list is narrowed to.
    pub(crate) group: Option<String>,
    /// Fetch selected chapters again even when their folder already exists.
    pub(crate) redownload: bool,
}

fn group_of(chapter: &ChapterMeta) -> Option<&str> {
    chapter.scanlator.as_deref().filter(|g| !g.is_empty())
}

impl LoadedSeries {
    pub(crate) fn new(detail: SeriesDetail) -> Self {
        Self {
            manga: detail.manga,
            chapters: detail.chapters,
            on_disk: detail.on_disk,
            selected: HashSet::new(),
            group: None,
            redownload: false,
        }
    }

    /// Scanlator groups of the series, sorted by name.
    pub(crate) fn groups(&self) -> Vec<&str> {
        let mut groups: Vec<&str> = self.chapters.iter().filter_map(group_of).collect();
        groups.sort_unstable();
        groups.dedup();
        groups
    }

    /// Indices into `chapters` of the rows the group filter lets through.
    pub(crate) fn visible(&self) -> Vec<usize> {
        self.chapters
            .iter()
            .enumerate()
            .filter(|(_, c)| {
                self.group
                    .as_deref()
                    .is_none_or(|wanted| group_of(c) == Some(wanted))
            })
            .map(|(i, _)| i)
            .collect()
    }

    /// How many releases share each chapter number (as its folder name), for
    /// the numbers that have more than one.
    pub(crate) fn release_counts(&self) -> HashMap<String, usize> {
        let mut counts: HashMap<String, usize> = HashMap::new();
        for chapter in &self.chapters {
            *counts.entry(chapter_dir_name(chapter)).or_default() += 1;
        }
        counts.retain(|_, count| *count > 1);
        counts
    }

    /// Select or deselect a chapter. Only one release of a chapter number can
    /// be downloaded, so selecting one replaces any other selected release of
    /// the same number.
    pub(crate) fn toggle(&mut self, id: i64) {
        if self.selected.remove(&id) {
            return;
        }
        let Some(chosen) = self.chapters.iter().find(|c| c.id == id) else {
            return;
        };
        let number = chapter_dir_name(chosen);
        for rival in self
            .chapters
            .iter()
            .filter(|c| chapter_dir_name(c) == number)
        {
            self.selected.remove(&rival.id);
        }
        self.selected.insert(id);
    }

    /// The first shown release of each chapter number that `keep` accepts.
    fn one_release_per_number(&self, keep: impl Fn(&ChapterMeta) -> bool) -> HashSet<i64> {
        let mut seen = HashSet::new();
        self.visible()
            .into_iter()
            .map(|i| &self.chapters[i])
            .filter(|c| keep(c) && seen.insert(chapter_dir_name(c)))
            .map(|c| c.id)
            .collect()
    }

    pub(crate) fn select_all(&mut self) {
        self.selected = self.one_release_per_number(|_| true);
    }

    /// Whether Select all would change nothing.
    pub(crate) fn all_selected(&self) -> bool {
        self.selected == self.one_release_per_number(|_| true)
    }

    pub(crate) fn select_missing(&mut self) {
        self.selected = self.one_release_per_number(|c| !self.on_disk.contains(&c.id));
    }

    /// Whether some shown chapters are on disk and others are not.
    pub(crate) fn can_select_missing(&self) -> bool {
        !self.on_disk.is_empty()
            && !self
                .one_release_per_number(|c| !self.on_disk.contains(&c.id))
                .is_empty()
    }

    pub(crate) fn selection_has_on_disk(&self) -> bool {
        !self.selected.is_disjoint(&self.on_disk)
    }

    pub(crate) fn existing(&self) -> ExistingChapters {
        if self.redownload && self.selection_has_on_disk() {
            ExistingChapters::Redownload
        } else {
            ExistingChapters::Skip
        }
    }

    pub(crate) fn selected_sorted(&self) -> Vec<ChapterMeta> {
        let mut selected: Vec<ChapterMeta> = self
            .chapters
            .iter()
            .filter(|c| self.selected.contains(&c.id))
            .cloned()
            .collect();
        selected.sort_by(|a, b| a.chapter_number.total_cmp(&b.chapter_number));
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn release(id: i64, number: f32, group: &str) -> ChapterMeta {
        ChapterMeta {
            id,
            name: format!("Ch {number}"),
            chapter_number: number,
            volume_number: None,
            scanlator: Some(group.into()),
            downloaded: false,
        }
    }

    fn series(chapters: Vec<ChapterMeta>, on_disk: &[i64]) -> LoadedSeries {
        LoadedSeries::new(SeriesDetail {
            manga: MangaDetail {
                id: 1,
                title: "Dorohedoro".into(),
                author: None,
                artist: None,
                description: None,
                thumbnail_url: None,
            },
            chapters,
            on_disk: on_disk.iter().copied().collect(),
        })
    }

    fn with_duplicates(on_disk: &[i64]) -> LoadedSeries {
        series(
            vec![
                release(10, 2.0, "A"),
                release(11, 2.0, "B"),
                release(12, 1.0, "A"),
                release(13, 1.5, "A"),
                release(14, 1.0, "C"),
            ],
            on_disk,
        )
    }

    fn selected(series: &LoadedSeries) -> Vec<i64> {
        let mut ids: Vec<i64> = series.selected.iter().copied().collect();
        ids.sort_unstable();
        ids
    }

    #[test]
    fn select_all_picks_the_first_listed_release_of_each_number() {
        let mut s = with_duplicates(&[]);
        s.select_all();
        assert_eq!(selected(&s), [10, 12, 13]);
        assert!(s.all_selected());
    }

    #[test]
    fn selecting_a_release_replaces_a_rival_of_the_same_number() {
        let mut s = with_duplicates(&[]);
        s.toggle(10);
        s.toggle(11);
        assert_eq!(selected(&s), [11]);
        s.toggle(11);
        assert_eq!(selected(&s), [0_i64; 0]);
    }

    #[test]
    fn select_missing_skips_numbers_on_disk() {
        // The backend marks every release of a downloaded number.
        let mut s = with_duplicates(&[12, 14]);
        assert!(s.can_select_missing());
        s.select_missing();
        assert_eq!(selected(&s), [10, 13]);
        assert!(!s.selection_has_on_disk());

        assert!(!with_duplicates(&[]).can_select_missing());
        assert!(!with_duplicates(&[10, 11, 12, 13, 14]).can_select_missing());
    }

    #[test]
    fn group_filter_narrows_the_list_and_select_all() {
        let mut s = with_duplicates(&[]);
        assert_eq!(s.groups(), ["A", "B", "C"]);
        s.group = Some("C".into());
        assert_eq!(s.visible(), [4]);
        s.select_all();
        assert_eq!(selected(&s), [14]);
    }

    #[test]
    fn release_counts_list_shared_numbers_only() {
        assert_eq!(
            with_duplicates(&[]).release_counts(),
            HashMap::from([("Chapter 2".to_string(), 2), ("Chapter 1".to_string(), 2)])
        );
    }

    #[test]
    fn redownload_only_applies_when_the_selection_has_files() {
        let mut s = with_duplicates(&[12, 14]);
        s.redownload = true;
        s.toggle(10);
        assert_eq!(s.existing(), ExistingChapters::Skip);
        s.toggle(12);
        assert_eq!(s.existing(), ExistingChapters::Redownload);
    }

    #[test]
    fn selected_chapters_are_sorted_by_number() {
        let mut s = series(vec![release(2, 10.0, "A"), release(1, 2.0, "A")], &[]);
        s.select_all();
        assert_eq!(
            s.selected_sorted().iter().map(|c| c.id).collect::<Vec<_>>(),
            [1, 2]
        );
    }
}
