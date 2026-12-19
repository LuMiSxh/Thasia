use super::{
    ConversionEvents, ConversionStats, ConvertError, ConvertResult, PackageSelection,
    convert_volume, duration_ms, resolve_edit_pages,
};
use crate::events::{
    ConversionEvent, ConversionStatus, ConversionSummary, VolumeCompleteEvent, VolumeStartEvent,
    VolumeStatus,
};
use crate::state::{ConvState, ConvertOptions, VolumeEdit};
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Instant;
use thasia_core::prelude::{ParsedImage, VolumeNaming, apply_naming, sanitize_filename_component};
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

    let naming = VolumeNaming {
        name: &options.output_name,
        separator: &options.volume_separator,
        hide_single_volume: options.hide_single_volume,
    };
    let plans = apply_naming(groups, &naming);
    let total_volumes = plans.len() as u32;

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

        let result = convert_volume(
            plan,
            &out_root,
            package,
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
        state.last_output_dir = (!outputs.is_empty()).then(|| out_root.clone());
    }

    Ok(ConversionSummary {
        status,
        successful,
        failed,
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
    use thasia_core::prelude::{
        BundleMode, ColorEnhanceMode, Direction, ImageFormat, OutputFormat, SharpenMode,
    };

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
        }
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
