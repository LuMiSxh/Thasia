//! Progress and completion payloads shared between runtime services and the UI.

use serde::{Deserialize, Serialize};

pub use thasia_source::suwayomi::RuntimeState;

/// A volume the run will handle, known before any of them starts.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PlannedVolume {
    pub volume_num: u32,
    pub volume_name: String,
    /// Source pages the volume will process.
    pub total_pages: u32,
}

/// Emitted once, before the first volume, with every volume of the run in order.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionPlanEvent {
    pub volumes: Vec<PlannedVolume>,
}

/// Emitted when a volume starts converting.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeStartEvent {
    pub volume_num: u32,
    pub volume_name: String,
    pub total_volumes: u32,
}

/// Emitted after each source page is processed.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ImageProgressEvent {
    pub volume_num: u32,
    pub current: u32,
    pub elapsed_secs: f64,
    pub pages_per_sec: f64,
    pub estimated_remaining_secs: Option<f64>,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub passthrough_pages: u32,
    pub encoded_pages: u32,
    pub fetch_ms: f64,
    pub decode_ms: f64,
    pub transform_ms: f64,
    pub encode_ms: f64,
}

/// Emitted when a volume finishes (success or failure).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VolumeCompleteEvent {
    pub volume_num: u32,
    pub status: VolumeStatus,
    pub error: Option<String>,
    pub output_path: Option<String>,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum VolumeStatus {
    Completed,
    Failed,
    Cancelled,
    /// The output already existed and was left untouched.
    Skipped,
}

/// Events emitted by `AppServices::convert`.
#[derive(Debug, Clone)]
pub enum ConversionEvent {
    Planned(ConversionPlanEvent),
    VolumeStarted(VolumeStartEvent),
    ImageProgress(ImageProgressEvent),
    VolumeCompleted(VolumeCompleteEvent),
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionOutput {
    pub volume_num: u32,
    pub volume_name: String,
    pub path: String,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ConversionStatus {
    Completed,
    CompletedWithFailures,
    Cancelled,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ConversionSummary {
    pub status: ConversionStatus,
    pub successful: u32,
    pub failed: u32,
    /// Volumes left untouched because their output already existed.
    pub skipped: u32,
    pub duration_secs: f64,
    pub total_pages: u32,
    pub input_bytes: u64,
    pub output_bytes: u64,
    pub passthrough_pages: u32,
    pub encoded_pages: u32,
    pub fetch_ms: f64,
    pub decode_ms: f64,
    pub transform_ms: f64,
    pub encode_ms: f64,
    pub outputs: Vec<ConversionOutput>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadStartEvent {
    pub series_title: String,
    /// Chapters that will actually be fetched.
    pub total_chapters: u32,
    /// Selected chapters left alone because they are already on disk.
    pub skipped_chapters: u32,
}

/// Phase of an in-progress chapter download batch.
#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ChapterDownloadPhase {
    /// Waiting for the next chapter to finish downloading.
    Downloading,
    /// A single chapter finished downloading.
    Complete,
    /// The source refused more requests; the batch resumes on its own.
    RateLimited { resume_in_secs: u64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChapterDownloadEvent {
    /// Human-readable chapter label, e.g. `Chapter 12 · Title`.
    pub current_chapter: String,
    pub current: u32,
    pub total: u32,
    pub phase: ChapterDownloadPhase,
    pub tick: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DownloadCompleteEvent {
    pub outcome: DownloadOutcome,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub enum DownloadOutcome {
    Finished {
        /// The series folder the chapters were written to.
        output_dir: String,
        skipped_chapters: u32,
        /// Chapters that could not be fetched. The others are on disk.
        failed: Vec<FailedChapter>,
    },
    Cancelled,
}

/// A chapter the batch gave up on, with a reason fit for display.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct FailedChapter {
    pub chapter_id: i64,
    pub label: String,
    pub reason: String,
}

/// Events emitted by `AppServices::download_series`.
#[derive(Debug, Clone)]
pub enum DownloadEvent {
    Start(DownloadStartEvent),
    Chapter(ChapterDownloadEvent),
    Complete(DownloadCompleteEvent),
}
