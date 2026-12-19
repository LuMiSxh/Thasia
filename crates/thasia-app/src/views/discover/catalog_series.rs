use super::catalog::PaneLayout;
use crate::app::AppRoot;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashSet;
use thasia_runtime::discovery::chapter_dir_name;
use thasia_source::suwayomi::SearchResult;

impl AppRoot {
    /// Below the `2xl` breakpoint the selected series opens in a right-hand sheet.
    /// Enter starts the download once chapters are selected.
    pub(super) fn render_series_drawer(
        &self,
        series: SearchResult,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let weak = cx.entity().downgrade();
        let confirm = weak.clone();
        ui::Dialog::new("discover-series-drawer", &self.series_dialog)
            .placement(ui::DialogPlacement::Sheet)
            .width(px(704.))
            .on_dismiss(move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.discover_close_series(window, cx));
            })
            .on_confirm(move |window, cx| {
                let _ = confirm.update(cx, |this, cx| this.discover_download(window, cx));
            })
            .child(self.render_selected_series_pane(series, PaneLayout::Drawer, cx))
            .into_any_element()
    }

    pub(super) fn render_selected_series_pane(
        &self,
        series: SearchResult,
        layout: PaneLayout,
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = cx.lumi();
        let header = h_flex()
            .flex_none()
            .items_center()
            .justify_between()
            .gap_3()
            .px_4()
            .py_3()
            .rounded(px(12.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised)
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        ui::tracked_text("SELECTION", 10., 0.1)
                            .line_height(px(15.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.text_muted),
                    )
                    .child(
                        div()
                            .truncate()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::BOLD)
                            .child(series.title.clone()),
                    ),
            )
            .child(
                ui::Button::ghost("detail-close", "Close")
                    .sm()
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.discover_close_series(window, cx);
                    })),
            );

        let pane = v_flex().flex_1().min_h_0().gap_3().child(header);
        if self.discover.loading_chapters {
            return pane.child(
                h_flex()
                    .flex_1()
                    .min_h(px(320.))
                    .items_center()
                    .justify_center()
                    .rounded(px(12.))
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.raised)
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .text_color(palette.text_muted)
                    .child("Loading chapters…"),
            );
        }
        pane.child(self.render_series_detail(&series, layout, cx))
            .when_some(self.discover.detail_error.clone(), |col, err| {
                col.child(
                    ui::Alert::new(palette.danger)
                        .title("Could not load chapters")
                        .body(err),
                )
            })
            .when_some(self.discover.download_error.clone(), |col, err| {
                col.child(
                    ui::Alert::new(palette.danger)
                        .title("Download failed")
                        .body(err),
                )
            })
            .when(self.discover.download_progress.is_visible(), |col| {
                col.child(self.render_download_progress(cx))
            })
    }

    fn render_series_detail(
        &self,
        series: &SearchResult,
        layout: PaneLayout,
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = cx.lumi();
        let no_chapters = Vec::new();
        let chapters = if self.discover.detail_error.is_some() {
            &no_chapters
        } else {
            &self.discover.chapters
        };
        let selected_count = self.discover.selected_chapter_ids.len();
        let duplicated = self.discover.duplicated_numbers();
        let downloaded_count = chapters.iter().filter(|c| c.downloaded).count();
        let scanlator_count = chapters
            .iter()
            .filter_map(|c| c.scanlator.as_deref().filter(|s| !s.is_empty()))
            .collect::<HashSet<_>>()
            .len();
        let weak_mode = cx.entity().downgrade();
        let weak_redownload = weak_mode.clone();

        let cover = match series
            .thumbnail_url
            .as_deref()
            .filter(|url| !url.trim().is_empty())
        {
            Some(url) => img(url.to_string())
                .w_full()
                .aspect_ratio(3. / 4.)
                .rounded(px(8.))
                .border_1()
                .border_color(palette.border)
                .object_fit(ObjectFit::Cover)
                .into_any_element(),
            None => div()
                .flex()
                .items_center()
                .justify_center()
                .w_full()
                .aspect_ratio(3. / 4.)
                .rounded(px(8.))
                .border_1()
                .border_color(palette.border)
                .bg(palette.bg)
                .text_color(palette.text_muted)
                .child(Icon::from(IconName::BookOpen).size(px(24.)))
                .into_any_element(),
        };

        let mode = ui::SegmentedControl::new(
            "detail-dl-mode",
            &["Raw images", "Thasia CBZ"],
            usize::from(self.discover.convert_after),
        )
        .on_select(move |idx, _, cx| {
            if let Some(root) = weak_mode.upgrade() {
                root.update(cx, |this, cx| {
                    this.discover.convert_after = idx == 1;
                    cx.notify();
                });
            }
        });
        let download = ui::Button::primary(
            "detail-download",
            if self.discover.convert_after {
                "Continue to convert"
            } else {
                "Download raw"
            },
        )
        .sm()
        .icon(IconName::Download)
        .icon_size(px(15.))
        .busy(self.discover.downloading.then_some("Downloading…"))
        .disabled(selected_count == 0 || self.discover.downloading)
        .on_click(cx.listener(|this, _, window, cx| {
            this.discover_download(window, cx);
        }));
        let cancel = ui::Button::danger("detail-cancel-download", "Cancel")
            .sm()
            .icon(IconName::Square)
            .busy(self.discover.cancelling.then_some("Stopping…"))
            .on_click(cx.listener(|this, _, _, cx| {
                this.discover_cancel_download(cx);
            }));
        let redownload = ui::Toggle::new("detail-redownload", self.discover.redownload)
            .label("Re-download chapters already on disk")
            .on_change(move |checked, _, cx| {
                if let Some(root) = weak_redownload.upgrade() {
                    root.update(cx, |this, cx| {
                        this.discover.redownload = checked;
                        cx.notify();
                    });
                }
            });

        let summary = v_flex()
            .flex_none()
            .gap_2()
            .p_3()
            .rounded(px(8.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised)
            .child(
                v_flex()
                    .min_w_0()
                    .child(
                        div()
                            .line_clamp(2)
                            .text_size(px(18.))
                            .line_height(px(28.))
                            .font_weight(FontWeight::BOLD)
                            .child(series.title.clone()),
                    )
                    .child(
                        div()
                            .mt_1()
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .text_color(palette.text_muted)
                            .child(format!(
                                "{}Download raw chapter images or send the selection through Thasia's pipeline.",
                                if scanlator_count > 0 {
                                    format!(
                                        "{scanlator_count} scanlator{} · ",
                                        if scanlator_count == 1 { "" } else { "s" }
                                    )
                                } else {
                                    String::new()
                                }
                            )),
                    ),
            )
            .child(
                h_flex()
                    .gap_3()
                    .items_stretch()
                    .child(div().w(px(120.)).flex_none().child(cover))
                    .child(
                        v_flex()
                            .min_w_0()
                            .flex_1()
                            .gap_2()
                            .child(
                                div()
                                    .grid()
                                    .grid_cols(4)
                                    .gap_1p5()
                                    .child(stat_cell("ID", series.id.to_string(), cx))
                                    .child(stat_cell("Chapters", chapters.len().to_string(), cx))
                                    .child(stat_cell("Selected", selected_count.to_string(), cx))
                                    .child(stat_cell(
                                        "On server",
                                        downloaded_count.to_string(),
                                        cx,
                                    )),
                            )
                            .child(
                                v_flex()
                                    .gap_2()
                                    .px_2()
                                    .py_2()
                                    .rounded(px(6.))
                                    .border_1()
                                    .border_color(palette.border)
                                    .bg(palette.bg)
                                    .child(
                                        h_flex()
                                            .min_w_0()
                                            .flex_wrap()
                                            .items_center()
                                            .gap_2()
                                            .child(
                                                ui::Button::secondary("detail-select-all", "Select all")
                                                    .sm()
                                                    .icon(IconName::SquareCheck)
                                                    .disabled(
                                                        chapters.is_empty()
                                                            || self.discover.all_numbers_selected(),
                                                    )
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.discover.select_all_chapters();
                                                        cx.notify();
                                                    })),
                                            )
                                            .child(
                                                ui::Button::ghost("detail-clear-sel", "Clear")
                                                    .sm()
                                                    .icon(IconName::Square)
                                                    .disabled(selected_count == 0)
                                                    .on_click(cx.listener(|this, _, _, cx| {
                                                        this.discover.clear_chapter_selection();
                                                        cx.notify();
                                                    })),
                                            ),
                                    )
                                    .child(redownload)
                                    .child(match layout {
                                        PaneLayout::Drawer => h_flex()
                                            .min_w_0()
                                            .items_center()
                                            .gap_2()
                                            .child(div().flex_1().min_w_0().child(mode))
                                            .when(self.discover.downloading, |row| row.child(cancel))
                                            .child(download)
                                            .into_any_element(),
                                        PaneLayout::Docked => v_flex()
                                            .min_w_0()
                                            .gap_2()
                                            .child(mode)
                                            .child(
                                                h_flex()
                                                    .gap_2()
                                                    .when(self.discover.downloading, |row| {
                                                        row.child(cancel)
                                                    })
                                                    .child(download.flex_1()),
                                            )
                                            .into_any_element(),
                                    }),
                            ),
                    ),
            );

        let chapter_cols = match layout {
            PaneLayout::Drawer => 2,
            PaneLayout::Docked => 1,
        };
        let chapter_list =
            div()
                .id("detail-chapters-scroll")
                .flex_1()
                .min_h_0()
                .overflow_y_scroll()
                .rounded(px(8.))
                .border_1()
                .border_color(palette.border)
                .bg(palette.raised)
                .child(if chapters.is_empty() {
                    div()
                        .px_4()
                        .py_8()
                        .text_center()
                        .text_size(px(14.))
                        .line_height(px(20.))
                        .text_color(palette.text_muted)
                        .child("No chapters are available for this title from the selected source.")
                        .into_any_element()
                } else {
                    div()
                        .grid()
                        .grid_cols(chapter_cols)
                        .gap_px()
                        .bg(palette.border)
                        .children(chapters.iter().enumerate().map(|(i, ch)| {
                            let ch_id = ch.id;
                            let name = if ch.name.trim().is_empty() {
                                format!("Chapter {}", ch.chapter_number)
                            } else {
                                ch.name.clone()
                            };
                            let sub = format!(
                                "{}{}{}",
                                ch.scanlator
                                    .as_deref()
                                    .filter(|s| !s.is_empty())
                                    .unwrap_or("No scanlator"),
                                if ch.downloaded { " · on server" } else { "" },
                                if duplicated.contains(&chapter_dir_name(ch)) {
                                    " · duplicate number: one release per chapter"
                                } else {
                                    ""
                                }
                            );
                            h_flex()
                                .id(("ch-row", i))
                                .min_w_0()
                                .items_center()
                                .justify_between()
                                .gap_3()
                                .px_3()
                                .py_2()
                                .bg(palette.raised)
                                .cursor_pointer()
                                .hover(|style| style.bg(palette.surface))
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.discover.toggle_chapter(ch_id);
                                    cx.notify();
                                }))
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(14.))
                                                .line_height(px(20.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(name),
                                        )
                                        .child(
                                            div()
                                                .text_size(px(12.))
                                                .line_height(px(16.))
                                                .text_color(palette.text_muted)
                                                .child(sub),
                                        ),
                                )
                                .child(div().flex_none().child(
                                    Checkbox::new(("ch-cb", i)).checked(
                                        self.discover.selected_chapter_ids.contains(&ch_id),
                                    ),
                                ))
                        }))
                        .into_any_element()
                });

        v_flex()
            .flex_1()
            .min_h_0()
            .gap_2p5()
            .child(summary)
            .child(chapter_list)
    }
}

/// One bordered stat tile (`ID`, `Chapters`, ...) of the series summary.
fn stat_cell(label: &'static str, value: String, cx: &App) -> Div {
    let palette = cx.lumi();
    v_flex()
        .min_w_0()
        .px_2()
        .py_1()
        .rounded(px(6.))
        .border_1()
        .border_color(palette.border)
        .bg(palette.bg)
        .child(
            div()
                .text_size(px(9.))
                .line_height(px(13.5))
                .font_weight(FontWeight::BOLD)
                .text_color(palette.text_muted)
                .child(label.to_uppercase()),
        )
        .child(
            div()
                .truncate()
                .text_size(px(12.))
                .line_height(px(16.))
                .child(value),
        )
}
