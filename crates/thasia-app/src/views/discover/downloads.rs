//! The download status bar at the bottom of the Search tab.

use super::{error_line, muted};
use crate::app::AppRoot;
use crate::state::download::{Download, DownloadStatus};
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AppRoot {
    pub(super) fn render_download_bar(&self, cx: &mut Context<Self>) -> Option<Div> {
        let download = self.discover.download.as_ref()?;
        let palette = cx.lumi();
        let fill = match download.status {
            DownloadStatus::Finished { .. } if download.failed_chapters().is_empty() => {
                palette.success.fg
            }
            DownloadStatus::Finished { .. } => palette.warning.fg,
            DownloadStatus::Failed(_) => palette.danger.fg,
            DownloadStatus::Cancelled => palette.text_muted,
            DownloadStatus::Running | DownloadStatus::Cancelling => palette.accent,
        };
        let count = (download.is_running() && download.total > 0)
            .then(|| format!("{}/{}", download.current, download.total));

        Some(
            v_flex()
                .flex_none()
                .w_full()
                .gap_2()
                .px_6()
                .py_2p5()
                .border_t_1()
                .border_color(palette.border)
                .bg(palette.raised)
                .child(
                    h_flex()
                        .w_full()
                        .items_center()
                        .gap_3()
                        .child(
                            v_flex()
                                .flex_1()
                                .min_w_0()
                                .child(
                                    div()
                                        .truncate()
                                        .text_size(px(13.))
                                        .line_height(px(18.))
                                        .font_weight(FontWeight::BOLD)
                                        .child(download.request.title.clone()),
                                )
                                .child(div().truncate().child(muted(download.status_line(), cx))),
                        )
                        .when_some(count, |row, count| row.child(muted(count, cx)))
                        .child(self.render_download_actions(download, cx)),
                )
                .child(ui::ProgressBar::new(
                    "download-progress",
                    download.fraction(),
                    fill,
                ))
                .when(!download.failed_chapters().is_empty(), |col| {
                    col.child(render_failed(download, cx))
                })
                .when_some(download.error.clone(), |col, message| {
                    col.child(error_line(message, cx))
                }),
        )
    }

    fn render_download_actions(&self, download: &Download, cx: &mut Context<Self>) -> Div {
        let row = h_flex().flex_none().items_center().gap_2();
        if download.is_running() {
            return row.child(
                ui::Button::danger("download-cancel", "Cancel")
                    .sm()
                    .icon(IconName::Square)
                    .busy((download.status == DownloadStatus::Cancelling).then_some("Stopping…"))
                    .on_click(cx.listener(|this, _, _, cx| this.discover_cancel_download(cx))),
            );
        }
        let failed = !download.failed_chapters().is_empty();
        row.when(download.output_dir().is_some(), |row| {
            row.child(
                ui::Button::secondary("download-open", "Open folder")
                    .sm()
                    .icon(IconName::FolderOpen)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.discover_open_download_folder(cx);
                    })),
            )
            .child(
                ui::Button::secondary(
                    "download-convert",
                    if failed && download.request.convert_after {
                        "Convert anyway"
                    } else {
                        "Convert"
                    },
                )
                .sm()
                .on_click(cx.listener(|this, _, window, cx| {
                    this.discover_convert_downloaded(window, cx);
                })),
            )
        })
        .when(download.retry().is_some(), |row| {
            row.child(
                ui::Button::primary(
                    "download-retry",
                    if failed { "Retry failed" } else { "Retry" },
                )
                .sm()
                .icon(IconName::RefreshCw)
                .on_click(cx.listener(|this, _, window, cx| {
                    this.discover_retry_download(window, cx);
                })),
            )
        })
        .child(
            ui::Button::ghost("download-dismiss", "Dismiss")
                .sm()
                .on_click(cx.listener(|this, _, _, cx| this.discover_dismiss_download(cx))),
        )
    }
}

fn render_failed(download: &Download, cx: &App) -> Div {
    let failed = download.failed_chapters();
    let count = failed.len();
    v_flex()
        .w_full()
        .gap_1()
        .child(error_line(
            format!(
                "{count} chapter{} could not be downloaded",
                if count == 1 { "" } else { "s" }
            ),
            cx,
        ))
        .child(
            v_flex()
                .id("download-failed")
                .max_h(px(72.))
                .overflow_y_scroll()
                .children(failed.iter().map(|chapter| {
                    div()
                        .flex_none()
                        .child(muted(format!("{}: {}", chapter.label, chapter.reason), cx))
                })),
        )
}
