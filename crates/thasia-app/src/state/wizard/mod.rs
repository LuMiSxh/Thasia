//! Pure state and business rules for the conversion wizard.

mod labels;
mod navigation;
mod run;
mod volumes;

pub(crate) use labels::{TransformFlags, active_transform_labels};
pub(crate) use run::*;

use std::collections::HashSet;
use std::path::PathBuf;
use thasia_core::BundleMode;
use thasia_core::models::{
    ColorEnhanceMode, Direction, ImageFormat, OutputFormat, QualityProfile, SharpenMode,
};
use thasia_runtime::events::{
    ConversionOutput, ConversionStatus, ConversionSummary, ImageProgressEvent, VolumeCompleteEvent,
    VolumeStartEvent, VolumeStatus,
};
use thasia_runtime::settings::UserSettings;
use thasia_runtime::state::{
    ConvertOptions, PageEditEntry, PageEditSource, VolumeEdit, VolumeMeta,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum WizardStepId {
    Source,
    Format,
    VolumeReview,
    PageEditor,
    Review,
    Convert,
}

impl WizardStepId {
    pub(crate) const ALL: [Self; 6] = [
        Self::Source,
        Self::Format,
        Self::VolumeReview,
        Self::PageEditor,
        Self::Review,
        Self::Convert,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Source => "Setup",
            Self::Format => "Output",
            Self::VolumeReview => "Volumes",
            Self::PageEditor => "Pages",
            Self::Review => "Review",
            Self::Convert => "Convert",
        }
    }
}

/// The part of a step a blocker belongs to, so the view can show it next to that part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BlockedField {
    Source,
    OutputDir,
    OutputName,
    Volumes,
    Review,
}

/// One reason the current step cannot advance yet.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Blocker {
    pub(crate) field: BlockedField,
    pub(crate) message: String,
}

impl Blocker {
    fn new(field: BlockedField, message: impl Into<String>) -> Self {
        Self {
            field,
            message: message.into(),
        }
    }
}

/// Whether the sidebar may jump to a step, and why not.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum StepAccess {
    Current,
    Reachable,
    Locked(String),
}

/// A volume size being edited; `original` is restored when the edit is cancelled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct EditingVolume {
    pub(crate) idx: usize,
    pub(crate) original: usize,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WizardPageEdit {
    pub(crate) original_page_index: Option<u32>,
    pub(crate) source_volume_num: Option<u32>,
    pub(crate) custom_path: Option<PathBuf>,
    pub(crate) excluded: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct WizardVolumeEdit {
    pub(crate) volume_num: u32,
    pub(crate) pages: Vec<WizardPageEdit>,
}

#[derive(Debug, Clone)]
pub(crate) struct WizardState {
    // Step 1 — Setup
    pub(crate) source_path: String,
    pub(crate) output_dir: String,
    pub(crate) output_name: String,
    /// True once the name was typed or handed over, so a new source no longer overwrites it.
    output_name_pinned: bool,
    pub(crate) create_directory: bool,
    pub(crate) scanning: bool,
    pub(crate) scan_error: Option<String>,

    // Step 2 — Output
    pub(crate) image_format: ImageFormat,
    pub(crate) quality_profile: QualityProfile,
    pub(crate) max_width: Option<u32>,
    pub(crate) force_reencode: bool,
    pub(crate) clean_tones: bool,
    pub(crate) color_enhance: ColorEnhanceMode,
    pub(crate) sharpen: SharpenMode,
    pub(crate) auto_crop: bool,
    pub(crate) crop_padding: u32,
    pub(crate) moire_reduction: bool,
    pub(crate) eink_dither: bool,
    pub(crate) split_double_page: bool,
    pub(crate) container: OutputFormat,
    pub(crate) direction: Direction,
    pub(crate) bundle: BundleMode,
    pub(crate) volume_separator: String,
    pub(crate) hide_single_volume: bool,
    pub(crate) advanced_open: bool,

    // Step 3 — Volume Assignment
    pub(crate) volume_sizes: Vec<usize>,
    pub(crate) editing_volume: Option<EditingVolume>,

    // Step 4 — Page Editor
    pub(crate) scan_result: Option<Vec<VolumeMeta>>,
    pub(crate) page_edits: Vec<WizardVolumeEdit>,
    pub(crate) active_volume_idx: usize,

    // Step 6 — Convert
    pub(crate) run: ConversionRunState,

    // Navigation
    pub(crate) current_step: WizardStepId,
    pub(crate) completed_steps: HashSet<WizardStepId>,
    pub(crate) converting: bool,
}

impl Default for WizardState {
    fn default() -> Self {
        Self::from_settings(&UserSettings::default())
    }
}

impl WizardState {
    pub(crate) fn from_settings(settings: &UserSettings) -> Self {
        Self {
            source_path: String::new(),
            output_dir: settings.default_output_dir.clone(),
            output_name: "output".into(),
            output_name_pinned: false,
            create_directory: settings.create_directory,
            scanning: false,
            scan_error: None,
            image_format: settings.image_format,
            quality_profile: settings.quality_profile,
            max_width: settings.max_width,
            force_reencode: settings.force_reencode,
            clean_tones: settings.clean_tones,
            color_enhance: settings.color_enhance,
            sharpen: settings.sharpen,
            auto_crop: settings.auto_crop,
            crop_padding: settings.crop_padding,
            moire_reduction: settings.moire_reduction,
            eink_dither: settings.eink_dither,
            split_double_page: settings.split_double_page,
            container: settings.container,
            direction: settings.direction,
            bundle: settings.bundle,
            volume_separator: settings.volume_separator.clone(),
            hide_single_volume: settings.hide_single_volume,
            advanced_open: false,
            volume_sizes: Vec::new(),
            editing_volume: None,
            scan_result: None,
            page_edits: Vec::new(),
            active_volume_idx: 0,
            run: ConversionRunState::default(),
            current_step: WizardStepId::Source,
            completed_steps: HashSet::new(),
            converting: false,
        }
    }

    pub(crate) fn apply_settings(&mut self, settings: &UserSettings) {
        self.output_dir = settings.default_output_dir.clone();
        self.create_directory = settings.create_directory;
        self.image_format = settings.image_format;
        self.quality_profile = settings.quality_profile;
        self.max_width = settings.max_width;
        self.force_reencode = settings.force_reencode;
        self.clean_tones = settings.clean_tones;
        self.color_enhance = settings.color_enhance;
        self.sharpen = settings.sharpen;
        self.auto_crop = settings.auto_crop;
        self.crop_padding = settings.crop_padding;
        self.moire_reduction = settings.moire_reduction;
        self.eink_dither = settings.eink_dither;
        self.split_double_page = settings.split_double_page;
        self.container = settings.container;
        self.direction = settings.direction;
        self.bundle = settings.bundle;
        self.volume_separator = settings.volume_separator.clone();
        self.hide_single_volume = settings.hide_single_volume;
    }

    pub(crate) fn reset(&mut self, settings: &UserSettings) {
        *self = Self::from_settings(settings);
    }

    pub(crate) fn build_convert_options(&self) -> ConvertOptions {
        ConvertOptions {
            output_dir: self.output_dir.clone(),
            output_name: self.output_name.clone(),
            create_directory: self.create_directory,
            image_format: self.image_format,
            quality_profile: self.quality_profile,
            max_width: self.max_width,
            force_reencode: self.force_reencode,
            clean_tones: self.clean_tones,
            color_enhance: self.color_enhance,
            sharpen: self.sharpen,
            auto_crop: self.auto_crop,
            crop_padding: self.crop_padding,
            moire_reduction: self.moire_reduction,
            eink_dither: self.eink_dither,
            split_double_page: self.split_double_page,
            output_format: self.container,
            direction: self.direction,
            bundle: self.bundle,
            volume_separator: self.volume_separator.clone(),
            hide_single_volume: self.hide_single_volume,
        }
    }

    pub(crate) fn build_volume_edits(&self) -> Vec<VolumeEdit> {
        self.page_edits
            .iter()
            .map(|vol| VolumeEdit {
                volume_num: vol.volume_num,
                pages: vol
                    .pages
                    .iter()
                    .map(|p| PageEditEntry {
                        source: match &p.custom_path {
                            Some(path) => PageEditSource::Custom { path: path.clone() },
                            None => PageEditSource::Original {
                                page_index: p.original_page_index.unwrap_or(0),
                                source_volume_num: p.source_volume_num,
                            },
                        },
                        excluded: p.excluded,
                    })
                    .collect(),
            })
            .collect()
    }
}

/// The first blocker, plus how many more there are, for the footer next to Next.
pub(crate) fn blocker_summary(blockers: &[Blocker]) -> Option<String> {
    let (first, rest) = blockers.split_first()?;
    Some(if rest.is_empty() {
        first.message.clone()
    } else {
        format!("{} (+{} more)", first.message, rest.len())
    })
}

pub(crate) fn infer_output_name(path: &str) -> String {
    let base = path.rsplit(['/', '\\']).next().unwrap_or("");
    let stripped = base
        .strip_suffix(".zip")
        .or_else(|| base.strip_suffix(".ZIP"))
        .or_else(|| base.strip_suffix(".cbz"))
        .or_else(|| base.strip_suffix(".CBZ"))
        .unwrap_or(base);
    stripped.to_string()
}

#[cfg(test)]
mod tests;
