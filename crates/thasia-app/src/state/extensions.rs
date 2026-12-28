//! Pure state for the Extensions tab: filtering, ordering and row busy state.

use crate::state::fuzzy;
use std::cmp::Reverse;
use thasia_source::suwayomi::ExtensionInfo;

/// An install or removal that did not work.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct ExtensionFailure {
    pub(crate) name: String,
    pub(crate) removing: bool,
    pub(crate) message: String,
}

/// A line of the list; `Item` indexes `ExtensionsState::list`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ExtensionRow {
    Heading(&'static str),
    Item(usize),
}

#[derive(Debug, Clone, Default)]
pub(crate) struct ExtensionsState {
    pub(crate) list: Vec<ExtensionInfo>,
    pub(crate) loading: bool,
    /// Bumped by every reload; an older response is stale.
    pub(crate) generation: u64,
    pub(crate) error: Option<String>,
    /// Package being installed or removed.
    pub(crate) busy: Option<String>,
    pub(crate) failure: Option<ExtensionFailure>,
    /// Name of the extension installed last, to point at Search.
    pub(crate) installed_notice: Option<String>,
    pub(crate) query: String,
    pub(crate) language: Option<String>,
}

impl ExtensionsState {
    pub(crate) fn languages(&self) -> Vec<&str> {
        let mut languages: Vec<&str> = self
            .list
            .iter()
            .filter_map(|e| e.lang.as_deref().filter(|l| !l.is_empty()))
            .collect();
        languages.sort_unstable();
        languages.dedup();
        languages
    }

    /// Installed extensions, then available ones, each under its heading. With
    /// a query, name matches come before package or language matches and each
    /// kind is ordered best first.
    pub(crate) fn rows(&self) -> Vec<ExtensionRow> {
        let query = self.query.trim();
        let mut matches: Vec<(usize, (u8, Reverse<i32>))> = self
            .list
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                self.language
                    .as_deref()
                    .is_none_or(|wanted| e.lang.as_deref() == Some(wanted))
            })
            .filter_map(|(i, e)| Some((i, rank(e, query)?)))
            .collect();
        matches.sort_by_key(|&(_, rank)| rank);

        let mut rows = Vec::with_capacity(matches.len() + 2);
        for (heading, installed) in [("Installed", true), ("Available", false)] {
            let mut group = matches
                .iter()
                .filter(|&&(i, _)| self.list[i].installed == installed)
                .map(|&(i, _)| ExtensionRow::Item(i))
                .peekable();
            if group.peek().is_some() {
                rows.push(ExtensionRow::Heading(heading));
                rows.extend(group);
            }
        }
        rows
    }
}

/// Sort key of an extension for `query`; `None` when it does not match.
fn rank(extension: &ExtensionInfo, query: &str) -> Option<(u8, Reverse<i32>)> {
    if query.is_empty() {
        return Some((0, Reverse(0)));
    }
    if let Some(score) = fuzzy::score(query, &extension.name) {
        return Some((0, Reverse(score)));
    }
    // Every package shares a long prefix that would match almost any query.
    let package = extension.pkg_name.rsplit('.').next();
    [package, extension.lang.as_deref()]
        .into_iter()
        .flatten()
        .filter_map(|text| fuzzy::score(query, text))
        .max()
        .map(|score| (1, Reverse(score)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extension(name: &str, lang: &str, installed: bool) -> ExtensionInfo {
        ExtensionInfo {
            pkg_name: format!("pkg.{lang}.{}", name.to_lowercase()),
            name: name.into(),
            lang: Some(lang.into()),
            version_name: None,
            installed,
        }
    }

    fn state() -> ExtensionsState {
        ExtensionsState {
            list: vec![
                extension("Batoto", "en", false),
                extension("MangaDex", "en", true),
                extension("Toonily", "ko", false),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn installed_come_first_and_the_list_order_is_kept() {
        assert_eq!(
            state().rows(),
            [
                ExtensionRow::Heading("Installed"),
                ExtensionRow::Item(1),
                ExtensionRow::Heading("Available"),
                ExtensionRow::Item(0),
                ExtensionRow::Item(2),
            ]
        );
    }

    #[test]
    fn query_matches_loosely_and_drops_the_rest() {
        let mut s = state();
        s.query = "mgdx".into();
        assert_eq!(
            s.rows(),
            [ExtensionRow::Heading("Installed"), ExtensionRow::Item(1)]
        );
        s.query = "qqq".into();
        assert_eq!(s.rows(), []);
    }

    #[test]
    fn the_package_prefix_all_extensions_share_does_not_match() {
        let mut s = state();
        for extension in &mut s.list {
            extension.pkg_name = format!(
                "eu.kanade.tachiyomi.extension.en.{}",
                extension.name.to_lowercase()
            );
        }
        s.query = "tachiyomi".into();
        assert_eq!(s.rows(), []);
    }

    #[test]
    fn name_matches_come_before_package_matches() {
        let renamed = ExtensionInfo {
            pkg_name: "pkg.en.oldname".into(),
            ..extension("Zzz", "en", false)
        };
        let mut s = ExtensionsState {
            list: vec![renamed, extension("Oldname Reader", "ko", false)],
            query: "oldname".into(),
            ..Default::default()
        };
        assert_eq!(
            s.rows(),
            [
                ExtensionRow::Heading("Available"),
                ExtensionRow::Item(1),
                ExtensionRow::Item(0),
            ]
        );
        s.language = Some("en".into());
        assert_eq!(
            s.rows(),
            [ExtensionRow::Heading("Available"), ExtensionRow::Item(0)]
        );
        assert_eq!(s.languages(), ["en", "ko"]);
    }
}
