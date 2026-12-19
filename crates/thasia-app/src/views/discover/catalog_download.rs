use crate::app::AppRoot;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AppRoot {
    pub(super) fn render_download_progress(&self, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let progress = &self.discover.download_progress;
        let text = if let Some(finished) = &progress.finished {
            finished.summary(progress.total)
        } else if progress.cancelled {
            "Download cancelled".to_string()
        } else {
            progress.label.clone()
        };
        let fill = if progress.finished.is_some() {
            palette.success.fg
        } else if progress.cancelled {
            palette.text_muted
        } else {
            palette.accent
        };
        let finished_dir = progress.finished.as_ref().map(|f| f.dir.clone());
        let can_convert = !self.discover.convert_after && finished_dir.is_some();
        v_flex()
            .flex_none()
            .px_4()
            .py_3()
            .rounded(px(12.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised)
            .child(
                h_flex()
                    .mb_2()
                    .justify_between()
                    .gap_4()
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(palette.text_muted)
                    .child(div().min_w_0().truncate().child(text))
                    .when(progress.total > 0, |row| {
                        row.child(format!("{}/{}", progress.current, progress.total))
                    }),
            )
            .child(ui::ProgressBar::new(
                "download-progress",
                progress.progress_percent() / 100.,
                fill,
            ))
            .when_some(finished_dir, |col, dir| {
                col.child(
                    h_flex()
                        .mt_2()
                        .items_center()
                        .gap_2()
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(px(11.))
                                .line_height(px(16.))
                                .text_color(palette.text_muted)
                                .child(dir),
                        )
                        .child(
                            ui::Button::secondary("download-open-folder", "Open folder")
                                .sm()
                                .icon(IconName::FolderOpen)
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.discover_open_download_folder(cx);
                                })),
                        )
                        .when(can_convert, |row| {
                            row.child(
                                ui::Button::primary("download-convert", "Convert")
                                    .sm()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.discover_convert_downloaded(window, cx);
                                    })),
                            )
                        }),
                )
            })
    }
}
