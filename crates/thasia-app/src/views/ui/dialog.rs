use std::cell::RefCell;
use std::rc::Rc;

use crate::theme::ActiveLumi as _;
use gpui_kit::assets::IconName;
use gpui_kit::base::animation::ease_out_cubic;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::motion;

actions!(thasia_dialog, [DismissDialog]);

const DIALOG_CONTEXT: &str = "ThasiaDialog";

/// Escape dismisses while focus is inside a [`Dialog`].
pub(crate) fn bind_keys(cx: &mut App) {
    cx.bind_keys([KeyBinding::new(
        "escape",
        DismissDialog,
        Some(DIALOG_CONTEXT),
    )]);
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
    /// focus to the dialog.
    fn capture(&self, window: &mut Window, cx: &mut App) {
        if self.handle.contains_focused(window, cx) {
            return;
        }
        *self.return_to.borrow_mut() = window.focused(cx);
        let target = self.handle.clone();
        window.defer(cx, move |window, cx| window.focus(&target, cx));
    }
}

type Handler = Rc<dyn Fn(&mut Window, &mut App)>;

/// Lumi `<Dialog>`: a dimmed backdrop over its parent (which must be
/// `relative`) with a centred card under a header bar. Escape and a backdrop
/// click call `on_dismiss`, and focus moves into the dialog on open. The owner closes it by no longer rendering it and calling
/// [`DialogFocus::restore`].
#[derive(IntoElement)]
pub(crate) struct Dialog {
    id: ElementId,
    focus: DialogFocus,
    width: Pixels,
    title: Option<SharedString>,
    on_dismiss: Option<Handler>,
    children: Vec<AnyElement>,
}

impl Dialog {
    pub(crate) fn new(id: impl Into<ElementId>, focus: &DialogFocus) -> Self {
        Self {
            id: id.into(),
            focus: focus.clone(),
            width: px(512.),
            title: None,
            on_dismiss: None,
            children: Vec::new(),
        }
    }

    pub(crate) fn width(mut self, width: Pixels) -> Self {
        self.width = width;
        self
    }

    /// Header title, with a close button.
    pub(crate) fn title(mut self, title: impl Into<SharedString>) -> Self {
        self.title = Some(title.into());
        self
    }

    pub(crate) fn on_dismiss(mut self, handler: impl Fn(&mut Window, &mut App) + 'static) -> Self {
        self.on_dismiss = Some(Rc::new(handler));
        self
    }
}

impl_parent!(Dialog);

impl RenderOnce for Dialog {
    fn render(self, window: &mut Window, cx: &mut App) -> impl IntoElement {
        let lumi = cx.lumi();
        let viewport = window.viewport_size();
        let (view_w, view_h) = (f32::from(viewport.width), f32::from(viewport.height));
        self.focus.capture(window, cx);

        let dismiss = self.on_dismiss;
        let close_button = dismiss.clone();
        let card = v_flex()
            .id((self.id.clone(), "card"))
            .overflow_hidden()
            .rounded(px(16.))
            .border_1()
            .border_color(lumi.border)
            .shadow_2xl()
            .on_click(|_, _, cx| cx.stop_propagation())
            .bg(lumi.raised)
            .w(px(f32::from(self.width).min(view_w - 32.)))
            .max_h(px(view_h - 32.))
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
                            div()
                                .min_w_0()
                                .text_size(px(16.))
                                .line_height(px(24.))
                                .font_weight(FontWeight::BOLD)
                                .child(title),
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
            .child(motion::rise_in(card, enter_id))
            .with_animation(
                backdrop_id,
                Animation::new(motion::FAST).with_easing(ease_out_cubic),
                |backdrop, t| backdrop.opacity(t),
            )
    }
}
