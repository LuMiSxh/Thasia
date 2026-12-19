use thasia_core::models::{ColorEnhanceMode, SharpenMode};

#[derive(Debug, Clone, Copy)]
pub(crate) struct TransformFlags {
    pub(crate) force_reencode: bool,
    pub(crate) clean_tones: bool,
    pub(crate) color_enhance: ColorEnhanceMode,
    pub(crate) sharpen: SharpenMode,
    pub(crate) auto_crop: bool,
    pub(crate) crop_padding: u32,
    pub(crate) moire_reduction: bool,
    pub(crate) eink_dither: bool,
    pub(crate) split_double_page: bool,
}

pub(crate) fn active_transform_labels(flags: &TransformFlags) -> Vec<String> {
    let mut labels = Vec::new();
    if flags.force_reencode {
        labels.push("Force re-encode".into());
    }
    if flags.clean_tones {
        labels.push("Tone cleanup".into());
    }
    match flags.color_enhance {
        ColorEnhanceMode::Off => {}
        ColorEnhanceMode::Mild => labels.push("mild color".into()),
        ColorEnhanceMode::Balanced => labels.push("balanced color".into()),
        ColorEnhanceMode::Strong => labels.push("strong color".into()),
    }
    if flags.sharpen != SharpenMode::Off {
        labels.push("Sharpen".into());
    }
    if flags.auto_crop {
        if flags.crop_padding > 0 {
            labels.push(format!("Crop +{}px", flags.crop_padding));
        } else {
            labels.push("Auto crop".into());
        }
    }
    if flags.moire_reduction {
        labels.push("Moiré reduction".into());
    }
    if flags.eink_dither {
        labels.push("E-ink".into());
    }
    if flags.split_double_page {
        labels.push("Split spreads".into());
    }
    labels
}
