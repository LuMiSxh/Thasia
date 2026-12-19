use crate::theme::{self, ActiveLumi as _};
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// A borderless block of settings or content: a semibold title, an optional
/// muted one-line description and right-aligned actions, then the body.
/// Children are rows; a hairline separates them and each is at least 44px
/// tall. A single child renders as a free-form body.
#[derive(IntoElement)]
pub(crate) struct Section {
    title: SharedString,
    description: Option<SharedString>,
    actions: Option<AnyElement>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Section {
    pub(crate) fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            description: None,
            actions: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Controls aligned to the right of the heading.
    pub(crate) fn actions(mut self, actions: impl IntoElement) -> Self {
        self.actions = Some(actions.into_any_element());
        self
    }
}

impl_styled!(Section);
impl_parent!(Section);

impl RenderOnce for Section {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let rows = self
            .children
            .into_iter()
            .map(|row| {
                v_flex()
                    .w_full()
                    .min_h(px(44.))
                    .justify_center()
                    .py_2p5()
                    .child(row)
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        let mut section = v_flex()
            .w_full()
            .gap_2()
            .child(
                h_flex()
                    .w_full()
                    .items_start()
                    .justify_between()
                    .gap_4()
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_color(lumi.text)
                                    .child(self.title),
                            )
                            .when_some(self.description, |this, description| {
                                this.child(
                                    div()
                                        .mt_0p5()
                                        .text_size(px(13.))
                                        .line_height(px(18.))
                                        .text_color(lumi.text_muted)
                                        .whitespace_normal()
                                        .child(description),
                                )
                            }),
                    )
                    .when_some(self.actions, |this, actions| {
                        this.child(h_flex().items_center().gap_2().flex_none().child(actions))
                    }),
            )
            .when(!rows.is_empty(), |section| {
                section.child(v_flex().w_full().children(separated(rows, lumi.border)))
            });
        section.style().refine(&self.style);
        section
    }
}

/// A single-column stack of [`Section`]s capped at 720px and centred, with a
/// hairline and generous space between them.
#[derive(IntoElement)]
pub(crate) struct Sections {
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Sections {
    pub(crate) fn new() -> Self {
        Self {
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }
}

impl_styled!(Sections);
impl_parent!(Sections);

impl RenderOnce for Sections {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let spaced = self
            .children
            .into_iter()
            .map(|section| div().py(px(15.)).child(section).into_any_element())
            .collect();
        let mut stack = v_flex()
            .w_full()
            .max_w(px(720.))
            .mx_auto()
            .children(separated(spaced, cx.lumi().border));
        stack.style().refine(&self.style);
        stack
    }
}

/// A plain figure: a large value over a muted label and optional detail line.
#[derive(IntoElement)]
pub(crate) struct Stat {
    label: SharedString,
    value: SharedString,
    detail: Option<SharedString>,
    value_color: Option<Hsla>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl Stat {
    pub(crate) fn new(label: impl Into<SharedString>, value: impl Into<SharedString>) -> Self {
        Self {
            label: label.into(),
            value: value.into(),
            detail: None,
            value_color: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn detail(mut self, detail: impl Into<SharedString>) -> Self {
        self.detail = Some(detail.into());
        self
    }

    pub(crate) fn value_color(mut self, color: Hsla) -> Self {
        self.value_color = Some(color);
        self
    }
}

impl_styled!(Stat);
impl_parent!(Stat);

impl RenderOnce for Stat {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let muted = |text: SharedString| {
            div()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(lumi.text_muted)
                .child(text)
        };
        let mut stat = v_flex()
            .min_w_0()
            .child(
                div()
                    .text_size(px(24.))
                    .line_height(px(32.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(self.value_color.unwrap_or(lumi.text))
                    .child(self.value),
            )
            .child(muted(self.label))
            .when_some(self.detail, |this, detail| this.child(muted(detail)))
            .children(self.children);
        stat.style().refine(&self.style);
        stat
    }
}

/// `items` with a 1px `color` rule between each pair.
fn separated(items: Vec<AnyElement>, color: Hsla) -> Vec<AnyElement> {
    let mut out = Vec::with_capacity(items.len() * 2);
    for (i, item) in items.into_iter().enumerate() {
        if i > 0 {
            out.push(
                div()
                    .w_full()
                    .border_t_1()
                    .border_color(color)
                    .into_any_element(),
            );
        }
        out.push(item);
    }
    out
}

/// A 14px muted icon before a `text-sm font-medium` label.
#[derive(IntoElement)]
pub(crate) struct IconLabel {
    icon: IconName,
    label: SharedString,
    style: StyleRefinement,
}

impl IconLabel {
    pub(crate) fn new(icon: IconName, label: impl Into<SharedString>) -> Self {
        Self {
            icon,
            label: label.into(),
            style: StyleRefinement::default(),
        }
    }
}

impl_styled!(IconLabel);

impl RenderOnce for IconLabel {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let mut row = h_flex()
            .items_center()
            .gap_2()
            .child(
                Icon::from(self.icon)
                    .size(px(14.))
                    .flex_none()
                    .text_color(lumi.text_muted),
            )
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(self.label),
            );
        row.style().refine(&self.style);
        row
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Orientation {
    Horizontal,
    Vertical,
}

/// Lumi `<FieldRow>`: a 14px medium label over an optional 12px muted hint,
/// with the children as the control. Horizontal puts the control to the right
/// of the label; vertical lets it span the width below.
#[derive(IntoElement)]
pub(crate) struct FieldRow {
    orientation: Orientation,
    label: SharedString,
    hint: Option<SharedString>,
    children: Vec<AnyElement>,
    style: StyleRefinement,
}

impl FieldRow {
    fn new(orientation: Orientation, label: impl Into<SharedString>) -> Self {
        Self {
            orientation,
            label: label.into(),
            hint: None,
            children: Vec::new(),
            style: StyleRefinement::default(),
        }
    }

    pub(crate) fn horizontal(label: impl Into<SharedString>) -> Self {
        Self::new(Orientation::Horizontal, label)
    }

    pub(crate) fn vertical(label: impl Into<SharedString>) -> Self {
        Self::new(Orientation::Vertical, label)
    }

    pub(crate) fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }
}

impl_styled!(FieldRow);
impl_parent!(FieldRow);

impl RenderOnce for FieldRow {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let label = v_flex()
            .min_w_0()
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(lumi.text)
                    .child(self.label),
            )
            .when_some(self.hint, |this, hint| {
                this.child(
                    div()
                        .mt_0p5()
                        .text_size(px(12.))
                        .line_height(px(19.5))
                        .text_color(lumi.text_muted)
                        .whitespace_normal()
                        .child(hint),
                )
            });
        let mut row = match self.orientation {
            Orientation::Horizontal => h_flex()
                .w_full()
                .items_center()
                .justify_between()
                .gap_4()
                .child(label.flex_1())
                .child(
                    h_flex()
                        .flex_none()
                        .items_center()
                        .gap_2()
                        .children(self.children),
                ),
            Orientation::Vertical => v_flex()
                .w_full()
                .gap_4()
                .child(label)
                .child(v_flex().gap_2().children(self.children)),
        };
        row.style().refine(&self.style);
        row
    }
}

/// Monospace path box. By default a long
/// value is truncated on one line; [`PathDisplay::wrapped`] wraps it over
/// several lines instead (the Review step).
#[derive(IntoElement)]
pub(crate) struct PathDisplay {
    value: SharedString,
    empty: SharedString,
    error: bool,
    wrapped: bool,
    style: StyleRefinement,
}

impl PathDisplay {
    /// `empty` is shown muted when `value` is blank.
    pub(crate) fn new(value: impl Into<SharedString>, empty: impl Into<SharedString>) -> Self {
        Self {
            value: value.into(),
            empty: empty.into(),
            error: false,
            wrapped: false,
            style: StyleRefinement::default(),
        }
    }

    /// Tint the frame with the danger red.
    pub(crate) fn error(mut self, error: bool) -> Self {
        self.error = error;
        self
    }

    pub(crate) fn wrapped(mut self) -> Self {
        self.wrapped = true;
        self
    }
}

impl_styled!(PathDisplay);

impl RenderOnce for PathDisplay {
    fn render(self, _window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let has_value = !self.value.trim().is_empty();
        let text = if has_value { self.value } else { self.empty };
        let text_color = if has_value {
            lumi.text
        } else {
            lumi.text_muted
        };
        let frame = h_flex()
            .min_h(px(36.))
            .items_center()
            .px_3()
            .py_2()
            .rounded(px(12.))
            .border_1()
            .border_color(if self.error {
                lumi.danger.border
            } else {
                lumi.border
            })
            .bg(if self.error { lumi.danger.bg } else { lumi.bg });
        let mut frame = if self.wrapped {
            frame
                .w_full()
                .min_w_0()
                .font_family(theme::MONO_FAMILY)
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(text_color)
                .child(text)
        } else {
            frame.min_w_0().flex_1().overflow_hidden().child(
                div()
                    .min_w_0()
                    .truncate()
                    .font_family(theme::MONO_FAMILY)
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(text_color)
                    .child(text),
            )
        };
        frame.style().refine(&self.style);
        frame
    }
}
