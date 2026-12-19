use super::{StepFooter, fr};
use crate::app::AppRoot;
use crate::state::discover::format_bytes;
use crate::state::wizard::ConversionPhase;
use crate::theme::{self, ActiveLumi as _};
use crate::views::ui::{self, BadgeTone};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_runtime::events::VolumeStatus;

impl AppRoot {
    pub(crate) fn render_step_run(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let run = &self.wizard.run;
        let done_count = run.done_count();
        let failed_count = run.failed_count();
        let skipped_count = run.skipped_count();
        let current_pages = run.current_pages();
        let total_pages = run.total_pages();
        let pages_per_sec = if run.elapsed_secs > 0.001 {
            f64::from(current_pages) / run.elapsed_secs
        } else {
            0.0
        };
        let remaining_secs = if run.phase == ConversionPhase::Converting
            && total_pages > current_pages
            && pages_per_sec > 0.0
        {
            Some(f64::from(total_pages - current_pages) / pages_per_sec)
        } else {
            None
        };

        let title = match run.phase {
            ConversionPhase::Done => "Conversion complete",
            ConversionPhase::Partial => "Conversion finished with errors",
            ConversionPhase::Cancelled => "Conversion cancelled",
            ConversionPhase::Error => "Conversion failed",
            ConversionPhase::Idle | ConversionPhase::Converting => "Converting…",
        };
        let description = match run.phase {
            ConversionPhase::Done => format!(
                "{done_count} volume{} written{} in {:.1}s",
                if done_count == 1 { "" } else { "s" },
                skipped_note(skipped_count),
                run.elapsed_secs
            ),
            ConversionPhase::Partial => {
                format!(
                    "{done_count} written · {failed_count} failed{} · {:.1}s",
                    skipped_note(skipped_count),
                    run.elapsed_secs
                )
            }
            ConversionPhase::Cancelled => {
                if done_count > 0 {
                    format!(
                        "Stopped after writing {done_count} volume{}",
                        if done_count == 1 { "" } else { "s" }
                    )
                } else {
                    "No output was committed".into()
                }
            }
            ConversionPhase::Error => "An error occurred during conversion".into(),
            ConversionPhase::Idle | ConversionPhase::Converting => {
                "Processing pages and packaging output…".into()
            }
        };

        let mut sections = ui::Sections::new();
        let mut notices = v_flex().w_full().gap_3();

        if matches!(
            run.phase,
            ConversionPhase::Converting
                | ConversionPhase::Done
                | ConversionPhase::Partial
                | ConversionPhase::Cancelled
        ) {
            sections = sections.child(
                ui::Section::new("Status").child(
                    h_flex()
                        .w_full()
                        .gap_4()
                        .child(fr(
                            ui::Stat::new("Elapsed", ui::format_duration(Some(run.elapsed_secs))),
                            1.,
                        ))
                        .child(fr(
                            ui::Stat::new(
                                "Remaining",
                                if run.phase == ConversionPhase::Converting {
                                    ui::format_duration(remaining_secs)
                                } else {
                                    "—".into()
                                },
                            ),
                            1.,
                        ))
                        .child(fr(
                            ui::Stat::new(
                                "Progress",
                                format!("{current_pages}/{}", total_pages.max(current_pages)),
                            ),
                            1.,
                        ))
                        .child(fr(
                            ui::Stat::new("Speed", ui::format_rate(pages_per_sec)),
                            1.,
                        )),
                ),
            );
        }

        if !run.volumes.is_empty() {
            let vol_section = ui::Section::new("Volumes")
                .description(format!(
                    "{} of {} finished",
                    done_count + failed_count + skipped_count,
                    run.volumes.len()
                ))
                .children(run.volumes.iter().enumerate().map(|(i, vol)| {
                    let fraction = if vol.total > 0 {
                        vol.current as f32 / vol.total as f32
                    } else {
                        0.
                    };
                    let badge = match vol.result {
                        Some(VolumeStatus::Completed) => {
                            status_badge(BadgeTone::Success, Some(IconName::Check), "Done".into())
                        }
                        Some(VolumeStatus::Failed) => {
                            status_badge(BadgeTone::Danger, Some(IconName::X), "Failed".into())
                        }
                        Some(VolumeStatus::Cancelled) => status_badge(
                            BadgeTone::Warning,
                            Some(IconName::Square),
                            "Cancelled".into(),
                        ),
                        Some(VolumeStatus::Skipped) => {
                            status_badge(BadgeTone::Default, None, "Already exists".into())
                        }
                        None if !vol.started => {
                            status_badge(BadgeTone::Default, None, "Pending".into())
                        }
                        None => status_badge(
                            BadgeTone::Default,
                            None,
                            format!("{}/{}", vol.current, vol.total),
                        ),
                    };
                    let bar_color: Hsla = match vol.result {
                        Some(VolumeStatus::Completed) => palette.success.fg,
                        Some(VolumeStatus::Failed) => palette.danger.fg,
                        _ => palette.accent,
                    };
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .justify_between()
                                .items_center()
                                .child(
                                    div()
                                        .text_size(px(14.))
                                        .line_height(px(20.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child(vol.name.clone()),
                                )
                                .child(badge),
                        )
                        .child(ui::ProgressBar::new(
                            ("run-progress", i),
                            fraction,
                            bar_color,
                        ))
                        .when(vol.current > 0 && vol.result.is_none(), |col| {
                            col.child(
                                h_flex()
                                    .justify_between()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(palette.text_muted)
                                    .child(ui::format_rate(vol.pages_per_sec))
                                    .child(format!(
                                        "ETA {}",
                                        ui::format_duration(vol.estimated_remaining_secs)
                                    )),
                            )
                        })
                        .when_some(vol.error.clone(), |col, err| {
                            col.child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(palette.danger.fg)
                                    .child(err),
                            )
                        })
                }));
            sections = sections.child(vol_section);
        }

        if let Some(summary) = &run.summary
            && !summary.outputs.is_empty()
        {
            let out_section = ui::Section::new("Output")
                .description(format!(
                    "{} volume{} written",
                    summary.outputs.len(),
                    if summary.outputs.len() == 1 { "" } else { "s" }
                ))
                .child(
                    h_flex()
                        .w_full()
                        .gap_4()
                        .child(fr(
                            ui::Stat::new("Input", format_bytes(summary.input_bytes)),
                            1.,
                        ))
                        .child(fr(
                            ui::Stat::new("Encoded", format_bytes(summary.output_bytes)),
                            1.,
                        ))
                        .child(fr(
                            ui::Stat::new("Pages", format!("{} total", summary.total_pages)).child(
                                h_flex()
                                    .mt_1()
                                    .flex_wrap()
                                    .gap_1()
                                    .child(ui::Badge::new(format!(
                                        "{} encoded",
                                        summary.encoded_pages
                                    )))
                                    .child(ui::Badge::new(format!(
                                        "{} passthrough",
                                        summary.passthrough_pages
                                    ))),
                            ),
                            1.,
                        )),
                )
                .children(summary.outputs.iter().map(|output| {
                    h_flex()
                        .w_full()
                        .min_w_0()
                        .items_center()
                        .gap_3()
                        .child(
                            div()
                                .w(px(96.))
                                .flex_none()
                                .truncate()
                                .text_size(px(14.))
                                .line_height(px(20.))
                                .font_weight(FontWeight::MEDIUM)
                                .child(output.volume_name.clone()),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .font_family(theme::MONO_FAMILY)
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(palette.text_muted)
                                .child(output.path.clone()),
                        )
                }));
            sections = sections.child(out_section);
        }

        if run.phase == ConversionPhase::Partial {
            notices = notices.child(ui::Alert::new(palette.warning).title("Some volumes failed").body("Completed volumes were kept. Retry the failed volumes, or go back to adjust settings first."));
        } else if run.phase == ConversionPhase::Cancelled {
            notices = notices.child(
                ui::Alert::new(palette.warning)
                    .title("Stopped safely")
                    .body("Finished volumes were kept; the in-progress volume was discarded. Retry to convert the rest."),
            );
        }
        if let Some(err) = &run.open_error {
            notices = notices.child(
                ui::Alert::new(palette.danger)
                    .title("Could not open output")
                    .body(err.clone()),
            );
        }
        if let Some(err) = &run.cancel_error {
            notices = notices.child(
                ui::Alert::new(palette.danger)
                    .title("Could not stop conversion")
                    .body(err.clone()),
            );
        }
        if run.phase == ConversionPhase::Error
            && let Some(err) = &run.error_message
        {
            notices = notices.child(
                ui::Alert::new(palette.danger)
                    .title("Failed")
                    .body(err.clone()),
            );
        }

        let has_outputs = !run.outputs().is_empty() || skipped_count > 0;
        let open_output = |id: &'static str, disabled: bool, cx: &mut Context<Self>| {
            ui::Button::secondary(id, "Open output")
                .icon(IconName::FolderOpen)
                .disabled(disabled)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.wizard_open_last_output(cx);
                }))
        };
        let footer_row = h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap_2()
            .px_5()
            .py_4()
            .border_t_1()
            .border_color(palette.border);
        let footer = match run.phase {
            ConversionPhase::Idle | ConversionPhase::Converting => footer_row.justify_end().child(
                ui::Button::danger("run-cancel", "Cancel")
                    .icon(IconName::Square)
                    .busy(run.cancelling.then_some("Stopping…"))
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.wizard_ask_cancel_conversion(cx);
                    })),
            ),
            ConversionPhase::Error | ConversionPhase::Cancelled | ConversionPhase::Partial => {
                let retry_label = if run.phase == ConversionPhase::Cancelled {
                    "Retry remaining"
                } else {
                    "Retry failed"
                };
                let can_retry = run.phase != ConversionPhase::Error;
                footer_row
                    .child(
                        ui::Button::secondary("run-back", "Back")
                            .icon(IconName::ArrowLeft)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.wizard_back_from_run(window, cx);
                            })),
                    )
                    .child(div().flex_1())
                    .when(has_outputs, |row| {
                        row.child(open_output("run-open-output", false, cx))
                    })
                    .when(can_retry, |row| {
                        row.child(
                            ui::Button::secondary("run-retry", retry_label)
                                .icon(IconName::RotateCw)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.wizard_retry_conversion(window, cx);
                                })),
                        )
                    })
                    .when(run.phase == ConversionPhase::Partial, |row| {
                        row.child(start_over_button(cx))
                    })
            }
            ConversionPhase::Done => footer_row
                .child(open_output("run-open-output-done", !has_outputs, cx))
                .child(start_over_button(cx)),
        };

        let shell = self.wizard_step_shell(
            title,
            description,
            StepFooter::Custom(footer.into_any_element()),
            v_flex()
                .w_full()
                .max_w(px(720.))
                .mx_auto()
                .gap_6()
                .child(sections)
                .child(notices),
            window,
            cx,
        );
        div()
            .relative()
            .size_full()
            .child(shell)
            .when(run.confirm_cancel, |root| {
                root.child(self.render_cancel_dialog(cx))
            })
            .into_any_element()
    }

    /// Confirmation before a running conversion is stopped.
    fn render_cancel_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let discarded = match self.wizard.run.in_progress_volume() {
            Some(volume) => format!(
                "{} is still being converted and will be discarded.",
                volume.name
            ),
            None => "The conversion stops before the next volume starts.".into(),
        };
        let weak = cx.entity().downgrade();
        let dismiss = {
            let weak = weak.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| this.wizard_dismiss_cancel(window, cx));
            }
        };
        let confirm = move |window: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| this.wizard_confirm_cancel(window, cx));
        };

        ui::Dialog::new("cancel-conversion-dialog", &self.cancel_dialog)
            .title("Stop converting?")
            .width(px(448.))
            // No Enter-to-confirm: stopping discards work, so it takes a deliberate click.
            .on_dismiss(dismiss.clone())
            .child(
                v_flex()
                    .gap_4()
                    .p_4()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(palette.text_muted)
                            .child(format!(
                                "{discarded} Volumes that already finished are kept."
                            )),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                ui::Button::secondary("cancel-dialog-keep", "Keep converting")
                                    .on_click(move |_, window, cx| dismiss(window, cx)),
                            )
                            .child(
                                ui::Button::danger("cancel-dialog-stop", "Stop conversion")
                                    .icon(IconName::Square)
                                    .on_click(move |_, window, cx| confirm(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }
}

fn start_over_button(cx: &mut Context<AppRoot>) -> ui::Button {
    ui::Button::primary("run-start-over", "Start over")
        .icon(IconName::RefreshCw)
        .on_click(cx.listener(|this, _, window, cx| {
            this.wizard_start_over(window, cx);
        }))
}

/// " · N skipped" when volumes were left alone because their output existed.
fn skipped_note(skipped: u32) -> String {
    if skipped == 0 {
        String::new()
    } else {
        format!(" · {skipped} skipped")
    }
}

/// A `<Badge>` holding an optional 12px icon and a label.
fn status_badge(tone: BadgeTone, icon: Option<IconName>, label: String) -> AnyElement {
    ui::Badge::new(
        h_flex()
            .items_center()
            .gap_1()
            .when_some(icon, |row, icon| row.child(Icon::from(icon).size(px(12.))))
            .child(label),
    )
    .tone(tone)
    .into_any_element()
}
