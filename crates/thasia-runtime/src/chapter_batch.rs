//! Downloads a selection of chapters, riding out source rate limits and
//! recording the chapters it has to give up on.

use crate::discovery::{chapter_dir_name, chapter_label};
use crate::error::{AppError, AppResult};
use crate::events::{
    ChapterDownloadEvent, ChapterDownloadPhase, DownloadCompleteEvent, DownloadEvent,
    DownloadOutcome, FailedChapter,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use thasia_source::SourceError;
use thasia_source::suwayomi::ChapterMeta;
use tokio::sync::mpsc;
use tokio::task::{Id, JoinSet};
use tokio::time::{Duration, Instant};

const WORKERS: usize = 4;
/// Pauses after consecutive rate limits; the last one repeats.
const COOLDOWNS: [Duration; 3] = [
    Duration::from_secs(30),
    Duration::from_secs(60),
    Duration::from_secs(120),
];
/// Rate limits, of one chapter or in a row without any success, before giving up.
const MAX_RATE_LIMITS: u32 = 5;
/// Waits before retrying a chapter after a transient failure.
const RETRY_DELAYS: [Duration; 2] = [Duration::from_secs(2), Duration::from_secs(5)];

#[derive(Clone, Copy)]
struct Job {
    index: usize,
    rate_limits: u32,
    retries: usize,
    not_before: Instant,
    /// Cooldowns begun before this attempt started.
    cooldowns_seen: u32,
}

struct Batch<'a> {
    chapters: &'a [ChapterMeta],
    queue: VecDeque<Job>,
    running: HashMap<Id, Job>,
    /// End of the rate-limit cooldown.
    resume_at: Option<Instant>,
    /// Nothing starts before this while Suwayomi is not answering.
    server_hold: Instant,
    cooldowns: u32,
    cooldowns_without_success: u32,
    completed: u32,
    failed: Vec<(usize, FailedChapter)>,
}

impl Batch<'_> {
    fn next_ready(&mut self, now: Instant) -> Option<Job> {
        if self.server_hold > now || self.resume_at.is_some_and(|at| at > now) {
            return None;
        }
        let position = self.queue.iter().position(|job| job.not_before <= now)?;
        self.queue.remove(position)
    }

    fn fail(&mut self, index: usize, reason: String) {
        let chapter = &self.chapters[index];
        tracing::warn!(chapter_id = chapter.id, %reason, "chapter download failed");
        self.failed.push((
            index,
            FailedChapter {
                chapter_id: chapter.id,
                label: chapter_label(chapter),
                reason,
            },
        ));
    }

    /// The source stays limited, so nothing left in the batch can succeed.
    fn abandon(&mut self, job: Job) {
        let left: Vec<usize> = std::iter::once(job.index)
            .chain(self.running.drain().map(|(_, job)| job.index))
            .chain(self.queue.drain(..).map(|job| job.index))
            .collect();
        for index in left {
            self.fail(index, SourceError::RateLimited.to_string());
        }
    }

    fn rate_limited(&mut self, mut job: Job) {
        job.rate_limits += 1;
        // Attempts that were already under way when a cooldown began belong to it.
        if job.cooldowns_seen == self.cooldowns {
            self.cooldowns += 1;
            self.cooldowns_without_success += 1;
            if self.cooldowns_without_success >= MAX_RATE_LIMITS {
                return self.abandon(job);
            }
            let step = (self.cooldowns_without_success as usize).min(COOLDOWNS.len()) - 1;
            tracing::info!(
                seconds = COOLDOWNS[step].as_secs(),
                "source rate limit, pausing downloads"
            );
            self.resume_at = Some(Instant::now() + COOLDOWNS[step]);
        }
        if job.rate_limits >= MAX_RATE_LIMITS {
            self.fail(job.index, SourceError::RateLimited.to_string());
        } else {
            // The most often limited chapter goes first, so none is starved.
            let position = self
                .queue
                .iter()
                .position(|queued| queued.rate_limits < job.rate_limits)
                .unwrap_or(self.queue.len());
            self.queue.insert(position, job);
        }
    }

    /// Records the outcome of one attempt. An error ends the whole batch.
    fn settle(&mut self, mut job: Job, result: Result<(), SourceError>) -> AppResult<()> {
        let error = match result {
            Ok(()) => {
                if job.cooldowns_seen == self.cooldowns {
                    self.cooldowns_without_success = 0;
                } else if job.cooldowns_seen + 1 == self.cooldowns {
                    // It got through in the window the current cooldown ended.
                    self.cooldowns_without_success = 1;
                }
                self.completed += 1;
                return Ok(());
            }
            Err(error) => error,
        };
        match error {
            SourceError::RateLimited => self.rate_limited(job),
            SourceError::Unavailable(_) | SourceError::ServerUnreachable
                if job.retries < RETRY_DELAYS.len() =>
            {
                tracing::debug!(%error, "retrying chapter");
                job.not_before = Instant::now() + RETRY_DELAYS[job.retries];
                job.retries += 1;
                if matches!(error, SourceError::ServerUnreachable) {
                    // Every other chapter would fail the same way.
                    self.server_hold = job.not_before;
                    self.queue.push_front(job);
                } else {
                    self.queue.push_back(job);
                }
            }
            SourceError::ServerUnreachable => return Err(error.into()),
            error => self.fail(job.index, error.to_string()),
        }
        Ok(())
    }

    fn progress(&self, tick: u32) -> ChapterDownloadEvent {
        let now = Instant::now();
        let (current_chapter, phase) = match self.resume_at.filter(|at| *at > now) {
            Some(at) => (
                "Waiting for the source to allow more requests",
                ChapterDownloadPhase::RateLimited {
                    resume_in_secs: (at - now).as_millis().div_ceil(1000) as u64,
                },
            ),
            None => ("Downloading chapters…", ChapterDownloadPhase::Downloading),
        };
        ChapterDownloadEvent {
            current_chapter: current_chapter.to_string(),
            current: self.completed,
            total: self.chapters.len() as u32,
            phase,
            tick,
        }
    }
}

/// Fetches every chapter into its folder under `destination` and returns those
/// that failed. Errs when cancelled, when Suwayomi stops responding, or when no
/// chapter at all could be fetched.
pub(crate) async fn download_chapters<F, Fut>(
    chapters: &[ChapterMeta],
    destination: &Path,
    cancel: &AtomicBool,
    events: &mpsc::UnboundedSender<DownloadEvent>,
    fetch: F,
) -> AppResult<Vec<FailedChapter>>
where
    F: Fn(i64, PathBuf) -> Fut,
    Fut: Future<Output = Result<(), SourceError>> + Send + 'static,
{
    let start = Instant::now();
    let mut batch = Batch {
        chapters,
        queue: (0..chapters.len())
            .map(|index| Job {
                index,
                rate_limits: 0,
                retries: 0,
                not_before: start,
                cooldowns_seen: 0,
            })
            .collect(),
        running: HashMap::new(),
        resume_at: None,
        server_hold: start,
        cooldowns: 0,
        cooldowns_without_success: 0,
        completed: 0,
        failed: Vec::new(),
    };
    let mut tasks = JoinSet::new();
    let mut tick = 0_u32;
    let mut interval = tokio::time::interval(Duration::from_secs(1));

    loop {
        if cancel.load(Ordering::SeqCst) {
            tasks.abort_all();
            let _ = events.send(DownloadEvent::Complete(DownloadCompleteEvent {
                outcome: DownloadOutcome::Cancelled,
            }));
            return Err(AppError::Cancelled);
        }
        while tasks.len() < WORKERS
            && let Some(mut job) = batch.next_ready(Instant::now())
        {
            job.cooldowns_seen = batch.cooldowns;
            let chapter = &chapters[job.index];
            let attempt = fetch(chapter.id, destination.join(chapter_dir_name(chapter)));
            batch.running.insert(tasks.spawn(attempt).id(), job);
        }
        if batch.queue.is_empty() && batch.running.is_empty() {
            break;
        }

        tokio::select! {
            _ = interval.tick() => {
                tick = tick.saturating_add(1);
                let _ = events.send(DownloadEvent::Chapter(batch.progress(tick)));
            }
            Some(joined) = tasks.join_next_with_id() => {
                let (id, result) = match joined {
                    Ok((id, result)) => (id, result),
                    Err(error) => {
                        tracing::warn!(%error, "chapter download task died");
                        (
                            error.id(),
                            Err(SourceError::suwayomi("The download stopped unexpectedly.")),
                        )
                    }
                };
                let Some(job) = batch.running.remove(&id) else {
                    continue;
                };
                let succeeded = result.is_ok();
                let cooldowns = batch.cooldowns;
                batch.settle(job, result)?;
                if batch.cooldowns != cooldowns {
                    let _ = events.send(DownloadEvent::Chapter(batch.progress(tick)));
                }
                if succeeded {
                    let _ = events.send(DownloadEvent::Chapter(ChapterDownloadEvent {
                        current_chapter: chapter_label(&chapters[job.index]),
                        current: batch.completed,
                        total: chapters.len() as u32,
                        phase: ChapterDownloadPhase::Complete,
                        tick,
                    }));
                }
            }
        }
    }

    batch.failed.sort_by_key(|(index, _)| *index);
    let failed: Vec<FailedChapter> = batch
        .failed
        .into_iter()
        .map(|(_, chapter)| chapter)
        .collect();
    match failed.first() {
        Some(first) if batch.completed == 0 => Err(AppError::Message {
            message: format!("No chapter could be downloaded. {}", first.reason),
        }),
        _ => Ok(failed),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// What the fake source answers to one attempt.
    #[derive(Clone, Copy)]
    enum Reply {
        Pages,
        SlowPages,
        Limited,
        TimedOut,
        Broken,
        Refused,
        Panics,
    }

    struct Run {
        result: AppResult<Vec<FailedChapter>>,
        /// Chapter id and seconds since the start of every attempt.
        attempts: Vec<(i64, u64)>,
        events: Vec<DownloadEvent>,
        elapsed: u64,
    }

    /// Runs chapters `1..=count`; `reply` gets the chapter id and its attempt number.
    async fn run(
        count: i64,
        cancel_after: Option<Duration>,
        reply: impl Fn(i64, usize) -> Reply,
    ) -> Run {
        let chapters: Vec<ChapterMeta> = (1..=count)
            .map(|id| ChapterMeta {
                id,
                name: String::new(),
                chapter_number: id as f32,
                volume_number: None,
                scanlator: None,
                downloaded: false,
            })
            .collect();
        let cancel = Arc::new(AtomicBool::new(false));
        if let Some(after) = cancel_after {
            let cancel = cancel.clone();
            tokio::spawn(async move {
                tokio::time::sleep(after).await;
                cancel.store(true, Ordering::SeqCst);
            });
        }
        let start = Instant::now();
        let attempts = Mutex::new(Vec::<(i64, u64)>::new());
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let result =
            download_chapters(&chapters, Path::new("series"), &cancel, &sender, |id, _| {
                let mut attempts = attempts.lock().unwrap();
                let number = attempts.iter().filter(|(seen, _)| *seen == id).count() + 1;
                attempts.push((id, start.elapsed().as_secs()));
                let reply = reply(id, number);
                async move {
                    match reply {
                        Reply::Pages => Ok(()),
                        Reply::SlowPages => {
                            tokio::time::sleep(Duration::from_secs(5)).await;
                            Ok(())
                        }
                        Reply::Limited => Err(SourceError::RateLimited),
                        Reply::TimedOut => Err(SourceError::Unavailable("Timed out.".into())),
                        Reply::Broken => Err(SourceError::suwayomi("Broken chapter.")),
                        Reply::Refused => Err(SourceError::ServerUnreachable),
                        Reply::Panics => panic!("fetch panicked"),
                    }
                }
            })
            .await;
        let mut events = Vec::new();
        while let Ok(event) = receiver.try_recv() {
            events.push(event);
        }
        Run {
            result,
            attempts: attempts.into_inner().unwrap(),
            events,
            elapsed: start.elapsed().as_secs(),
        }
    }

    fn times(run: &Run, chapter_id: i64) -> Vec<u64> {
        run.attempts
            .iter()
            .filter(|(id, _)| *id == chapter_id)
            .map(|(_, at)| *at)
            .collect()
    }

    fn completed(run: &Run) -> u32 {
        run.events
            .iter()
            .filter_map(|event| match event {
                DownloadEvent::Chapter(chapter) => Some(chapter.current),
                _ => None,
            })
            .max()
            .unwrap_or(0)
    }

    fn failed_ids(run: &Run) -> Vec<i64> {
        let failed = run.result.as_ref().expect("batch finished");
        failed.iter().map(|chapter| chapter.chapter_id).collect()
    }

    #[tokio::test(start_paused = true)]
    async fn simultaneous_rate_limits_are_one_cooldown_and_the_chapters_are_retried() {
        let run = run(6, None, |id, attempt| match (id, attempt) {
            (1..=4, 1) => Reply::Limited,
            _ => Reply::Pages,
        })
        .await;
        assert_eq!(failed_ids(&run), [0_i64; 0]);
        assert_eq!(completed(&run), 6);
        for id in 1..=4 {
            assert_eq!(times(&run, id), [0, 30], "chapter {id}");
        }
        assert_eq!(times(&run, 5), [30]);
        let waits: Vec<u64> = run
            .events
            .iter()
            .filter_map(|event| match event {
                DownloadEvent::Chapter(ChapterDownloadEvent {
                    phase: ChapterDownloadPhase::RateLimited { resume_in_secs },
                    ..
                }) => Some(*resume_in_secs),
                _ => None,
            })
            .collect();
        assert_eq!((waits.first(), waits.last()), (Some(&30), Some(&1)));
    }

    #[tokio::test(start_paused = true)]
    async fn a_source_that_stays_limited_is_given_up_after_escalating_pauses() {
        let run = run(6, None, |id, _| match id {
            1 => Reply::Pages,
            _ => Reply::Limited,
        })
        .await;
        assert_eq!(failed_ids(&run), [2, 3, 4, 5, 6]);
        assert_eq!(times(&run, 2), [0, 30, 90, 210, 330]);
        assert_eq!(run.elapsed, 330);
    }

    #[tokio::test(start_paused = true)]
    async fn a_source_that_allows_one_chapter_per_window_is_not_given_up() {
        let granted = Mutex::new(None::<Instant>);
        let run = run(12, None, |_, _| {
            let mut granted = granted.lock().unwrap();
            if granted.is_some_and(|at| at.elapsed() < Duration::from_secs(30)) {
                return Reply::Limited;
            }
            *granted = Some(Instant::now());
            Reply::SlowPages
        })
        .await;
        assert_eq!(failed_ids(&run), [0_i64; 0]);
        assert_eq!(completed(&run), 12);
    }

    #[tokio::test(start_paused = true)]
    async fn broken_chapters_are_recorded_and_the_rest_complete() {
        let run = run(7, None, |id, _| match id {
            2 => Reply::Broken,
            3 => Reply::Panics,
            _ => Reply::Pages,
        })
        .await;
        assert_eq!(completed(&run), 5);
        let failed = run.result.as_ref().unwrap();
        assert_eq!(
            failed[0],
            FailedChapter {
                chapter_id: 2,
                label: "Chapter 2".into(),
                reason: "Broken chapter.".into(),
            }
        );
        assert_eq!(failed_ids(&run), [2, 3]);
        assert_eq!(times(&run, 2), [0]);
    }

    #[tokio::test(start_paused = true)]
    async fn transient_failures_are_retried_twice() {
        let run = run(3, None, |id, attempt| match (id, attempt) {
            (1, 1) => Reply::TimedOut,
            (2, _) => Reply::TimedOut,
            _ => Reply::Pages,
        })
        .await;
        assert_eq!(failed_ids(&run), [2]);
        assert_eq!(times(&run, 1), [0, 2]);
        assert_eq!(times(&run, 2), [0, 2, 7]);
    }

    #[tokio::test(start_paused = true)]
    async fn an_unreachable_server_stops_the_batch() {
        let run = run(200, None, |_, _| Reply::Refused).await;
        assert_eq!(
            run.result.unwrap_err().to_string(),
            "Suwayomi-Server is not responding."
        );
        assert_eq!(run.elapsed, 7);
        assert!(
            run.attempts.iter().all(|(id, _)| *id <= 4),
            "{:?}",
            run.attempts
        );
    }

    #[tokio::test(start_paused = true)]
    async fn a_batch_without_a_single_chapter_is_an_error() {
        let run = run(2, None, |_, _| Reply::Broken).await;
        assert_eq!(
            run.result.unwrap_err().to_string(),
            "No chapter could be downloaded. Broken chapter."
        );
    }

    #[tokio::test(start_paused = true)]
    async fn cancel_during_a_cooldown_ends_within_a_second() {
        let run = run(3, Some(Duration::from_millis(5_500)), |_, _| Reply::Limited).await;
        assert!(matches!(run.result, Err(AppError::Cancelled)));
        assert_eq!(run.elapsed, 6);
        assert!(matches!(
            run.events.last(),
            Some(DownloadEvent::Complete(DownloadCompleteEvent {
                outcome: DownloadOutcome::Cancelled
            }))
        ));
    }
}
