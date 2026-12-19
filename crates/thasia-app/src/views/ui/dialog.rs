use std::cell::RefCell;
use std::rc::Rc;

use crate::theme::ActiveLumi as _;
use gpui_kit::assets::IconName;
use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::motion;

actions!(thasia_dialog, [DismissDialog, ConfirmDialog]);

const DIALOG_CONTEXT: &str = "ThasiaDialog";

/// Escape dismisses and Enter confirms while focus is inside a [`Dialog`].
/// A focused text input handles Enter itself, so confirming never fires while typing.
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("escape", DismissDialog, Some(DIALOG_CONTEXT)),
        KeyBinding::new("enter", ConfirmDialog, Some(DIALOG_CONTEXT)),
    ]);
}

/// Focus bookkeeping for one dialog: the handle that carries its key context
/// and the element that had focus when it opened. The owner creates it once,
/// passes it to every render of the [`Dialog`] and calls [`DialogFocus::restore`]
/// when it closes the dialog.
#[derive(Clone)]
pub(crate) struct DialogFocus {
    handle: FocusHandle,
    return_to: Rc<RefCell<Option<FocusHandle>>>,
}

impl DialogFocus {
    pub(crate) fn new(cx: &App) -> Self {
        Self {
            handle: cx.focus_handle(),
            return_to: Rc::default(),
        }
    }

    /// Give focus back to whatever held it before the dialog opened.
    pub(crate) fn restore(&self, window: &mut Window, cx: &mut App) {
        if let Some(previous) = self.return_to.borrow_mut().take() {
            window.focus(&previous, cx);
        }
    }

    /// On the dialog's first frame, remember the previous focus owner and move
    /// focus to `target` (or the dialog itself).
    fn capture(&self, target: Option<FocusHandle>, window: &mut Window, cx: &mut App) {
        if self.handle.contains_focused(window, cx) {
            return;
        }
        *self.return_to.borrow_mut() = window.focused(cx);
        let target = target.unwrap_or_else(|| self.handle.clone());
        window.defer(cx, move |window, cx| window.focus(&target, cx));
    }
}

/// Where a [`Dialog`] sits over its backdrop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum DialogPlacement {
    /// Centred card with a header bar, as Lumi's `<Dialog>`.
    Center,
    /// Right-hand sheet that holds its own header.
    Sheet,
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Lumi `<Dialog>`: a dimmed backdrop over its parent (which must be
/// `relative`) with a rounded card. Escape and a backdrop click call
/// `on_dismiss`, Enter calls `on_confirm`, and focus moves into the dialog on
/// open. The owner closes it by no longer rendering it and calling
/// [`DialogFocus::restore`].
#[derive(IntoElement)]
pub(crate) struct Dialog {
    id: ElementId,
    focus: DialogFocus,
    placement: DialogPlacement,
    width: Pixels,
    title: Option<SharedString>,
    description: Option<SharedString>,
    initial_focus: Option<FocusHandle>,
    on_dismiss: Option<Handler>,
    on_confirm: Option<Handler>,
    children: Vec<AnyElement>,
}

impl Dialog {
    pub(crate) fn new(id: impl Into<ElementId>, focus: &DialogFocus) -> Self {
        Self {
            id: id.into(),
            focus: focus.clone(),
            placement: DialogPlacement::Center,
            width: px(512.),
            title: None,
            description: None,
            initial_focus: None,
            on_dismiss: None,
            on_confirm: None,
            children: Vec::new(),
        }
    }

    pub(crate) fn placement(mut self, placement: DialogPlacement) -> Self {
        self.placement = placement;
        self
    }

    pub(crate) fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// Header title of a centred dialog, with a close button.
    pub(crate) fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub(crate) fn description(mut self, description: impl Into<SharedString>) -> Self {
        self.description = Some(description.into());
        self
    }

    /// Element inside the dialog that takes focus on open, such as its search input.
    pub(crate) fn initial_focus(mut self, handle: FocusHandle) -> Self {
        self.initial_focus = Some(handle);
        self
    }

    pub(crate) fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }

    pub(crate) fn on_confirm(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_confirm = Some(Rc::new(handler));
        self
    }
}

impl_parent!(Dialog);

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let viewport = window.viewport_size();
        let (view_w, view_h) = (f32::from(viewport.width), f32::from(viewport.height));
        self.focus.capture(self.initial_focus, window, cx);

        let dismiss = self.on_dismiss;
        let close_button = dismiss.clone();
        let card = v_flex()
            .id((self.id.clone(), "card"))
            .overflow_hidden()
            .rounded(px(if self.placement == DialogPlacement::Center {
                16.
            } else {
                12.
            }))
            .border_1()
            .border_color(lumi.border)
            .shadow_2xl()
            .on_click(|_, _, cx| cx.stop_propagation())
            .map(|card| match self.placement {
                DialogPlacement::Center => card
                    .bg(lumi.raised)
                    .w(px(f32::from(self.width).min(view_w - 32.)))
                    .max_h(px(view_h - 32.)),
                DialogPlacement::Sheet => card
                    .absolute()
                    .top(px(40.))
                    .bottom(px(40.))
                    .right(px(24.))
                    .w(px(f32::from(self.width).min(view_w - 128.)))
                    .bg(lumi.bg)
                    .p_3(),
            })
            .when_some(self.title, |card, title| {
                card.child(
                    h_flex()
                        .flex_none()
                        .items_start()
                        .justify_between()
                        .gap_4()
                        .px_4()
                        .py_3()
                        .bg(lumi.surface)
                        .border_b_1()
                        .border_color(lumi.border)
                        .child(
                            v_flex()
                                .min_w_0()
                                .child(
                                    div()
                                        .text_size(px(16.))
                                        .line_height(px(24.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(title),
                                )
                                .when_some(self.description, |col, description| {
                                    col.child(
                                        div()
                                            .mt_1()
                                            .text_size(px(14.))
                                            .line_height(px(20.))
                                            .text_color(lumi.text_muted)
                                            .child(description),
                                    )
                                }),
                        )
                        .child(
                            div()
                                .id((self.id.clone(), "close"))
                                .p_1()
                                .rounded(px(8.))
                                .cursor_pointer()
                                .text_color(lumi.text_muted)
                                .hover(|style| style.bg(lumi.bg).text_color(lumi.text))
                                .child(Icon::from(IconName::X).size(px(16.)))
                                .on_click(move |_, window, cx| {
                                    if let Some(handler) = &close_button {
                                        handler(window, cx);
                                    }
                                }),
                        ),
                )
            })
            .children(self.children);

        let enter_id = ElementId::from((self.id.clone(), "enter"));
        let backdrop_id = ElementId::from((self.id.clone(), "backdrop"));
        let backdrop_dismiss = dismiss.clone();
        let confirm = self.on_confirm;
        div()
            .id(self.id)
            .role(Role::Dialog)
            .key_context(DIALOG_CONTEXT)
            .track_focus(&self.focus.handle)
            .absolute()
            .inset_0()
            .bg(lumi.overlay)
            .flex()
            .items_center()
            .justify_center()
            .on_click(move |_, window, cx| {
                if let Some(handler) = &backdrop_dismiss {
                    handler(window, cx);
                }
            })
            .on_action(move |_: &DismissDialog, window, cx| {
                if let Some(handler) = &dismiss {
                    handler(window, cx);
                }
            })
            .on_action(move |_: &ConfirmDialog, window, cx| {
                if let Some(handler) = &confirm {
                    handler(window, cx);
                }
            })
            .child(match self.placement {
                DialogPlacement::Center => motion::rise_in(card, enter_id).into_any_element(),
                // The sheet is absolutely positioned, so it slides in from the
                // right edge instead of rising.
                DialogPlacement::Sheet => card
                    .with_animation(
                        enter_id,
                        Animation::new(motion::BASE).with_easing(ease_out_cubic),
                        |card, t| card.opacity(t).right(px(24. - 16. * (1. - t))),
                    )
                    .into_any_element(),
            })
            .with_animation(
                backdrop_id,
                Animation::new(motion::FAST).with_easing(ease_out_cubic),
                |backdrop, t| backdrop.opacity(t),
            )
    }
}
