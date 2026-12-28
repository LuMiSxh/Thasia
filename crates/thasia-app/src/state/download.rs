//! Pure state for the one chapter download that can run at a time.

use std::collections::HashSet;
use thasia_runtime::discovery::ExistingChapters;
use thasia_runtime::events::{ChapterDownloadPhase, DownloadEvent, DownloadOutcome, FailedChapter};
use thasia_source::suwayomi::ChapterMeta;

/// What was asked for, kept so failed chapters can be fetched again.
#[derive(Debug, Clone)]
pub(crate) struct DownloadRequest {
    pub(crate) manga_id: i64,
    pub(crate) title: String,
    pub(crate) chapters: Vec<ChapterMeta>,
    pub(crate) convert_after: bool,
    pub(crate) existing: ExistingChapters,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DownloadStatus {
    Running,
    Cancelling,
    /// The batch ran to the end; `failed` chapters are not on disk.
    Finished {
        dir: String,
        failed: Vec<FailedChapter>,
    },
    Cancelled,
    /// Nothing usable came out of the batch.
    Failed(String),
}

#[derive(Debug, Clone)]
pub(crate) struct Download {
    pub(crate) request: DownloadRequest,
    pub(crate) status: DownloadStatus,
    /// A follow-up action (cancel, convert) that did not work.
    pub(crate) error: Option<String>,
    pub(crate) current: u32,
    pub(crate) total: u32,
    /// Chapters of the batch that were already on disk.
    skipped: u32,
    label: String,
    phase: ChapterDownloadPhase,
    tick: u32,
}

impl Download {
    pub(crate) fn new(request: DownloadRequest) -> Self {
        Self {
            request,
            status: DownloadStatus::Running,
            error: None,
            current: 0,
            total: 0,
            skipped: 0,
            label: String::new(),
            phase: ChapterDownloadPhase::Downloading,
            tick: 0,
        }
    }

    pub(crate) fn apply(&mut self, event: DownloadEvent) {
        match event {
            DownloadEvent::Start(start) => {
                self.total = start.total_chapters;
                self.skipped = start.skipped_chapters;
            }
            DownloadEvent::Chapter(chapter) => {
                self.current = chapter.current;
                self.total = chapter.total;
                self.label = chapter.current_chapter;
                self.phase = chapter.phase;
                self.tick = chapter.tick;
            }
            DownloadEvent::Complete(done) => match done.outcome {
                DownloadOutcome::Finished {
                    output_dir,
                    skipped_chapters,
                    failed,
                } => {
                    self.skipped = skipped_chapters;
                    self.status = DownloadStatus::Finished {
                        dir: output_dir,
                        failed,
                    };
                }
                DownloadOutcome::Cancelled => self.status = DownloadStatus::Cancelled,
            },
        }
    }

    /// Record how the backend call returned. A completion event already seen
    /// says more than the error that may come with it.
    pub(crate) fn settle(&mut self, result: Result<(), String>) {
        if let Err(message) = result
            && self.is_running()
        {
            self.status = DownloadStatus::Failed(message);
        }
    }

    pub(crate) fn is_running(&self) -> bool {
        matches!(
            self.status,
            DownloadStatus::Running | DownloadStatus::Cancelling
        )
    }

    pub(crate) fn failed_chapters(&self) -> &[FailedChapter] {
        match &self.status {
            DownloadStatus::Finished { failed, .. } => failed,
            _ => &[],
        }
    }

    pub(crate) fn output_dir(&self) -> Option<&str> {
        match &self.status {
            DownloadStatus::Finished { dir, .. } => Some(dir),
            _ => None,
        }
    }

    /// Whether a CBZ download is complete and goes straight to Convert.
    pub(crate) fn hands_off_to_convert(&self) -> bool {
        self.request.convert_after
            && matches!(&self.status, DownloadStatus::Finished { failed, .. } if failed.is_empty())
    }

    /// The same request narrowed to what did not arrive: the failed chapters,
    /// or everything when the whole batch failed. `None` if nothing failed.
    pub(crate) fn retry(&self) -> Option<DownloadRequest> {
        let chapters = match &self.status {
            DownloadStatus::Finished { failed, .. } => {
                let ids: HashSet<i64> = failed.iter().map(|f| f.chapter_id).collect();
                self.request
                    .chapters
                    .iter()
                    .filter(|c| ids.contains(&c.id))
                    .cloned()
                    .collect()
            }
            DownloadStatus::Failed(_) => self.request.chapters.clone(),
            _ => Vec::new(),
        };
        (!chapters.is_empty()).then(|| DownloadRequest {
            chapters,
            ..self.request.clone()
        })
    }

    /// One line on where the download stands.
    pub(crate) fn status_line(&self) -> String {
        let plural = |n: u32| if n == 1 { "chapter" } else { "chapters" };
        match &self.status {
            DownloadStatus::Cancelling => "Stopping…".into(),
            DownloadStatus::Running => match self.phase {
                ChapterDownloadPhase::RateLimited { resume_in_secs } => {
                    format!("Source limit reached. Continuing in {resume_in_secs}s")
                }
                _ if self.label.is_empty() => "Preparing download…".into(),
                _ => self.label.clone(),
            },
            DownloadStatus::Finished { failed, .. } => {
                let failed = u32::try_from(failed.len()).unwrap_or(u32::MAX);
                let done = self.total.saturating_sub(failed);
                match (done, self.skipped) {
                    (0, 0) => "Nothing was downloaded".into(),
                    (0, skipped) => format!(
                        "Nothing to download: {skipped} {} already on disk",
                        plural(skipped)
                    ),
                    (n, 0) => format!("Downloaded {n} {}", plural(n)),
                    (n, skipped) => {
                        format!("Downloaded {n} {} · {skipped} already on disk", plural(n))
                    }
                }
            }
            DownloadStatus::Cancelled => "Download cancelled".into(),
            DownloadStatus::Failed(message) => format!("Download failed: {message}"),
        }
    }

    /// Share of the batch done, from 0 to 1. Before the first chapter lands the
    /// bar creeps so the download does not look stuck.
    pub(crate) fn fraction(&self) -> f32 {
        if matches!(self.status, DownloadStatus::Finished { .. }) {
            return 1.0;
        }
        if self.current > 0 && self.total > 0 {
            self.current as f32 / self.total as f32
        } else if self.is_running() {
            0.08 + ((self.tick % 18) as f32 / 18.0) * 0.22
        } else {
            0.0
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use thasia_runtime::events::{ChapterDownloadEvent, DownloadCompleteEvent, DownloadStartEvent};

    fn chapter(id: i64) -> ChapterMeta {
        ChapterMeta {
            id,
            name: format!("Ch {id}"),
            chapter_number: id as f32,
            volume_number: None,
            scanlator: None,
            downloaded: false,
        }
    }

    fn download(convert_after: bool) -> Download {
        let mut download = Download::new(DownloadRequest {
            manga_id: 7,
            title: "Dorohedoro".into(),
            chapters: vec![chapter(1), chapter(2), chapter(3)],
            convert_after,
            existing: ExistingChapters::Skip,
        });
        download.apply(DownloadEvent::Start(DownloadStartEvent {
            series_title: "Dorohedoro".into(),
            total_chapters: 3,
            skipped_chapters: 0,
        }));
        download
    }

    fn finished(failed_ids: &[i64]) -> DownloadEvent {
        DownloadEvent::Complete(DownloadCompleteEvent {
            outcome: DownloadOutcome::Finished {
                output_dir: "/tmp/dorohedoro".into(),
                skipped_chapters: 0,
                failed: failed_ids
                    .iter()
                    .map(|&chapter_id| FailedChapter {
                        chapter_id,
                        label: format!("Chapter {chapter_id}"),
                        reason: "timed out".into(),
                    })
                    .collect(),
            },
        })
    }

    fn progress(phase: ChapterDownloadPhase) -> DownloadEvent {
        DownloadEvent::Chapter(ChapterDownloadEvent {
            current_chapter: "Chapter 1".into(),
            current: 1,
            total: 4,
            phase,
            tick: 1,
        })
    }

    #[test]
    fn rate_limit_is_explained_while_progress_is_kept() {
        let mut d = download(false);
        d.apply(progress(ChapterDownloadPhase::RateLimited {
            resume_in_secs: 28,
        }));
        assert_eq!(d.status_line(), "Source limit reached. Continuing in 28s");
        assert_eq!(d.fraction(), 0.25);
    }

    #[test]
    fn retry_takes_only_the_failed_chapters_and_blocks_the_hand_off() {
        let mut d = download(true);
        d.apply(finished(&[2]));
        assert!(!d.hands_off_to_convert());
        assert_eq!(d.status_line(), "Downloaded 2 chapters");
        let retry = d.retry().unwrap();
        assert_eq!(retry.chapters.iter().map(|c| c.id).collect::<Vec<_>>(), [2]);
        assert!(retry.convert_after);
    }

    #[test]
    fn complete_cbz_download_hands_off_and_has_nothing_to_retry() {
        let mut d = download(true);
        d.apply(finished(&[]));
        assert!(d.hands_off_to_convert());
        assert!(d.retry().is_none());
        assert_eq!(d.output_dir(), Some("/tmp/dorohedoro"));
        assert_eq!(d.status_line(), "Downloaded 3 chapters");

        let mut raw = download(false);
        raw.apply(finished(&[]));
        assert!(!raw.hands_off_to_convert());
    }

    #[test]
    fn an_error_retries_everything_unless_the_batch_already_ended() {
        let mut d = download(false);
        d.settle(Err("source down".into()));
        assert_eq!(d.status_line(), "Download failed: source down");
        assert_eq!(d.retry().unwrap().chapters.len(), 3);

        let mut cancelled = download(false);
        cancelled.apply(DownloadEvent::Complete(DownloadCompleteEvent {
            outcome: DownloadOutcome::Cancelled,
        }));
        cancelled.settle(Err("cancelled".into()));
        assert_eq!(cancelled.status, DownloadStatus::Cancelled);
        assert!(cancelled.retry().is_none());
    }
}
