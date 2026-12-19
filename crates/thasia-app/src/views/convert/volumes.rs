use super::{NextAction, StepFooter, blocker_for, fr, inline_note};
use crate::app::AppRoot;
use crate::state::wizard::BlockedField;
use crate::theme::{self, ActiveLumi as _};
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Lumi's `rounded-md border bg-bg text-sm` number field around GPUI Kit's `Input`.
fn count_field(input: Input, height: f32, cx: &App) -> Input {
    let palette = cx.lumi();
    Styled::h(input, px(height))
        .rounded(px(6.))
        .bg(palette.bg)
        .text_size(px(14.))
        .text_center()
}

impl AppRoot {
    pub(crate) fn render_step_volumes(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let wizard = &self.wizard;
        let unit = wizard.volume_unit();
        let total = wizard.volume_total();
        let used: usize = wizard.volume_sizes.iter().sum();
        let remaining = total as isize - used as isize;
        let is_over = used > total;
        let is_valid =
            remaining == 0 && !wizard.volume_sizes.is_empty() && !wizard.volume_sizes.contains(&0);

        let usage_fill = if is_valid {
            palette.success.fg
        } else if is_over {
            palette.danger.fg
        } else {
            palette.warning.fg
        };
        let assigned_sub = if remaining > 0 {
            format!("{remaining} remaining")
        } else if is_over {
            format!("{} over", -remaining)
        } else {
            "all assigned".into()
        };

        let stat_row = h_flex()
            .w_full()
            .gap_4()
            .child(stat_item(
                "Detected",
                total.to_string(),
                format!("{unit}s"),
                palette.text,
            ))
            .child(stat_item(
                "Assigned",
                used.to_string(),
                assigned_sub,
                usage_fill,
            ))
            .child(stat_item(
                "Volumes",
                wizard.volume_sizes.len().to_string(),
                "output files".into(),
                palette.text,
            ));

        let mut item_map: Vec<Option<usize>> = vec![None; total];
        let mut offset = 0usize;
        for (v_idx, &count) in wizard.volume_sizes.iter().enumerate() {
            for _ in 0..count {
                if offset >= total {
                    break;
                }
                item_map[offset] = Some(v_idx);
                offset += 1;
            }
        }

        let new_volume_valid = self
            .wizard_new_volume_input
            .read(cx)
            .value()
            .trim()
            .parse::<usize>()
            .is_ok_and(|n| n > 0);

        let volume_rows: Vec<Div> = wizard
            .volume_sizes
            .iter()
            .enumerate()
            .map(|(i, &count)| {
                let slot = palette.volume_slots[i % palette.volume_slots.len()];
                let fraction = if total > 0 {
                    count as f32 / total as f32
                } else {
                    0.
                };
                let unit_label = if count == 1 {
                    unit.to_string()
                } else {
                    format!("{unit}s")
                };
                let is_editing = wizard.editing_volume.is_some_and(|e| e.idx == i);

                h_flex()
                    .w_full()
                    .items_center()
                    .gap_3()
                    .child(
                        div()
                            .flex()
                            .size(px(32.))
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .bg(slot.opacity(0.15))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(slot)
                            .child((i + 1).to_string()),
                    )
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .child(
                                div()
                                    .mb_1p5()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(format!("Volume {}", i + 1)),
                            )
                            .child(
                                ui::ProgressBar::new(("volume-fill", i), fraction, slot)
                                    .height(px(4.)),
                            ),
                    )
                    .child(if is_editing {
                        div()
                            .w(px(56.))
                            .flex_none()
                            .child(
                                count_field(Input::new(&self.wizard_edit_volume_input), 32., cx)
                                    .w_full()
                                    .border_color(palette.accent),
                            )
                            .into_any_element()
                    } else {
                        div()
                            .id(("vol-edit", i))
                            .flex()
                            .h(px(32.))
                            .w(px(56.))
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(palette.border)
                            .bg(palette.bg)
                            .cursor_pointer()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .hover(|style| style.border_color(palette.accent))
                            .tooltip(|window, cx| Tooltip::new("Click to edit").build(window, cx))
                            .child(count.to_string())
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.begin_edit_volume_size(i, window, cx);
                            }))
                            .into_any_element()
                    })
                    .child(
                        div()
                            .whitespace_nowrap()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(palette.text_muted)
                            .child(unit_label),
                    )
                    .child(
                        ui::IconButton::new(("vol-del", i), IconName::X, "Remove volume")
                            .variant(ui::ButtonVariant::Danger)
                            .sm()
                            .on_click(cx.listener(move |this, _, _, cx| {
                                if i < this.wizard.volume_sizes.len() {
                                    this.wizard.volume_sizes.remove(i);
                                    if this.wizard.editing_volume.is_some_and(|e| e.idx == i) {
                                        this.wizard.editing_volume = None;
                                    }
                                    cx.notify();
                                }
                            })),
                    )
            })
            .collect();

        let blockers = wizard.current_blockers();
        let volumes_section = ui::Section::new("Volumes")
            .description("Output files and how many items each holds.")
            .children(if volume_rows.is_empty() {
                vec![
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(palette.text_muted)
                        .child("No volumes yet — add one below"),
                ]
            } else {
                volume_rows
            })
            .child(
                h_flex()
                    .w_full()
                    .gap_1p5()
                    .child(div().flex_1().min_w_0().child(
                        count_field(Input::new(&self.wizard_new_volume_input), 34., cx).w_full(),
                    ))
                    .child(
                        ui::Button::primary("vol-add", "Add")
                            .disabled(!new_volume_valid)
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.wizard_add_volume(window, cx);
                            })),
                    ),
            )
            .when_some(
                blocker_for(&blockers, BlockedField::Volumes),
                |section, note| {
                    section.child(inline_note(note.message.clone(), palette.warning.fg))
                },
            );

        let usage_fraction = used as f32 / total.max(1) as f32;
        let distribution_section =
            ui::Section::new("Distribution")
                .description("How the items are spread across volumes.")
                .child(
                    v_flex()
                        .gap_3()
                        .child(
                            v_flex()
                                .child(
                                    h_flex()
                                        .mb_1()
                                        .justify_between()
                                        .text_size(px(12.))
                                        .line_height(px(16.))
                                        .child("Usage")
                                        .child(
                                            div()
                                                .font_family(theme::MONO_FAMILY)
                                                .child(format!("{used}/{total}")),
                                        ),
                                )
                                .child(ui::ProgressBar::new(
                                    "page-usage",
                                    usage_fraction,
                                    usage_fill,
                                )),
                        )
                        .child(
                            div()
                                .mb_1p5()
                                .text_size(px(11.))
                                .line_height(px(16.5))
                                .text_color(palette.text_muted)
                                .child(if unit == "chapter" {
                                    "Chapter map"
                                } else {
                                    "Page map"
                                }),
                        )
                        .child(h_flex().flex_wrap().gap(px(2.)).children(
                            item_map.into_iter().map(|slot_idx| {
                                let fill = slot_idx.map_or(palette.border, |v| {
                                    palette.volume_slots[v % palette.volume_slots.len()]
                                });
                                div().size(px(10.)).rounded(px(4.)).bg(fill)
                            }),
                        )),
                );

        let body = ui::Sections::new()
            .child(stat_row)
            .child(volumes_section)
            .child(distribution_section);

        self.wizard_step_shell(
            "Volume Assignment",
            format!(
                "Detected {total} {unit}{} — assign them to output volumes.",
                if total == 1 { "" } else { "s" }
            ),
            StepFooter::Nav(NextAction::secondary("Next")),
            body,
            window,
            cx,
        )
    }
}

fn stat_item(label: &'static str, value: String, detail: String, value_color: Hsla) -> ui::Stat {
    fr(
        ui::Stat::new(label, value)
            .detail(detail)
            .value_color(value_color),
        1.,
    )
}
