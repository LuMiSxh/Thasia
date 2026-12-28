use crate::discovery::format_chapter_number;
use crate::error::{AppError, AppResult};
use crate::state::{ConvState, PageMeta, ScanGroups, VolumeMeta};
use ordered_float::OrderedFloat;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::RwLock;
use std::sync::atomic::Ordering;
use thasia_core::models::ParsedImage;
use thasia_parser::{Resolver, RuleConfig};
use thasia_source::{ExtractProgress, LocalSource, Source};

/// Something worth telling the user about a scanned source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ScanWarning {
    /// Pages of one chapter number were found in several folders and are
    /// merged into a single chapter.
    DuplicateChapter {
        /// The chapter number as shown to the user, e.g. `12` or `10.5`.
        chapter: String,
        /// Folders relative to the source; empty for the source root.
        folders: Vec<String>,
    },
}

impl fmt::Display for ScanWarning {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DuplicateChapter { chapter, folders } => {
                let names: Vec<&str> = folders
                    .iter()
                    .map(|folder| {
                        if folder.is_empty() {
                            "(source root)"
                        } else {
                            folder
                        }
                    })
                    .collect();
                write!(
                    f,
                    "Chapter {chapter} appears in several folders ({}). Their pages are merged into one chapter.",
                    names.join(", ")
                )
            }
        }
    }
}

/// The volumes found in a source, plus what the user should double-check.
#[derive(Debug, Clone)]
pub struct ScanReport {
    pub volumes: Vec<VolumeMeta>,
    pub warnings: Vec<ScanWarning>,
}

#[tracing::instrument(skip(state, progress), fields(source = %source_path.display()), err(level = tracing::Level::WARN))]
pub(crate) async fn scan_source(
    state: &RwLock<ConvState>,
    source_path: PathBuf,
    progress: impl Fn(ExtractProgress) + Send + Sync + 'static,
) -> AppResult<ScanReport> {
    let cancel = {
        let state = state.read()?;
        state.scan_cancel.clone()
    };
    cancel.store(false, Ordering::SeqCst);

    // Build the source — handles both directories and ZIP/CBZ archives
    let source = if LocalSource::is_archive(&source_path) {
        LocalSource::from_archive(source_path, cancel, progress).await?
    } else {
        LocalSource::new(source_path)
    };

    let (report, scan_result_for_state) = scan_local_source(&source).await?;
    tracing::info!(
        groups = report.volumes.len(),
        pages = report
            .volumes
            .iter()
            .map(|group| group.pages.len())
            .sum::<usize>(),
        warnings = report.warnings.len(),
        "source scanned"
    );

    // Store scan result + keep source alive (holds TempDir for ZIP extractions)
    {
        let mut state = state.write()?;
        state.scan_result = Some(scan_result_for_state);
        state.source = Some(std::sync::Arc::new(source));
    }

    Ok(report)
}

#[tracing::instrument(skip_all, err(level = tracing::Level::WARN))]
pub(crate) async fn scan_current_source(state: &RwLock<ConvState>) -> AppResult<ScanReport> {
    let source = {
        let state = state.read()?;
        state.source.clone().ok_or_else(|| AppError::Message {
            message: "No source is prepared for conversion.".to_string(),
        })?
    };

    let (report, scan_result_for_state) = scan_local_source(source.as_ref()).await?;
    tracing::info!(
        groups = report.volumes.len(),
        warnings = report.warnings.len(),
        "current source rescanned"
    );

    {
        let mut state = state.write()?;
        state.scan_result = Some(scan_result_for_state);
    }

    Ok(report)
}

async fn scan_local_source(source: &LocalSource) -> AppResult<(ScanReport, ScanGroups)> {
    let resolver = Resolver::new(RuleConfig::default());

    // Discover all images
    let mut rx = source.discover().await?;

    // Collect discovered images for batch resolution (so natord-fallback can
    // run across siblings for directories with unparseable filenames).
    let mut discovered = Vec::new();
    while let Some(img) = rx.recv().await {
        discovered.push(img);
    }
    let discovered_count = discovered.len();
    let parsed_images = resolver.resolve_batch(discovered);
    tracing::debug!(
        discovered = discovered_count,
        parsed = parsed_images.len(),
        "images resolved"
    );

    // Group by (volume, chapter) to preserve per-chapter granularity.
    // OrderedFloat gives a real total order over f32 (NaN sorts after everything).
    let mut chapter_map: BTreeMap<(u32, OrderedFloat<f32>), Vec<_>> = BTreeMap::new();
    // A source usually leaves the volume out for chapters newer than the last
    // collected one, so those follow the known volumes. Loose pages stay in volume 1.
    let last_volume = parsed_images
        .iter()
        .filter_map(|parsed| parsed.identifier.volume)
        .max()
        .unwrap_or(0);
    for parsed in parsed_images {
        let vol = match (parsed.identifier.volume, parsed.identifier.chapter) {
            (Some(volume), _) => volume.max(1),
            (None, Some(_)) => last_volume.saturating_add(1),
            (None, None) => 1,
        };
        let chapter = OrderedFloat(parsed.identifier.chapter.unwrap_or(0.0));
        chapter_map.entry((vol, chapter)).or_default().push(parsed);
    }

    let warnings = duplicate_chapter_warnings(&chapter_map);

    // Sort pages within each chapter group: covers first, then by page_number.
    for pages in chapter_map.values_mut() {
        pages.sort_by(|a, b| {
            b.is_cover
                .cmp(&a.is_cover)
                .then_with(|| a.page_number.total_cmp(&b.page_number))
        });
    }

    // Assign sequential scan indices (1, 2, …) as unique lookup keys.
    // source_volume_num carries the actual parsed volume for UI grouping.
    let mut result: Vec<VolumeMeta> = Vec::new();
    let mut scan_result_for_state: Vec<(u32, Vec<_>)> = Vec::new();

    for ((source_vol, _chapter), pages) in chapter_map {
        let scan_num = (result.len() as u32) + 1;

        let page_metas: Vec<PageMeta> = pages
            .iter()
            .enumerate()
            .map(|(page_index, p)| PageMeta {
                volume_num: scan_num,
                page_index: page_index as u32,
                path: p.source.absolute_path.clone(),
                file_name: p
                    .source
                    .absolute_path
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("")
                    .to_string(),
            })
            .collect();

        result.push(VolumeMeta {
            volume_num: scan_num,
            source_volume_num: source_vol,
            pages: page_metas,
        });

        scan_result_for_state.push((scan_num, pages));
    }

    Ok((
        ScanReport {
            volumes: result,
            warnings,
        },
        scan_result_for_state,
    ))
}

/// Chapters whose pages come from more than one folder. They are merged into one
/// group on purpose (a chapter split into folders is legitimate), so this only warns.
/// Chapter 0 is where unnumbered pages land, so it is never reported.
fn duplicate_chapter_warnings(
    chapter_map: &BTreeMap<(u32, OrderedFloat<f32>), Vec<ParsedImage>>,
) -> Vec<ScanWarning> {
    chapter_map
        .iter()
        .filter(|((_, chapter), _)| chapter.0 != 0.0)
        .filter_map(|((_, chapter), pages)| {
            let folders: BTreeSet<String> = pages
                .iter()
                .map(|page| {
                    Path::new(&page.source.relative_path)
                        .parent()
                        .map(|dir| dir.to_string_lossy().into_owned())
                        .unwrap_or_default()
                })
                .collect();
            (folders.len() > 1).then(|| ScanWarning::DuplicateChapter {
                chapter: format_chapter_number(chapter.0),
                folders: folders.into_iter().collect(),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn touch(root: &Path, files: &[&str]) {
        for file in files {
            let path = root.join(file);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, b"x").unwrap();
        }
    }

    async fn scan(files: &[&str]) -> ScanReport {
        let dir = tempfile::tempdir().unwrap();
        touch(dir.path(), files);
        let source = LocalSource::new(dir.path().to_path_buf());
        scan_local_source(&source).await.unwrap().0
    }

    #[tokio::test]
    async fn a_chapter_split_over_two_folders_is_merged_with_a_warning() {
        let report = scan(&[
            "Scan A/Chapter 1/001.png",
            "Scan B/Chapter 1/002.png",
            "Scan A/Chapter 2/001.png",
        ])
        .await;

        assert_eq!(
            report.warnings,
            vec![ScanWarning::DuplicateChapter {
                chapter: "1".to_string(),
                folders: vec![
                    "Scan A/Chapter 1".to_string(),
                    "Scan B/Chapter 1".to_string()
                ],
            }]
        );
        assert_eq!(
            report.warnings[0].to_string(),
            "Chapter 1 appears in several folders (Scan A/Chapter 1, Scan B/Chapter 1). Their pages are merged into one chapter."
        );
        let pages: Vec<usize> = report.volumes.iter().map(|v| v.pages.len()).collect();
        assert_eq!(pages, vec![2, 1]);
    }

    #[tokio::test]
    async fn chapters_without_a_volume_form_the_volume_after_the_last_known_one() {
        let report = scan(&[
            "001-1/001.png",
            "004-152.5/001.png",
            "Chapter 153/001.png",
            "Chapter 154/001.png",
        ])
        .await;
        let volumes: Vec<u32> = report.volumes.iter().map(|v| v.source_volume_num).collect();
        assert_eq!(volumes, [1, 4, 5, 5]);
    }

    #[tokio::test]
    async fn a_source_without_any_volume_and_loose_pages_stay_in_volume_one() {
        let unnumbered = scan(&["Chapter 1/001.png", "Chapter 2/001.png"]).await;
        let volumes: Vec<u32> = unnumbered
            .volumes
            .iter()
            .map(|v| v.source_volume_num)
            .collect();
        assert_eq!(volumes, [1, 1]);

        let loose_cover = scan(&["cover.png", "002-7/001.png"]).await;
        let volumes: Vec<u32> = loose_cover
            .volumes
            .iter()
            .map(|v| v.source_volume_num)
            .collect();
        assert_eq!(volumes, [1, 2]);
    }

    #[tokio::test]
    async fn distinct_chapters_do_not_warn() {
        let report = scan(&["Chapter 1/001.png", "Chapter 2/001.png"]).await;
        assert_eq!(report.warnings, vec![]);
    }
}
