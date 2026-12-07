//! AVIF encoding with 5-tier adaptive quality tuning.
//! Ported from the Palaxy project.

use super::constants::*;
use super::grayscale::ImageTone;
use crate::{ProcessorError, Result};
use thasia_core::QualityProfile;
use tracing::trace;

fn auto_tune_avif(
    img: &image::DynamicImage,
    tone: ImageTone,
    profile: QualityProfile,
) -> (f32, u8) {
    let pixels = img.width() as u64 * img.height() as u64;
    avif_settings_for_pixels(pixels, tone, profile)
}

fn avif_settings_for_pixels(pixels: u64, tone: ImageTone, profile: QualityProfile) -> (f32, u8) {
    let tier = if pixels < AVIF_TINY_THRESHOLD {
        0
    } else if pixels < AVIF_SMALL_THRESHOLD {
        1
    } else if pixels < AVIF_MEDIUM_THRESHOLD {
        2
    } else if pixels < AVIF_LARGE_THRESHOLD {
        3
    } else {
        4
    };
    let (qualities, speeds) = match profile {
        QualityProfile::High => (
            [
                AVIF_QUALITY_TINY,
                AVIF_QUALITY_SMALL,
                AVIF_QUALITY_MEDIUM,
                AVIF_QUALITY_LARGE,
                AVIF_QUALITY_HUGE,
            ],
            [
                AVIF_SPEED_TINY,
                AVIF_SPEED_SMALL,
                AVIF_SPEED_MEDIUM,
                AVIF_SPEED_LARGE,
                AVIF_SPEED_HUGE,
            ],
        ),
        QualityProfile::Balanced => (
            [
                AVIF_BALANCED_QUALITY_TINY,
                AVIF_BALANCED_QUALITY_SMALL,
                AVIF_BALANCED_QUALITY_MEDIUM,
                AVIF_BALANCED_QUALITY_LARGE,
                AVIF_BALANCED_QUALITY_HUGE,
            ],
            [
                AVIF_BALANCED_SPEED_TINY,
                AVIF_BALANCED_SPEED_SMALL,
                AVIF_BALANCED_SPEED_MEDIUM,
                AVIF_BALANCED_SPEED_LARGE,
                AVIF_BALANCED_SPEED_HUGE,
            ],
        ),
        QualityProfile::Compact => (
            [
                AVIF_COMPACT_QUALITY_TINY,
                AVIF_COMPACT_QUALITY_SMALL,
                AVIF_COMPACT_QUALITY_MEDIUM,
                AVIF_COMPACT_QUALITY_LARGE,
                AVIF_COMPACT_QUALITY_HUGE,
            ],
            [
                AVIF_COMPACT_SPEED_TINY,
                AVIF_COMPACT_SPEED_SMALL,
                AVIF_COMPACT_SPEED_MEDIUM,
                AVIF_COMPACT_SPEED_LARGE,
                AVIF_COMPACT_SPEED_HUGE,
            ],
        ),
    };
    let mut quality = qualities[tier];
    let mut speed = speeds[tier];

    if tone != ImageTone::Color {
        speed = speed.saturating_sub(1).max(AVIF_MIN_SPEED);
        let reduction = if tone == ImageTone::LineArt {
            AVIF_GRAYSCALE_QUALITY_REDUCTION + AVIF_LINE_ART_EXTRA_QUALITY_REDUCTION
        } else {
            AVIF_GRAYSCALE_QUALITY_REDUCTION
        };
        quality = (quality - reduction).max(AVIF_MIN_QUALITY);
    }

    (quality, speed)
}

pub(crate) fn convert_to_avif(
    img: &image::DynamicImage,
    tone: ImageTone,
    profile: QualityProfile,
) -> Result<Vec<u8>> {
    let width = img.width() as usize;
    let height = img.height() as usize;
    let (quality, speed) = auto_tune_avif(img, tone, profile);
    let alpha_quality = match profile {
        QualityProfile::High => AVIF_ALPHA_QUALITY_HIGH,
        QualityProfile::Balanced => AVIF_ALPHA_QUALITY_BALANCED,
        QualityProfile::Compact => AVIF_ALPHA_QUALITY_COMPACT,
    };

    trace!(
        "AVIF encode: {}x{} quality={} speed={} tone={:?}",
        width, height, quality, speed, tone
    );

    // Single thread per encode: rayon handles parallelism across images.
    let encoder = ravif::Encoder::new()
        .with_quality(quality)
        .with_speed(speed)
        .with_alpha_quality(alpha_quality)
        .with_num_threads(Some(1));

    if img.color().has_alpha() {
        encode_rgba(&encoder, img, width, height)
    } else if tone != ImageTone::Color {
        encode_gray(&encoder, img, width, height)
    } else {
        encode_color(&encoder, img, width, height)
    }
}

/// Grayscale path: feeds luma as Y with neutral chroma (Cb=Cr=128).
/// The constant chroma planes compress to near-zero, yielding much smaller files.
fn encode_gray(
    encoder: &ravif::Encoder,
    img: &image::DynamicImage,
    width: usize,
    height: usize,
) -> Result<Vec<u8>> {
    // Fast path: avoid allocating a luma buffer for RGB/RGBA images — use the
    // red channel as Y (exact for R=G=B grayscale; negligible error otherwise).
    if let Some(rgb) = img.as_rgb8() {
        let planes = rgb
            .as_raw()
            .as_chunks::<3>()
            .0
            .iter()
            .map(|p| [p[0], 128u8, 128u8]);
        return encoder
            .encode_raw_planes_8_bit(
                width,
                height,
                planes,
                None::<[u8; 0]>,
                rav1e::prelude::PixelRange::Full,
                ravif::MatrixCoefficients::BT601,
            )
            .map(|e| e.avif_file)
            .map_err(ProcessorError::avif_encode);
    }

    let luma = img.to_luma8();
    let planes = luma.as_raw().iter().map(|&y| [y, 128u8, 128u8]);

    let encoded = encoder
        .encode_raw_planes_8_bit(
            width,
            height,
            planes,
            None::<[u8; 0]>,
            rav1e::prelude::PixelRange::Full,
            ravif::MatrixCoefficients::BT601,
        )
        .map_err(ProcessorError::avif_encode)?;

    Ok(encoded.avif_file)
}

fn encode_color(
    encoder: &ravif::Encoder,
    img: &image::DynamicImage,
    width: usize,
    height: usize,
) -> Result<Vec<u8>> {
    use ravif::{Img, RGB8};

    let rgb_cow = if let Some(r) = img.as_rgb8() {
        std::borrow::Cow::Borrowed(r)
    } else {
        std::borrow::Cow::Owned(img.to_rgb8())
    };

    // image::Rgb<u8> and rgb::RGB8 are both tightly packed three-byte pixels.
    let rgb_slice: &[RGB8] = unsafe {
        std::slice::from_raw_parts(rgb_cow.as_raw().as_ptr() as *const RGB8, width * height)
    };

    let encoded = encoder
        .encode_rgb(Img::new(rgb_slice, width, height))
        .map_err(ProcessorError::avif_encode)?;

    Ok(encoded.avif_file)
}

fn encode_rgba(
    encoder: &ravif::Encoder,
    img: &image::DynamicImage,
    width: usize,
    height: usize,
) -> Result<Vec<u8>> {
    use ravif::{Img, RGBA8};

    let rgba = img.to_rgba8();
    // image::Rgba<u8> and rgb::RGBA8 are both tightly packed four-byte pixels.
    let pixels: &[RGBA8] = unsafe {
        std::slice::from_raw_parts(rgba.as_raw().as_ptr() as *const RGBA8, width * height)
    };
    encoder
        .encode_rgba(Img::new(pixels, width, height))
        .map(|encoded| encoded.avif_file)
        .map_err(ProcessorError::avif_encode)
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::{DynamicImage, ImageBuffer, Rgb};

    #[test]
    fn test_auto_tune_quality_tiers() {
        // 100x100 = 10_000 pixels → tiny tier
        let tiny = ImageBuffer::from_fn(100, 100, |_, _| Rgb([128u8, 128u8, 128u8]));
        let (q, s) = auto_tune_avif(
            &DynamicImage::ImageRgb8(tiny),
            ImageTone::Color,
            QualityProfile::High,
        );
        assert_eq!(q, AVIF_QUALITY_TINY);
        assert_eq!(s, AVIF_SPEED_TINY);

        // 1200x1200 = 1_440_000 pixels → medium tier
        let medium = ImageBuffer::from_fn(1200, 1200, |_, _| Rgb([128u8, 128u8, 128u8]));
        let (q, _) = auto_tune_avif(
            &DynamicImage::ImageRgb8(medium),
            ImageTone::Color,
            QualityProfile::High,
        );
        assert_eq!(q, AVIF_QUALITY_MEDIUM);
    }

    #[test]
    fn test_grayscale_reduces_quality() {
        let img = ImageBuffer::from_fn(100, 100, |_, _| Rgb([128u8, 128u8, 128u8]));
        let (q_color, _) = auto_tune_avif(
            &DynamicImage::ImageRgb8(img.clone()),
            ImageTone::Color,
            QualityProfile::High,
        );
        let (q_gray, _) = auto_tune_avif(
            &DynamicImage::ImageRgb8(img),
            ImageTone::Grayscale,
            QualityProfile::High,
        );
        assert!(q_gray < q_color);
    }

    #[test]
    fn test_large_grayscale_and_line_art_keep_aggressive_settings() {
        let (gray_quality, gray_speed) = avif_settings_for_pixels(
            AVIF_LARGE_THRESHOLD,
            ImageTone::Grayscale,
            QualityProfile::High,
        );
        let (line_quality, line_speed) = avif_settings_for_pixels(
            AVIF_LARGE_THRESHOLD,
            ImageTone::LineArt,
            QualityProfile::High,
        );

        assert_eq!(
            gray_quality,
            AVIF_QUALITY_HUGE - AVIF_GRAYSCALE_QUALITY_REDUCTION
        );
        assert_eq!(
            line_quality,
            AVIF_QUALITY_HUGE
                - AVIF_GRAYSCALE_QUALITY_REDUCTION
                - AVIF_LINE_ART_EXTRA_QUALITY_REDUCTION
        );
        assert_eq!(gray_speed, AVIF_MIN_SPEED);
        assert_eq!(line_speed, AVIF_MIN_SPEED);
    }

    #[test]
    fn high_profile_preserves_more_detail_than_compact() {
        let image = ImageBuffer::from_fn(384, 384, |x, y| {
            let checker = if (x / 8 + y / 8) % 2 == 0 { 36 } else { 214 };
            Rgb([
                checker,
                ((x * 17 + y * 7) % 256) as u8,
                ((x * 3 + y * 19) % 256) as u8,
            ])
        });
        let dynamic = DynamicImage::ImageRgb8(image);
        let high_bytes = convert_to_avif(&dynamic, ImageTone::Color, QualityProfile::High).unwrap();
        let compact_bytes =
            convert_to_avif(&dynamic, ImageTone::Color, QualityProfile::Compact).unwrap();
        let high = crate::pipeline::decode_image(&high_bytes, "avif")
            .unwrap()
            .to_rgb8();
        let compact = crate::pipeline::decode_image(&compact_bytes, "avif")
            .unwrap()
            .to_rgb8();
        let original = dynamic.to_rgb8();
        let error = |decoded: &image::RgbImage| {
            original
                .as_raw()
                .iter()
                .zip(decoded.as_raw())
                .map(|(expected, actual)| {
                    let delta = f64::from(*expected) - f64::from(*actual);
                    delta * delta
                })
                .sum::<f64>()
        };
        assert!(
            error(&high) < error(&compact),
            "high quality should have less reconstruction error"
        );
        assert!(high_bytes.len() > compact_bytes.len());
    }

    #[test]
    fn rgba_grayscale_encoding_succeeds() {
        use image::Rgba;
        let img = ImageBuffer::from_fn(100, 100, |_, _| Rgba([128u8, 128u8, 128u8, 255u8]));
        let dyn_img = DynamicImage::ImageRgba8(img);
        let result = convert_to_avif(&dyn_img, ImageTone::Grayscale, QualityProfile::High);
        assert!(result.is_ok());
        assert!(!result.unwrap().is_empty());
    }

    #[test]
    fn transparent_alpha_is_preserved() {
        use image::Rgba;
        let image = ImageBuffer::from_fn(64, 64, |x, _| {
            let alpha = if x < 16 {
                0
            } else if x < 48 {
                128
            } else {
                255
            };
            Rgba([80, 120, 200, alpha])
        });
        let encoded = convert_to_avif(
            &DynamicImage::ImageRgba8(image),
            ImageTone::Color,
            QualityProfile::High,
        )
        .unwrap();
        let decoded = crate::pipeline::decode_image(&encoded, "avif")
            .unwrap()
            .to_rgba8();

        assert!(decoded.get_pixel(4, 4).0[3] < 16);
        assert!((96..=160).contains(&decoded.get_pixel(32, 4).0[3]));
        assert!(decoded.get_pixel(60, 4).0[3] > 240);
    }
}
