//! Search tab: source and title row, cover grid and paging.

use super::{SelectOption, error_line, synced_picker};
use crate::app::AppRoot;
use crate::state::discover::DiscoverTab;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::select::Select;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_runtime::events::RuntimeState;
use thasia_source::suwayomi::SearchResult;

/// Height of every control in the search row.
const CONTROL: f32 = 36.;
const MIN_COVER: f32 = 150.;
const GRID_GAP: f32 = 12.;

impl AppRoot {
    pub(super) fn render_discover_search(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let body = if !matches!(self.suwayomi, RuntimeState::Ready { .. }) {
            self.render_server_unavailable(cx)
        } else if self.discover.series.is_some() {
            self.render_series_page(window, cx)
        } else {
            self.render_results(window, cx)
        };
        v_flex()
            .size_full()
            .overflow_hidden()
            .child(div().flex_1().min_h_0().w_full().child(body))
            .children(self.render_download_bar(cx))
            .into_any_element()
    }

    fn render_results(&self, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let sidebar = if self.prefs.sidebar_collapsed {
            48.
        } else {
            200.
        };
        // The width left for the grid after the sidebar and the side padding.
        let width = f32::from(window.viewport_size().width) - sidebar - 48.;
        let columns = (((width + GRID_GAP) / (MIN_COVER + GRID_GAP)) as u16).max(2);

        let results: AnyElement = if !self.discover.results.is_empty() {
            v_flex()
                .w_full()
                .gap_3()
                .child(
                    div()
                        .grid()
                        .grid_cols(columns)
                        .gap(px(GRID_GAP))
                        .w_full()
                        .children(
                            self.discover
                                .results
                                .iter()
                                .enumerate()
                                .map(|(index, item)| self.render_result_card(item, index, cx)),
                        ),
                )
                .child(self.render_results_footer(cx))
                .into_any_element()
        } else if self.discover.searching {
            div()
                .grid()
                .grid_cols(columns)
                .gap(px(GRID_GAP))
                .w_full()
                .children((0..columns * 2).map(|i| skeleton_card(i, cx)))
                .into_any_element()
        } else if self.discover.has_no_results() {
            ui::EmptyState::new(
                Icon::from(IconName::Search).size(px(22.)),
                "No titles found",
                "Try a shorter title or choose another source.",
            )
            .into_any_element()
        } else {
            ui::EmptyState::new(
                Icon::from(IconName::Search).size(px(22.)),
                "Search a source",
                "Enter a title to search the selected source.",
            )
            .into_any_element()
        };

        v_flex()
            .size_full()
            .child(
                div()
                    .flex_none()
                    .px_6()
                    .pt_4()
                    .pb_3()
                    .child(self.render_search_row(window, cx)),
            )
            .child(
                div()
                    .id("discover-grid")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .track_scroll(&self.discover_grid_scroll)
                    .px_6()
                    .pb_5()
                    .child(results),
            )
            .into_any_element()
    }

    fn render_search_row(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let options = self
            .discover
            .sources
            .iter()
            .map(|source| SelectOption {
                value: source.id.clone(),
                label: match source.lang.as_deref().filter(|lang| !lang.is_empty()) {
                    Some(lang) => format!("{} · {lang}", source.name).into(),
                    None => source.name.clone().into(),
                },
            })
            .collect();
        let select = synced_picker(
            "discover-source",
            options,
            &self.discover.selected_source_id,
            Self::discover_pick_source,
            window,
            cx,
        );
        let no_sources = self.discover.sources.is_empty();
        let invalid = self.discover.search_error.is_some();

        v_flex()
            .w_full()
            .gap_1p5()
            .child(
                h_flex()
                    .w_full()
                    .items_center()
                    .gap_2()
                    .child(
                        div().w(px(220.)).h(px(CONTROL)).flex_none().child(
                            Styled::h(Select::new(&select).placeholder("Source"), px(CONTROL))
                                .px_3()
                                .rounded(px(12.))
                                .bg(palette.bg)
                                .text_size(px(14.))
                                .disabled(no_sources),
                        ),
                    )
                    .child(
                        div().flex_1().min_w_0().child(
                            Styled::h(Input::new(&self.discover_search_input), px(CONTROL))
                                .w_full()
                                .px_3()
                                .rounded(px(12.))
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
                        ui::Button::primary("discover-search", "Search")
                            .icon(IconName::Search)
                            .busy(self.discover.searching.then_some("Searching…"))
                            .h(px(CONTROL))
                            .on_click(cx.listener(|this, _, _, cx| this.discover_search(cx))),
                    ),
            )
            .when_some(self.discover.search_error.clone(), |col, message| {
                col.child(error_line(message, cx))
            })
            .when_some(self.discover.sources_error.clone(), |col, message| {
                col.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(error_line(message, cx))
                        .child(
                            ui::Button::ghost("discover-reload-sources", "Try again")
                                .sm()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.discover_load_sources(cx);
                                })),
                        ),
                )
            })
            .when(no_sources && self.discover.sources_error.is_none(), |col| {
                col.child(
                    h_flex()
                        .gap_2()
                        .items_center()
                        .child(super::muted("No sources installed yet.", cx))
                        .child(
                            ui::Button::ghost("discover-add-source", "Add an extension")
                                .sm()
                                .icon(IconName::Package)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.discover_set_tab(DiscoverTab::Extensions, cx);
                                })),
                        ),
                )
            })
    }

    /// Footer under the results. While more pages exist and nothing is loading
    /// or failed, it holds a sentinel that loads the next page once it scrolls
    /// within a viewport of the visible area.
    fn render_results_footer(&self, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let row = h_flex()
            .w_full()
            .items_center()
            .justify_center()
            .gap_3()
            .py_3()
            .text_size(px(12.))
            .line_height(px(16.))
            .text_color(palette.text_muted);
        if self.discover.loading_more {
            return row.child("Loading more results…");
        }
        if let Some(message) = self.discover.more_error.clone() {
            return row
                .text_color(palette.danger.fg)
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .child(format!("Could not load more results: {message}")),
                )
                .child(
                    ui::Button::secondary("discover-retry-more", "Retry")
                        .sm()
                        .icon(IconName::RefreshCw)
                        .on_click(cx.listener(|this, _, _, cx| this.discover_retry_more(cx))),
                );
        }
        if self.discover.can_load_more() {
            div().w_full().child(load_more_sentinel(cx))
        } else {
            row.child("No more results")
        }
    }

    fn render_result_card(
        &self,
        item: &SearchResult,
        index: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let series = item.clone();
        let series_id = item.id;
        let card = v_flex()
            .id(("search-result", index))
            .min_w_0()
            .rounded(px(8.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised)
            .overflow_hidden()
            .cursor_pointer()
            .hover(move |style| {
                style
                    .border_color(palette.accent.opacity(0.4))
                    .bg(palette.surface)
            })
            .on_click(cx.listener(move |this, _, window, cx| {
                this.discover_open_series(series.clone(), window, cx);
            }))
            .child(
                div()
                    .w_full()
                    .aspect_ratio(3. / 4.)
                    .relative()
                    .bg(palette.bg)
                    .overflow_hidden()
                    // Out of flow, so a tall image cannot stretch the box.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .child(cover_image(item.thumbnail_url.as_deref(), cx)),
                    ),
            )
            .child(
                div().h(px(52.)).px_2().py_1p5().child(
                    div()
                        .line_clamp(2)
                        .text_ellipsis()
                        .text_size(px(13.))
                        .line_height(px(18.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(item.title.clone()),
                ),
            );
        ui::motion::rise_in_staggered(
            card,
            ("search-result-enter", series_id as u64),
            index.saturating_sub(self.discover.batch_start),
        )
        .into_any_element()
    }
}

/// The cover filling its box, or a placeholder icon when there is none or it
/// fails to load.
pub(super) fn cover_image(url: Option<&str>, cx: &App) -> AnyElement {
    let muted = cx.lumi().text_muted;
    let placeholder = move || {
        div()
            .size_full()
            .flex()
            .items_center()
            .justify_center()
            .text_color(muted)
            .child(Icon::from(IconName::ImageOff).size(px(22.)))
            .into_any_element()
    };
    match url.filter(|url| !url.trim().is_empty()) {
        Some(url) => img(url.to_string())
            .size_full()
            .object_fit(ObjectFit::Cover)
            .with_fallback(placeholder)
            .into_any_element(),
        None => placeholder(),
    }
}

/// Pulsing placeholder with the layout of a result card, shown while a search loads.
fn skeleton_card(index: u16, cx: &App) -> impl IntoElement {
    let palette = cx.lumi();
    let card = v_flex()
        .min_w_0()
        .rounded(px(8.))
        .border_1()
        .border_color(palette.border)
        .bg(palette.raised)
        .overflow_hidden()
        .child(div().w_full().aspect_ratio(3. / 4.).bg(palette.surface))
        .child(
            div().h(px(52.)).px_2().py_2().child(
                div()
                    .h(px(10.))
                    .w(relative(0.8))
                    .rounded(px(4.))
                    .bg(palette.border),
            ),
        );
    ui::motion::pulse(card, ("discover-skeleton", u32::from(index)))
}

/// Zero-height probe at the end of the results. It paints only while another
/// page may be fetched, and requests it when its on-screen position is within
/// one viewport height below the window's bottom edge.
fn load_more_sentinel(cx: &mut Context<AppRoot>) -> impl IntoElement {
    let root = cx.entity().downgrade();
    canvas(
        move |bounds, window, cx| {
            let reach = window.viewport_size().height * 2.;
            if bounds.origin.y < reach {
                window.defer(cx, move |_, cx| {
                    let _ = root.update(cx, |this, cx| this.discover_load_more(cx));
                });
            }
        },
        |_, (), _, _| {},
    )
    .w_full()
    .h(px(1.))
}
