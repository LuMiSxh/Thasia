pub(crate) mod output;
pub(crate) mod page_editor;
pub(crate) mod review;
pub(crate) mod run;
pub(crate) mod setup;
pub(crate) mod volumes;

use crate::app::AppRoot;
use crate::state::wizard::{BlockedField, Blocker, WizardStepId, blocker_summary};
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Window-width breakpoints (Tailwind's `lg` and `2xl`) the wizard grids switch on.
const LG_WIDTH: f32 = 1024.;
const XXL_WIDTH: f32 = 1536.;

/// Viewport width class of the window, as Tailwind's `lg:` and `2xl:` variants see it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) enum Viewport {
    Compact,
    Lg,
    Xxl,
}

impl Viewport {
    pub(super) fn of(window: &Window) -> Self {
        let width = f32::from(window.viewport_size().width);
        if width >= XXL_WIDTH {
            Self::Xxl
        } else if width >= LG_WIDTH {
            Self::Lg
        } else {
            Self::Compact
        }
    }

    pub(super) fn is_lg(self) -> bool {
        self >= Self::Lg
    }
}

/// A flex child sharing free space by `grow` like a CSS grid `minmax(0, <grow>fr)` track.
pub(super) fn fr<E: Styled>(mut element: E, grow: f32) -> E {
    let style = element.style();
    style.flex_grow = Some(grow);
    style.flex_shrink = Some(1.);
    style.flex_basis = Some(relative(0.).into());
    element.min_w_0()
}

/// The "Next" button of the standard wizard footer.
pub(super) struct NextAction {
    label: &'static str,
    primary: bool,
    loading: Option<&'static str>,
}

impl NextAction {
    pub(super) fn secondary(label: &'static str) -> Self {
        Self {
            label,
            primary: false,
            loading: None,
        }
    }

    pub(super) fn primary(label: &'static str) -> Self {
        Self {
            primary: true,
            ..Self::secondary(label)
        }
    }

    /// Show `label` and disable the footer while `busy`.
    pub(super) fn loading_while(mut self, busy: bool, label: &'static str) -> Self {
        self.loading = busy.then_some(label);
        self
    }
}

/// Bottom bar of a wizard step.
pub(super) enum StepFooter {
    /// Back and Next buttons (`WizardStep`'s default footer).
    Nav(NextAction),
    /// A step-specific footer element.
    Custom(AnyElement),
}

impl AppRoot {
    /// One alert per scan warning (the first few), for Setup and Review.
    pub(super) fn scan_warning_alerts(&self, cx: &Context<Self>) -> Vec<AnyElement> {
        const SHOWN: usize = 3;
        let palette = cx.lumi();
        let warnings = &self.wizard.scan_warnings;
        let shown = warnings.iter().take(SHOWN).map(|warning| {
            ui::Alert::new(palette.warning)
                .title("Duplicate chapter")
                .body(warning.to_string())
                .into_any_element()
        });
        let hidden = warnings.len().saturating_sub(SHOWN);
        let more = (hidden > 0).then(|| {
            ui::Alert::new(palette.warning)
                .title(format!("{hidden} more duplicate chapters"))
                .into_any_element()
        });
        shown.chain(more).collect()
    }

    pub(crate) fn render_convert(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();

        if self.discovery_handoff_loading {
            return h_flex()
                .size_full()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(palette.text_muted)
                .child("Preparing downloaded chapters…")
                .into_any_element();
        }
        if let Some(error) = &self.discovery_handoff_error {
            return v_flex()
                .size_full()
                .items_center()
                .justify_center()
                .px_6()
                .child(
                    ui::Alert::new(palette.danger)
                        .title("Could not prepare download for conversion")
                        .body(error.clone())
                        .w_full()
                        .max_w(px(672.)),
                )
                .into_any_element();
        }

        match self.wizard.current_step {
            WizardStepId::Source => self.render_step_setup(window, cx),
            WizardStepId::Format => self.render_step_output(window, cx),
            WizardStepId::VolumeReview => self.render_step_volumes(window, cx),
            WizardStepId::PageEditor => self.render_step_page_editor(window, cx),
            WizardStepId::Review => self.render_step_review(window, cx),
            WizardStepId::Convert => self.render_step_run(window, cx),
        }
    }

    /// Lumi `<WizardStep>`: header, scrolling body, validation alert and footer.
    pub(super) fn wizard_step_shell(
        &self,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
        footer: StepFooter,
        body: impl IntoElement,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let review_errors: Vec<String> = self
            .wizard
            .current_blockers()
            .into_iter()
            .filter(|blocker| blocker.field == BlockedField::Review)
            .map(|blocker| blocker.message)
            .collect();
        let footer = match footer {
            StepFooter::Nav(next) => self.nav_footer(next, cx),
            StepFooter::Custom(footer) => footer,
        };

        v_flex()
            .size_full()
            .overflow_hidden()
            .child(
                v_flex()
                    .flex_none()
                    .px_5()
                    .py(px(14.))
                    .border_b_1()
                    .border_color(palette.border)
                    .child(
                        div()
                            .text_size(px(16.))
                            .line_height(px(24.))
                            .font_weight(FontWeight::BOLD)
                            .child(title.into()),
                    )
                    .child(
                        div()
                            .mt_0p5()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(palette.text_muted)
                            .child(description.into()),
                    ),
            )
            .child(
                div()
                    .id(("wizard-step-scroll", self.wizard.current_step as usize))
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.wizard_scroll[self.wizard.current_step as usize])
                    .when(Viewport::of(window).is_lg(), |scroll| scroll.px_5())
                    .when(!Viewport::of(window).is_lg(), |scroll| scroll.px_4())
                    .py_4()
                    .child(ui::motion::rise_in(
                        v_flex().gap_3().w_full().child(body),
                        ("wizard-step-body", self.wizard.current_step as usize),
                    )),
            )
            .when(!review_errors.is_empty(), |this| {
                this.child(ui::motion::rise_in(
                    div().flex_none().px_5().pb_3().child(
                        ui::Alert::new(palette.danger)
                            .title("Can't continue yet")
                            .body(validation_body(&review_errors)),
                    ),
                    "wizard-review-errors",
                ))
            })
            .child(footer)
            .into_any_element()
    }

    fn nav_footer(&self, next: NextAction, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let loading = next.loading.is_some();
        let back_disabled = !self.wizard.can_go_back() || loading;
        let summary = blocker_summary(&self.wizard.current_blockers());
        let variant = if next.primary {
            ui::ButtonVariant::Primary
        } else {
            ui::ButtonVariant::Secondary
        };

        h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap_2()
            .px_5()
            .py(px(14.))
            .border_t_1()
            .border_color(palette.border)
            .child(
                ui::Button::secondary("wizard-back", "Back")
                    .icon(IconName::ArrowLeft)
                    .disabled(back_disabled)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.wizard_go_back(window, cx);
                    })),
            )
            .child(div().flex_1())
            .when_some(summary, |row, summary| {
                row.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(palette.warning.fg)
                        .child(summary),
                )
            })
            .child(
                ui::Button::secondary("wizard-next", next.label)
                    .variant(variant)
                    .disabled(!self.wizard.can_advance() && !loading)
                    .trailing_icon(IconName::ArrowRight)
                    .busy(next.loading)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.wizard_try_next(window, cx);
                    })),
            )
            .into_any_element()
    }
}

/// A short problem or hint next to the field it belongs to.
pub(super) fn inline_note(message: impl Into<SharedString>, color: Hsla) -> Div {
    h_flex()
        .items_center()
        .gap_1()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(color)
        .child(Icon::from(IconName::CircleAlert).size(px(12.)).flex_none())
        .child(div().min_w_0().child(message.into()))
}

/// The blocker for `field` on the current step, if any.
pub(super) fn blocker_for(blockers: &[Blocker], field: BlockedField) -> Option<&Blocker> {
    blockers.iter().find(|blocker| blocker.field == field)
}

/// One error as plain text, several as a disc list (`<ul class="list-disc pl-4">`).
fn validation_body(errors: &[String]) -> AnyElement {
    match errors {
        [single] => single.clone().into_any_element(),
        many => v_flex()
            .pl_4()
            .children(many.iter().map(|error| {
                h_flex()
                    .items_start()
                    .gap_2()
                    .child("•")
                    .child(div().min_w_0().child(error.clone()))
            }))
            .into_any_element(),
    }
}
