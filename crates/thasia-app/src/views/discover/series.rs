//! The full-width series page: header, chapter list and download bar.

use super::search::cover_image;
use super::{SelectOption, muted, synced_picker};
use crate::app::AppRoot;
use crate::state::series::{LoadedSeries, SeriesLoad, SeriesPage};
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::checkbox::Checkbox;
use gpui_kit::component::select::Select;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::collections::HashMap;
use std::rc::Rc;
use thasia_runtime::discovery::chapter_dir_name;

const ROW: f32 = 40.;

impl AppRoot {
    pub(super) fn render_series_page(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let Some(page) = &self.discover.series else {
            return div().into_any_element();
        };
        let column = v_flex()
            .size_full()
            .overflow_hidden()
            .px_6()
            .pt_3()
            .gap_3()
            .child(
                // Pulled left by the button's padding, so its icon lines up with the cover.
                h_flex().flex_none().ml(px(-13.)).child(
                    ui::Button::ghost("series-back", "Back to results")
                        .sm()
                        .icon(IconName::ArrowLeft)
                        .on_click(cx.listener(|this, _, _, cx| this.discover_close_series(cx))),
                ),
            )
            .child(self.render_series_header(page, cx));

        match &page.load {
            SeriesLoad::Loading => column.child(muted("Loading chapters…", cx)),
            SeriesLoad::Failed(message) => {
                let result = page.result.clone();
                column
                    .child(
                        ui::Alert::new(palette.danger)
                            .title("Could not load chapters")
                            .body(message.clone()),
                    )
                    .child(
                        h_flex().child(
                            ui::Button::secondary("series-retry", "Try again")
                                .icon(IconName::RefreshCw)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.discover_open_series(result.clone(), window, cx);
                                })),
                        ),
                    )
            }
            SeriesLoad::Loaded(series) => column
                .child(self.render_chapter_toolbar(series, window, cx))
                .child(self.render_chapter_list(page.result.id, series, cx))
                .child(self.render_selection_bar(series, cx)),
        }
        .into_any_element()
    }

    fn render_series_header(&self, page: &SeriesPage, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let loaded = self.discover.loaded_series();
        let title = loaded.map_or(&page.result.title, |s| &s.manga.title);
        let thumbnail = loaded
            .and_then(|s| s.manga.thumbnail_url.as_deref())
            .or(page.result.thumbnail_url.as_deref());

        let mut text = v_flex().min_w_0().flex_1().gap_1().child(
            div()
                .line_clamp(2)
                .text_ellipsis()
                .text_size(px(18.))
                .line_height(px(24.))
                .font_weight(FontWeight::BOLD)
                .child(title.clone()),
        );
        if let Some(series) = loaded {
            let manga = &series.manga;
            let mut people: Vec<&str> = [manga.author.as_deref(), manga.artist.as_deref()]
                .into_iter()
                .flatten()
                .filter(|name| !name.is_empty())
                .collect();
            people.dedup();
            let chapters = series.chapters.len();
            let groups = series.groups().len();
            let mut counts = format!("{chapters} chapter{}", if chapters == 1 { "" } else { "s" });
            if groups > 0 {
                counts.push_str(&format!(
                    " · {groups} group{}",
                    if groups == 1 { "" } else { "s" }
                ));
            }
            let description = manga
                .description
                .as_deref()
                .map(|d| d.split_whitespace().collect::<Vec<_>>().join(" "))
                .filter(|d| !d.is_empty());
            text = text
                .when(!people.is_empty(), |col| {
                    col.child(div().truncate().child(muted(people.join(", "), cx)))
                })
                .child(muted(counts, cx))
                .when_some(description, |col, description| {
                    col.child(
                        div()
                            .line_clamp(3)
                            .text_ellipsis()
                            .text_size(px(13.))
                            .line_height(px(18.))
                            .child(description),
                    )
                });
        }

        h_flex()
            .flex_none()
            .w_full()
            .items_start()
            .gap_4()
            .child(
                div()
                    .w(px(120.))
                    .h(px(160.))
                    .flex_none()
                    .overflow_hidden()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.raised)
                    .child(cover_image(thumbnail, cx)),
            )
            .child(text)
    }

    fn render_chapter_toolbar(
        &self,
        series: &LoadedSeries,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = cx.lumi();
        let groups = series.groups();
        let picker = (groups.len() > 1).then(|| {
            let options = std::iter::once(SelectOption {
                value: String::new(),
                label: "All groups".into(),
            })
            .chain(groups.iter().map(|group| SelectOption {
                value: (*group).to_string(),
                label: (*group).to_string().into(),
            }))
            .collect();
            synced_picker(
                "discover-group",
                options,
                series.group.as_deref().unwrap_or_default(),
                |this, group, cx| {
                    if let Some(series) = this.discover.loaded_series_mut() {
                        series.group = Some(group).filter(|g| !g.is_empty());
                        cx.notify();
                    }
                },
                window,
                cx,
            )
        });
        let nothing = series.visible().is_empty();

        h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap_2()
            .child(
                ui::Button::secondary("series-select-all", "Select all")
                    .sm()
                    .icon(IconName::SquareCheck)
                    .disabled(nothing || series.all_selected())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(series) = this.discover.loaded_series_mut() {
                            series.select_all();
                            cx.notify();
                        }
                    })),
            )
            .when(series.can_select_missing(), |row| {
                row.child(
                    ui::Button::secondary("series-select-missing", "Select missing")
                        .sm()
                        .on_click(cx.listener(|this, _, _, cx| {
                            if let Some(series) = this.discover.loaded_series_mut() {
                                series.select_missing();
                                cx.notify();
                            }
                        })),
                )
            })
            .child(
                ui::Button::ghost("series-clear", "Clear")
                    .sm()
                    .disabled(series.selected.is_empty())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some(series) = this.discover.loaded_series_mut() {
                            series.selected.clear();
                            cx.notify();
                        }
                    })),
            )
            .child(div().flex_1())
            .when_some(picker, |row, select| {
                row.child(
                    div().w(px(220.)).h(px(32.)).flex_none().child(
                        Styled::h(Select::new(&select), px(32.))
                            .px_3()
                            .rounded(px(12.))
                            .bg(palette.bg)
                            .text_size(px(13.)),
                    ),
                )
            })
    }

    fn render_chapter_list(
        &self,
        manga_id: i64,
        series: &LoadedSeries,
        cx: &mut Context<Self>,
    ) -> Div {
        let palette = cx.lumi();
        let frame = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .rounded(px(8.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised);
        let visible = series.visible();
        if visible.is_empty() {
            return frame
                .p_4()
                .child(muted("This source has no chapters for this title.", cx));
        }
        let releases = Rc::new(series.release_counts());
        let count = visible.len();
        frame.child(
            uniform_list(
                ("series-chapters", manga_id as u64),
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    let Some(series) = this.discover.loaded_series() else {
                        return Vec::new();
                    };
                    range
                        .filter_map(|row| visible.get(row).copied())
                        .filter_map(|index| render_chapter_row(series, index, &releases, cx))
                        .collect()
                }),
            )
            .flex_1()
            .min_h_0()
            .w_full(),
        )
    }

    fn render_selection_bar(&self, series: &LoadedSeries, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let selected = series.selected.len();
        let downloading = self.discover.is_downloading();
        let weak_mode = cx.entity().downgrade();
        let weak_redownload = weak_mode.clone();
        let mode = ui::SegmentedControl::new(
            "series-mode",
            &["Raw images", "Thasia CBZ"],
            usize::from(self.discover.convert_after),
        )
        .on_select(move |index, _, cx| {
            if let Some(root) = weak_mode.upgrade() {
                root.update(cx, |this, cx| {
                    this.discover.convert_after = index == 1;
                    cx.notify();
                });
            }
        });
        let redownload = ui::Toggle::new("series-redownload", series.redownload)
            .label("Re-download files on disk")
            .on_change(move |checked, _, cx| {
                if let Some(root) = weak_redownload.upgrade() {
                    root.update(cx, |this, cx| {
                        if let Some(series) = this.discover.loaded_series_mut() {
                            series.redownload = checked;
                            cx.notify();
                        }
                    });
                }
            });

        h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap_4()
            .pb_3()
            .child(
                div()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(palette.text)
                    .child(format!("{selected} selected")),
            )
            .child(div().flex_1())
            .when(series.selection_has_on_disk(), |row| row.child(redownload))
            .child(mode)
            .child(
                ui::Button::primary("series-download", "Download")
                    .icon(IconName::Download)
                    .busy(downloading.then_some("Downloading…"))
                    .disabled(selected == 0)
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.discover_download(window, cx);
                    })),
            )
    }
}

fn render_chapter_row(
    series: &LoadedSeries,
    index: usize,
    releases: &HashMap<String, usize>,
    cx: &mut Context<AppRoot>,
) -> Option<AnyElement> {
    let palette = cx.lumi();
    let chapter = series.chapters.get(index)?;
    let id = chapter.id;
    let name = if chapter.name.trim().is_empty() {
        format!("Chapter {}", chapter.chapter_number)
    } else {
        chapter.name.clone()
    };
    let shared = releases.get(&chapter_dir_name(chapter));

    let row =
        h_flex()
            .id(("chapter-row", index))
            .w_full()
            .h(px(ROW))
            .items_center()
            .gap_3()
            .px_3()
            .border_b_1()
            .border_color(palette.border)
            .cursor_pointer()
            .hover(move |style| style.bg(palette.surface))
            .on_click(cx.listener(move |this, _, _, cx| {
                if let Some(series) = this.discover.loaded_series_mut() {
                    series.toggle(id);
                    cx.notify();
                }
            }))
            .child(div().flex_none().child(
                Checkbox::new(("chapter-check", index)).checked(series.selected.contains(&id)),
            ))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(13.))
                    .line_height(px(18.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(name),
            )
            .when_some(shared, |row, count| {
                row.child(muted(format!("{count} releases, pick one"), cx).flex_none())
            })
            .child(
                div()
                    .w(px(160.))
                    .flex_none()
                    .truncate()
                    .child(muted(chapter.scanlator.clone().unwrap_or_default(), cx)),
            )
            .child(
                div()
                    .w(px(64.))
                    .flex_none()
                    .when(series.on_disk.contains(&id), |slot| {
                        slot.child(ui::Badge::new("On disk").tone(ui::BadgeTone::Success))
                    }),
            );
    Some(row.into_any_element())
}
