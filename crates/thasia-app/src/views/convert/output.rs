use super::{NextAction, StepFooter};
use crate::app::AppRoot;
use crate::views::encoding::EncodingTarget;
use crate::views::ui;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_core::BundleMode;
use thasia_core::models::{Direction, OutputFormat};

impl AppRoot {
    pub(crate) fn render_step_output(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let wizard = &self.wizard;

        let container_idx = match wizard.container {
            OutputFormat::Cbz => 0,
            OutputFormat::Epub => 1,
            OutputFormat::Raw => 2,
        };
        let container_hint = match wizard.container {
            OutputFormat::Cbz => "Comic Book ZIP — widely supported by all readers",
            OutputFormat::Epub => "EPUB 3 fixed-layout — best for e-readers",
            OutputFormat::Raw => "Flat image folder — no packaging",
        };
        let direction_idx = match wizard.direction {
            Direction::Ltr => 0,
            Direction::Rtl => 1,
        };
        let direction_hint = match wizard.direction {
            Direction::Rtl => "Right-to-left — standard for manga and manhua",
            Direction::Ltr => "Left-to-right — standard for Western comics and manhwa",
        };
        let bundle_idx = match wizard.bundle {
            BundleMode::Auto => 0,
            BundleMode::Flatten => 1,
        };
        let bundle_hint = match wizard.bundle {
            BundleMode::Auto => "Group chapters by detected volume number",
            BundleMode::Flatten => "Merge everything into a single output file",
        };

        let weak_container = cx.entity().downgrade();
        let weak_direction = cx.entity().downgrade();
        let weak_bundle = cx.entity().downgrade();
        let weak_hide = cx.entity().downgrade();

        let packaging_section = ui::Section::new("Packaging")
            .description("Container format and reading direction.")
            .child(
                ui::FieldRow::vertical("Container")
                    .hint(container_hint)
                    .child(
                        ui::SegmentedControl::new(
                            "wizard-container",
                            &["CBZ", "EPUB", "Raw"],
                            container_idx,
                        )
                        .on_select(move |idx, _, cx| {
                            let next = match idx {
                                0 => OutputFormat::Cbz,
                                1 => OutputFormat::Epub,
                                _ => OutputFormat::Raw,
                            };
                            if let Some(root) = weak_container.upgrade() {
                                root.update(cx, |this, cx| {
                                    this.wizard.container = next;
                                    cx.notify();
                                });
                            }
                        }),
                    ),
            )
            .when(wizard.container == OutputFormat::Epub, |section| {
                section.child(
                    ui::FieldRow::vertical("Reading direction")
                        .hint(direction_hint)
                        .child(
                            ui::SegmentedControl::new(
                                "wizard-direction",
                                &["Left to Right", "Right to Left"],
                                direction_idx,
                            )
                            .on_select(move |idx, _, cx| {
                                let next = if idx == 1 {
                                    Direction::Rtl
                                } else {
                                    Direction::Ltr
                                };
                                if let Some(root) = weak_direction.upgrade() {
                                    root.update(cx, |this, cx| {
                                        this.wizard.direction = next;
                                        cx.notify();
                                    });
                                }
                            }),
                        ),
                )
            });

        let bundling_section = ui::Section::new("Bundling")
            .description("How chapters are grouped into volumes.")
            .child(
                ui::FieldRow::vertical("Mode").hint(bundle_hint).child(
                    ui::SegmentedControl::new("wizard-bundle", &["Auto", "Flatten"], bundle_idx)
                        .on_select(move |idx, _, cx| {
                            let next = if idx == 1 {
                                BundleMode::Flatten
                            } else {
                                BundleMode::Auto
                            };
                            if let Some(root) = weak_bundle.upgrade() {
                                root.update(cx, |this, cx| {
                                    this.wizard.bundle = next;
                                    cx.notify();
                                });
                            }
                        }),
                ),
            )
            .when(wizard.bundle == BundleMode::Auto, |section| {
                section
                    .child(
                        ui::InputField::new(&self.wizard_separator_input)
                            .label("Volume separator")
                            .hint(format!(
                                "e.g. \"{}{}1\"",
                                wizard.output_name, wizard.volume_separator
                            )),
                    )
                    .child(
                        ui::Toggle::new("wizard-hide-single", wizard.hide_single_volume)
                            .label("Omit volume number when only one volume is produced")
                            .on_change(move |checked, _, cx| {
                                if let Some(root) = weak_hide.upgrade() {
                                    root.update(cx, |this, cx| {
                                        this.wizard.hide_single_volume = checked;
                                        cx.notify();
                                    });
                                }
                            }),
                    )
            });

        let [core, advanced] = self.render_encoding_controls(EncodingTarget::Wizard, cx);
        let body = ui::Sections::new()
            .child(core)
            .child(advanced)
            .child(packaging_section)
            .child(bundling_section);

        self.wizard_step_shell(
            "Output",
            "Encoding, container, and how chapters are grouped.",
            StepFooter::Nav(NextAction::secondary("Next")),
            body,
            window,
            cx,
        )
    }
}
