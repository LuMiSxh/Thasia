use super::catalog_results::skeleton_card;
use crate::app::AppRoot;
use crate::state::discover::DiscoverTab;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::searchable_list::{SearchableListItem, SearchableVec};
use gpui_kit::component::select::{Select, SelectEvent, SelectState};
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_runtime::events::RuntimeState;

/// Tailwind `2xl`: the selected-series pane docks beside the results.
const DOCK_MIN_WIDTH: f32 = 1536.;

/// Where the selected-series pane is shown, which decides its inner layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum PaneLayout {
    Docked,
    Drawer,
}

/// One installed source in the picker; the id is what the controller stores.
#[derive(Debug, Clone, PartialEq)]
struct SourceOption {
    id: String,
    label: SharedString,
}

impl SearchableListItem for SourceOption {
    type Value = String;

    fn title(&self) -> SharedString {
        self.label.clone()
    }

    fn value(&self) -> &String {
        &self.id
    }
}

type SourceSelect = Entity<SelectState<SearchableVec<SourceOption>>>;

impl AppRoot {
    pub(crate) fn render_discover_catalog(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let view_w = f32::from(window.viewport_size().width);

        if !matches!(self.suwayomi, RuntimeState::Ready { .. }) {
            return div()
                .id("discover-catalog-scroll")
                .size_full()
                .overflow_y_scroll()
                .px_6()
                .py_5()
                .child(self.render_server_unavailable(cx))
                .into_any_element();
        }

        let layout = if view_w >= DOCK_MIN_WIDTH {
            PaneLayout::Docked
        } else {
            PaneLayout::Drawer
        };
        let grid_cols = match view_w {
            w if w >= 1280. => 5,
            w if w >= 1024. => 4,
            w if w >= 768. => 3,
            _ => 2,
        };

        let search_section = ui::Section::new("Search")
            .description("Pick a source catalog and search for a title.")
            .max_w(px(720.))
            .child(
                v_flex()
                    .gap_3()
                    .child(self.render_source_picker(window, cx))
                    .child(self.render_search_bar(cx)),
            );

        let results: AnyElement = if !self.discover.results.is_empty() {
            v_flex()
                .w_full()
                .gap_4()
                .child(
                    div().grid().grid_cols(grid_cols).gap_3().w_full().children(
                        self.discover
                            .results
                            .iter()
                            .enumerate()
                            .map(|(idx, item)| self.render_result_card(item, idx, cx)),
                    ),
                )
                .child(self.render_results_footer(cx))
                .into_any_element()
        } else if self.discover.searching {
            div()
                .grid()
                .grid_cols(grid_cols)
                .gap_3()
                .w_full()
                .children((0..grid_cols * 2).map(|i| skeleton_card(i, cx)))
                .into_any_element()
        } else {
            let has_query = !self.discover.query.trim().is_empty();
            ui::EmptyState::new(
                Icon::from(IconName::Search).size(px(22.)),
                if has_query {
                    "No titles found"
                } else {
                    "Search a source"
                },
                if has_query {
                    "Try a shorter title or choose another source catalog."
                } else {
                    "Enter a manga title to search the selected catalog."
                },
            )
            .into_any_element()
        };

        let left_pane = div()
            .id("discover-catalog-scroll")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .px_6()
            .py_5()
            .child(
                ui::Sections::new()
                    .max_w(px(1600.))
                    .child(search_section)
                    .child(results),
            );

        let dock = (layout == PaneLayout::Docked).then(|| {
            div()
                .id("discover-selected-dock")
                .w(px(544.))
                .flex_none()
                .h_full()
                .overflow_y_scroll()
                .border_l_1()
                .border_color(palette.border)
                .bg(palette.bg.opacity(0.7))
                .p_4()
                .child(match self.discover.selected_series.clone() {
                    Some(series) => self
                        .render_selected_series_pane(series, PaneLayout::Docked, cx)
                        .into_any_element(),
                    None => super::no_selection().into_any_element(),
                })
        });

        let drawer = match (layout, self.discover.selected_series.clone()) {
            (PaneLayout::Drawer, Some(series)) => Some(self.render_series_drawer(series, cx)),
            _ => None,
        };

        div()
            .relative()
            .size_full()
            .overflow_hidden()
            .child(
                h_flex()
                    .size_full()
                    .overflow_hidden()
                    .child(left_pane)
                    .children(dock),
            )
            .children(drawer)
            .into_any_element()
    }

    fn render_server_unavailable(&self, cx: &mut Context<Self>) -> ui::EmptyState {
        let not_installed = matches!(self.suwayomi, RuntimeState::NotInstalled);
        ui::EmptyState::new(Icon::from(if not_installed {
                IconName::Server
            } else {
                IconName::Search
            })
            .size(px(24.)), if not_installed {
                "Set up Discover"
            } else {
                "Start the discovery server"
            }, if not_installed {
                "Install the local Suwayomi service, then choose a source catalog to search."
            } else {
                "The local discovery service must be running before source catalogs can be searched."
            }).actions(h_flex()
                    .gap_2()
                    .when(!not_installed, |row| {
                        row.child(
                            ui::Button::primary("discover-start-server", "Start server")
                                .icon(IconName::Play)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.server_start(cx);
                                })),
                        )
                    })
                    .child(
                        ui::Button::secondary("discover-go-server-setup", "Server setup")
                            .icon(IconName::Settings)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.discover_set_tab(DiscoverTab::Server, cx);
                            })),
                    )
                    .into_any_element(),)
        .min_h(px(384.))
    }

    /// Picker state that lives with the element tree: items and the committed
    /// source follow `discover.sources`; a confirmed pick resets the results.
    fn source_select(&self, window: &mut Window, cx: &mut Context<Self>) -> SourceSelect {
        let root = cx.entity().downgrade();
        let select = window.use_keyed_state("discover-source-select", cx, move |window, cx| {
            let state =
                SelectState::new(SearchableVec::new(Vec::new()), None, window, cx).searchable(true);
            let this = cx.entity();
            cx.subscribe(
                &this,
                move |_, _, event: &SelectEvent<SearchableVec<SourceOption>>, cx| {
                    let SelectEvent::Confirm(Some(id)) = event else {
                        return;
                    };
                    if let Some(root) = root.upgrade() {
                        root.update(cx, |this, cx| {
                            this.discover.selected_source_id = id.clone();
                            this.discover.search_error = None;
                            this.discover.reset_results();
                            this.discover_remember_selection();
                            cx.notify();
                        });
                    }
                },
            )
            .detach();
            state
        });

        let options: Vec<SourceOption> = self
            .discover
            .sources
            .iter()
            .map(|source| SourceOption {
                id: source.id.clone(),
                label: match source.lang.as_deref().filter(|lang| !lang.is_empty()) {
                    Some(lang) => format!("{} · {lang}", source.name).into(),
                    None => source.name.clone().into(),
                },
            })
            .collect();
        let shown = window.use_keyed_state("discover-source-items", cx, |_, _| {
            Vec::<SourceOption>::new()
        });
        if *shown.read(cx) != options {
            shown.update(cx, |shown, _| shown.clone_from(&options));
            select.update(cx, |state, cx| {
                state.set_items(SearchableVec::new(options.clone()), window, cx);
            });
        }
        let wanted = &self.discover.selected_source_id;
        let known = options.iter().any(|option| &option.id == wanted);
        if known && select.read(cx).selected_value() != Some(wanted) {
            select.update(cx, |state, cx| state.set_selected_value(wanted, window, cx));
        }
        select
    }

    /// Lumi `<Select>` next to the extension buttons.
    fn render_source_picker(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let select = self.source_select(window, cx);
        let no_sources = self.discover.sources.is_empty();
        let field = Styled::h(
            Select::new(&select).placeholder("Install a source extension first"),
            px(34.),
        )
        .px_3()
        .rounded(px(12.))
        .text_size(px(14.))
        .when(no_sources, |field| {
            field
                .bg(palette.danger.bg)
                .border_color(palette.danger.border)
        })
        .when(!no_sources, |field| field.bg(palette.bg))
        .disabled(no_sources);

        h_flex()
            .w_full()
            .gap_3()
            .child(
                v_flex()
                    .flex_1()
                    .min_w(px(256.))
                    .gap_1p5()
                    .child(
                        ui::tracked_text("SOURCE", 12., 0.05)
                            .line_height(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.text_muted),
                    )
                    .child(div().w_full().h(px(34.)).child(field))
                    .when_some(
                        self.discover.sources_error.clone().or_else(|| {
                            no_sources.then(|| "No installed source extensions".to_string())
                        }),
                        |col, message| col.child(field_error(message, cx)),
                    ),
            )
            .child(
                v_flex()
                    .flex_none()
                    .gap_1p5()
                    .child(div().h(px(16.)))
                    .child(
                        h_flex()
                            .gap_3()
                            .child(
                                ui::Button::secondary("discover-manage-ext", "Manage extensions")
                                    .icon(IconName::Package)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.discover_open_extensions(window, cx);
                                    })),
                            )
                            .child(
                                ui::Button::ghost("discover-refresh-sources", "Refresh")
                                    .icon(IconName::RefreshCw)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.discover_load_sources(cx);
                                    })),
                            ),
                    )
                    .child(div().h(px(16.))),
            )
    }

    fn render_search_bar(&self, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let error = self.discover.search_error.clone();
        let invalid = error.is_some();
        v_flex()
            .w_full()
            .gap_1p5()
            .child(
                h_flex()
                    .w_full()
                    .gap_2()
                    .child(
                        div().flex_1().min_w_0().child(
                            Styled::h(Input::new(&self.discover_search_input), px(40.))
                                .w_full()
                                .px_3()
                                .rounded(px(8.))
                                .when(invalid, |input| {
                                    input
                                        .border_color(palette.danger.border)
                                        .bg(palette.danger.bg)
                                })
                                .when(!invalid, |input| input.bg(palette.bg))
                                .text_size(px(14.)),
                        ),
                    )
                    .child(
                        ui::Button::primary("discover-search-btn", "Search")
                            .icon(IconName::Search)
                            .busy(self.discover.searching.then_some("Searching…"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.discover_search(cx);
                            })),
                    ),
            )
            .when_some(error, |col, message| col.child(field_error(message, cx)))
    }
}

/// Danger-toned message under the field that caused it.
fn field_error(message: impl Into<SharedString>, cx: &App) -> Div {
    div()
        .text_size(px(12.))
        .line_height(px(16.))
        .text_color(cx.lumi().danger.fg)
        .child(message.into())
}
