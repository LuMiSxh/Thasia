use super::*;
use std::collections::BTreeSet;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ConversionPhase {
    Idle,
    Converting,
    Done,
    Partial,
    Cancelled,
    Error,
}

#[derive(Debug, Clone)]
pub(crate) struct VolumeProgress {
    pub(crate) volume_num: u32,
    pub(crate) name: String,
    pub(crate) current: u32,
    pub(crate) total: u32,
    /// The runner has begun this volume; until then it is only planned.
    pub(crate) started: bool,
    pub(crate) result: Option<VolumeStatus>,
    pub(crate) error: Option<String>,
    pub(crate) pages_per_sec: f64,
    pub(crate) estimated_remaining_secs: Option<f64>,
}

#[derive(Debug, Clone)]
pub(crate) struct ConversionRunState {
    pub(crate) phase: ConversionPhase,
    pub(crate) volumes: Vec<VolumeProgress>,
    pub(crate) error_message: Option<String>,
    pub(crate) cancel_error: Option<String>,
    pub(crate) open_error: Option<String>,
    pub(crate) cancelling: bool,
    /// The "stop converting?" dialog is open.
    pub(crate) confirm_cancel: bool,
    pub(crate) elapsed_secs: f64,
    pub(crate) summary: Option<ConversionSummary>,
    /// Volumes that finished or were skipped as already present, so a retry
    /// leaves them alone. Carried over from run to retry.
    pub(crate) settled: BTreeSet<u32>,
}

impl Default for ConversionRunState {
    fn default() -> Self {
        Self {
            phase: ConversionPhase::Idle,
            volumes: Vec::new(),
            error_message: None,
            cancel_error: None,
            open_error: None,
            cancelling: false,
            confirm_cancel: false,
            elapsed_secs: 0.0,
            summary: None,
            settled: BTreeSet::new(),
        }
    }
}

impl ConversionRunState {
    /// A run that has just started, keeping the volumes `settled` by earlier runs.
    pub(crate) fn converting(settled: BTreeSet<u32>) -> Self {
        Self {
            phase: ConversionPhase::Converting,
            settled,
            ..Self::default()
        }
    }

    /// Lists every volume of the run as pending, with its page count.
    pub(crate) fn on_planned(&mut self, event: ConversionPlanEvent) {
        self.volumes = event
            .volumes
            .into_iter()
            .map(|volume| VolumeProgress {
                volume_num: volume.volume_num,
                name: volume.volume_name,
                current: 0,
                total: volume.total_pages,
                started: false,
                result: None,
                error: None,
                pages_per_sec: 0.0,
                estimated_remaining_secs: None,
            })
            .collect();
    }

    pub(crate) fn on_volume_started(&mut self, event: VolumeStartEvent) {
        if let Some(existing) = self
            .volumes
            .iter_mut()
            .find(|v| v.volume_num == event.volume_num)
        {
            existing.name = event.volume_name;
            existing.started = true;
        }
    }

    pub(crate) fn on_image_progress(&mut self, event: ImageProgressEvent) {
        if let Some(existing) = self
            .volumes
            .iter_mut()
            .find(|v| v.volume_num == event.volume_num)
        {
            existing.current = event.current;
            existing.pages_per_sec = event.pages_per_sec;
            existing.estimated_remaining_secs = event.estimated_remaining_secs;
        }
    }

    pub(crate) fn on_volume_completed(&mut self, event: VolumeCompleteEvent) {
        if let Some(existing) = self
            .volumes
            .iter_mut()
            .find(|v| v.volume_num == event.volume_num)
        {
            existing.result = Some(event.status);
            existing.error = event.error;
        }
        if matches!(
            event.status,
            VolumeStatus::Completed | VolumeStatus::Skipped
        ) {
            self.settled.insert(event.volume_num);
        }
    }

    pub(crate) fn apply_summary(&mut self, summary: ConversionSummary) {
        self.elapsed_secs = summary.duration_secs;
        self.phase = match summary.status {
            ConversionStatus::Completed => ConversionPhase::Done,
            ConversionStatus::CompletedWithFailures => ConversionPhase::Partial,
            ConversionStatus::Cancelled => ConversionPhase::Cancelled,
        };
        self.summary = Some(summary);
        self.cancelling = false;
        self.confirm_cancel = false;
    }

    /// The volume being converted right now, which a cancel would discard.
    pub(crate) fn in_progress_volume(&self) -> Option<&VolumeProgress> {
        self.volumes
            .iter()
            .find(|v| v.started && v.result.is_none())
    }

    pub(crate) fn skipped_count(&self) -> u32 {
        self.summary.as_ref().map_or_else(
            || {
                self.volumes
                    .iter()
                    .filter(|v| v.result == Some(VolumeStatus::Skipped))
                    .count() as u32
            },
            |s| s.skipped,
        )
    }
    pub(crate) fn done_count(&self) -> u32 {
        self.summary.as_ref().map_or_else(
            || {
                self.volumes
                    .iter()
                    .filter(|v| v.result == Some(VolumeStatus::Completed))
                    .count() as u32
            },
            |s| s.successful,
        )
    }

    pub(crate) fn failed_count(&self) -> u32 {
        self.summary.as_ref().map_or_else(
            || {
                self.volumes
                    .iter()
                    .filter(|v| v.result == Some(VolumeStatus::Failed))
                    .count() as u32
            },
            |s| s.failed,
        )
    }

    pub(crate) fn current_pages(&self) -> u32 {
        self.counted_volumes().map(|v| v.current).sum()
    }

    pub(crate) fn total_pages(&self) -> u32 {
        self.counted_volumes().map(|v| v.total).sum()
    }

    /// Volumes whose pages this run actually processes: skipped ones never are.
    fn counted_volumes(&self) -> impl Iterator<Item = &VolumeProgress> {
        self.volumes
            .iter()
            .filter(|v| v.result != Some(VolumeStatus::Skipped))
    }

    pub(crate) fn outputs(&self) -> &[ConversionOutput] {
        self.summary.as_ref().map_or(&[], |s| s.outputs.as_slice())
    }
}
