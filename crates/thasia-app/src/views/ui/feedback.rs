use crate::theme::{ActiveLumi as _, Tone};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Lumi `<Alert>`: a rounded-xl tinted box with an optional bold title and a
/// 12px body. The body takes any element, so lists and rich content fit.
#[derive(IntoElement)]
pub(crate) struct Alert {
    tone: Tone,
    title: Option<SharedString>,
    body: Option<AnyElement>,
    style: StyleRefinement,
}

impl Alert {
    pub(crate) fn new(tone: Tone) -> Self {
        Self {
            tone,
            title: None,
            body: None,
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub(crate) fn body(mut self, body: impl IntoElement) -> Self {
        self.body = Some(body.into_any_element());
        self
    }
}

impl_styled!(Alert);

impl RenderOnce for Alert {
    fn render(self, _window: &mut Window, _cx: &mut App) -> impl IntoElement {
        let tone = self.tone;
        let mut alert = v_flex()
            .rounded(px(16.))
            .border_1()
            .border_color(tone.border)
            .bg(tone.bg)
            .px_4()
            .py_3()
            .text_color(tone.fg)
            .when_some(self.title, |this, title| {
                this.child(
                    div()
                        .mb_1()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::BOLD)
                        .child(title),
                )
            })
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(19.5))
                    .text_color(tone.fg.opacity(0.9))
                    .children(self.body),
            );
        alert.style().refine(&self.style);
        alert
    }
}

/// Lumi `<EmptyState>`: a dashed, centred panel with an icon, a bold title,
/// a description and an optional action row.
#[derive(IntoElement)]
pub(crate) struct EmptyState {
    icon: AnyElement,
    title: SharedString,
    description: SharedString,
    actions: Option<AnyElement>,
    style: StyleRefinement,
}

impl EmptyState {
    pub(crate) fn new(
        icon: impl IntoElement,
        title: impl Into<SharedString>,
        description: impl Into<SharedString>,
    ) -> Self {
        Self {
            icon: icon.into_any_element(),
            title: title.into(),
            description: description.into(),
            actions: None,
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn actions(mut self, actions: impl IntoElement) -> Self {
        self.actions = Some(actions.into_any_element());
        self
    }
}

impl_styled!(EmptyState);

impl RenderOnce for EmptyState {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let mut state = v_flex()
            .items_center()
            .justify_center()
            .rounded(px(16.))
            .border_1()
            .border_dashed()
            .border_color(lumi.border)
            .bg(lumi.surface)
            .px_6()
            .py_10()
            .text_center()
            .child(div().mb_3().text_color(lumi.text_muted).child(self.icon))
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(lumi.text)
                    .child(self.title),
            )
            .child(
                div()
                    .mt_1()
                    .max_w(px(384.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(lumi.text_muted)
                    .child(self.description),
            )
            .when_some(self.actions, |this, actions| {
                this.child(
                    h_flex()
                        .mt_4()
                        .flex_wrap()
                        .justify_center()
                        .gap_2()
                        .child(actions),
                )
            });
        state.style().refine(&self.style);
        state
    }
}

/// Lumi `<ProgressBar>`: a bordered full-round track with a `fill` coloured
/// bar covering `fraction` (clamped to 0..=1) of its width. The track is 6px high.
/// The fill springs to a new fraction, so `id` must stay stable per bar.
#[derive(IntoElement)]
pub(crate) struct ProgressBar {
    id: ElementId,
    fraction: f32,
    fill: Hsla,
    height: Pixels,
    style: StyleRefinement,
}

impl ProgressBar {
    pub(crate) fn new(id: impl Into<ElementId>, fraction: f32, fill: Hsla) -> Self {
        Self {
            id: id.into(),
            fraction,
            fill,
            height: px(6.),
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn height(mut self, height: Pixels) -> Self {
        self.height = height;
        self
    }
}

impl_styled!(ProgressBar);

impl RenderOnce for ProgressBar {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let mut bar = div()
            .w_full()
            .h(self.height)
            .flex_none()
            .rounded_full()
            .border_1()
            .border_color(lumi.border)
            .bg(lumi.bg)
            .overflow_hidden()
            .child(div().h_full().rounded_full().bg(self.fill).with_spring(
                self.id,
                super::motion::settle().to(self.fraction.clamp(0., 1.)),
                // A spring that never overshoots stays within 0..=1.
                |fill, fraction: f32| fill.w(relative(fraction)),
            ));
        bar.style().refine(&self.style);
        bar
    }
}

/// The 6px pulsing dot Lumi's `<Button loading>` shows before its loading label.
pub(super) fn pulse_dot(id: impl Into<ElementId>, color: Hsla) -> impl IntoElement {
    super::motion::pulse(div().size(px(6.)).rounded_full().bg(color), id)
}
