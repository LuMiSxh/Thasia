use super::{
    ConversionEvents, ConversionStats, ConvertError, ConvertResult, PackageSelection,
    convert_volume, duration_ms, resolve_edit_pages,
};
use crate::events::{
    ConversionEvent, ConversionPlanEvent, ConversionStatus, ConversionSummary, PlannedVolume,
    VolumeCompleteEvent, VolumeStartEvent, VolumeStatus,
};
use crate::state::{ConvState, ConvertOptions, VolumeEdit};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;
use thasia_core::prelude::{
    ParsedImage, VolumeNaming, VolumePlan, apply_naming, sanitize_filename_component,
};
use thasia_processor::EncodeOptions;
use thasia_source::LocalSource;

#[tracing::instrument(skip_all, err(level = tracing::Level::WARN))]
pub(crate) async fn run_conversion(
    options: ConvertOptions,
    edits: Vec<VolumeEdit>,
    state: &RwLock<ConvState>,
    events: &ConversionEvents,
) -> ConvertResult<ConversionSummary> {
    let start = Instant::now();
    let snapshot = conversion_state_snapshot(state)?;

    snapshot.cancel.store(false, Ordering::SeqCst);

    let scan_map: BTreeMap<u32, Vec<ParsedImage>> = snapshot.scan_result.into_iter().collect();
    let mut groups = Vec::with_capacity(edits.len());
    for edit in &edits {
        let pages = resolve_edit_pages(edit, &scan_map).await?;
        groups.push((edit.volume_num, pages));
    }
    if groups.is_empty() {
        return Err(ConvertError::EmptyPlan);
    }

    let plans = name_volumes(&options, groups);
    let total_volumes = plans.len() as u32;
    events.emit(ConversionEvent::Planned(ConversionPlanEvent {
        volumes: plans
            .iter()
            .map(|plan| PlannedVolume {
                volume_num: plan.volume_num,
                volume_name: plan.display_name.clone(),
                total_pages: plan.pages.len() as u32,
            })
            .collect(),
    }));

    let out_root = output_root(&options)?;
    tracing::info!(
        volumes = total_volumes,
        image_format = ?options.image_format,
        output_format = ?options.output_format,
        output = %out_root.display(),
        "conversion started"
    );
    let output_root_created = create_output_dir(&out_root).await?;

    let encode_opts = encode_options(&options);
    let package = PackageSelection::from(&options);

    let mut successful = 0u32;
    let mut failed = 0u32;
    let mut skipped = 0u32;
    let mut conversion_stats = ConversionStats::default();
    let mut outputs = Vec::new();
    let mut cancelled = false;

    for plan in plans {
        if snapshot.cancel.load(Ordering::SeqCst) {
            break;
        }

        let vol_num = plan.volume_num;
        events.emit(ConversionEvent::VolumeStarted(VolumeStartEvent {
            volume_num: vol_num,
            volume_name: plan.display_name.clone(),
            total_volumes,
        }));

        if options.skip_existing {
            let existing = planned_output(&options, &out_root, &plan.display_name)?;
            if output_exists(&existing).await {
                skipped += 1;
                tracing::info!(volume = vol_num, output = %existing.display(), "output exists, skipping volume");
                events.emit(ConversionEvent::VolumeCompleted(VolumeCompleteEvent {
                    volume_num: vol_num,
                    status: VolumeStatus::Skipped,
                    error: None,
                    output_path: Some(existing.to_string_lossy().into_owned()),
                }));
                continue;
            }
        }

        let result = convert_volume(
            plan,
            &out_root,
            &package,
            encode_opts,
            snapshot.source.clone(),
            snapshot.cancel.clone(),
            events,
        )
        .await;

        let (status, error, output_path) = match result {
            Ok(result) => {
                successful += 1;
                conversion_stats.merge(&result.stats);
                outputs.push(result.output.clone());
                (VolumeStatus::Completed, None, Some(result.output.path))
            }
            Err(ConvertError::Cancelled) => {
                cancelled = true;
                tracing::info!(volume = vol_num, "volume cancelled");
                (VolumeStatus::Cancelled, None, None)
            }
            Err(error) => {
                failed += 1;
                tracing::error!(volume = vol_num, %error, "volume failed");
                (VolumeStatus::Failed, Some(error.to_string()), None)
            }
        };

        events.emit(ConversionEvent::VolumeCompleted(VolumeCompleteEvent {
            volume_num: vol_num,
            status,
            error,
            output_path,
        }));
        if cancelled {
            break;
        }
    }

    if snapshot.cancel.load(Ordering::SeqCst) {
        cancelled = true;
    }
    let status = if cancelled {
        ConversionStatus::Cancelled
    } else if failed > 0 {
        ConversionStatus::CompletedWithFailures
    } else {
        ConversionStatus::Completed
    };

    tracing::info!(
        ?status,
        successful,
        failed,
        skipped,
        pages = conversion_stats.pages,
        input_bytes = conversion_stats.input_bytes,
        output_bytes = conversion_stats.output_bytes,
        elapsed_ms = duration_ms(start.elapsed()),
        "conversion finished"
    );

    if outputs.is_empty()
        && output_root_created
        && let Err(error) = tokio::fs::remove_dir(&out_root).await
        && error.kind() != std::io::ErrorKind::NotFound
    {
        tracing::debug!(path = %out_root.display(), %error, "could not remove empty conversion directory");
    }

    {
        let mut state = state.write()?;
        state.last_output_dir = (!outputs.is_empty() || skipped > 0).then(|| out_root.clone());
    }

    Ok(ConversionSummary {
        status,
        successful,
        failed,
        skipped,
        duration_secs: start.elapsed().as_secs_f64(),
        total_pages: conversion_stats.pages,
        input_bytes: conversion_stats.input_bytes,
        output_bytes: conversion_stats.output_bytes,
        passthrough_pages: conversion_stats.passthrough_pages,
        encoded_pages: conversion_stats.encoded_pages,
        fetch_ms: duration_ms(conversion_stats.fetch_time),
        decode_ms: duration_ms(conversion_stats.decode_time),
        transform_ms: duration_ms(conversion_stats.transform_time),
        encode_ms: duration_ms(conversion_stats.encode_time),
        outputs,
    })
}

fn name_volumes(options: &ConvertOptions, groups: Vec<(u32, Vec<ParsedImage>)>) -> Vec<VolumePlan> {
    let naming = VolumeNaming {
        name: &options.output_name,
        separator: &options.volume_separator,
        hide_single_volume: options.hide_single_volume,
    };
    apply_naming(groups, &naming)
}

fn planned_output(
    options: &ConvertOptions,
    out_root: &Path,
    display_name: &str,
) -> ConvertResult<PathBuf> {
    Ok(thasia_packager::output_path(
        options.output_format,
        out_root,
        display_name,
    )?)
}

async fn output_exists(path: &Path) -> bool {
    tokio::fs::try_exists(path).await.unwrap_or_else(|error| {
        tracing::debug!(path = %path.display(), %error, "could not check for an existing output");
        false
    })
}

/// Display names of the `volumes` whose output already exists at the destination.
pub(crate) async fn existing_outputs(
    options: &ConvertOptions,
    volumes: &[u32],
) -> ConvertResult<Vec<String>> {
    let out_root = output_root(options)?;
    let groups = volumes.iter().map(|&volume| (volume, Vec::new())).collect();
    let mut existing = Vec::new();
    for plan in name_volumes(options, groups) {
        if output_exists(&planned_output(options, &out_root, &plan.display_name)?).await {
            existing.push(plan.display_name);
        }
    }
    Ok(existing)
}

fn conversion_state_snapshot(state: &RwLock<ConvState>) -> ConvertResult<ConversionStateSnapshot> {
    let state = state.read()?;
    Ok(ConversionStateSnapshot {
        scan_result: state
            .scan_result
            .clone()
            .ok_or(ConvertError::MissingScanResult)?,
        source: state.source.clone().ok_or(ConvertError::MissingSource)?,
        cancel: state.cancel.clone(),
    })
}

fn output_root(options: &ConvertOptions) -> ConvertResult<PathBuf> {
    if options.create_directory {
        Ok(PathBuf::from(&options.output_dir)
            .join(sanitize_filename_component(&options.output_name)?))
    } else {
        Ok(PathBuf::from(&options.output_dir))
    }
}

async fn create_output_dir(path: &std::path::Path) -> ConvertResult<bool> {
    let existed =
        tokio::fs::try_exists(path)
            .await
            .map_err(|source| ConvertError::CreateOutputDir {
                path: path.to_path_buf(),
                source,
            })?;
    tokio::fs::create_dir_all(path)
        .await
        .map_err(|source| ConvertError::CreateOutputDir {
            path: path.to_path_buf(),
            source,
        })?;
    Ok(!existed)
}

fn encode_options(options: &ConvertOptions) -> EncodeOptions {
    EncodeOptions {
        format: options.image_format,
        quality_profile: options.quality_profile,
        force_reencode: options.force_reencode,
        transform: options.transform_options(),
    }
}

struct ConversionStateSnapshot {
    scan_result: Vec<(u32, Vec<ParsedImage>)>,
    source: Arc<LocalSource>,
    cancel: Arc<AtomicBool>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{PageEditEntry, PageEditSource};
    use thasia_core::prelude::{
        BundleMode, ChapterIdentifier, ColorEnhanceMode, Direction, DiscoveredImage, ImageFormat,
        OutputFormat, SharpenMode,
    };
    use tokio::sync::mpsc;

    fn options() -> ConvertOptions {
        ConvertOptions {
            output_dir: "/tmp/out".into(),
            output_name: "Series 01".into(),
            create_directory: true,
            image_format: ImageFormat::Avif,
            quality_profile: thasia_core::QualityProfile::High,
            max_width: Some(1920),
            force_reencode: true,
            clean_tones: true,
            color_enhance: ColorEnhanceMode::Balanced,
            sharpen: SharpenMode::Mild,
            auto_crop: true,
            crop_padding: 12,
            moire_reduction: true,
            eink_dither: false,
            split_double_page: true,
            output_format: OutputFormat::Cbz,
            direction: Direction::Ltr,
            bundle: BundleMode::Auto,
            volume_separator: " - ".into(),
            hide_single_volume: false,
            skip_existing: false,
        }
    }

    const PNG_1X1: [u8; 67] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    fn page(source: &Path, name: &str) -> ParsedImage {
        std::fs::write(source.join(name), PNG_1X1).unwrap();
        ParsedImage {
            source: DiscoveredImage {
                absolute_path: source.join(name),
                relative_path: name.into(),
            },
            identifier: ChapterIdentifier {
                volume: Some(1),
                chapter: None,
            },
            page_number: 0.0,
            is_cover: true,
        }
    }

    fn two_volume_state(source: &Path) -> RwLock<ConvState> {
        RwLock::new(ConvState {
            scan_result: Some(vec![
                (1, vec![page(source, "a.png")]),
                (2, vec![page(source, "b.png")]),
            ]),
            source: Some(Arc::new(LocalSource::new(source.to_path_buf()))),
            ..ConvState::default()
        })
    }

    fn whole_volume_edits() -> Vec<VolumeEdit> {
        [1, 2]
            .map(|volume_num| VolumeEdit {
                volume_num,
                pages: vec![PageEditEntry {
                    source: PageEditSource::Original {
                        page_index: 0,
                        source_volume_num: None,
                    },
                    excluded: false,
                }],
            })
            .into()
    }

    fn skip_options(output_dir: &Path, skip_existing: bool) -> ConvertOptions {
        ConvertOptions {
            output_dir: output_dir.to_string_lossy().into_owned(),
            create_directory: false,
            image_format: ImageFormat::Original,
            output_format: OutputFormat::Cbz,
            skip_existing,
            ..options()
        }
    }

    #[tokio::test]
    async fn skip_existing_leaves_finished_volumes_alone_and_converts_the_rest() {
        let (source, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let finished = out.path().join("Series 01 - 1.cbz");
        std::fs::write(&finished, b"previous").unwrap();
        let (sink, mut received) = mpsc::unbounded_channel();

        let summary = run_conversion(
            skip_options(out.path(), true),
            whole_volume_edits(),
            &two_volume_state(source.path()),
            &ConversionEvents::new(sink),
        )
        .await
        .unwrap();

        assert_eq!(std::fs::read(&finished).unwrap(), b"previous");
        assert_eq!(
            (summary.successful, summary.failed, summary.skipped),
            (1, 0, 1)
        );
        assert_eq!(summary.status, ConversionStatus::Completed);
        assert_eq!(summary.outputs.len(), 1);
        assert!(out.path().join("Series 01 - 2.cbz").exists());
        let mut statuses = Vec::new();
        while let Ok(event) = received.try_recv() {
            if let ConversionEvent::VolumeCompleted(done) = event {
                statuses.push((done.volume_num, done.status));
            }
        }
        assert_eq!(
            statuses,
            [(1, VolumeStatus::Skipped), (2, VolumeStatus::Completed)]
        );
    }

    #[tokio::test]
    async fn without_skip_existing_every_volume_is_rewritten() {
        let (source, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        let finished = out.path().join("Series 01 - 1.cbz");
        std::fs::write(&finished, b"previous").unwrap();
        let (sink, _received) = mpsc::unbounded_channel();

        let summary = run_conversion(
            skip_options(out.path(), false),
            whole_volume_edits(),
            &two_volume_state(source.path()),
            &ConversionEvents::new(sink),
        )
        .await
        .unwrap();

        assert_eq!((summary.successful, summary.skipped), (2, 0));
        assert_eq!(&std::fs::read(&finished).unwrap()[..2], b"PK");
    }

    #[tokio::test]
    async fn existing_outputs_names_the_volumes_already_on_disk() {
        let out = tempfile::tempdir().unwrap();
        std::fs::write(out.path().join("Series 01 - 2.cbz"), b"previous").unwrap();

        let existing = existing_outputs(&skip_options(out.path(), true), &[1, 2])
            .await
            .unwrap();

        assert_eq!(existing, ["Series 01 - 2"]);
    }

    #[test]
    fn output_root_creates_sanitized_child_directory() {
        let root = output_root(&options()).expect("valid output root");
        assert!(root.ends_with("Series 01"));
    }

    #[test]
    fn output_root_sanitizes_invalid_child_directory_characters() {
        let mut options = options();
        options.output_name = "Series: 01".into();
        let root = output_root(&options).expect("sanitized output root");
        assert!(root.ends_with("Series 01"));
    }

    #[test]
    fn output_root_uses_output_dir_directly_when_disabled() {
        let mut options = options();
        options.create_directory = false;
        let root = output_root(&options).expect("valid output root");
        assert_eq!(root, PathBuf::from("/tmp/out"));
    }

    #[test]
    fn encode_options_preserve_frontend_transform_contract() {
        let encode = encode_options(&options());
        assert_eq!(encode.format, ImageFormat::Avif);
        assert!(encode.force_reencode);
        assert_eq!(encode.transform.max_width, Some(1920));
        assert!(encode.transform.clean_tones);
        assert_eq!(encode.transform.color_enhance, ColorEnhanceMode::Balanced);
        assert_eq!(encode.transform.sharpen, SharpenMode::Mild);
        assert!(encode.transform.auto_crop);
        assert_eq!(encode.transform.crop_padding, 12);
        assert!(encode.transform.moire_reduction);
        assert!(!encode.transform.eink_dither);
        assert!(encode.transform.split_double_page);
    }
}
