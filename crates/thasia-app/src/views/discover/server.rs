use crate::app::AppRoot;
use crate::state::discover::{format_bytes, store_url_error};
use crate::theme::{self, ActiveLumi as _};
use crate::views::ui;
use chrono::{DateTime, Local, Locale, TimeZone};
use gpui_kit::assets::IconName;
use gpui_kit::component::input::Input;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_runtime::events::RuntimeState;

const SUWAYOMI_URL: &str = "https://github.com/Suwayomi/Suwayomi-Server";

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

/// Title (14px medium) over a 12px muted hint.
fn title_hint(title: &'static str, hint: &'static str, cx: &App) -> Div {
    let palette = cx.lumi();
    v_flex()
        .min_w_0()
        .flex_1()
        .child(
            div()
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
                .child(hint),
        )
}

impl AppRoot {
    pub(crate) fn render_discover_server(
        &self,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let palette = cx.lumi();
        let srv = &self.discover.server;

        let integration = ui::Section::new("Integration")
            .description(
                "Discovery uses Suwayomi-Server for catalog sources and extension management.",
            )
            .actions(
                ui::Button::ghost("suwayomi-link", "Suwayomi-Server")
                    .sm()
                    .trailing_icon(IconName::ExternalLink)
                    .on_click(|_, _, cx| cx.open_url(SUWAYOMI_URL)),
            );

        let sections = ui::Sections::new()
            .child(integration)
            .when_some(srv.error.clone(), |col, err| {
                col.child(
                    ui::Alert::new(palette.danger)
                        .title("Discovery error")
                        .body(err),
                )
            })
            .child(self.render_install_section(cx))
            .when(srv.installed.is_some(), |col| {
                col.child(self.render_stores_section(cx))
                    .child(self.render_runtime_section(cx))
                    .child(self.render_downloads_section(cx))
            });

        div()
            .id("discover-server-scroll")
            .size_full()
            .overflow_y_scroll()
            .px_6()
            .py_6()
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

    fn render_install_section(&self, cx: &mut Context<Self>) -> ui::Section {
        let palette = cx.lumi();
        let srv = &self.discover.server;
        let info = srv.installed.as_ref();
        let installing = srv.busy == Some("install");
        let weak_enabled = cx.entity().downgrade();

        let buttons = match info {
            None => h_flex().flex_wrap().gap_2().child(
                ui::Button::primary("srv-install", "Install Suwayomi-Server (~330 MB)")
                    .icon(IconName::Download)
                    .busy(installing.then_some("Installing…"))
                    .on_click(cx.listener(|this, _, _, cx| this.server_install(cx))),
            ),
            Some(_) => h_flex()
                .flex_wrap()
                .gap_2()
                .child(
                    ui::Button::secondary("srv-check-update", "Check update")
                        .icon(IconName::RefreshCw)
                        .busy((srv.busy == Some("check-update")).then_some("Checking…"))
                        .on_click(cx.listener(|this, _, _, cx| this.server_check_update(cx))),
                )
                .child(
                    ui::Button::secondary("srv-reinstall", "Reinstall")
                        .icon(IconName::Download)
                        .busy(installing.then_some("Reinstalling…"))
                        .on_click(cx.listener(|this, _, _, cx| this.server_install(cx))),
                )
                .child(
                    ui::Button::danger("srv-delete", "Delete")
                        .icon(IconName::Trash)
                        .busy((srv.busy == Some("delete")).then_some("Deleting…"))
                        .on_click(cx.listener(|this, _, _, cx| this.server_ask_uninstall(cx))),
                ),
        };

        // The toggle is inert until Suwayomi is installed.
        let toggle = ui::Toggle::new("srv-enable-discovery", srv.settings.enabled)
            .label("Enable Discovery")
            .on_change(move |checked, _, cx| {
                if let Some(root) = weak_enabled.upgrade() {
                    root.update(cx, |this, cx| this.server_set_enabled(checked, cx));
                }
            });
        let toggle_slot = div()
            .relative()
            .flex_none()
            .child(toggle)
            .when(info.is_none(), |slot| {
                slot.opacity(0.4)
                    .child(div().absolute().inset_0().occlude())
            });

        ui::Section::new("Installation")
            .description("The local Suwayomi service that powers Discover.")
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .gap_4()
                    .child(
                        v_flex()
                            .min_w_0()
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(match info {
                                        Some(info) => format!("Installed {}", info.version),
                                        None => "Not installed".into(),
                                    }),
                            )
                            .child(
                                div()
                                    .mt_1()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(palette.text_muted)
                                    .child(match info {
                                        Some(info) => {
                                            format!("{} in app data", format_bytes(info.size))
                                        }
                                        None => {
                                            "Install Suwayomi-Server to enable catalog discovery."
                                                .into()
                                        }
                                    }),
                            )
                            .when_some(
                                srv.update_info.clone().or_else(|| {
                                    srv.settings.last_update_check.as_ref().map(|checked| {
                                        last_checked_line(
                                            checked,
                                            &Local,
                                            chrono_locale(sys_locale::get_locale().as_deref()),
                                        )
                                    })
                                }),
                                |col, line| {
                                    col.child(
                                        div()
                                            .mt_1()
                                            .text_size(px(12.))
                                            .line_height(px(16.))
                                            .text_color(palette.text_muted)
                                            .child(line),
                                    )
                                },
                            ),
                    )
                    .child(toggle_slot),
            )
            .when(installing, |col| {
                col.child(
                    v_flex()
                        .gap_2()
                        .child(
                            h_flex()
                                .justify_between()
                                .text_size(px(12.))
                                .line_height(px(16.))
                                .text_color(palette.text_muted)
                                .child(srv.install_label.clone())
                                .child(format!("{}%", srv.install_progress.round() as u32)),
                        )
                        .child(ui::ProgressBar::new(
                            "server-install",
                            srv.install_progress / 100.,
                            palette.accent,
                        )),
                )
            })
            .child(buttons)
    }

    fn render_stores_section(&self, cx: &mut Context<Self>) -> ui::Section {
        let palette = cx.lumi();
        let srv = &self.discover.server;
        ui::Section::new("Extension stores")
            .description("Suwayomi no longer ships default extension stores. Thasia starts with Keiyoushi, a community-maintained Mihon extension store. Both index.pb and index.json store URLs are supported. Changes apply after restart.")
            .child(
                v_flex().gap_2().children(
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

    fn render_runtime_section(&self, cx: &mut Context<Self>) -> ui::Section {
        let palette = cx.lumi();
        let srv = &self.discover.server;
        let is_ready = matches!(self.suwayomi, RuntimeState::Ready { .. });
        let weak_autostart = cx.entity().downgrade();
        let runtime_error = match &self.suwayomi {
            RuntimeState::Error { message } => Some(message.clone()),
            _ => None,
        };

        ui::Section::new("Runtime")
            .description("Start, stop and monitor the discovery service.")
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        ui::Toggle::new("srv-autostart", srv.settings.auto_start)
                            .label("Start with Thasia")
                            .on_change(move |checked, _, cx| {
                                if let Some(root) = weak_autostart.upgrade() {
                                    root.update(cx, |this, cx| {
                                        this.server_set_autostart(checked, cx);
                                    });
                                }
                            }),
                    )
                    .child(
                        v_flex()
                            .items_end()
                            .gap_1()
                            .child(ui::RuntimeBadge::new(&self.suwayomi).with_icon())
                            .child(
                                div()
                                    .text_size(px(12.))
                                    .line_height(px(16.))
                                    .text_color(palette.text_muted)
                                    .child(ui::RuntimeBadge::detail(&self.suwayomi)),
                            ),
                    ),
            )
            .when_some(runtime_error, |col, message| {
                col.child(
                    ui::Alert::new(palette.danger)
                        .title("Runtime failed")
                        .body(message),
                )
            })
            .child(
                h_flex()
                    .flex_wrap()
                    .gap_2()
                    .child(
                        ui::Button::primary("srv-start", "Start")
                            .icon(IconName::Play)
                            .busy((srv.busy == Some("start")).then_some("Starting…"))
                            .disabled(is_ready)
                            .on_click(cx.listener(|this, _, _, cx| this.server_start(cx))),
                    )
                    .child(
                        ui::Button::secondary("srv-stop", "Stop")
                            .icon(IconName::Square)
                            .busy((srv.busy == Some("stop")).then_some("Stopping…"))
                            .disabled(!is_ready)
                            .on_click(cx.listener(|this, _, _, cx| this.server_stop(cx))),
                    )
                    .child(
                        ui::Button::secondary("srv-restart", "Restart")
                            .icon(IconName::RotateCw)
                            .busy((srv.busy == Some("restart")).then_some("Restarting…"))
                            .on_click(cx.listener(|this, _, _, cx| this.server_restart(cx))),
                    )
                    .child(
                        ui::Button::ghost("srv-open-data", "Open data folder")
                            .icon(IconName::FolderOpen)
                            .on_click(cx.listener(|this, _, _, cx| {
                                let dir = this.services.discovery().data_dir();
                                cx.open_with_system(&dir);
                            })),
                    ),
            )
    }

    fn render_downloads_section(&self, cx: &mut Context<Self>) -> ui::Section {
        let palette = cx.lumi();
        let dir = self
            .discover
            .server
            .settings
            .download_dir
            .clone()
            .filter(|dir| !dir.is_empty());

        ui::Section::new("Downloads")
            .description("Where downloaded chapters are kept.")
            .child(
                h_flex()
                    .items_start()
                    .justify_between()
                    .gap_4()
                    .child(title_hint(
                        "Download location",
                        "Downloaded chapters are stored as CBZ files in a per-series folder.",
                        cx,
                    ))
                    .child(
                        h_flex()
                            .items_center()
                            .px_2()
                            .py_1()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(palette.border)
                            .bg(palette.bg)
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .font_weight(FontWeight::BOLD)
                            .text_color(palette.text_muted)
                            .child(if dir.is_some() { "Custom" } else { "Temporary" }),
                    ),
            )
            .child(
                h_flex()
                    .h(px(36.))
                    .min_w_0()
                    .items_center()
                    .px_3()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(palette.border)
                    .bg(palette.bg)
                    .font_family(theme::MONO_FAMILY)
                    .text_size(px(12.))
                    .line_height(px(16.))
                    .text_color(if dir.is_some() {
                        palette.text
                    } else {
                        palette.text_muted
                    })
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .child(dir.unwrap_or_else(|| "Temporary folder".into())),
                    ),
            )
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
                    .child(
                        ui::Button::ghost("srv-dl-temp", "Use temporary")
                            .sm()
                            .icon(IconName::Clock)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.server_use_temp_downloads(cx);
                            })),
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
