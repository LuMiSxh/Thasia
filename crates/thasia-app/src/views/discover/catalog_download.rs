use crate::app::AppRoot;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AppRoot {
    pub(super) fn render_download_progress(&self, cx: &App) -> Div {
        let palette = cx.lumi();
        let progress = &self.discover.download_progress;
        let text = progress
            .error
            .as_deref()
            .or(progress.complete.as_deref())
            .unwrap_or(&progress.label)
            .to_string();
        let fill = if progress.error.is_some() {
            palette.danger.fg
        } else if progress.complete.is_some() {
            palette.success.fg
        } else {
            palette.accent
        };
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
    }
}
