use super::{NextAction, StepFooter, fr};
use crate::app::AppRoot;
use crate::state::wizard::{TransformFlags, active_transform_labels};
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::component::h_flex;
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_core::BundleMode;
use thasia_core::models::{Direction, ImageFormat, OutputFormat, QualityProfile};
use thasia_runtime::pipeline_plan;

impl AppRoot {
    pub(crate) fn render_step_review(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let plan = pipeline_plan::build(
            self.wizard.build_convert_options(),
            self.wizard.build_volume_edits(),
        );
        let active_stage_count = plan.stages.iter().filter(|s| s.enabled).count();

        let mut image_recipe: Vec<String> = vec![match self.wizard.image_format {
            ImageFormat::Avif => "AVIF".into(),
            ImageFormat::Webp => "WEBP".into(),
            ImageFormat::Original => "ORIGINAL".into(),
        }];
        if self.wizard.image_format == ImageFormat::Avif {
            image_recipe.push(
                match self.wizard.quality_profile {
                    QualityProfile::High => "high detail",
                    QualityProfile::Balanced => "balanced detail",
                    QualityProfile::Compact => "compact detail",
                }
                .into(),
            );
        }
        if let Some(mw) = self.wizard.max_width {
            image_recipe.push(format!("Max {mw}px"));
        }
        image_recipe.extend(active_transform_labels(&TransformFlags {
            force_reencode: self.wizard.force_reencode,
            clean_tones: self.wizard.clean_tones,
            color_enhance: self.wizard.color_enhance,
            sharpen: self.wizard.sharpen,
            auto_crop: self.wizard.auto_crop,
            crop_padding: self.wizard.crop_padding,
            moire_reduction: self.wizard.moire_reduction,
            eink_dither: self.wizard.eink_dither,
            split_double_page: self.wizard.split_double_page,
        }));

        let mut package_recipe: Vec<String> = vec![match self.wizard.container {
            OutputFormat::Cbz => "CBZ".into(),
            OutputFormat::Epub => "EPUB".into(),
            OutputFormat::Raw => "RAW".into(),
        }];
        if self.wizard.container == OutputFormat::Epub {
            package_recipe.push(
                match self.wizard.direction {
                    Direction::Ltr => "LTR",
                    Direction::Rtl => "RTL",
                }
                .into(),
            );
        }
        package_recipe.push(
            match self.wizard.bundle {
                BundleMode::Flatten => "Single volume",
                BundleMode::Auto => "Detected volumes",
            }
            .into(),
        );

        let conversion_section = ui::Section::new("Conversion")
            .description(self.wizard.output_name.clone())
            .child(
                ui::FieldRow::vertical("Source")
                    .hint("Pages currently selected in the editor")
                    .child(
                        ui::PathDisplay::new(self.wizard.source_path.clone(), "No value selected")
                            .wrapped(),
                    ),
            )
            .child(
                ui::FieldRow::vertical("Destination")
                    .hint("Folder and output name")
                    .child(
                        ui::PathDisplay::new(
                            format!("{} / {}", self.wizard.output_dir, self.wizard.output_name),
                            "No value selected",
                        )
                        .wrapped(),
                    ),
            )
            .child(
                ui::FieldRow::vertical("Image recipe")
                    .hint("Applied from left to right where relevant")
                    .child(h_flex().flex_wrap().gap_1p5().children(
                        image_recipe.into_iter().enumerate().map(|(i, item)| {
                            if i == 0 {
                                ui::Badge::accent(item)
                            } else {
                                ui::Badge::new(item)
                            }
                        }),
                    )),
            )
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .gap_4()
                    .child(fr(div(), 1.).child(ui::FieldRow::vertical("Package").child(
                        h_flex().flex_wrap().gap_1p5().children(
                            package_recipe.into_iter().enumerate().map(|(i, item)| {
                                if i == 0 {
                                    ui::Badge::accent(item)
                                } else {
                                    ui::Badge::new(item)
                                }
                            }),
                        ),
                    )))
                    .child(
                        fr(div(), 1.).child(
                            ui::FieldRow::vertical("Pages").child(
                                h_flex()
                                    .flex_wrap()
                                    .gap_1p5()
                                    .child(ui::Badge::mono(format!(
                                        "{} included",
                                        plan.included_pages
                                    )))
                                    .when(plan.excluded_pages > 0, |row| {
                                        row.child(ui::Badge::new(format!(
                                            "{} excluded",
                                            plan.excluded_pages
                                        )))
                                    })
                                    .when(plan.added_pages > 0, |row| {
                                        row.child(ui::Badge::accent(format!(
                                            "{} added",
                                            plan.added_pages
                                        )))
                                    })
                                    .child(ui::Badge::new(format!("{} volumes", plan.volumes))),
                            ),
                        ),
                    ),
            );

        let pipeline_section = ui::Section::new("Pipeline")
            .description("Processing recipe")
            .actions(ui::Badge::accent(format!("{active_stage_count} active")))
            .children(plan.stages.into_iter().map(|stage| {
                div().when(!stage.enabled, |s| s.opacity(0.6)).child(
                    ui::FieldRow::vertical(stage.label)
                        .hint(if stage.enabled {
                            "Active for this conversion"
                        } else {
                            "Skipped"
                        })
                        .child(h_flex().flex_wrap().gap_1p5().children(
                            stage.steps.into_iter().map(|step| {
                                if step.enabled {
                                    ui::Badge::accent(step.label).into_any_element()
                                } else {
                                    div()
                                        .opacity(0.7)
                                        .child(ui::Badge::new(step.label))
                                        .into_any_element()
                                }
                            }),
                        )),
                )
            }));

        let mut body = ui::Sections::new().child(conversion_section);
        let warning_alerts = self.scan_warning_alerts(cx);
        if !warning_alerts.is_empty() {
            body = body.child(
                ui::Section::new("Scan warnings")
                    .description("Check these before converting")
                    .children(warning_alerts),
            );
        }
        if let Some(existing_section) = self.render_existing_outputs_section(cx) {
            body = body.child(existing_section);
        }
        let body = body.child(pipeline_section);

        self.wizard_step_shell(
            "Review",
            "Confirm your settings before converting.",
            StepFooter::Nav(NextAction::primary("Start Converting")),
            body,
            window,
            cx,
        )
    }

    /// Lists the volumes whose output already exists, with the choice to skip or replace them.
    fn render_existing_outputs_section(&self, cx: &mut Context<Self>) -> Option<ui::Section> {
        let existing = &self.wizard.existing_outputs;
        if existing.is_empty() {
            return None;
        }
        let palette = cx.lumi();
        let skip = self.wizard.skip_existing;
        let weak = cx.entity().downgrade();
        let consequence = if skip {
            "They will be left untouched and only the missing volumes are converted."
        } else {
            "They will be replaced."
        };
        Some(
            ui::Section::new("Existing outputs")
                .description(format!(
                    "{} of {} volumes already exist in the destination",
                    existing.len(),
                    self.wizard.page_edits.len()
                ))
                .child(
                    ui::Alert::new(palette.warning)
                        .title(existing_titles(existing))
                        .body(consequence),
                )
                .child(
                    ui::Toggle::new("review-skip-existing", skip)
                        .label("Skip volumes that already exist")
                        .on_change(move |checked, _, cx| {
                            if let Some(root) = weak.upgrade() {
                                root.update(cx, |this, cx| this.set_skip_existing(checked, cx));
                            }
                        }),
                ),
        )
    }
}

/// The first few existing volume names, then how many more there are.
fn existing_titles(existing: &[String]) -> String {
    const SHOWN: usize = 4;
    let names = existing
        .iter()
        .take(SHOWN)
        .cloned()
        .collect::<Vec<_>>()
        .join(", ");
    match existing.len().saturating_sub(SHOWN) {
        0 => names,
        more => format!("{names} and {more} more"),
    }
}
