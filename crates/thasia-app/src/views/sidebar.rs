use crate::app::{AppRoot, Route};
use crate::images;
use crate::state::wizard::{StepAccess, WizardStepId};
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::tooltip::Tooltip;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

/// Highlight behind the active item; absolute so it does not shift the content.
/// One entry of the main navigation.
#[derive(Clone, Copy)]
struct NavItem {
    id: &'static str,
    label: &'static str,
    icon: IconName,
    route: Route,
}

const NAV_ITEMS: [NavItem; 4] = [
    NavItem {
        id: "nav-home",
        label: "Home",
        icon: IconName::House,
        route: Route::Home,
    },
    NavItem {
        id: "nav-convert",
        label: "Convert",
        icon: IconName::FileSignal,
        route: Route::Convert,
    },
    NavItem {
        id: "nav-discover",
        label: "Discover",
        icon: IconName::Search,
        route: Route::Discover,
    },
    NavItem {
        id: "nav-settings",
        label: "Settings",
        icon: IconName::Settings,
        route: Route::Settings,
    },
];

fn active_pill(cx: &App) -> Div {
    let palette = cx.lumi();
    div()
        .absolute()
        .inset_0()
        .rounded(px(8.))
        .border_1()
        .border_color(palette.accent.opacity(0.25))
        .bg(palette.accent.opacity(0.08))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StepStatus {
    Done,
    Active,
    Conditional,
    Locked,
}

impl AppRoot {
    pub(crate) fn render_sidebar(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.lumi();
        let collapsed = self.prefs.sidebar_collapsed;
        let wizard_mode = self.route == Route::Convert;
        let locked = self.wizard.converting;
        let pfp = images::pfp_image();

        v_flex()
            .h_full()
            .w(if collapsed { px(48.) } else { px(200.) })
            .flex_none()
            .bg(palette.raised)
            .border_r_1()
            .border_color(palette.border)
            .py_3()
            .justify_between()
            .overflow_hidden()
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .overflow_hidden()
                    // Brand header
                    .child(
                        h_flex()
                            .h(px(44.))
                            .flex_none()
                            .items_center()
                            .px_2()
                            .child(
                                div()
                                    .id("sidebar-brand-home")
                                    .flex()
                                    .size(px(32.))
                                    .flex_none()
                                    .items_center()
                                    .justify_center()
                                    .rounded(px(8.))
                                    .border_1()
                                    .border_color(palette.border)
                                    .bg(palette.surface)
                                    .when(locked, |s| s.opacity(0.4))
                                    .when(!locked, |s| {
                                        s.cursor_pointer()
                                            .hover(|h| h.border_color(palette.accent.opacity(0.4)))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.navigate(Route::Home, window, cx);
                                            }))
                                    })
                                    .child(match pfp {
                                        Some(image) => img(ImageSource::Render(image))
                                            .size(px(24.))
                                            .rounded(px(6.))
                                            .object_fit(ObjectFit::Cover)
                                            .into_any_element(),
                                        None => Icon::from(IconName::BookOpen)
                                            .size(px(16.))
                                            .text_color(palette.accent)
                                            .into_any_element(),
                                    }),
                            )
                            .when(!collapsed, |this| {
                                this.child(
                                    v_flex()
                                        .ml_2()
                                        .min_w_0()
                                        .child(
                                            ui::tracked_text("THASIA", 12., 0.1)
                                                .line_height(px(16.))
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(palette.accent),
                                        )
                                        .child(
                                            ui::tracked_text(
                                                if wizard_mode { "STEPS" } else { "WORKSPACE" },
                                                9.,
                                                0.05,
                                            )
                                            .line_height(px(12.))
                                            .text_color(palette.text_muted),
                                        ),
                                )
                            }),
                    )
                    // Main nav or wizard step list
                    .child(
                        v_flex()
                            .mt_3()
                            .flex_1()
                            .gap_1()
                            .px_2()
                            .when(!wizard_mode, |this| {
                                this.children(
                                    NAV_ITEMS
                                        .iter()
                                        .map(|item| self.nav_item(item, collapsed, locked, cx)),
                                )
                            })
                            .when(wizard_mode, |this| {
                                this.when(!collapsed, |col| {
                                    col.child(
                                        div().px_2().pb_2().child(
                                            ui::tracked_text("WIZARD", 12., 0.05)
                                                .font_weight(FontWeight::BOLD)
                                                .text_color(palette.text_muted),
                                        ),
                                    )
                                })
                                .children(
                                    WizardStepId::ALL
                                        .into_iter()
                                        .map(|step| self.wizard_step_item(step, collapsed, cx)),
                                )
                            }),
                    ),
            )
            // Bottom theme + collapse actions
            .child(
                v_flex()
                    .flex_none()
                    .gap_1()
                    .px_2()
                    .child(sidebar_action_button(
                        "sidebar-theme-toggle",
                        if self.dark {
                            IconName::Sun
                        } else {
                            IconName::Moon
                        },
                        if self.dark { "Light mode" } else { "Dark mode" },
                        collapsed,
                        palette.text,
                        cx,
                        cx.listener(|this, _, _, cx| this.toggle_theme(cx)),
                    ))
                    .child(sidebar_action_button(
                        "sidebar-collapse-toggle",
                        if collapsed {
                            IconName::ChevronRight
                        } else {
                            IconName::ChevronLeft
                        },
                        "Collapse",
                        collapsed,
                        palette.accent,
                        cx,
                        cx.listener(|this, _, _, cx| this.toggle_sidebar(cx)),
                    )),
            )
    }

    fn nav_item(
        &self,
        item: &NavItem,
        collapsed: bool,
        locked: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let NavItem {
            id,
            label,
            icon,
            route,
        } = *item;
        let palette = cx.lumi();
        let active = self.route == route;
        let disabled = locked && !active;

        h_flex()
            .id(id)
            .h(px(32.))
            .rounded(px(8.))
            .items_center()
            .when(collapsed, |s| s.w(px(32.)).justify_center())
            .when(!collapsed, |s| s.w_full().gap_2().px_2().justify_start())
            .relative()
            .when(active, |s| {
                s.text_color(palette.text).child(active_pill(cx))
            })
            .when(!active && !disabled, |s| {
                s.cursor_pointer()
                    .text_color(palette.text_muted)
                    .hover(|h| h.bg(palette.surface).text_color(palette.text))
            })
            .when(disabled, |s| s.opacity(0.4).text_color(palette.text_muted))
            .when(!disabled, |s| {
                s.on_click(cx.listener(move |this, _, window, cx| {
                    this.navigate(route, window, cx);
                }))
            })
            .child(Icon::from(icon).size(px(15.)).text_color(if active {
                palette.accent
            } else {
                palette.text_muted
            }))
            .when(!collapsed, |s| {
                s.child(div().min_w_0().truncate().text_size(px(14.)).child(label))
            })
            .into_any_element()
    }

    fn wizard_step_item(
        &self,
        step: WizardStepId,
        collapsed: bool,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let access = self.wizard.step_access(step);
        let status = if access == StepAccess::Current {
            StepStatus::Active
        } else if !self.wizard.is_step_enabled(step) {
            StepStatus::Conditional
        } else if self.wizard.completed_steps.contains(&step) {
            StepStatus::Done
        } else {
            StepStatus::Locked
        };

        let clickable = access == StepAccess::Reachable;
        let lock_reason = match &access {
            StepAccess::Locked(reason) => Some(SharedString::from(reason.clone())),
            _ => None,
        };

        let indicator: AnyElement = match status {
            StepStatus::Done => div()
                .flex()
                .size(px(16.))
                .flex_none()
                .items_center()
                .justify_center()
                .rounded_full()
                .bg(palette.accent_fill)
                .child(
                    Icon::from(IconName::Check)
                        .size(px(10.))
                        .text_color(palette.on_accent),
                )
                .into_any_element(),
            StepStatus::Active => div()
                .flex()
                .size(px(16.))
                .flex_none()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(8.))
                        .rounded_full()
                        .border_2()
                        .border_color(palette.accent),
                )
                .into_any_element(),
            StepStatus::Conditional => div()
                .flex()
                .size(px(16.))
                .flex_none()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(12.))
                        .rounded_full()
                        .border_1()
                        .border_dashed()
                        .border_color(palette.border_strong),
                )
                .into_any_element(),
            StepStatus::Locked => div()
                .flex()
                .size(px(16.))
                .flex_none()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(12.))
                        .rounded_full()
                        .border_1()
                        .border_color(palette.border_strong),
                )
                .into_any_element(),
        };

        h_flex()
            .id(("wizard-step", step as usize))
            .h(px(32.))
            .rounded(px(8.))
            .items_center()
            .when(collapsed, |s| s.w(px(32.)).justify_center())
            .when(!collapsed, |s| s.w_full().gap_2().px_2().justify_start())
            .relative()
            .when(status == StepStatus::Active, |s| {
                s.text_color(palette.text).child(active_pill(cx))
            })
            .when(clickable, |s| {
                s.cursor_pointer()
                    .text_color(palette.text_muted)
                    .hover(|h| h.bg(palette.surface).text_color(palette.text))
            })
            .when(clickable, |s| {
                s.on_click(cx.listener(move |this, _, window, cx| {
                    this.wizard_goto_step(step, window, cx);
                }))
            })
            .when(
                matches!(status, StepStatus::Locked | StepStatus::Conditional)
                    || !clickable && status == StepStatus::Done,
                |s| s.opacity(0.4).text_color(palette.text_muted),
            )
            .when_some(lock_reason, |s, reason| {
                s.tooltip(move |window, cx| Tooltip::new(reason.clone()).build(window, cx))
            })
            .child(indicator)
            .when(!collapsed, |s| {
                s.child(
                    div()
                        .min_w_0()
                        .truncate()
                        .text_size(px(14.))
                        .when(status == StepStatus::Conditional, |t| t.italic())
                        .child(step.label()),
                )
            })
            .into_any_element()
    }
}

fn sidebar_action_button(
    id: &'static str,
    icon: IconName,
    label: &'static str,
    collapsed: bool,
    hover_text: Hsla,
    cx: &App,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    let palette = cx.lumi();
    h_flex()
        .id(id)
        .h(px(32.))
        .rounded(px(8.))
        .items_center()
        .cursor_pointer()
        .text_color(palette.text_muted)
        .hover(move |h| h.bg(palette.surface).text_color(hover_text))
        .when(collapsed, |s| s.w(px(32.)).justify_center())
        .when(!collapsed, |s| s.w_full().gap_2().px_2().justify_start())
        .on_click(on_click)
        .child(Icon::from(icon).size(px(15.)))
        .when(!collapsed, |s| {
            s.child(div().min_w_0().truncate().text_size(px(14.)).child(label))
        })
        .into_any_element()
}
