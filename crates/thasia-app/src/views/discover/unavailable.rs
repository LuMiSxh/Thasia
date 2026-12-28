//! What Search and Extensions show while the server is not ready.

use super::server::SUWAYOMI_URL;
use crate::app::AppRoot;
use crate::state::discover::DiscoverTab;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_runtime::events::RuntimeState;

impl AppRoot {
    pub(super) fn render_server_unavailable(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let server = &self.discover.server;
        let installing = server.busy == Some("install");
        let starting = matches!(self.suwayomi, RuntimeState::Starting)
            || matches!(server.busy, Some("start" | "restart"));
        let server_tab = || {
            ui::Button::secondary("discover-server-tab", "Server tab")
                .icon(IconName::Settings)
                .on_click(cx.listener(|this, _, _, cx| {
                    this.discover_set_tab(DiscoverTab::Server, cx);
                }))
        };
        let start = |label: &'static str| {
            ui::Button::primary("discover-start-server", label)
                .icon(IconName::Play)
                .on_click(cx.listener(|this, _, _, cx| this.server_start(cx)))
        };

        let (title, description, actions): (&str, String, AnyElement) = match &self.suwayomi {
            RuntimeState::NotInstalled => (
                "Set up Discover",
                "Discover needs Suwayomi-Server to search catalogs.".into(),
                if installing {
                    self.render_install_progress(cx)
                        .w(px(320.))
                        .into_any_element()
                } else {
                    h_flex()
                        .gap_2()
                        .child(
                            ui::Button::primary(
                                "discover-install",
                                "Install Suwayomi-Server (~330 MB)",
                            )
                            .icon(IconName::Download)
                            .on_click(cx.listener(|this, _, _, cx| this.server_install(cx))),
                        )
                        .child(
                            ui::Button::ghost("discover-suwayomi-link", "Project page")
                                .trailing_icon(IconName::ExternalLink)
                                .on_click(|_, _, cx| cx.open_url(SUWAYOMI_URL)),
                        )
                        .into_any_element()
                },
            ),
            _ if starting => (
                "Starting the server…",
                "This can take a few seconds.".into(),
                div()
                    .w(px(320.))
                    .child(ui::motion::pulse(
                        ui::ProgressBar::new("discover-starting", 0.6, palette.accent),
                        "discover-starting-pulse",
                    ))
                    .into_any_element(),
            ),
            RuntimeState::Error { message } => (
                "The server could not start",
                message.clone(),
                h_flex()
                    .gap_2()
                    .child(start("Try again"))
                    .child(server_tab())
                    .into_any_element(),
            ),
            _ => (
                "The server is stopped",
                "Start it to search catalogs and manage extensions.".into(),
                h_flex()
                    .gap_2()
                    .child(start("Start server"))
                    .child(server_tab())
                    .into_any_element(),
            ),
        };

        // A failed start already shows its message in the card below.
        let extra_error = server.error.clone().filter(
            |error| !matches!(&self.suwayomi, RuntimeState::Error { message } if message == error),
        );

        div()
            .id("discover-unavailable")
            .size_full()
            .overflow_y_scroll()
            .px_6()
            .py_5()
            .child(
                v_flex()
                    .gap_3()
                    .when_some(extra_error, |col, message| {
                        col.child(ui::Alert::new(palette.danger).body(message))
                    })
                    .child(
                        ui::EmptyState::new(
                            Icon::from(IconName::Server).size(px(24.)),
                            title,
                            description,
                        )
                        .actions(actions)
                        .min_h(px(320.)),
                    ),
            )
            .into_any_element()
    }
}
