//! Reusable `EncodingControls` shared by Settings and Wizard Output step.

use crate::app::AppRoot;
use crate::state::wizard::{TransformFlags, active_transform_labels};
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::InputState;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_core::models::{ColorEnhanceMode, ImageFormat, QualityProfile, SharpenMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum EncodingTarget {
    Settings,
    Wizard,
}

impl AppRoot {
    pub(crate) fn render_encoding_controls(
        &self,
        target: EncodingTarget,
        cx: &mut Context<Self>,
    ) -> [ui::Section; 2] {
        let palette = cx.lumi();
        let prefix = match target {
            EncodingTarget::Settings => "settings-enc",
            EncodingTarget::Wizard => "wizard-enc",
        };

        let snap = self.encoding_snapshot(target);
        let format = snap.format;
        let quality_profile = snap.quality_profile;
        let max_width = snap.max_width;
        let force_reencode = snap.flags.force_reencode;
        let clean_tones = snap.flags.clean_tones;
        let color_enhance = snap.flags.color_enhance;
        let sharpen = snap.flags.sharpen;
        let auto_crop = snap.flags.auto_crop;
        let moire_reduction = snap.flags.moire_reduction;
        let eink_dither = snap.flags.eink_dither;
        let split_double_page = snap.flags.split_double_page;
        let advanced_open = snap.advanced_open;
        let max_width_input = snap.max_width_input;
        let crop_padding_input = snap.crop_padding_input;

        let format_idx = match format {
            ImageFormat::Avif => 0,
            ImageFormat::Webp => 1,
            ImageFormat::Original => 2,
        };
        let format_hint = match format {
            ImageFormat::Avif => "Small reader-ready files with adjustable detail retention",
            ImageFormat::Webp => "Faster encoding with broad reader support",
            ImageFormat::Original => "Copies source images without processing them",
        };
        let quality_idx = match quality_profile {
            QualityProfile::High => 0,
            QualityProfile::Balanced => 1,
            QualityProfile::Compact => 2,
        };
        let quality_hint = match quality_profile {
            QualityProfile::High => {
                "Best for fine linework and gradients; largest files and longest encoding time"
            }
            QualityProfile::Balanced => "Good detail with smaller files and less encoding time",
            QualityProfile::Compact => "Prioritizes file size; fine detail may look softer",
        };
        let color_idx = match color_enhance {
            ColorEnhanceMode::Off => 0,
            ColorEnhanceMode::Mild => 1,
            ColorEnhanceMode::Balanced => 2,
            ColorEnhanceMode::Strong => 3,
        };
        let sharpen_idx = match sharpen {
            SharpenMode::Off => 0,
            SharpenMode::Mild => 1,
        };

        let active_transforms = active_transform_labels(&snap.flags);

        let weak_fmt = cx.entity().downgrade();
        let weak_qual = cx.entity().downgrade();
        let weak_mw = cx.entity().downgrade();
        let weak_adv_toggle = cx.entity().downgrade();
        let weak_reenc = cx.entity().downgrade();
        let weak_tones = cx.entity().downgrade();
        let weak_color = cx.entity().downgrade();
        let weak_sharp = cx.entity().downgrade();
        let weak_crop = cx.entity().downgrade();
        let weak_moire = cx.entity().downgrade();
        let weak_eink = cx.entity().downgrade();
        let weak_split = cx.entity().downgrade();

        let advanced_actions: AnyElement = if format == ImageFormat::Original {
            ui::Badge::new("Unavailable").into_any_element()
        } else {
            h_flex()
                .items_center()
                .gap_2()
                .when(!active_transforms.is_empty(), |this| {
                    this.child(ui::Badge::accent(format!(
                        "{} active",
                        active_transforms.len()
                    )))
                })
                .child(
                    ui::Button::ghost(
                        format!("{prefix}-adv-toggle"),
                        if advanced_open { "Hide" } else { "Configure" },
                    )
                    .sm()
                    .trailing_icon(if advanced_open {
                        IconName::ChevronUp
                    } else {
                        IconName::ChevronDown
                    })
                    .on_click(move |_, _, cx| {
                        if let Some(root) = weak_adv_toggle.upgrade() {
                            root.update(cx, |this, cx| {
                                match target {
                                    EncodingTarget::Settings => {
                                        this.settings_advanced_open.toggle()
                                    }
                                    EncodingTarget::Wizard => this.wizard.advanced_open.toggle(),
                                }
                                cx.notify();
                            });
                        }
                    }),
                )
                .into_any_element()
        };

        let core_section = ui::Section::new("Encoding")
            .description("Core output format and size.")
            .child(
                ui::FieldRow::vertical("Image format")
                    .hint(format_hint)
                    .child(
                        ui::SegmentedControl::new(
                            format!("{prefix}-format"),
                            &["AVIF", "WebP", "Original"],
                            format_idx,
                        )
                        .on_select(move |idx, window, cx| {
                            let next = match idx {
                                0 => ImageFormat::Avif,
                                1 => ImageFormat::Webp,
                                _ => ImageFormat::Original,
                            };
                            if let Some(root) = weak_fmt.upgrade() {
                                root.update(cx, |this, cx| {
                                    this.set_encoding_format(target, next, window, cx);
                                });
                            }
                        }),
                    ),
            )
            .when(format == ImageFormat::Avif, |this| {
                this.child(
                    ui::FieldRow::vertical("AVIF quality")
                        .hint(quality_hint)
                        .child(
                            ui::SegmentedControl::new(
                                format!("{prefix}-quality"),
                                &["High detail", "Balanced", "Compact"],
                                quality_idx,
                            )
                            .on_select(move |idx, _, cx| {
                                let next = match idx {
                                    0 => QualityProfile::High,
                                    1 => QualityProfile::Balanced,
                                    _ => QualityProfile::Compact,
                                };
                                if let Some(root) = weak_qual.upgrade() {
                                    root.update(cx, |this, cx| {
                                        this.set_encoding_quality(target, next, cx);
                                    });
                                }
                            }),
                        ),
                )
            })
            .when(format != ImageFormat::Original, |this| {
                this.child(
                    v_flex()
                        .gap_3()
                        .child(
                            ui::FieldRow::horizontal("Maximum width")
                                .hint("Downscale images wider than the selected pixel width")
                                .child(
                                    ui::Toggle::new(
                                        format!("{prefix}-max-width-toggle"),
                                        max_width.is_some(),
                                    )
                                    .on_change(
                                        move |checked, window, cx| {
                                            if let Some(root) = weak_mw.upgrade() {
                                                root.update(cx, |this, cx| {
                                                    let val = checked.then_some(1920);
                                                    this.set_encoding_max_width(
                                                        target, val, window, cx,
                                                    );
                                                });
                                            }
                                        },
                                    ),
                                ),
                        )
                        .when(max_width.is_some(), |col| {
                            col.child(
                                ui::InputField::new(max_width_input)
                                    .hint("Common values: 1200, 1440, 1920"),
                            )
                        }),
                )
            });

        let advanced_section = ui::Section::new("Advanced processing")
            .description("Optional cleanup, enhancement and page splitting.")
            .actions(advanced_actions);
        let advanced_section = if format == ImageFormat::Original {
            advanced_section.child(
                ui::Alert::new(palette.info)
                    .title("Original images stay untouched")
                    .body("Choose AVIF or WebP to resize, clean, enhance, or split source pages."),
            )
        } else if advanced_open {
            advanced_section
                .child(
                    ui::FieldRow::horizontal("Force re-encode")
                        .hint("Encode matching source formats instead of passing them through")
                        .child(
                            ui::Toggle::new(format!("{prefix}-force-reencode"), force_reencode)
                                .on_change(move |checked, _, cx| {
                                    if let Some(root) = weak_reenc.upgrade() {
                                        root.update(cx, |this, cx| {
                                            this.mutate_encoding(target, cx, |enc| {
                                                *enc.force_reencode = checked
                                            });
                                        });
                                    }
                                }),
                        ),
                )
                .child(
                    ui::FieldRow::horizontal("Clean scan tones")
                        .hint("Normalize near-white paper and near-black ink")
                        .child(
                            ui::Toggle::new(format!("{prefix}-clean-tones"), clean_tones)
                                .on_change(move |checked, _, cx| {
                                    if let Some(root) = weak_tones.upgrade() {
                                        root.update(cx, |this, cx| {
                                            this.mutate_encoding(target, cx, |enc| {
                                                *enc.clean_tones = checked
                                            });
                                        });
                                    }
                                }),
                        ),
                )
                .child(
                    ui::FieldRow::vertical("Color enhancement")
                        .hint(if eink_dither {
                            "Unavailable while e-ink processing is active"
                        } else {
                            "Lift contrast and color in faded scans"
                        })
                        .child(
                            ui::SegmentedControl::new(
                                format!("{prefix}-color-enhance"),
                                &["Off", "Mild", "Balanced", "Strong"],
                                color_idx,
                            )
                            .disabled(eink_dither)
                            .on_select(move |idx, _, cx| {
                                let next = match idx {
                                    1 => ColorEnhanceMode::Mild,
                                    2 => ColorEnhanceMode::Balanced,
                                    3 => ColorEnhanceMode::Strong,
                                    _ => ColorEnhanceMode::Off,
                                };
                                if let Some(root) = weak_color.upgrade() {
                                    root.update(cx, |this, cx| {
                                        this.mutate_encoding(target, cx, |enc| {
                                            *enc.color_enhance = next
                                        });
                                    });
                                }
                            }),
                        ),
                )
                .child(
                    ui::FieldRow::horizontal("Sharpen")
                        .hint("Apply a mild unsharp mask to soft pages")
                        .child(
                            ui::SegmentedControl::new(
                                format!("{prefix}-sharpen"),
                                &["Off", "Mild"],
                                sharpen_idx,
                            )
                            .on_select(move |idx, _, cx| {
                                let next = if idx == 1 {
                                    SharpenMode::Mild
                                } else {
                                    SharpenMode::Off
                                };
                                if let Some(root) = weak_sharp.upgrade() {
                                    root.update(cx, |this, cx| {
                                        this.mutate_encoding(target, cx, |enc| *enc.sharpen = next);
                                    });
                                }
                            }),
                        ),
                )
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            ui::FieldRow::horizontal("Auto crop")
                                .hint("Remove white borders and margins")
                                .child(
                                    ui::Toggle::new(format!("{prefix}-auto-crop"), auto_crop)
                                        .on_change(move |checked, _, cx| {
                                            if let Some(root) = weak_crop.upgrade() {
                                                root.update(cx, |this, cx| {
                                                    this.mutate_encoding(target, cx, |enc| {
                                                        *enc.auto_crop = checked
                                                    });
                                                });
                                            }
                                        }),
                                ),
                        )
                        .when(auto_crop, |col| {
                            col.child(
                                ui::InputField::new(crop_padding_input)
                                    .label("Padding after crop")
                                    .hint("Pixels restored around the detected content"),
                            )
                        }),
                )
                .child(
                    ui::FieldRow::horizontal("Moiré reduction")
                        .hint("Reduce screentone interference patterns")
                        .child(
                            ui::Toggle::new(format!("{prefix}-moire"), moire_reduction).on_change(
                                move |checked, _, cx| {
                                    if let Some(root) = weak_moire.upgrade() {
                                        root.update(cx, |this, cx| {
                                            this.mutate_encoding(target, cx, |enc| {
                                                *enc.moire_reduction = checked
                                            });
                                        });
                                    }
                                },
                            ),
                        ),
                )
                .child(
                    ui::FieldRow::horizontal("E-ink processing")
                        .hint("Quantize pages to 16 grayscale levels")
                        .child(
                            ui::Toggle::new(format!("{prefix}-eink"), eink_dither).on_change(
                                move |checked, _, cx| {
                                    if let Some(root) = weak_eink.upgrade() {
                                        root.update(cx, |this, cx| {
                                            this.mutate_encoding(target, cx, |enc| {
                                                *enc.eink_dither = checked;
                                                if checked {
                                                    *enc.color_enhance = ColorEnhanceMode::Off;
                                                }
                                            });
                                        });
                                    }
                                },
                            ),
                        ),
                )
                .child(
                    ui::FieldRow::horizontal("Split double pages")
                        .hint("Separate wide spreads into two pages in reading order")
                        .child(
                            ui::Toggle::new(format!("{prefix}-split-spread"), split_double_page)
                                .on_change(move |checked, _, cx| {
                                    if let Some(root) = weak_split.upgrade() {
                                        root.update(cx, |this, cx| {
                                            this.mutate_encoding(target, cx, |enc| {
                                                *enc.split_double_page = checked
                                            });
                                        });
                                    }
                                }),
                        ),
                )
        } else if !active_transforms.is_empty() {
            advanced_section.child(
                h_flex()
                    .flex_wrap()
                    .gap_1p5()
                    .children(active_transforms.into_iter().map(ui::Badge::new)),
            )
        } else {
            advanced_section.child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(palette.text_muted)
                    .whitespace_normal()
                    .child("No optional processing. Source pixels only pass through format conversion and resizing."),
            )
        };

        [core_section, advanced_section]
    }
    fn encoding_snapshot(&self, target: EncodingTarget) -> EncodingSnapshot<'_> {
        match target {
            EncodingTarget::Settings => EncodingSnapshot {
                format: self.prefs.user.image_format,
                quality_profile: self.prefs.user.quality_profile,
                max_width: self.prefs.user.max_width,
                flags: TransformFlags {
                    force_reencode: self.prefs.user.force_reencode,
                    clean_tones: self.prefs.user.clean_tones,
                    color_enhance: self.prefs.user.color_enhance,
                    sharpen: self.prefs.user.sharpen,
                    auto_crop: self.prefs.user.auto_crop,
                    crop_padding: self.prefs.user.crop_padding,
                    moire_reduction: self.prefs.user.moire_reduction,
                    eink_dither: self.prefs.user.eink_dither,
                    split_double_page: self.prefs.user.split_double_page,
                },
                advanced_open: self.settings_advanced_open,
                max_width_input: &self.settings_max_width_input,
                crop_padding_input: &self.settings_crop_padding_input,
            },
            EncodingTarget::Wizard => EncodingSnapshot {
                format: self.wizard.image_format,
                quality_profile: self.wizard.quality_profile,
                max_width: self.wizard.max_width,
                flags: TransformFlags {
                    force_reencode: self.wizard.force_reencode,
                    clean_tones: self.wizard.clean_tones,
                    color_enhance: self.wizard.color_enhance,
                    sharpen: self.wizard.sharpen,
                    auto_crop: self.wizard.auto_crop,
                    crop_padding: self.wizard.crop_padding,
                    moire_reduction: self.wizard.moire_reduction,
                    eink_dither: self.wizard.eink_dither,
                    split_double_page: self.wizard.split_double_page,
                },
                advanced_open: self.wizard.advanced_open,
                max_width_input: &self.wizard_max_width_input,
                crop_padding_input: &self.wizard_crop_padding_input,
            },
        }
    }
}

struct EncodingSnapshot<'a> {
    format: ImageFormat,
    quality_profile: QualityProfile,
    max_width: Option<u32>,
    flags: TransformFlags,
    advanced_open: bool,
    max_width_input: &'a Entity<InputState>,
    crop_padding_input: &'a Entity<InputState>,
}

pub(crate) struct EncodingMut<'a> {
    pub(crate) force_reencode: &'a mut bool,
    pub(crate) clean_tones: &'a mut bool,
    pub(crate) color_enhance: &'a mut ColorEnhanceMode,
    pub(crate) sharpen: &'a mut SharpenMode,
    pub(crate) auto_crop: &'a mut bool,
    pub(crate) moire_reduction: &'a mut bool,
    pub(crate) eink_dither: &'a mut bool,
    pub(crate) split_double_page: &'a mut bool,
}
