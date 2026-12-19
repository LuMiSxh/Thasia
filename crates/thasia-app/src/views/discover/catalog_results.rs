use crate::app::AppRoot;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_source::suwayomi::SearchResult;

impl AppRoot {
    /// Footer under the results. While more pages exist and nothing is loading
    /// or failed, it holds a sentinel that loads the next page once it scrolls
    /// within a viewport of the visible area.
    pub(super) fn render_results_footer(&self, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let count = self.discover.results.len();
        let summary = format!(
            "{count} result{} · page {}",
            if count == 1 { "" } else { "s" },
            self.discover.page
        );
        let row = h_flex()
            .w_full()
            .items_center()
            .justify_center()
            .gap_3()
            .px_4()
            .py_3()
            .rounded(px(16.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised)
            .text_size(px(14.))
            .line_height(px(20.))
            .text_color(palette.text_muted);
        if self.discover.loading_more {
            return div().w_full().child(row.child("Loading more results…"));
        }
        if let Some(message) = self.discover.more_error.clone() {
            return div().w_full().child(
                row.border_color(palette.danger.border)
                    .bg(palette.danger.bg)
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
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.discover_retry_more(cx);
                            })),
                    ),
            );
        }
        let has_more = self.discover.can_load_more();
        div()
            .w_full()
            .child(row.child(if has_more {
                format!("Showing {summary}")
            } else {
                "No more results".to_string()
            }))
            .when(has_more, |footer| footer.child(load_more_sentinel(cx)))
    }

    pub(super) fn render_result_card(
        &self,
        item: &SearchResult,
        idx: usize,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let series = item.clone();
        let series_id = item.id;
        let placeholder = move || {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(palette.text_muted)
                .child(Icon::from(IconName::ImageOff).size(px(22.)))
                .into_any_element()
        };

        let card = v_flex()
            .id(("search-result", idx))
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
            .on_click(cx.listener(move |this, _, _, cx| {
                this.discover_pick_series(series.clone(), cx);
            }))
            .child(
                div()
                    .relative()
                    .w_full()
                    .aspect_ratio(3. / 4.)
                    .bg(palette.bg)
                    .overflow_hidden()
                    .child(
                        match item
                            .thumbnail_url
                            .as_deref()
                            .filter(|url| !url.trim().is_empty())
                        {
                            Some(url) => img(url.to_string())
                                .size_full()
                                .object_fit(ObjectFit::Cover)
                                .with_fallback(placeholder)
                                .into_any_element(),
                            None => placeholder(),
                        },
                    )
                    .child(
                        div()
                            .absolute()
                            .top_2()
                            .right_2()
                            .px_1p5()
                            .py_0p5()
                            .rounded(px(4.))
                            .bg(palette.scrim.opacity(0.65))
                            .text_size(px(10.))
                            .line_height(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.on_scrim)
                            .child(if item.initialized { "LOADED" } else { "NEW" }),
                    ),
            )
            .child(
                v_flex()
                    .min_h(px(96.))
                    .justify_between()
                    .gap_2()
                    .px_2p5()
                    .py_2p5()
                    .child(
                        div()
                            .line_clamp(3)
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(item.title.clone()),
                    )
                    .child(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_2()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(palette.text_muted)
                            .child(
                                h_flex()
                                    .min_w_0()
                                    .items_center()
                                    .gap_1()
                                    .child(Icon::from(IconName::BookOpen).size(px(13.)))
                                    .child(div().truncate().child(format!("Manga #{}", item.id))),
                            )
                            .child(
                                div()
                                    .flex_none()
                                    .child(Icon::from(IconName::ChevronRight).size(px(14.))),
                            ),
                    ),
            );
        ui::motion::rise_in_staggered(
            card,
            ("search-result-enter", series_id as u64),
            idx.saturating_sub(self.discover.batch_start),
        )
        .into_any_element()
    }
}

/// Pulsing placeholder with the layout of a result card, shown while a search loads.
pub(super) fn skeleton_card(index: u16, cx: &App) -> impl IntoElement {
    let palette = cx.lumi();
    let bar = |width: f32| {
        div()
            .h(px(10.))
            .w(relative(width))
            .rounded(px(4.))
            .bg(palette.border)
    };
    let card = v_flex()
        .min_w_0()
        .rounded(px(8.))
        .border_1()
        .border_color(palette.border)
        .bg(palette.raised)
        .overflow_hidden()
        .child(div().w_full().aspect_ratio(3. / 4.).bg(palette.surface))
        .child(
            v_flex()
                .min_h(px(96.))
                .gap_2()
                .px_2p5()
                .py_2p5()
                .child(bar(0.9))
                .child(bar(0.6))
                .child(div().mt_2().child(bar(0.35))),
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
