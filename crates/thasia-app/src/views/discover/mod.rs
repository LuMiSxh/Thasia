pub(crate) mod catalog;
mod catalog_download;
mod catalog_results;
mod catalog_series;
pub(crate) mod server;

use crate::app::AppRoot;
use crate::state::discover::DiscoverTab;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_runtime::events::RuntimeState;

/// Width from which the selected-series dock sits beside the catalog instead of
/// in a drawer. The catalog draws its own dock once the server is ready; before
/// that this view draws the empty one so the dock is always present.
const DOCK_MIN_WIDTH: f32 = 1536.;

/// What the dock shows while no search result is selected.
pub(super) fn no_selection() -> ui::EmptyState {
    ui::EmptyState::new(
        Icon::from(IconName::BookOpen).size(px(22.)),
        "No title selected",
        "Choose a search result to inspect chapters and download options.",
    )
    .size_full()
    .border_0()
    .bg(gpui_kit::transparent_black())
}

impl AppRoot {
    fn render_empty_dock(cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        div()
            .w(px(544.))
            .flex_none()
            .h_full()
            .border_l_1()
            .border_color(palette.border)
            .bg(palette.bg.opacity(0.7))
            .p_4()
            .child(no_selection())
    }

    pub(crate) fn render_discover(
        &self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let tab_idx = match self.discover.active_tab {
            DiscoverTab::Catalog => 0,
            DiscoverTab::Server => 1,
        };
        let weak_tab = cx.entity().downgrade();

        let body: AnyElement = match self.discover.active_tab {
            DiscoverTab::Catalog => {
                let catalog = self.render_discover_catalog(window, cx);
                let docked = f32::from(window.viewport_size().width) >= DOCK_MIN_WIDTH;
                if docked && !matches!(self.suwayomi, RuntimeState::Ready { .. }) {
                    h_flex()
                        .size_full()
                        .child(div().flex_1().min_w_0().h_full().child(catalog))
                        .child(Self::render_empty_dock(cx))
                        .into_any_element()
                } else {
                    catalog
                }
            }
            DiscoverTab::Server => self.render_discover_server(window, cx),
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
                            .py_4()
                            .border_b_1()
                            .border_color(palette.border)
                            .child(
                                v_flex()
                                    .min_w_0()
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
                                    .child(
                                        div()
                                            .mt_0p5()
                                            .text_size(px(14.))
                                            .line_height(px(20.))
                                            .text_color(palette.text_muted)
                                            .child(
                                                "Catalog search, extensions, downloads, and Suwayomi runtime",
                                            ),
                                    ),
                            )
                            .child(ui::SegmentedControl::new("discover-workspace-tabs", &["Catalog", "Suwayomi"], tab_idx).on_select(move |idx, _, cx| {
                                    let next = if idx == 1 {
                                        DiscoverTab::Server
                                    } else {
                                        DiscoverTab::Catalog
                                    };
                                    if let Some(root) = weak_tab.upgrade() {
                                        root.update(cx, |this, cx| {
                                            this.discover_set_tab(next, cx);
                                        });
                                    }
                                })),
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
            .when(self.discover.extensions_open, |this| {
                this.child(self.render_extensions_modal(window, cx))
            })
            .when(self.discover.server.confirm_uninstall, |this| {
                this.child(self.render_uninstall_dialog(cx))
            })
            .into_any_element()
    }

    /// Lumi `<Dialog>` (512px wide, rounded-2xl) holding the extensions manager.
    fn render_extensions_modal(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let filtered = self.discover.filtered_extensions();
        let list_h = (f32::from(window.viewport_size().height) * 0.52).max(320.);

        let list: AnyElement = if self.discover.extensions_loading {
            h_flex()
                .size_full()
                .items_center()
                .justify_center()
                .text_size(px(14.))
                .line_height(px(20.))
                .text_color(palette.text_muted)
                .child("Loading extensions…")
                .into_any_element()
        } else if !filtered.is_empty() {
            v_flex()
                .w_full()
                .children(filtered.into_iter().enumerate().map(|(i, ext)| {
                    let pkg = ext.pkg_name.clone();
                    let installed = ext.installed;
                    let busy = self.discover.extensions_busy_pkg.as_deref() == Some(pkg.as_str());
                    let sub = format!(
                        "{} · {}",
                        ext.lang
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .unwrap_or("unknown"),
                        ext.version_name
                            .as_deref()
                            .filter(|s| !s.is_empty())
                            .unwrap_or(&ext.pkg_name),
                    );
                    let row_error = self
                        .discover
                        .extension_row_error
                        .as_ref()
                        .filter(|(failed, _)| *failed == ext.pkg_name)
                        .map(|(_, message)| message.clone());
                    v_flex()
                        .w_full()
                        .py_3()
                        .gap_1p5()
                        .when(i > 0, |row| row.border_t_1().border_color(palette.border))
                        .child(
                            h_flex()
                                .w_full()
                                .items_center()
                                .justify_between()
                                .gap_4()
                                .child(
                                    v_flex()
                                        .min_w_0()
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(14.))
                                                .line_height(px(20.))
                                                .font_weight(FontWeight::MEDIUM)
                                                .child(ext.name.clone()),
                                        )
                                        .child(
                                            div()
                                                .truncate()
                                                .text_size(px(12.))
                                                .line_height(px(16.))
                                                .text_color(palette.text_muted)
                                                .child(sub),
                                        ),
                                )
                                .child(
                                    ui::Button::secondary(
                                        ("ext-btn", i),
                                        if installed { "Remove" } else { "Install" },
                                    )
                                    .sm()
                                    .variant(if installed {
                                        ui::ButtonVariant::Secondary
                                    } else {
                                        ui::ButtonVariant::Primary
                                    })
                                    .icon(IconName::Download)
                                    .busy(busy.then_some(if installed {
                                        "Removing…"
                                    } else {
                                        "Installing…"
                                    }))
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| {
                                            this.discover_toggle_extension(
                                                pkg.clone(),
                                                installed,
                                                cx,
                                            );
                                        },
                                    )),
                                ),
                        )
                        .when_some(row_error, |col, message| {
                            col.child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(palette.danger.fg)
                                    .child(message),
                            )
                        })
                }))
                .into_any_element()
        } else if !self.discover.extensions.is_empty() {
            extension_empty(
                Some(
                    Icon::from(IconName::Search)
                        .size(px(18.))
                        .into_any_element(),
                ),
                "No matching extensions",
                "Try a different name, package, or language.",
                cx,
            )
        } else {
            extension_empty(
                None,
                "No extensions available",
                "Check the Suwayomi tab, then refresh. Thasia should ship with the Keiyoushi extension store configured.",
                cx,
            )
        };

        let weak = cx.entity().downgrade();
        ui::Dialog::new("extensions-dialog", &self.extensions_dialog)
            .title("Extensions")
            .description("Install source extensions through Suwayomi-Server.")
            .width(px(512.))
            .initial_focus(self.discover_ext_search_input.read(cx).focus_handle(cx))
            .on_dismiss(move |window, cx| {
                let _ = weak.update(cx, |this, cx| this.discover_close_extensions(window, cx));
            })
            .child(
                div()
                    .id("ext-modal-body")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .p_4()
                    .child(
                        v_flex()
                            .gap_3()
                            .when_some(self.discover.extensions_error.clone(), |col, err| {
                                col.child(
                                    div()
                                        .rounded(px(8.))
                                        .border_1()
                                        .border_color(palette.danger.border)
                                        .bg(palette.danger.bg)
                                        .px_3()
                                        .py_2()
                                        .text_size(px(14.))
                                        .line_height(px(20.))
                                        .text_color(palette.danger.fg)
                                        .child(err),
                                )
                            })
                            .child(ui::InputField::new(&self.discover_ext_search_input))
                            .child(
                                div()
                                    .id("ext-list-scroll")
                                    .h(px(list_h))
                                    .overflow_y_scroll()
                                    .child(list),
                            ),
                    ),
            )
            .into_any_element()
    }
}

/// Dashed placeholder filling the extensions list.
fn extension_empty(
    icon: Option<AnyElement>,
    title: &'static str,
    description: &'static str,
    cx: &App,
) -> AnyElement {
    let palette = cx.lumi();
    let has_icon = icon.is_some();
    v_flex()
        .size_full()
        .items_center()
        .justify_center()
        .rounded(px(8.))
        .border_1()
        .border_dashed()
        .border_color(palette.border)
        .px_4()
        .py_8()
        .text_center()
        .when_some(icon, |this, icon| {
            this.child(div().text_color(palette.text_muted).child(icon))
        })
        .child(
            div()
                .when(has_icon, |title| title.mt_2())
                .text_size(px(14.))
                .line_height(px(20.))
                .font_weight(FontWeight::MEDIUM)
                .child(title),
        )
        .child(
            div()
                .mt_1()
                .text_size(px(12.))
                .line_height(px(16.))
                .text_color(palette.text_muted)
                .child(description),
        )
        .into_any_element()
}
