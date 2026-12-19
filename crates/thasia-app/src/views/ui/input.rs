use std::rc::Rc;

use crate::theme::ActiveLumi as _;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::motion;

type SelectHandler = Rc<dyn Fn(usize, &mut Window, &mut App)>;
type ChangeHandler = Box<dyn Fn(bool, &mut Window, &mut App)>;

/// Lumi `<Input>` chrome: sentence-case label (as in `FieldRow`), a 34px bordered field and a
/// caption. GPUI Kit's `Input` supplies the text editing; its frame is
/// restyled. An `error` swaps the caption for a danger-toned message and tints
/// the frame, as Lumi's `<Input error>` does.
#[derive(IntoElement)]
pub(crate) struct InputField {
    state: Entity<InputState>,
    label: Option<SharedString>,
    hint: Option<SharedString>,
    error: Option<SharedString>,
    style: StyleRefinement,
}

impl InputField {
    pub(crate) fn new(state: &Entity<InputState>) -> Self {
        Self {
            state: state.clone(),
            label: None,
            hint: None,
            error: None,
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    pub(crate) fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    pub(crate) fn error(mut self, error: impl Into<SharedString>) -> Self {
        self.error = Some(error.into());
        self
    }
}

impl_styled!(InputField);

impl RenderOnce for InputField {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let invalid = self.error.is_some();
        let mut field = v_flex()
            .w_full()
            .gap_1p5()
            .when_some(self.label, |this, label| {
                this.child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(lumi.text)
                        .child(label),
                )
            })
            .child(
                Styled::h(Input::new(&self.state), px(34.))
                    .w_full()
                    .px_3()
                    .rounded(px(12.))
                    .when(invalid, |input| {
                        input.border_color(lumi.danger.border).bg(lumi.danger.bg)
                    })
                    .when(!invalid, |input| input.bg(lumi.bg))
                    .text_size(px(14.)),
            )
            .when_some(self.error, |this, error| {
                this.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(16.))
                        .text_color(lumi.danger.fg)
                        .child(error),
                )
            })
            .when_some(self.hint.filter(|_| !invalid), |this, hint| {
                this.child(
                    div()
                        .text_size(px(12.))
                        .line_height(px(19.5))
                        .text_color(lumi.text_muted)
                        .child(hint),
                )
            });
        field.style().refine(&self.style);
        field
    }
}

/// Lumi `<SegmentedControl>`: a raised surface pill with an accent border marks
/// the selected option. GPUI Kit's `TabBar::segmented()` paints its pill in the
/// window background, which is the Lumi bar colour in dark mode. A disabled
/// control is dimmed to 40% and ignores clicks.
#[derive(IntoElement)]
pub(crate) struct SegmentedControl {
    id: ElementId,
    options: Vec<&'static str>,
    selected: usize,
    disabled: bool,
    on_select: Option<SelectHandler>,
    style: StyleRefinement,
}

impl SegmentedControl {
    pub(crate) fn new(id: impl Into<ElementId>, options: &[&'static str], selected: usize) -> Self {
        Self {
            id: id.into(),
            options: options.to_vec(),
            selected,
            disabled: false,
            on_select: None,
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Called with the index of a newly chosen option; the selected one is inert.
    pub(crate) fn on_select(
        mut self,
        handler: impl Fn(usize, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_select = Some(Rc::new(handler));
        self
    }
}

impl_styled!(SegmentedControl);

impl RenderOnce for SegmentedControl {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let disabled = self.disabled;
        let columns = u16::try_from(self.options.len().max(1)).unwrap_or(u16::MAX);
        let count = f32::from(columns);
        // One pill slides under the options instead of each option painting its
        // own, so a new selection glides there rather than jumping.
        let pill = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(relative(1. / count))
            .rounded(px(8.))
            .border_1()
            .border_color(lumi.accent)
            .bg(lumi.raised)
            .shadow_sm()
            .with_spring(
                (self.id.clone(), "pill"),
                motion::settle().to(self.selected as f32),
                move |pill, index: f32| pill.left(relative(index / count)),
            );
        // Equal columns as wide as the widest label, so the pill's `i / n`
        // offset lines up and no label gets another's spare width.
        let options = div()
            .relative()
            .grid()
            .grid_cols_min_content(columns)
            .w_full()
            .child(pill)
            .children(self.options.into_iter().enumerate().map(|(index, label)| {
                let selected = index == self.selected;
                let on_select = self.on_select.clone();
                div()
                    .id(index)
                    .flex()
                    .justify_center()
                    .px_3()
                    .py_1()
                    .rounded(px(8.))
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(if selected {
                        lumi.accent
                    } else {
                        lumi.text_muted
                    })
                    .when(!disabled && !selected, |option| {
                        option
                            .cursor_pointer()
                            .hover(|style| style.text_color(lumi.text))
                            .when_some(on_select, |option, on_select| {
                                option.on_click(move |_, window, cx| on_select(index, window, cx))
                            })
                    })
                    .child(div().relative().child(label))
            }));
        let mut bar = h_flex()
            .id(self.id)
            .p(px(2.))
            .rounded(px(12.))
            .border_1()
            .border_color(lumi.border_strong)
            .bg(lumi.bg)
            .when(disabled, |bar| bar.opacity(0.4))
            .when(!disabled, |bar| {
                bar.hover(|style| style.border_color(lumi.accent.opacity(0.4)))
            })
            .child(options);
        bar.style().refine(&self.style);
        bar
    }
}

/// Lumi `<Toggle>`: a 36x20 rounded-md track with a square thumb. Checked is an
/// accent track with an on-accent thumb; unchecked is a bordered track with a
/// light (white in light mode, muted in dark) thumb. GPUI Kit's `Switch` has a single thumb colour and round shapes.
#[derive(IntoElement)]
pub(crate) struct Toggle {
    id: ElementId,
    checked: bool,
    label: Option<SharedString>,
    on_change: Option<ChangeHandler>,
    style: StyleRefinement,
}

impl Toggle {
    pub(crate) fn new(id: impl Into<ElementId>, checked: bool) -> Self {
        Self {
            id: id.into(),
            checked,
            label: None,
            on_change: None,
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn label(mut self, label: impl Into<SharedString>) -> Self {
        self.label = Some(label.into());
        self
    }

    /// Called with the new checked state.
    pub(crate) fn on_change(
        mut self,
        handler: impl Fn(bool, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_change = Some(Box::new(handler));
        self
    }
}

impl_styled!(Toggle);

impl RenderOnce for Toggle {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let checked = self.checked;
        let track = div()
            .relative()
            .flex_none()
            .w(px(36.))
            .h(px(20.))
            .rounded(px(8.))
            .border_1()
            .map(|track| {
                if checked {
                    track.border_color(lumi.accent).bg(lumi.accent_fill)
                } else {
                    track
                        .border_color(lumi.border_strong)
                        .bg(lumi.bg)
                        .group_hover("toggle", |style| {
                            style.border_color(lumi.accent.opacity(0.4))
                        })
                }
            })
            .child(
                div()
                    .absolute()
                    .top(px(2.))
                    .size(px(14.))
                    .rounded(px(6.))
                    .border_1()
                    .shadow_sm()
                    .map(|thumb| {
                        if checked {
                            thumb
                                .border_color(gpui_kit::transparent_black())
                                .bg(lumi.on_accent)
                        } else {
                            thumb.border_color(lumi.border_strong).bg(lumi.toggle_thumb)
                        }
                    })
                    .with_spring(
                        (self.id.clone(), "thumb"),
                        motion::settle().to(if checked { 1. } else { 0. }),
                        // The thumb travels 16px between its off and on stops.
                        |thumb, travel: f32| thumb.left(px(2. + 16. * travel)),
                    ),
            );
        let mut toggle = h_flex()
            .id(self.id)
            .group("toggle")
            .items_center()
            .gap(px(10.))
            .cursor_pointer()
            .child(track)
            .when_some(self.label, |this, label| {
                this.child(
                    div()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(lumi.text)
                        .child(label),
                )
            });
        toggle.style().refine(&self.style);
        toggle.when_some(self.on_change, |toggle, on_change| {
            toggle.on_click(move |_, window, cx| on_change(!checked, window, cx))
        })
    }
}
