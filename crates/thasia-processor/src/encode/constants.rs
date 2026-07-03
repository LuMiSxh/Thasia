//! Tunable constants for image processing and encoding.
//! Ported and adapted from the Palaxy project.

// === AVIF ===

pub const AVIF_QUALITY_TINY: f32 = 58.0;
pub const AVIF_QUALITY_SMALL: f32 = 54.0;
pub const AVIF_QUALITY_MEDIUM: f32 = 50.0;
pub const AVIF_QUALITY_LARGE: f32 = 46.0;
pub const AVIF_QUALITY_HUGE: f32 = 42.0;

pub const AVIF_SPEED_TINY: u8 = 2;
pub const AVIF_SPEED_SMALL: u8 = 2;
pub const AVIF_SPEED_MEDIUM: u8 = 1;
pub const AVIF_SPEED_LARGE: u8 = 1;
pub const AVIF_SPEED_HUGE: u8 = 1;

pub const AVIF_ALPHA_QUALITY: f32 = 1.0;
pub const AVIF_GRAYSCALE_QUALITY_REDUCTION: f32 = 8.0;
pub const AVIF_LINE_ART_EXTRA_QUALITY_REDUCTION: f32 = 4.0;
pub const AVIF_MIN_QUALITY: f32 = 28.0;
pub const AVIF_MIN_SPEED: u8 = 1;

pub const AVIF_TINY_THRESHOLD: u64 = 300_000;
pub const AVIF_SMALL_THRESHOLD: u64 = 1_000_000;
pub const AVIF_MEDIUM_THRESHOLD: u64 = 3_000_000;
pub const AVIF_LARGE_THRESHOLD: u64 = 6_000_000;

// === WebP ===

pub const WEBP_QUALITY_TINY: f32 = 78.0;
pub const WEBP_QUALITY_SMALL: f32 = 76.0;
pub const WEBP_QUALITY_MEDIUM: f32 = 73.0;
pub const WEBP_QUALITY_LARGE: f32 = 70.0;
pub const WEBP_QUALITY_HUGE: f32 = 68.0;

pub const WEBP_GRAYSCALE_QUALITY_REDUCTION: f32 = 5.0;

pub const WEBP_TINY_THRESHOLD: u64 = 300_000;
pub const WEBP_SMALL_THRESHOLD: u64 = 1_000_000;
pub const WEBP_MEDIUM_THRESHOLD: u64 = 3_000_000;
pub const WEBP_LARGE_THRESHOLD: u64 = 6_000_000;
