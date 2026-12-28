//! Extensions tab: search, language filter and the virtualized list.

use super::{SelectOption, muted, synced_picker};
use crate::app::AppRoot;
use crate::state::discover::DiscoverTab;
use crate::state::extensions::{ExtensionRow, ExtensionsState};
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::select::Select;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::rc::Rc;
use thasia_runtime::events::RuntimeState;

/// Height of every list line, headings included, as the list requires.
const ROW: f32 = 44.;

impl AppRoot {
    pub(super) fn render_discover_extensions(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if !matches!(self.suwayomi, RuntimeState::Ready { .. }) {
            return self.render_server_unavailable(cx);
        }
        let palette = cx.lumi();
        let extensions = &self.discover.extensions;

        v_flex()
            .size_full()
            .overflow_hidden()
            .px_6()
            .py_4()
            .gap_3()
            .child(self.render_extension_filters(window, cx))
            .when_some(extensions.failure.as_ref(), |col, failure| {
                let verb = if failure.removing {
                    "remove"
                } else {
                    "install"
                };
                col.child(
                    ui::Alert::new(palette.danger)
                        .title(format!("Could not {verb} {}", failure.name))
                        .body(failure.message.clone()),
                )
            })
            .when_some(extensions.error.clone(), |col, message| {
                col.child(
                    ui::Alert::new(palette.danger)
                        .title("Could not load extensions")
                        .body(message),
                )
            })
            .when_some(extensions.installed_notice.clone(), |col, name| {
                col.child(
                    ui::Alert::new(palette.success).body(
                        h_flex()
                            .items_center()
                            .justify_between()
                            .gap_3()
                            .child(format!("{name} is installed."))
                            .child(
                                ui::Button::secondary("ext-go-search", "Search it")
                                    .sm()
                                    .icon(IconName::Search)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.discover.extensions.installed_notice = None;
                                        this.discover_set_tab(DiscoverTab::Search, cx);
                                    })),
                            ),
                    ),
                )
            })
            .child(self.render_extension_list(cx))
            .into_any_element()
    }

    fn render_extension_filters(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let extensions = &self.discover.extensions;
        let options = std::iter::once(SelectOption {
            value: String::new(),
            label: "All languages".into(),
        })
        .chain(extensions.languages().into_iter().map(|lang| SelectOption {
            value: lang.to_string(),
            label: lang.to_string().into(),
        }))
        .collect();
        let select = synced_picker(
            "discover-language",
            options,
            extensions.language.as_deref().unwrap_or_default(),
            |this, language, cx| {
                this.discover.extensions.language = Some(language).filter(|l| !l.is_empty());
                this.extensions_scroll
                    .scroll_to_item(0, ScrollStrategy::Top);
                cx.notify();
            },
            window,
            cx,
        );
        h_flex()
            .flex_none()
            .w_full()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .child(ui::InputField::new(&self.discover_ext_search_input)),
            )
            .child(
                div().w(px(180.)).h(px(34.)).flex_none().child(
                    Styled::h(Select::new(&select), px(34.))
                        .px_3()
                        .rounded(px(12.))
                        .bg(palette.bg)
                        .text_size(px(14.)),
                ),
            )
            .child(
                ui::IconButton::new("ext-refresh", IconName::RefreshCw, "Refresh")
                    .size(px(34.))
                    .on_click(cx.listener(|this, _, _, cx| this.discover_load_extensions(cx))),
            )
    }

    fn render_extension_list(&self, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let extensions = &self.discover.extensions;
        let frame = v_flex()
            .flex_1()
            .min_h_0()
            .w_full()
            .overflow_hidden()
            .rounded(px(8.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised);
        let rows = Rc::new(extensions.rows());
        if rows.is_empty() {
            let message = if extensions.list.is_empty() {
                if extensions.loading {
                    "Loading extensions…"
                } else {
                    "No extensions. Check the extension stores on the Server tab."
                }
            } else {
                "No matching extensions."
            };
            return frame.p_4().child(muted(message, cx));
        }
        let count = rows.len();
        frame.child(
            uniform_list(
                "extension-list",
                count,
                cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                    range
                        .filter_map(|row| rows.get(row).copied())
                        .filter_map(|row| match row {
                            ExtensionRow::Heading(title) => Some(heading(title, cx)),
                            ExtensionRow::Item(index) => {
                                render_row(&this.discover.extensions, index, cx)
                            }
                        })
                        .collect()
                }),
            )
            .track_scroll(&self.extensions_scroll)
            .flex_1()
            .min_h_0()
            .w_full(),
        )
    }
}

fn heading(title: &'static str, cx: &App) -> AnyElement {
    let palette = cx.lumi();
    h_flex()
        .w_full()
        .h(px(ROW))
        .items_end()
        .px_3()
        .pb_1p5()
        .border_b_1()
        .border_color(palette.border)
        .bg(palette.surface)
        .text_size(px(12.))
        .font_weight(FontWeight::BOLD)
        .text_color(palette.text_muted)
        .child(title)
        .into_any_element()
}

fn render_row(
    extensions: &ExtensionsState,
    index: usize,
    cx: &mut Context<AppRoot>,
) -> Option<AnyElement> {
    let palette = cx.lumi();
    let extension = extensions.list.get(index)?;
    let installed = extension.installed;
    let busy = extensions.busy.as_deref() == Some(extension.pkg_name.as_str());
    let other_busy = extensions.busy.is_some() && !busy;
    let pkg = extension.pkg_name.clone();
    let button = if installed {
        ui::Button::secondary(("ext-toggle", index), "Remove")
    } else {
        ui::Button::primary(("ext-toggle", index), "Install").icon(IconName::Download)
    };
    let row = h_flex()
        .w_full()
        .h(px(ROW))
        .items_center()
        .gap_3()
        .px_3()
        .border_b_1()
        .border_color(palette.border)
        .child(
            Icon::from(IconName::Package)
                .size(px(14.))
                .flex_none()
                .text_color(palette.text_muted),
        )
        .child(
            v_flex().flex_1().min_w_0().child(
                div()
                    .truncate()
                    .text_size(px(14.))
                    .line_height(px(20.))
                    .font_weight(FontWeight::MEDIUM)
                    .child(extension.name.clone()),
            ),
        )
        .child(
            div()
                .w(px(64.))
                .flex_none()
                .child(muted(extension.lang.clone().unwrap_or_default(), cx)),
        )
        .child(div().w(px(96.)).flex_none().truncate().child(muted(
            extension.version_name.clone().unwrap_or_default(),
            cx,
        )))
        .child(
            h_flex().w(px(120.)).flex_none().justify_end().child(
                button
                    .sm()
                    .busy(busy.then_some(if installed {
                        "Removing…"
                    } else {
                        "Installing…"
                    }))
                    .disabled(other_busy)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.discover_toggle_extension(pkg.clone(), cx);
                    })),
            ),
        );
    Some(row.into_any_element())
}
