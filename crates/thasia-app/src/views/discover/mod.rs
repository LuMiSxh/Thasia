mod downloads;
mod extensions;
mod search;
mod series;
mod server;
mod unavailable;

use crate::app::AppRoot;
use crate::state::discover::DiscoverTab;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use gpui_kit::component::select::{SelectEvent, SelectState};
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

const TABS: [DiscoverTab; 3] = [
    DiscoverTab::Search,
    DiscoverTab::Extensions,
    DiscoverTab::Server,
];

/// One entry of a Discover picker; the value is what the controller stores.
#[derive(Debug, Clone, PartialEq)]
struct SelectOption {
    value: String,
    label: SharedString,
}

impl SearchableListItem for SelectOption {
    type Value = String;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &String {
        &self.value
    }
}

type PickerState = Entity<SelectState<SearchableVec<SelectOption>>>;

impl AppRoot {
    pub(crate) fn render_discover(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let selected = TABS
            .iter()
            .position(|tab| *tab == self.discover.active_tab)
            .unwrap_or_default();
        let weak = cx.entity().downgrade();
        let tabs = ui::SegmentedControl::new(
            "discover-tabs",
            &["Search", "Extensions", "Server"],
            selected,
        )
        .on_select(move |index, _, cx| {
            if let Some(root) = weak.upgrade() {
                root.update(cx, |this, cx| this.discover_set_tab(TABS[index], cx));
            }
        });

        let body = match self.discover.active_tab {
            DiscoverTab::Search => self.render_discover_search(window, cx),
            DiscoverTab::Extensions => self.render_discover_extensions(window, cx),
            DiscoverTab::Server => self.render_discover_server(cx),
        };

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                v_flex()
                    .size_full()
                    .overflow_hidden()
                    .child(
                        h_flex()
                            .flex_none()
                            .items_center()
                            .justify_between()
                            .gap_4()
                            .px_6()
                            .py_3()
                            .border_b_1()
                            .border_color(palette.border)
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(20.))
                                            .line_height(px(28.))
                                            .font_weight(FontWeight::BOLD)
                                            .child("Discover"),
                                    )
                                    .child(ui::RuntimeBadge::new(&self.suwayomi)),
                            )
                            .child(tabs),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .w_full()
                            .overflow_hidden()
                            .child(body),
                    ),
            )
            .when(self.discover.server.confirm_uninstall, |this| {
                this.child(self.render_uninstall_dialog(cx))
            })
            .into_any_element()
    }
}

/// Picker state that lives with the element tree. Items and the shown value
/// follow `options` and `selected`; a confirmed pick goes to `on_pick`.
fn synced_picker(
    key: &'static str,
    options: Vec<SelectOption>,
    selected: &str,
    on_pick: fn(&mut AppRoot, String, &mut Context<AppRoot>),
    window: &mut Window,
    cx: &mut Context<AppRoot>,
) -> PickerState {
    let root = cx.entity().downgrade();
    let select = window.use_keyed_state(key, cx, move |window, cx| {
        let state =
            SelectState::new(SearchableVec::new(Vec::new()), None, window, cx).searchable(true);
        let this = cx.entity();
        cx.subscribe(
            &this,
            move |_, _, event: &SelectEvent<SearchableVec<SelectOption>>, cx| {
                let SelectEvent::Confirm(Some(value)) = event else {
                    return;
                };
                if let Some(root) = root.upgrade() {
                    root.update(cx, |this, cx| on_pick(this, value.clone(), cx));
                }
            },
        )
        .detach();
        state
    });
    let shown = window.use_keyed_state((ElementId::from(key), "items"), cx, |_, _| {
        Vec::<SelectOption>::new()
    });
    if *shown.read(cx) != options {
        shown.update(cx, |shown, _| shown.clone_from(&options));
        select.update(cx, |state, cx| {
            state.set_items(SearchableVec::new(options.clone()), window, cx);
        });
    }
    let selected = selected.to_string();
    let known = options.iter().any(|option| option.value == selected);
    if known && select.read(cx).selected_value() != Some(&selected) {
        select.update(cx, |state, cx| {
            state.set_selected_value(&selected, window, cx);
        });
    }
    select
}

/// Danger-toned one-line message under the controls that caused it.
fn error_line(message: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(cx.lumi().danger.fg)
        .child(message.into())
}

/// Small muted text.
fn muted(text: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(cx.lumi().text_muted)
        .child(text.into())
}
