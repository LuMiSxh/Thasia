use super::{ConversionEvents, ConvertError, ConvertResult};
use crate::events::{ConversionEvent, ConversionOutput, ImageProgressEvent};
use crate::state::ConvertOptions;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use thasia_core::prelude::{BundleMode, Direction, OutputFormat, ProcessedImage, VolumePlan};
use thasia_packager::{CbzGenerator, ComicMetadata, EpubGenerator, Generator, RawGenerator};
use thasia_processor::{EncodeOptions, start_pipeline_with_cancel};
use thasia_source::LocalSource;

#[derive(Debug, Default, Clone)]
pub(crate) struct ConversionStats {
    pub(crate) pages: u32,
    pub(crate) input_bytes: u64,
    pub(crate) output_bytes: u64,
    pub(crate) passthrough_pages: u32,
    pub(crate) encoded_pages: u32,
    pub(crate) fetch_time: Duration,
    pub(crate) decode_time: Duration,
    pub(crate) transform_time: Duration,
    pub(crate) encode_time: Duration,
}

#[derive(Debug, Clone)]
pub(crate) struct VolumeConversionResult {
    pub(crate) stats: ConversionStats,
    pub(crate) output: ConversionOutput,
}

#[derive(Debug, Clone)]
pub(crate) struct PackageSelection {
    output_format: OutputFormat,
    direction: Direction,
    bundle: BundleMode,
    series: String,
}

impl From<&ConvertOptions> for PackageSelection {
    fn from(options: &ConvertOptions) -> Self {
        Self {
            output_format: options.output_format,
            direction: options.direction,
            bundle: options.bundle,
            series: series_title(&options.output_name),
        }
    }
}

/// The series name for ComicInfo: the output name without a trailing volume
/// marker such as `v01`, `Vol. 1` or `Volume 01`, which `<Volume>` already carries.
fn series_title(output_name: &str) -> String {
    const SEPARATORS: &[char] = &[' ', '.', '_', '-'];
    let name = output_name.trim();
    let without_number = name.trim_end_matches(|c: char| c.is_ascii_digit());
    if without_number.len() == name.len() {
        return name.to_string();
    }
    let marker_end = without_number.trim_end_matches(SEPARATORS);
    let lower = marker_end.to_ascii_lowercase();
    let Some(marker) = ["volume", "vol", "v"]
        .into_iter()
        .find(|marker| lower.ends_with(marker))
    else {
        return name.to_string();
    };
    let title = &marker_end[..marker_end.len() - marker.len()];
    let standalone = title.is_empty() || title.ends_with(SEPARATORS);
    let title = title.trim_end_matches(SEPARATORS);
    if standalone && !title.is_empty() {
        title.to_string()
    } else {
        name.to_string()
    }
}

impl ConversionStats {
    fn add_image(&mut self, img: &ProcessedImage) {
        self.pages += 1;
        self.input_bytes += img.stats.input_bytes;
        self.output_bytes += img.stats.output_bytes;
        if img.stats.passthrough {
            self.passthrough_pages += 1;
        } else {
            self.encoded_pages += 1;
        }
        self.fetch_time += duration_from_ms(img.stats.fetch_ms);
        self.decode_time += duration_from_ms(img.stats.decode_ms);
        self.transform_time += duration_from_ms(img.stats.transform_ms);
        self.encode_time += duration_from_ms(img.stats.encode_ms);
    }

    pub(crate) fn merge(&mut self, other: &Self) {
        self.pages += other.pages;
        self.input_bytes += other.input_bytes;
        self.output_bytes += other.output_bytes;
        self.passthrough_pages += other.passthrough_pages;
        self.encoded_pages += other.encoded_pages;
        self.fetch_time += other.fetch_time;
        self.decode_time += other.decode_time;
        self.transform_time += other.transform_time;
        self.encode_time += other.encode_time;
    }
}

#[tracing::instrument(name = "volume", skip_all, fields(volume = plan.volume_num))]
pub(crate) async fn convert_volume(
    plan: VolumePlan,
    out_root: &Path,
    package: &PackageSelection,
    encode_opts: EncodeOptions,
    source: Arc<LocalSource>,
    cancel: Arc<AtomicBool>,
    events: &ConversionEvents,
) -> ConvertResult<VolumeConversionResult> {
    let started = Instant::now();
    let vol_num = plan.volume_num;
    let total = plan.pages.len() as u32;
    let display_name = plan.display_name;
    let mut stats = ConversionStats::default();
    tracing::info!(name = %display_name, pages = total, "volume started");

    let (tx_parsed, rx_parsed) = tokio::sync::mpsc::channel(256);
    let mut pages = plan.pages;
    for (i, page) in pages.iter_mut().enumerate() {
        page.page_number = i as f32;
    }
    tokio::spawn(async move {
        for parsed in pages {
            if tx_parsed.send(parsed).await.is_err() {
                break;
            }
        }
    });

    let mut rx_processed =
        start_pipeline_with_cancel(source, rx_parsed, encode_opts, cancel.clone()).await;
    let mut pkg = package_generator(package, vol_num);

    pkg.init(out_root, &display_name).await?;
    let output_path = pkg.output_path().ok_or(ConvertError::MissingOutputPath)?;

    let mut pending = BTreeMap::new();
    let mut next_source = 0u32;
    let mut next_output_page = 0u32;
    let mut current = 0u32;
    loop {
        let result = tokio::select! {
            result = rx_processed.recv() => result,
            () = cancelled(&cancel) => return Err(ConvertError::Cancelled),
        };
        let Some(result) = result else { break };
        if cancel.load(Ordering::SeqCst) {
            return Err(ConvertError::Cancelled);
        }
        let batch = result?;
        current += 1;
        for image in &batch.images {
            stats.add_image(image);
        }
        emit_image_progress(events, vol_num, current, total, started.elapsed(), &stats);
        pending.insert(batch.source_index, batch.images);
        while let Some(images) = pending.remove(&next_source) {
            for mut image in images {
                image.parsed_data.page_number = next_output_page as f32;
                pkg.add_page(image).await?;
                next_output_page += 1;
            }
            next_source += 1;
        }
    }
    if cancel.load(Ordering::SeqCst) {
        return Err(ConvertError::Cancelled);
    }
    if current != total {
        return Err(ConvertError::IncompleteVolume {
            volume_num: vol_num,
            expected: total,
            actual: current,
        });
    }

    pkg.finalize().await?;
    tracing::info!(
        pages = stats.pages,
        passthrough_pages = stats.passthrough_pages,
        encoded_pages = stats.encoded_pages,
        input_bytes = stats.input_bytes,
        output_bytes = stats.output_bytes,
        elapsed_ms = duration_ms(started.elapsed()),
        output = %output_path.display(),
        "volume finished"
    );
    Ok(VolumeConversionResult {
        stats,
        output: ConversionOutput {
            volume_num: vol_num,
            volume_name: display_name,
            path: output_path.to_string_lossy().into_owned(),
        },
    })
}

/// Resolves once `cancel` is set. The token is a plain flag shared with
/// synchronous workers, so it is polled rather than awaited.
async fn cancelled(cancel: &AtomicBool) {
    const POLL: Duration = Duration::from_millis(50);
    while !cancel.load(Ordering::SeqCst) {
        tokio::time::sleep(POLL).await;
    }
}

pub(crate) fn duration_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn package_generator(package: &PackageSelection, volume_num: u32) -> Generator {
    match package.output_format {
        OutputFormat::Cbz => Generator::Cbz(CbzGenerator::new().with_metadata(ComicMetadata {
            series: Some(package.series.clone()).filter(|series| !series.is_empty()),
            volume: (package.bundle == BundleMode::Auto).then_some(volume_num),
            direction: package.direction,
        })),
        OutputFormat::Epub => {
            Generator::Epub(EpubGenerator::new().with_direction(package.direction))
        }
        OutputFormat::Raw => Generator::Raw(RawGenerator::new()),
    }
}

fn emit_image_progress(
    events: &ConversionEvents,
    volume_num: u32,
    current: u32,
    total: u32,
    elapsed: Duration,
    stats: &ConversionStats,
) {
    let pages_per_sec = f64::from(current) / elapsed.as_secs_f64().max(0.001);
    events.emit(ConversionEvent::ImageProgress(ImageProgressEvent {
        volume_num,
        current,
        elapsed_secs: elapsed.as_secs_f64(),
        pages_per_sec,
        estimated_remaining_secs: estimated_remaining(elapsed, current, total),
        input_bytes: stats.input_bytes,
        output_bytes: stats.output_bytes,
        passthrough_pages: stats.passthrough_pages,
        encoded_pages: stats.encoded_pages,
        fetch_ms: duration_ms(stats.fetch_time),
        decode_ms: duration_ms(stats.decode_time),
        transform_ms: duration_ms(stats.transform_time),
        encode_ms: duration_ms(stats.encode_time),
    }));
}

fn duration_from_ms(ms: f64) -> Duration {
    Duration::from_secs_f64((ms / 1000.0).max(0.0))
}

fn estimated_remaining(elapsed: Duration, current: u32, total: u32) -> Option<f64> {
    if current == 0 || total <= current {
        return None;
    }
    let pages_per_sec = f64::from(current) / elapsed.as_secs_f64().max(0.001);
    Some(f64::from(total - current) / pages_per_sec)
}

#[cfg(test)]
mod tests {
    use super::*;
    use thasia_core::prelude::{ChapterIdentifier, DiscoveredImage, ImageFormat, ParsedImage};
    use thasia_processor::EncodeOptions;
    use tokio::sync::mpsc;

    const PNG_1X1: [u8; 67] = [
        0x89, 0x50, 0x4E, 0x47, 0x0D, 0x0A, 0x1A, 0x0A, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x48, 0x44,
        0x52, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x01, 0x08, 0x06, 0x00, 0x00, 0x00, 0x1F,
        0x15, 0xC4, 0x89, 0x00, 0x00, 0x00, 0x0D, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9C, 0x63, 0x00,
        0x01, 0x00, 0x00, 0x05, 0x00, 0x01, 0x0D, 0x0A, 0x2D, 0xB4, 0x00, 0x00, 0x00, 0x00, 0x49,
        0x45, 0x4E, 0x44, 0xAE, 0x42, 0x60, 0x82,
    ];

    fn parsed(path: std::path::PathBuf) -> ParsedImage {
        ParsedImage {
            source: DiscoveredImage {
                relative_path: path.file_name().unwrap().to_string_lossy().into_owned(),
                absolute_path: path,
            },
            identifier: ChapterIdentifier {
                volume: Some(1),
                chapter: None,
            },
            page_number: 0.0,
            is_cover: false,
        }
    }

    #[test]
    fn series_title_drops_the_trailing_volume_marker() {
        let cases = [
            ("Title v01", "Title"),
            ("Title - Vol. 1", "Title"),
            ("Title Volume 01", "Title"),
            ("Title_V2", "Title"),
            ("Title", "Title"),
            ("Dev 01", "Dev 01"),
            ("Title 2", "Title 2"),
            ("v01", "v01"),
        ];
        for (name, series) in cases {
            assert_eq!(series_title(name), series, "{name}");
        }
    }

    fn package() -> PackageSelection {
        PackageSelection {
            output_format: OutputFormat::Cbz,
            direction: Direction::Ltr,
            bundle: BundleMode::Auto,
            series: "Series".into(),
        }
    }

    fn encode_opts() -> EncodeOptions {
        EncodeOptions {
            format: ImageFormat::Original,
            quality_profile: thasia_core::QualityProfile::High,
            force_reencode: false,
            transform: Default::default(),
        }
    }

    /// Page 1 converts; page 2 is missing, so its fetch sits in retry back-off
    /// and the volume can only end early through the cancel flag.
    #[tokio::test]
    async fn cancel_ends_the_volume_while_a_page_is_still_pending_and_leaves_no_staging_file() {
        let (source, out) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
        std::fs::write(source.path().join("a.png"), PNG_1X1).unwrap();
        let plan = VolumePlan {
            volume_num: 1,
            display_name: "Series - 1".into(),
            pages: vec![
                parsed(source.path().join("a.png")),
                parsed(source.path().join("missing.png")),
            ],
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let (sink, mut received) = mpsc::unbounded_channel();
        let stop_after_first_page = {
            let cancel = cancel.clone();
            async move {
                while let Some(event) = received.recv().await {
                    if matches!(event, ConversionEvent::ImageProgress(_)) {
                        cancel.store(true, Ordering::SeqCst);
                        return;
                    }
                }
            }
        };
        let events = ConversionEvents::new(sink);
        let package = package();
        let convert = convert_volume(
            plan,
            out.path(),
            &package,
            encode_opts(),
            Arc::new(LocalSource::new(source.path().to_path_buf())),
            cancel,
            &events,
        );

        let (result, ()) = tokio::time::timeout(Duration::from_secs(5), async {
            tokio::join!(convert, stop_after_first_page)
        })
        .await
        .expect("cancel must not wait for the pending page");

        assert!(matches!(result, Err(ConvertError::Cancelled)));
        assert_eq!(std::fs::read_dir(out.path()).unwrap().count(), 0);
    }
}
