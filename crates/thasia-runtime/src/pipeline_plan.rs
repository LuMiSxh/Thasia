use crate::state::{
    ConvertOptions, PageEditSource, PipelineCostClass, PipelinePlan, PipelineStage, PipelineStep,
    PipelineStepEffects, VolumeEdit,
};
use thasia_core::{
    OutputFormat,
    models::{ColorEnhanceMode, ImageFormat, QualityProfile, SharpenMode},
};

pub fn build(options: ConvertOptions, edits: Vec<VolumeEdit>) -> PipelinePlan {
    let total_pages: u32 = edits.iter().map(|edit| edit.pages.len() as u32).sum();
    let excluded_pages = edits
        .iter()
        .flat_map(|edit| &edit.pages)
        .filter(|page| page.excluded)
        .count() as u32;
    let included_pages = total_pages.saturating_sub(excluded_pages);
    let added_pages = edits
        .iter()
        .flat_map(|edit| &edit.pages)
        .filter(|page| matches!(page.source, PageEditSource::Custom { .. }) && !page.excluded)
        .count() as u32;

    PipelinePlan {
        total_pages,
        included_pages,
        excluded_pages,
        added_pages,
        volumes: edits.len() as u32,
        image_format: options.image_format,
        output_format: options.output_format,
        stages: stages(&options),
    }
}

fn stages(options: &ConvertOptions) -> Vec<PipelineStage> {
    vec![
        PipelineStage {
            id: "input".into(),
            label: "Input".into(),
            enabled: true,
            steps: vec![step(
                "read-source",
                "Read selected pages",
                "source",
                true,
                StepDefault::On,
                PipelineCostClass::Cheap,
                PipelineStepEffects::default(),
            )],
        },
        decode_stage(options),
        transform_stage(options),
        encode_stage(options),
        package_stage(options),
    ]
}

fn decode_stage(options: &ConvertOptions) -> PipelineStage {
    let reencodes = reencodes(options);
    PipelineStage {
        id: "decode".into(),
        label: "Decode".into(),
        enabled: reencodes,
        steps: vec![
            step(
                "split-double-page",
                "Split wide spreads",
                "geometry",
                reencodes && options.split_double_page,
                StepDefault::Off,
                PipelineCostClass::Medium,
                PipelineStepEffects {
                    dimensions: true,
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "passthrough",
                "Pass through matching files",
                "decode",
                reencodes
                    && !options.force_reencode
                    && !options.transform_options().disables_passthrough(),
                StepDefault::On,
                PipelineCostClass::Cheap,
                PipelineStepEffects {
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "decode-image",
                "Decode when needed",
                "decode",
                reencodes,
                StepDefault::On,
                PipelineCostClass::Medium,
                PipelineStepEffects {
                    pixels: true,
                    ..PipelineStepEffects::default()
                },
            ),
        ],
    }
}

fn transform_stage(options: &ConvertOptions) -> PipelineStage {
    let reencodes = reencodes(options);
    PipelineStage {
        id: "transform".into(),
        label: "Transform".into(),
        enabled: reencodes,
        steps: vec![
            step(
                "normalize-color",
                "Normalize color buffers",
                "cleanup",
                reencodes,
                StepDefault::On,
                PipelineCostClass::Cheap,
                PipelineStepEffects {
                    pixels: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "drop-opaque-alpha",
                "Drop unused alpha",
                "cleanup",
                reencodes,
                StepDefault::On,
                PipelineCostClass::Cheap,
                PipelineStepEffects {
                    alpha: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "resize-max-width",
                "Downscale max width",
                "geometry",
                reencodes && options.max_width.is_some(),
                StepDefault::Off,
                PipelineCostClass::Medium,
                PipelineStepEffects {
                    dimensions: true,
                    pixels: true,
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "clean-scan-tones",
                "Clean scan tones",
                "cleanup",
                reencodes && options.clean_tones,
                StepDefault::Off,
                PipelineCostClass::Medium,
                PipelineStepEffects {
                    pixels: true,
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "reduce-moire",
                "Reduce moiré",
                "cleanup",
                reencodes && options.moire_reduction,
                StepDefault::Off,
                PipelineCostClass::Medium,
                PipelineStepEffects {
                    pixels: true,
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "enhance-color",
                color_enhance_label(options.color_enhance),
                "enhance",
                reencodes && options.color_enhance != ColorEnhanceMode::Off,
                StepDefault::Off,
                PipelineCostClass::Medium,
                PipelineStepEffects {
                    pixels: true,
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "sharpen",
                sharpen_label(options.sharpen),
                "enhance",
                reencodes && options.sharpen != SharpenMode::Off,
                StepDefault::Off,
                PipelineCostClass::Medium,
                PipelineStepEffects {
                    pixels: true,
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "auto-crop",
                "Crop page borders",
                "geometry",
                reencodes && options.auto_crop,
                StepDefault::Off,
                PipelineCostClass::Medium,
                PipelineStepEffects {
                    dimensions: true,
                    pixels: true,
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "eink-dither",
                "Dither for e-ink",
                "display",
                reencodes && options.eink_dither,
                StepDefault::Off,
                PipelineCostClass::Experimental,
                PipelineStepEffects {
                    pixels: true,
                    passthrough: true,
                    ..PipelineStepEffects::default()
                },
            ),
        ],
    }
}

fn encode_stage(options: &ConvertOptions) -> PipelineStage {
    let reencodes = reencodes(options);
    PipelineStage {
        id: "encode".into(),
        label: "Encode".into(),
        enabled: true,
        steps: vec![
            step(
                "strip-metadata",
                "Strip metadata through encode",
                "encode",
                reencodes,
                StepDefault::On,
                PipelineCostClass::Cheap,
                PipelineStepEffects {
                    metadata: true,
                    ..PipelineStepEffects::default()
                },
            ),
            step(
                "encode-output",
                encode_label(options),
                "encode",
                true,
                StepDefault::On,
                if options.image_format == ImageFormat::Avif {
                    PipelineCostClass::Expensive
                } else {
                    PipelineCostClass::Medium
                },
                PipelineStepEffects {
                    pixels: reencodes,
                    ..PipelineStepEffects::default()
                },
            ),
        ],
    }
}

fn reencodes(options: &ConvertOptions) -> bool {
    options.image_format != ImageFormat::Original
}

fn package_stage(options: &ConvertOptions) -> PipelineStage {
    PipelineStage {
        id: "package".into(),
        label: "Package".into(),
        enabled: true,
        steps: vec![step(
            "write-container",
            package_label(options),
            "package",
            true,
            StepDefault::On,
            PipelineCostClass::Medium,
            PipelineStepEffects::default(),
        )],
    }
}

/// Whether a step is switched on in the unmodified pipeline.
#[derive(Clone, Copy, PartialEq, Eq)]
enum StepDefault {
    On,
    Off,
}

fn step(
    id: &str,
    label: impl Into<String>,
    category: &str,
    enabled: bool,
    default: StepDefault,
    cost: PipelineCostClass,
    effects: PipelineStepEffects,
) -> PipelineStep {
    PipelineStep {
        id: id.into(),
        label: label.into(),
        category: category.into(),
        enabled,
        default_enabled: default == StepDefault::On,
        exclusive_group: None,
        conflicts: Vec::new(),
        effects,
        cost,
    }
}

fn encode_label(options: &ConvertOptions) -> String {
    match options.image_format {
        ImageFormat::Avif => format!(
            "Encode AVIF ({})",
            match options.quality_profile {
                QualityProfile::High => "high detail",
                QualityProfile::Balanced => "balanced",
                QualityProfile::Compact => "compact",
            }
        ),
        ImageFormat::Webp => "Encode WebP".into(),
        ImageFormat::Original => "Keep original files".into(),
    }
}

fn package_label(options: &ConvertOptions) -> &'static str {
    match options.output_format {
        OutputFormat::Cbz => "Write CBZ",
        OutputFormat::Epub => "Write EPUB",
        OutputFormat::Raw => "Write raw folder",
    }
}

fn color_enhance_label(mode: ColorEnhanceMode) -> &'static str {
    match mode {
        ColorEnhanceMode::Off => "Enhance color",
        ColorEnhanceMode::Mild => "Enhance color mildly",
        ColorEnhanceMode::Balanced => "Enhance color balanced",
        ColorEnhanceMode::Strong => "Enhance color strongly",
    }
}

fn sharpen_label(mode: SharpenMode) -> &'static str {
    match mode {
        SharpenMode::Off => "Sharpen",
        SharpenMode::Mild => "Sharpen mildly",
    }
}
