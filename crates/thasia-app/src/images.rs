//! Local image decoding (including AVIF) and bounded thumbnail cache for the page editor.

use gpui_kit::RenderImage;
use image::imageops::FilterType;
use image::{DynamicImage, ImageBuffer, RgbaImage};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

const MAX_PREVIEW_BYTES: u64 = 128 * 1024 * 1024;
const PFP_BYTES: &[u8] = include_bytes!("../../../src/assets/pfp.avif");

/// Width over height of `pfp.avif`.
pub(crate) const PFP_ASPECT: f32 = 683.0 / 768.0;

static PFP_RGBA: LazyLock<Option<RgbaImage>> =
    LazyLock::new(|| match decode_to_dynamic(PFP_BYTES, Some(900)) {
        Ok(img) => Some(img.to_rgba8()),
        Err(error) => {
            tracing::warn!(%error, "could not decode embedded pfp.avif");
            None
        }
    });

static PFP_IMAGE: LazyLock<Option<Arc<RenderImage>>> = LazyLock::new(|| {
    let rgba = PFP_RGBA.as_ref()?;
    let thumb = DynamicImage::ImageRgba8(rgba.clone())
        .resize(128, 128, FilterType::Triangle)
        .to_rgba8();
    Some(rgba_to_render_image(thumb))
});

static PFP_HERO_LIGHT: LazyLock<Option<Arc<RenderImage>>> =
    LazyLock::new(|| PFP_RGBA.as_ref().map(|src| build_hero_image(src, false)));

static PFP_HERO_DARK: LazyLock<Option<Arc<RenderImage>>> =
    LazyLock::new(|| PFP_RGBA.as_ref().map(|src| build_hero_image(src, true)));

/// Embedded Thasia avatar decoded once into a GPU-ready `RenderImage`.
pub(crate) fn pfp_image() -> Option<Arc<RenderImage>> {
    PFP_IMAGE.clone()
}

/// Home hero character image with soft accent halo + left-to-right alpha fade
/// (`mask-image` + `blur-3xl` halo).
pub(crate) fn pfp_hero_image(dark: bool) -> Option<Arc<RenderImage>> {
    if dark {
        PFP_HERO_DARK.clone()
    } else {
        PFP_HERO_LIGHT.clone()
    }
}

/// Decode an image file (JPEG, PNG, WebP, AVIF) into a BGRA `RenderImage`,
/// enforcing the 128 MB preview cap and optional downscaling.
pub(crate) fn decode_local_image(
    path: &Path,
    max_dim: Option<u32>,
) -> Result<Arc<RenderImage>, String> {
    let meta = std::fs::metadata(path).map_err(|e| format!("cannot read image: {e}"))?;
    if meta.len() > MAX_PREVIEW_BYTES {
        return Err("image exceeds 128 MB preview limit".into());
    }
    let bytes = std::fs::read(path).map_err(|e| format!("cannot read image: {e}"))?;
    let img = decode_to_dynamic(&bytes, max_dim)?;
    Ok(rgba_to_render_image(img.to_rgba8()))
}

fn is_avif_bytes(bytes: &[u8]) -> bool {
    bytes.len() >= 12
        && &bytes[4..8] == b"ftyp"
        && matches!(&bytes[8..12], b"avif" | b"avis" | b"mif1" | b"miaf")
}

fn decode_to_dynamic(bytes: &[u8], max_dim: Option<u32>) -> Result<DynamicImage, String> {
    let mut img = if is_avif_bytes(bytes) {
        decode_avif(bytes)?
    } else {
        image::load_from_memory(bytes)
            .or_else(|_| decode_avif(bytes))
            .map_err(|e| format!("decode failed: {e}"))?
    };
    if let Some(limit) = max_dim
        && (img.width() > limit || img.height() > limit)
    {
        img = img.resize(limit, limit, FilterType::Triangle);
    }
    Ok(img)
}

fn decode_avif(bytes: &[u8]) -> Result<DynamicImage, String> {
    use avif_decode::{Decoder, Image};

    let decoded = Decoder::from_avif(bytes)
        .and_then(Decoder::to_image)
        .map_err(|e| format!("AVIF decode failed: {e}"))?;

    match decoded {
        Image::Rgb8(img) => {
            let (pixels, w, h) = img.into_contiguous_buf();
            let raw: Vec<u8> = pixels.into_iter().flat_map(|p| [p.r, p.g, p.b]).collect();
            ImageBuffer::from_vec(w as u32, h as u32, raw)
                .map(DynamicImage::ImageRgb8)
                .ok_or_else(|| "invalid AVIF RGB8 buffer".into())
        }
        Image::Rgba8(img) => {
            let (pixels, w, h) = img.into_contiguous_buf();
            let raw: Vec<u8> = pixels
                .into_iter()
                .flat_map(|p| [p.r, p.g, p.b, p.a])
                .collect();
            ImageBuffer::from_vec(w as u32, h as u32, raw)
                .map(DynamicImage::ImageRgba8)
                .ok_or_else(|| "invalid AVIF RGBA8 buffer".into())
        }
        Image::Gray8(img) => {
            let (pixels, w, h) = img.into_contiguous_buf();
            let raw: Vec<u8> = pixels.into_iter().map(|p| p.value()).collect();
            ImageBuffer::from_vec(w as u32, h as u32, raw)
                .map(DynamicImage::ImageLuma8)
                .ok_or_else(|| "invalid AVIF Gray8 buffer".into())
        }
        Image::Rgb16(img) => {
            let (pixels, w, h) = img.into_contiguous_buf();
            let raw: Vec<u8> = pixels
                .into_iter()
                .flat_map(|p| [(p.r >> 8) as u8, (p.g >> 8) as u8, (p.b >> 8) as u8])
                .collect();
            ImageBuffer::from_vec(w as u32, h as u32, raw)
                .map(DynamicImage::ImageRgb8)
                .ok_or_else(|| "invalid AVIF RGB16 buffer".into())
        }
        Image::Rgba16(img) => {
            let (pixels, w, h) = img.into_contiguous_buf();
            let raw: Vec<u8> = pixels
                .into_iter()
                .flat_map(|p| {
                    [
                        (p.r >> 8) as u8,
                        (p.g >> 8) as u8,
                        (p.b >> 8) as u8,
                        (p.a >> 8) as u8,
                    ]
                })
                .collect();
            ImageBuffer::from_vec(w as u32, h as u32, raw)
                .map(DynamicImage::ImageRgba8)
                .ok_or_else(|| "invalid AVIF RGBA16 buffer".into())
        }
        Image::Gray16(img) => {
            let (pixels, w, h) = img.into_contiguous_buf();
            let raw: Vec<u8> = pixels.into_iter().map(|p| (p.value() >> 8) as u8).collect();
            ImageBuffer::from_vec(w as u32, h as u32, raw)
                .map(DynamicImage::ImageLuma8)
                .ok_or_else(|| "invalid AVIF Gray16 buffer".into())
        }
    }
}

/// Bake the hero treatment into the avatar: a blurred accent ellipse
/// (`bg-accent/40 blur-3xl`, 40% of the image box, 38% down and 32% from the
/// right) under the image, whose alpha follows
/// `mask-image: linear-gradient(to left, black 60%, transparent 100%)` at
/// 90% (light) or 95% (dark) opacity. Output keeps straight alpha.
fn build_hero_image(src: &RgbaImage, dark: bool) -> Arc<RenderImage> {
    // blur-3xl is 64px of blur on a box about 700px tall.
    const HALO_SOFTNESS: f32 = 0.23;

    let (w, h) = src.dimensions();
    let wf = w.max(1) as f32;
    let hf = h.max(1) as f32;
    let [halo_r, halo_g, halo_b] = crate::theme::halo_rgb(dark).map(f32::from);
    // The parchment light background shows next to no halo, so it gets a fainter one.
    let halo_alpha = if dark { 0.15_f32 } else { 0.12_f32 };
    let image_opacity = if dark { 0.95_f32 } else { 0.90_f32 };
    let mut out = RgbaImage::new(w, h);

    for (x, y, pixel) in out.enumerate_pixels_mut() {
        let dx = (x as f32 / wf - 0.68) / 0.2;
        let dy = (y as f32 / hf - 0.38) / 0.2;
        let edge = 1.0 - (dx * dx + dy * dy).sqrt();
        let t = (edge / (4.0 * HALO_SOFTNESS) + 0.5).clamp(0.0, 1.0);
        let halo = halo_alpha * t * t * (3.0 - 2.0 * t);

        let mask = (x as f32 / wf / 0.4).min(1.0);
        let [r, g, b, a] = src.get_pixel(x, y).0.map(|c| f32::from(c) / 255.0);
        let image_alpha = a * mask * image_opacity;
        let behind = halo * (1.0 - image_alpha);
        let alpha = image_alpha + behind;
        let blend = |image: f32, halo_channel: f32| {
            if alpha <= 0.0 {
                return 0;
            }
            ((image * image_alpha + halo_channel / 255.0 * behind) / alpha * 255.0).round() as u8
        };
        *pixel = image::Rgba([
            blend(r, halo_r),
            blend(g, halo_g),
            blend(b, halo_b),
            (alpha * 255.0).round() as u8,
        ]);
    }

    rgba_to_render_image(out)
}

fn rgba_to_render_image(mut rgba: RgbaImage) -> Arc<RenderImage> {
    // GPUI expects BGRA pixel order for RenderImage frames.
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel.swap(0, 2);
    }
    let frame = image::Frame::new(rgba);
    Arc::new(RenderImage::new([frame]))
}

#[derive(Clone)]
pub(crate) enum CachedImage {
    Loading,
    Ready(Arc<RenderImage>),
    Failed,
}

/// Bounded FIFO cache of decoded local page thumbnails so scrolling
/// large volumes does not accumulate unbounded GPU textures.
pub(crate) struct ThumbnailCache {
    capacity: usize,
    entries: HashMap<PathBuf, CachedImage>,
    order: VecDeque<PathBuf>,
}

impl ThumbnailCache {
    pub(crate) fn new(capacity: usize) -> Self {
        Self {
            capacity,
            entries: HashMap::with_capacity(capacity),
            order: VecDeque::with_capacity(capacity),
        }
    }

    pub(crate) fn get(&self, path: &Path) -> Option<&CachedImage> {
        self.entries.get(path)
    }

    pub(crate) fn mark_loading(&mut self, path: PathBuf) {
        if self.entries.contains_key(&path) {
            return;
        }
        self.evict_if_full();
        self.order.push_back(path.clone());
        self.entries.insert(path, CachedImage::Loading);
    }

    pub(crate) fn insert_result(
        &mut self,
        path: PathBuf,
        result: Result<Arc<RenderImage>, String>,
    ) {
        if !self.entries.contains_key(&path) {
            self.evict_if_full();
            self.order.push_back(path.clone());
        }
        let state = match result {
            Ok(img) => CachedImage::Ready(img),
            Err(_) => CachedImage::Failed,
        };
        self.entries.insert(path, state);
    }

    pub(crate) fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
    }

    fn evict_if_full(&mut self) {
        while self.entries.len() >= self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }
}
