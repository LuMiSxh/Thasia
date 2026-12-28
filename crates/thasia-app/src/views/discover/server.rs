use super::muted;
use crate::app::AppRoot;
use crate::state::server::{format_bytes, store_url_error};
use crate::theme::{self, ActiveLumi as _};
use crate::views::ui;
use chrono::{DateTime, Local, Locale, TimeZone};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_runtime::events::RuntimeState;

pub(super) const SUWAYOMI_URL: &str = "https://github.com/Suwayomi/Suwayomi-Server";

/// Chrono locale for a BCP 47 tag such as `de-DE`; `en-US` when the tag is
/// missing or chrono has no data for it.
fn chrono_locale(tag: Option<&str>) -> Locale {
    tag.and_then(|tag| {
        let mut parts = tag.split(['-', '_']);
        let (language, region) = (parts.next()?, parts.next()?);
        Locale::try_from(format!("{language}_{region}").as_str()).ok()
    })
    .unwrap_or(Locale::en_US)
}

/// "Last checked Dec 19, 2026, 03:45 PM" from the stored Unix-seconds string,
/// rendered in `tz` for `locale`: `en-US` keeps its short-month form, every
/// other locale uses its own date order with a 24-hour time (`19.12.2026, 15:45`
/// for `de-DE`). Unparseable input is shown verbatim.
fn last_checked_line<Tz: TimeZone>(stored: &str, tz: &Tz, locale: Locale) -> String
where
    Tz::Offset: std::fmt::Display,
{
    let pattern = if locale == Locale::en_US {
        "%b %-d, %Y, %I:%M %p"
    } else {
        "%x, %R"
    };
    let when = stored
        .parse::<i64>()
        .ok()
        .and_then(|secs| DateTime::from_timestamp(secs, 0))
        .map(|utc| {
            utc.with_timezone(tz)
                .format_localized(pattern, locale)
                .to_string()
        });
    format!("Last checked {}", when.as_deref().unwrap_or(stored))
}

impl AppRoot {
    pub(super) fn render_discover_server(&self, cx: &mut Context<Self>) -> AnyElement {
        let server = &self.discover.server;
        let palette = cx.lumi();
        let sections = ui::Sections::new().child(self.render_status_card(cx)).when(
            server.installed.is_some(),
            |col| {
                col.child(self.render_startup_section(cx))
                    .child(self.render_downloads_section(cx))
                    .child(self.render_stores_section(cx))
                    .child(self.render_maintenance_section(cx))
            },
        );
        div()
            .id("discover-server-scroll")
            .size_full()
            .overflow_y_scroll()
            .px_6()
            .py_4()
            .when_some(server.error.clone(), |page, message| {
                page.child(
                    ui::Alert::new(palette.danger)
                        .body(message)
                        .max_w(px(720.))
                        .mx_auto(),
                )
            })
            .child(sections)
            .into_any_element()
    }

    /// Confirmation shown before the installed server files are removed.
    pub(crate) fn render_uninstall_dialog(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let installed = self
            .discover
            .server
            .installed
            .as_ref()
            .map_or_else(String::new, |info| {
                format!(" (version {}, {})", info.version, format_bytes(info.size))
            });
        let weak = cx.entity().downgrade();
        let dismiss = {
            let weak = weak.clone();
            move |window: &mut Window, cx: &mut App| {
                let _ = weak.update(cx, |this, cx| this.server_cancel_uninstall(window, cx));
            }
        };
        let confirm = move |window: &mut Window, cx: &mut App| {
            let _ = weak.update(cx, |this, cx| this.server_confirm_uninstall(window, cx));
        };

        ui::Dialog::new("uninstall-dialog", &self.uninstall_dialog)
            .title("Delete Suwayomi-Server?")
            .width(px(448.))
            // No Enter-to-confirm: deleting the install must take a deliberate click.
            .on_dismiss(dismiss.clone())
            .child(
                v_flex()
                    .gap_4()
                    .p_4()
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .text_color(palette.text_muted)
                            .child(format!(
                                "This stops the server and removes the installed Suwayomi-Server files{installed}. \
                                 Your library, extensions and downloaded chapters are kept, and you can reinstall it at any time."
                            )),
                    )
                    .child(
                        h_flex()
                            .justify_end()
                            .gap_2()
                            .child(
                                ui::Button::secondary("uninstall-cancel", "Cancel")
                                    .on_click(move |_, window, cx| dismiss(window, cx)),
                            )
                            .child(
                                ui::Button::danger("uninstall-confirm", "Delete")
                                    .icon(IconName::Trash)
                                    .on_click(move |_, window, cx| confirm(window, cx)),
                            ),
                    ),
            )
            .into_any_element()
    }

    /// Version, size and state, with the one action that fits the state.
    fn render_status_card(&self, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let server = &self.discover.server;
        let installed = server.installed.as_ref();
        let installing = server.busy == Some("install");
        let ready = matches!(self.suwayomi, RuntimeState::Ready { .. });
        let starting =
            matches!(self.suwayomi, RuntimeState::Starting) || server.busy == Some("start");

        let actions = match installed {
            None => h_flex().child(
                ui::Button::primary("srv-install", "Install Suwayomi-Server (~330 MB)")
                    .icon(IconName::Download)
                    .busy(installing.then_some("Installing…"))
                    .on_click(cx.listener(|this, _, _, cx| this.server_install(cx))),
            ),
            Some(_) => h_flex()
                .gap_2()
                .child(if ready {
                    ui::Button::secondary("srv-stop", "Stop")
                        .icon(IconName::Square)
                        .busy((server.busy == Some("stop")).then_some("Stopping…"))
                        .on_click(cx.listener(|this, _, _, cx| this.server_stop(cx)))
                } else {
                    ui::Button::primary("srv-start", "Start")
                        .icon(IconName::Play)
                        .busy(starting.then_some("Starting…"))
                        .on_click(cx.listener(|this, _, _, cx| this.server_start(cx)))
                })
                .child(
                    ui::Button::secondary("srv-restart", "Restart")
                        .icon(IconName::RotateCw)
                        .busy((server.busy == Some("restart")).then_some("Restarting…"))
                        .disabled(!ready)
                        .on_click(cx.listener(|this, _, _, cx| this.server_restart(cx))),
                ),
        };
        let runtime_error = match &self.suwayomi {
            RuntimeState::Error { message } => Some(message.clone()),
            _ => None,
        };

        v_flex()
            .gap_3()
            .p_4()
            .rounded(px(12.))
            .border_1()
            .border_color(palette.border)
            .bg(palette.raised)
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        v_flex()
                            .min_w_0()
                            .gap_1()
                            .child(
                                h_flex()
                                    .items_center()
                                    .gap_2()
                                    .child(
                                        div()
                                            .text_size(px(14.))
                                            .line_height(px(20.))
                                            .font_weight(FontWeight::BOLD)
                                            .child(match installed {
                                                Some(info) => {
                                                    format!("Suwayomi-Server {}", info.version)
                                                }
                                                None => "Suwayomi-Server".into(),
                                            }),
                                    )
                                    .child(ui::RuntimeBadge::new(&self.suwayomi)),
                            )
                            .child(muted(
                                match installed {
                                    Some(info) => format!(
                                        "{} · {}",
                                        format_bytes(info.size),
                                        ui::RuntimeBadge::detail(&self.suwayomi)
                                    ),
                                    None => ui::RuntimeBadge::detail(&self.suwayomi),
                                },
                                cx,
                            )),
                    )
                    .child(actions.flex_none()),
            )
            .when(installing, |card| {
                card.child(self.render_install_progress(cx))
            })
            .when_some(runtime_error, |card, message| {
                card.child(
                    ui::Alert::new(palette.danger)
                        .title("The server could not start")
                        .body(message),
                )
            })
    }

    pub(super) fn render_install_progress(&self, cx: &mut Context<Self>) -> Div {
        let palette = cx.lumi();
        let server = &self.discover.server;
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .justify_between()
                    .gap_3()
                    .child(muted(server.install_label.clone(), cx))
                    .child(muted(
                        format!("{}%", server.install_progress.round() as u32),
                        cx,
                    )),
            )
            .child(ui::ProgressBar::new(
                "server-install",
                server.install_progress / 100.,
                palette.accent,
            ))
    }

    fn render_startup_section(&self, cx: &mut Context<Self>) -> ui::Section {
        let settings = &self.discover.server.settings;
        let weak = cx.entity().downgrade();
        ui::Section::new("Startup").child(
            ui::Toggle::new("srv-autostart", settings.enabled && settings.auto_start)
                .label("Start with Thasia")
                .on_change(move |checked, _, cx| {
                    if let Some(root) = weak.upgrade() {
                        root.update(cx, |this, cx| this.server_set_autostart(checked, cx));
                    }
                }),
        )
    }

    fn render_maintenance_section(&self, cx: &mut Context<Self>) -> ui::Section {
        let server = &self.discover.server;
        let installing = server.busy == Some("install");
        let checked = server.update_info.clone().or_else(|| {
            server.settings.last_update_check.as_ref().map(|checked| {
                last_checked_line(
                    checked,
                    &Local,
                    chrono_locale(sys_locale::get_locale().as_deref()),
                )
            })
        });
        ui::Section::new("Maintenance")
            .actions(
                ui::Button::ghost("suwayomi-link", "Suwayomi-Server")
                    .sm()
                    .trailing_icon(IconName::ExternalLink)
                    .on_click(|_, _, cx| cx.open_url(SUWAYOMI_URL)),
            )
            .child(
                v_flex()
                    .gap_2()
                    .when_some(checked, |col, line| col.child(muted(line, cx)))
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                ui::Button::secondary("srv-check-update", "Check update")
                                    .sm()
                                    .icon(IconName::RefreshCw)
                                    .busy(
                                        (server.busy == Some("check-update"))
                                            .then_some("Checking…"),
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.server_check_update(cx);
                                    })),
                            )
                            .child(
                                ui::Button::secondary("srv-reinstall", "Reinstall")
                                    .sm()
                                    .icon(IconName::Download)
                                    .busy(installing.then_some("Reinstalling…"))
                                    .on_click(
                                        cx.listener(|this, _, _, cx| this.server_install(cx)),
                                    ),
                            )
                            .child(
                                ui::Button::ghost("srv-open-data", "Open data folder")
                                    .sm()
                                    .icon(IconName::FolderOpen)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        let dir = this.services.discovery().data_dir();
                                        cx.open_with_system(&dir);
                                    })),
                            )
                            .child(
                                ui::Button::danger("srv-delete", "Delete")
                                    .sm()
                                    .icon(IconName::Trash)
                                    .busy((server.busy == Some("delete")).then_some("Deleting…"))
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.server_ask_uninstall(cx);
                                    })),
                            ),
                    ),
            )
    }

    fn render_stores_section(&self, cx: &mut Context<Self>) -> ui::Section {
        let palette = cx.lumi();
        let srv = &self.discover.server;
        ui::Section::new("Extension stores")
            .description("Where extensions come from. Thasia starts with the community Keiyoushi store. Use index.pb or index.json URLs.")
            .child(
                v_flex()
                    .gap_2()
                    .when(srv.restart_needed, |col| {
                        col.child(
                            ui::Alert::new(palette.warning).body(
                                h_flex()
                                    .items_center()
                                    .justify_between()
                                    .gap_3()
                                    .child("Restart the server to use the new stores.")
                                    .child(
                                        ui::Button::secondary("srv-stores-restart", "Restart")
                                            .sm()
                                            .icon(IconName::RotateCw)
                                            .busy(
                                                (srv.busy == Some("restart"))
                                                    .then_some("Restarting…"),
                                            )
                                            .on_click(cx.listener(|this, _, _, cx| {
                                                this.server_restart(cx);
                                            })),
                                    ),
                            ),
                        )
                    })
                    .children(
                    self.discover_store_inputs.iter().enumerate().map(|(i, input)| {
                        let error = srv
                            .show_store_errors
                            .then(|| store_url_error(input.read(cx).value().as_ref()))
                            .flatten();
                        v_flex()
                            .gap_1p5()
                            .child(
                                h_flex()
                                    .gap_2()
                                    .child(
                                        div().flex_1().min_w_0().child(
                                            Styled::h(Input::new(input), px(36.))
                                                .w_full()
                                                .px_3()
                                                .rounded(px(8.))
                                                .when(error.is_some(), |field| {
                                                    field
                                                        .border_color(palette.danger.border)
                                                        .bg(palette.danger.bg)
                                                })
                                                .when(error.is_none(), |field| field.bg(palette.bg))
                                                .font_family(theme::MONO_FAMILY)
                                                .text_size(px(12.)),
                                        ),
                                    )
                                    .child(
                                        ui::IconButton::new(("srv-rm-store", i), IconName::X, "Remove extension store")
                                            .size(px(36.))
                                            .on_click(cx.listener(move |this, _, window, cx| {
                                                this.server_remove_store(i, window, cx);
                                            })),
                                    ),
                            )
                            .when_some(error, |col, message| {
                                col.child(
                                    div()
                                        .text_size(px(12.))
                                        .line_height(px(16.))
                                        .text_color(palette.danger.fg)
                                        .child(message),
                                )
                            })
                    }),
                ))
                .child(
                    h_flex()
                        .flex_wrap()
                        .gap_2()
                        .child(
                            ui::Button::secondary("srv-add-store", "Add store")
                                .sm()
                                .icon(IconName::Plus)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.server_add_store(window, cx);
                                })),
                        )
                        .child(
                            ui::Button::secondary("srv-save-stores", "Save stores")
                                .sm()
                                .on_click(cx.listener(|this, _, _, cx| {
                                    this.server_save_stores(cx);
                                })),
                        )
                        .child(
                            ui::Button::ghost("srv-reset-stores", "Reset default")
                                .sm()
                                .icon(IconName::RefreshCw)
                                .on_click(cx.listener(|this, _, window, cx| {
                                    this.server_reset_stores(window, cx);
                                })),
                        ),
                )
    }

    fn render_downloads_section(&self, cx: &mut Context<Self>) -> ui::Section {
        let server = &self.discover.server;
        let custom = server.settings.download_dir.is_some();
        let path = server
            .download_root
            .as_ref()
            .map_or_else(String::new, |root| root.display().to_string());

        ui::Section::new("Download location")
            .description("Chapters are saved as image folders, one folder per series.")
            .child(
                v_flex()
                    .gap_2()
                    .child(ui::PathDisplay::new(path, "Loading…").w_full())
                    .child(
                        h_flex()
                            .flex_wrap()
                            .gap_2()
                            .child(
                                ui::Button::secondary("srv-dl-choose", "Choose folder")
                                    .sm()
                                    .icon(IconName::FolderOpen)
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.server_choose_download_dir(window, cx);
                                    })),
                            )
                            .child(
                                ui::Button::secondary("srv-dl-system", "Use Downloads")
                                    .sm()
                                    .icon(IconName::Download)
                                    .on_click(cx.listener(|this, _, _, cx| {
                                        this.server_use_system_downloads(cx);
                                    })),
                            )
                            .when(custom, |row| {
                                row.child(
                                    ui::Button::ghost("srv-dl-default", "Use default")
                                        .sm()
                                        .on_click(cx.listener(|this, _, _, cx| {
                                            this.server_use_default_downloads(cx);
                                        })),
                                )
                            }),
                    ),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{chrono_locale, last_checked_line};
    use chrono::{FixedOffset, Locale, Utc};

    #[test]
    fn formats_en_us_with_short_month() {
        assert_eq!(
            last_checked_line("1797695100", &Utc, Locale::en_US),
            "Last checked Dec 19, 2026, 03:45 PM"
        );
        let plus_two = FixedOffset::east_opt(2 * 3600).unwrap();
        assert_eq!(
            last_checked_line("1797695100", &plus_two, Locale::en_US),
            "Last checked Dec 19, 2026, 05:45 PM"
        );
    }

    #[test]
    fn formats_de_de_with_day_first_and_24_hour_time() {
        let plus_eight = FixedOffset::east_opt(8 * 3600).unwrap();
        assert_eq!(
            last_checked_line("1797695100", &plus_eight, Locale::de_DE),
            "Last checked 19.12.2026, 23:45"
        );
    }

    #[test]
    fn keeps_unparseable_value_verbatim() {
        assert_eq!(
            last_checked_line("soon", &Utc, Locale::en_US),
            "Last checked soon"
        );
    }

    #[test]
    fn resolves_system_locale_tags() {
        assert_eq!(chrono_locale(Some("de-DE")), Locale::de_DE);
        assert_eq!(chrono_locale(Some("de_DE")), Locale::de_DE);
        assert_eq!(chrono_locale(Some("xx-YY")), Locale::en_US);
        assert_eq!(chrono_locale(Some("de")), Locale::en_US);
        assert_eq!(chrono_locale(None), Locale::en_US);
    }
}
