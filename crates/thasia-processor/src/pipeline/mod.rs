mod encode;
#[cfg(test)]
pub(crate) use encode::decode_image;

use crate::{error::Result as ProcessorResult, retry::with_retries, transform::TransformOptions};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use thasia_core::prelude::{
    ImageFormat, ParsedImage, ProcessedImage, ProcessingStats, QualityProfile,
};
use thasia_source::prelude::{FetchedImage, Source};
use tokio::sync::mpsc;

#[derive(Debug, Clone, Copy)]
pub struct EncodeOptions {
    pub format: ImageFormat,
    pub quality_profile: QualityProfile,
    pub force_reencode: bool,
    pub transform: TransformOptions,
}

pub struct ProcessedBatch {
    pub source_index: u32,
    pub images: Vec<ProcessedImage>,
}

struct RawImage {
    source_index: u32,
    parsed: ParsedImage,
    bytes: FetchedImage,
    original_ext: String,
    fetch_duration: Duration,
}

struct EncodedImage {
    data: Vec<u8>,
    ext: String,
    width: u32,
    height: u32,
    stats: ProcessingStats,
}

/// Fetches asynchronously, then processes images on the Rayon pool. Each input
/// page produces one batch so split spreads stay ordered without distorting
/// source-page progress.
pub async fn start_pipeline_with_cancel<S: Source + 'static>(
    source: Arc<S>,
    parsed_rx: mpsc::Receiver<ParsedImage>,
    options: EncodeOptions,
    cancel: Arc<AtomicBool>,
) -> mpsc::Receiver<ProcessorResult<ProcessedBatch>> {
    start_pipeline_inner(source, parsed_rx, options, Some(cancel)).await
}

async fn start_pipeline_inner<S: Source + 'static>(
    source: Arc<S>,
    mut parsed_rx: mpsc::Receiver<ParsedImage>,
    options: EncodeOptions,
    cancel: Option<Arc<AtomicBool>>,
) -> mpsc::Receiver<ProcessorResult<ProcessedBatch>> {
    let (result_tx, result_rx) = mpsc::channel(64);

    let num_cores = std::thread::available_parallelism().map_or(4, std::num::NonZero::get);

    // Bounded channel: async fetch → sync Rayon encode.
    // Buffer = num_cores * 2 lets the fetch stage stay slightly ahead of encoding.
    let (raw_tx, raw_rx) = mpsc::channel::<RawImage>(num_cores * 2);

    // ── Stage 1: async fetch ──────────────────────────────────────────────────
    let fetch_concurrency = source.fetch_concurrency_hint();
    let fetch_sem = Arc::new(tokio::sync::Semaphore::new(fetch_concurrency));
    let cancel_fetch = cancel.clone();
    let result_tx_fetch = result_tx.clone();
    tokio::spawn(async move {
        while let Some(parsed) = parsed_rx.recv().await {
            if is_cancelled(&cancel_fetch) {
                break;
            }
            let Ok(permit) = fetch_sem.clone().acquire_owned().await else {
                break;
            };
            let source = source.clone();
            let raw_tx = raw_tx.clone();
            let result_tx = result_tx_fetch.clone();
            let cancel = cancel_fetch.clone();
            let source_index = parsed.page_number as u32;

            tokio::spawn(async move {
                let _permit = permit;
                if is_cancelled(&cancel) {
                    return;
                }
                let ext = parsed
                    .source
                    .absolute_path
                    .extension()
                    .and_then(|e| e.to_str())
                    .unwrap_or("jpg")
                    .to_lowercase();

                let label = || parsed.source.relative_path.clone();
                let fetch_start = Instant::now();
                match with_retries(&label(), || async {
                    source
                        .fetch(&parsed.source)
                        .await
                        .map_err(backoff::Error::transient)
                })
                .await
                {
                    Ok(bytes) => {
                        if is_cancelled(&cancel) {
                            return;
                        }
                        let _ = raw_tx
                            .send(RawImage {
                                source_index,
                                parsed,
                                bytes,
                                original_ext: ext,
                                fetch_duration: fetch_start.elapsed(),
                            })
                            .await;
                    }
                    Err(error) => {
                        let _ = result_tx
                            .send(Err(crate::ProcessorError::fetch(label(), error)))
                            .await;
                    }
                }
            });
        }
    });

    // ── Stage 2: Rayon encode ─────────────────────────────────────────────────
    let result_tx_enc = result_tx;
    let opts = options;
    let cancel_encode = cancel;
    std::thread::spawn(move || {
        let mut raw_rx = raw_rx;

        // Counting semaphore via sync_channel: N tokens pre-filled, take one
        // before spawning, return one after encoding to avoid accumulating huge
        // byte buffers when the result consumer is slow.
        let max_in_flight = encode_in_flight_limit(num_cores);
        let (slot_tx, slot_rx) = std::sync::mpsc::sync_channel::<()>(max_in_flight);
        for _ in 0..max_in_flight {
            let _ = slot_tx.send(());
        }

        rayon::scope(move |s| {
            while let Some(raw) = raw_rx.blocking_recv() {
                if is_cancelled(&cancel_encode) {
                    break;
                }
                if slot_rx.recv().is_err() {
                    break;
                }
                let result_tx = result_tx_enc.clone();
                let slot_tx = slot_tx.clone();
                let cancel = cancel_encode.clone();
                s.spawn(move |_| {
                    if is_cancelled(&cancel) {
                        let _ = slot_tx.send(());
                        return;
                    }
                    let source_index = raw.source_index;
                    let result = encode::encode_images(raw, opts);
                    if let Ok(batch) = &result {
                        tracing::trace!(source_index, images = batch.images.len(), "page encoded");
                    }
                    let _ = slot_tx.send(());
                    let _ = result_tx.blocking_send(result);
                });
            }
        });
    });

    result_rx
}

#[inline]
fn is_cancelled(cancel: &Option<Arc<AtomicBool>>) -> bool {
    cancel.as_ref().is_some_and(|c| c.load(Ordering::Relaxed))
}

fn duration_ms(duration: Duration) -> f64 {
    duration.as_secs_f64() * 1000.0
}

fn can_passthrough(original_ext: &str, opts: EncodeOptions) -> bool {
    if opts.force_reencode || opts.transform.disables_passthrough() {
        return false;
    }
    normalize_ext(original_ext) == target_extension(opts.format)
}

fn target_extension(format: ImageFormat) -> &'static str {
    match format {
        ImageFormat::Avif => "avif",
        ImageFormat::Webp => "webp",
        ImageFormat::Original => "",
    }
}

fn normalize_ext(ext: &str) -> &str {
    match ext.trim_start_matches('.').to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => "jpg",
        "avif" => "avif",
        "webp" => "webp",
        "png" => "png",
        _ => "",
    }
}

fn image_dimensions_best_effort(bytes: &[u8]) -> (u32, u32) {
    image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()
        .and_then(|reader| reader.into_dimensions().ok())
        .unwrap_or((0, 0))
}

fn encode_in_flight_limit(num_cores: usize) -> usize {
    num_cores.saturating_mul(4).max(1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Cursor;
    use std::path::PathBuf;
    use thasia_core::prelude::{
        ChapterIdentifier, ColorEnhanceMode, Direction, DiscoveredImage, SharpenMode,
    };

    fn encode_options(format: ImageFormat) -> EncodeOptions {
        EncodeOptions {
            format,
            quality_profile: QualityProfile::High,
            force_reencode: false,
            transform: TransformOptions::default(),
        }
    }

    #[test]
    fn passthrough_same_target_format_when_not_forced() {
        let opts = encode_options(ImageFormat::Avif);
        assert!(can_passthrough("avif", opts));
    }

    #[test]
    fn force_reencode_disables_passthrough() {
        let opts = EncodeOptions {
            force_reencode: true,
            ..encode_options(ImageFormat::Avif)
        };
        assert!(!can_passthrough("avif", opts));
    }

    #[test]
    fn resize_disables_passthrough() {
        let opts = EncodeOptions {
            transform: TransformOptions {
                max_width: Some(1920),
                ..TransformOptions::default()
            },
            ..encode_options(ImageFormat::Webp)
        };
        assert!(!can_passthrough("webp", opts));
    }

    #[test]
    fn cleanup_disables_passthrough() {
        let opts = EncodeOptions {
            transform: TransformOptions {
                clean_tones: true,
                ..TransformOptions::default()
            },
            ..encode_options(ImageFormat::Avif)
        };
        assert!(!can_passthrough("avif", opts));
    }

    #[test]
    fn color_enhance_disables_passthrough() {
        let opts = EncodeOptions {
            transform: TransformOptions {
                color_enhance: ColorEnhanceMode::Mild,
                ..TransformOptions::default()
            },
            ..encode_options(ImageFormat::Avif)
        };
        assert!(!can_passthrough("avif", opts));
    }

    #[test]
    fn sharpen_disables_passthrough() {
        let opts = EncodeOptions {
            transform: TransformOptions {
                sharpen: SharpenMode::Mild,
                ..TransformOptions::default()
            },
            ..encode_options(ImageFormat::Webp)
        };
        assert!(!can_passthrough("webp", opts));
    }

    #[test]
    fn transform_options_identify_passthrough_compatibility() {
        assert!(!TransformOptions::default().disables_passthrough());
        assert!(
            TransformOptions {
                sharpen: SharpenMode::Mild,
                ..TransformOptions::default()
            }
            .disables_passthrough()
        );
    }

    #[test]
    fn in_flight_limit_scales_with_cores() {
        assert_eq!(encode_in_flight_limit(1), 4);
        assert_eq!(encode_in_flight_limit(4), 16);
    }

    #[test]
    fn in_flight_limit_never_zero() {
        assert_eq!(encode_in_flight_limit(0), 1);
    }

    #[test]
    fn split_page_is_returned_as_one_ordered_batch() {
        let image = image::RgbImage::from_fn(240, 100, |x, _| {
            if x < 120 {
                image::Rgb([255, 0, 0])
            } else {
                image::Rgb([0, 0, 255])
            }
        });
        let mut bytes = Cursor::new(Vec::new());
        image::DynamicImage::ImageRgb8(image)
            .write_to(&mut bytes, image::ImageFormat::Png)
            .unwrap();
        let raw = RawImage {
            source_index: 7,
            parsed: ParsedImage {
                source: DiscoveredImage {
                    absolute_path: PathBuf::from("spread.png"),
                    relative_path: "spread.png".into(),
                },
                identifier: ChapterIdentifier {
                    volume: Some(1),
                    chapter: Some(1.0),
                },
                page_number: 7.0,
                is_cover: true,
            },
            bytes: FetchedImage::Vec(bytes.into_inner()),
            original_ext: "png".into(),
            fetch_duration: Duration::from_millis(4),
        };
        let options = EncodeOptions {
            transform: TransformOptions {
                split_double_page: true,
                direction: Direction::Ltr,
                ..TransformOptions::default()
            },
            ..encode_options(ImageFormat::Webp)
        };

        let batch = encode::encode_images(raw, options).unwrap();

        assert_eq!(batch.source_index, 7);
        assert_eq!(batch.images.len(), 2);
        assert!(batch.images[0].parsed_data.is_cover);
        assert!(!batch.images[1].parsed_data.is_cover);
        assert!(batch.images[0].stats.input_bytes > 0);
        assert_eq!(batch.images[1].stats.input_bytes, 0);
    }
}
