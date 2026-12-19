use crate::app::AppRoot;
use crate::theme::ActiveLumi as _;
use crate::views::encoding::EncodingTarget;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use thasia_core::BundleMode;
use thasia_core::models::{Direction, OutputFormat};

impl AppRoot {
    pub(crate) fn render_settings(
        &self,
        _window: &Window,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let palette = cx.lumi();
        let user = &self.prefs.user;
        let container_idx = match user.container {
            OutputFormat::Cbz => 0,
            OutputFormat::Epub => 1,
            OutputFormat::Raw => 2,
        };
        let direction_idx = match user.direction {
            Direction::Ltr => 0,
            Direction::Rtl => 1,
        };
        let bundle_idx = match user.bundle {
            BundleMode::Auto => 0,
            BundleMode::Flatten => 1,
        };

        let weak_container = cx.entity().downgrade();
        let weak_direction = cx.entity().downgrade();
        let weak_bundle = cx.entity().downgrade();
        let weak_hide = cx.entity().downgrade();
        let weak_mkdir = cx.entity().downgrade();
        let weak_skip = cx.entity().downgrade();
        let weak_hints = cx.entity().downgrade();
        let weak_updates = cx.entity().downgrade();
        let available_update = self.available_update.clone();

        let [core_encoding, advanced_encoding] =
            self.render_encoding_controls(EncodingTarget::Settings, cx);

        v_flex()
            .size_full()
            .overflow_hidden()
            // Header with inline saved pulse
            .child(
                h_flex()
                    .flex_none()
                    .items_baseline()
                    .justify_between()
                    .gap_4()
                    .px_8()
                    .py_5()
                    .border_b_1()
                    .border_color(palette.border)
                    .child(
                        v_flex()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_size(px(20.))
                                    .line_height(px(28.))
                                    .font_weight(FontWeight::BOLD)
                                    .child("Settings"),
                            )
                            .child(
                                div()
                                    .text_size(px(14.))
                                    .line_height(px(20.))
                                    .text_color(palette.text_muted)
                                    .child("Conversion defaults and interface"),
                            ),
                    )
                    .when(self.settings_saved_pulse, |this| {
                        this.child(ui::Badge::new("Defaults saved").tone(ui::BadgeTone::Success))
                    }),
            )
            // Content
            .child(
                div()
                    .id("settings-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_8()
                    .py_6()
                    .child(
                        ui::Sections::new()
                            .child(
                                ui::Section::new("Destination")
                                    .description("Where new conversions are written by default.")
                                    .child(
                                        ui::FieldRow::vertical("Default output folder")
                                            .hint("Pre-filled when a new conversion starts")
                                            .child(
                                                h_flex()
                                                    .w_full()
                                                    .gap_2()
                                                    .items_stretch()
                                                    .child(
                                                        ui::PathDisplay::new(
                                                            user.default_output_dir.clone(),
                                                            "No default — choose a folder in the wizard",
                                                        )
                                                        .wrapped(),
                                                    )
                                                    .when(
                                                        !user.default_output_dir.is_empty(),
                                                        |row| {
                                                            row.child(
                                                                ui::IconButton::new(
                                                                    "clear-default-output-dir",
                                                                    IconName::X,
                                                                    "Clear default",
                                                                )
                                                                .on_click(cx.listener(
                                                                    |this, _, window, cx| {
                                                                        this.clear_default_output_dir(
                                                                            window, cx,
                                                                        );
                                                                    },
                                                                )),
                                                            )
                                                        },
                                                    )
                                                    .child(
                                                        ui::Button::secondary(
                                                            "browse-default-output-dir",
                                                            "Browse…",
                                                        )
                                                        .on_click(cx.listener(
                                                            Self::on_browse_default_output_dir,
                                                        )),
                                                    ),
                                            ),
                                    ),
                            )
                            .child(
                                ui::Section::new("Output")
                                    .description("Package defaults for new conversions.")
                                    .child(
                                        ui::FieldRow::vertical("Container")
                                            .hint("File format written for each output volume")
                                            .child(
                                                ui::SegmentedControl::new(
                                                    "settings-container",
                                                    &["CBZ", "EPUB", "Raw"],
                                                    container_idx,
                                                )
                                                .on_select(move |idx, _, cx| {
                                                    let next = match idx {
                                                        0 => OutputFormat::Cbz,
                                                        1 => OutputFormat::Epub,
                                                        _ => OutputFormat::Raw,
                                                    };
                                                    if let Some(root) = weak_container.upgrade() {
                                                        root.update(cx, |this, cx| {
                                                            this.prefs.user.container = next;
                                                            this.commit_settings(cx);
                                                        });
                                                    }
                                                }),
                                            ),
                                    )
                                    .when(user.container != OutputFormat::Raw, |section| {
                                        section.child(
                                            ui::FieldRow::horizontal("Reading direction").child(
                                                ui::SegmentedControl::new(
                                                    "settings-direction",
                                                    &["LTR", "RTL"],
                                                    direction_idx,
                                                )
                                                .on_select(move |idx, _, cx| {
                                                    let next = if idx == 1 {
                                                        Direction::Rtl
                                                    } else {
                                                        Direction::Ltr
                                                    };
                                                    if let Some(root) = weak_direction.upgrade() {
                                                        root.update(cx, |this, cx| {
                                                            this.prefs.user.direction = next;
                                                            this.commit_settings(cx);
                                                        });
                                                    }
                                                }),
                                            ),
                                        )
                                    })
                                    .child(
                                        ui::FieldRow::vertical("Volume handling")
                                            .hint("Keep detected volumes or merge everything")
                                            .child(
                                                ui::SegmentedControl::new(
                                                    "settings-bundle",
                                                    &["Detected volumes", "Single volume"],
                                                    bundle_idx,
                                                )
                                                .on_select(move |idx, _, cx| {
                                                    let next = if idx == 1 {
                                                        BundleMode::Flatten
                                                    } else {
                                                        BundleMode::Auto
                                                    };
                                                    if let Some(root) = weak_bundle.upgrade() {
                                                        root.update(cx, |this, cx| {
                                                            this.prefs.user.bundle = next;
                                                            this.commit_settings(cx);
                                                        });
                                                    }
                                                }),
                                            ),
                                    )
                                    .when(user.bundle == BundleMode::Auto, |section| {
                                        section
                                            .child(
                                                ui::InputField::new(&self.settings_separator_input)
                                                    .label("Volume separator")
                                                    .hint(format!(
                                                        "Example: \"Manga{}1\"",
                                                        user.volume_separator
                                                    )),
                                            )
                                            .child(
                                                ui::Toggle::new(
                                                    "settings-hide-single",
                                                    user.hide_single_volume,
                                                )
                                                .label("Omit the number when there is only one volume")
                                                .on_change(move |checked, _, cx| {
                                                    if let Some(root) = weak_hide.upgrade() {
                                                        root.update(cx, |this, cx| {
                                                            this.prefs.user.hide_single_volume =
                                                                checked;
                                                            this.commit_settings(cx);
                                                        });
                                                    }
                                                }),
                                            )
                                    })
                                    .child(
                                        ui::FieldRow::horizontal("Create a subdirectory")
                                            .hint("Place the conversion inside a folder named after the output")
                                            .child(
                                                ui::Toggle::new(
                                                    "settings-create-dir",
                                                    user.create_directory,
                                                )
                                                .on_change(move |checked, _, cx| {
                                                    if let Some(root) = weak_mkdir.upgrade() {
                                                        root.update(cx, |this, cx| {
                                                            this.prefs.user.create_directory =
                                                                checked;
                                                            this.commit_settings(cx);
                                                        });
                                                    }
                                                }),
                                            ),
                                    )
                                    .child(
                                        ui::FieldRow::horizontal("Skip existing outputs")
                                            .hint("Leave volumes that already exist in the destination untouched")
                                            .child(
                                                ui::Toggle::new(
                                                    "settings-skip-existing",
                                                    user.skip_existing,
                                                )
                                                .on_change(move |checked, _, cx| {
                                                    if let Some(root) = weak_skip.upgrade() {
                                                        root.update(cx, |this, cx| {
                                                            this.prefs.user.skip_existing = checked;
                                                            this.commit_settings(cx);
                                                        });
                                                    }
                                                }),
                                            ),
                                    ),
                            )
                            .child(core_encoding)
                            .child(advanced_encoding)
                            .child(
                                ui::Section::new("Interface")
                                    .description("Desktop workspace.")
                                    .child(
                                        ui::FieldRow::horizontal("Keyboard hint bar")
                                            .hint("Show relevant shortcuts at the bottom of the window")
                                            .child(
                                                ui::Toggle::new(
                                                    "setting-show-key-hints",
                                                    user.show_key_hints,
                                                )
                                                .on_change(move |checked, _, cx| {
                                                    if let Some(root) = weak_hints.upgrade() {
                                                        root.update(cx, |this, cx| {
                                                            this.set_show_key_hints(checked, cx);
                                                        });
                                                    }
                                                }),
                                            ),
                                    ),
                            )
                            .child(
                                ui::Section::new("Updates")
                                    .description("Thasia is not signed and does not update itself.")
                                    .child(
                                        ui::FieldRow::horizontal("Check for updates at startup")
                                            .hint("Ask GitHub whether a newer release exists")
                                            .child(
                                                ui::Toggle::new(
                                                    "setting-check-for-updates",
                                                    user.check_for_updates,
                                                )
                                                .on_change(move |checked, _, cx| {
                                                    if let Some(root) = weak_updates.upgrade() {
                                                        root.update(cx, |this, cx| {
                                                            this.set_check_for_updates(checked, cx);
                                                        });
                                                    }
                                                }),
                                            ),
                                    )
                                    .when_some(available_update, |section, update| {
                                        section.child(
                                            ui::Button::secondary(
                                                "settings-update-available",
                                                format!("Version {} is available", update.version),
                                            )
                                            .trailing_icon(IconName::ExternalLink)
                                            .on_click(move |_, _, cx| {
                                                crate::app::update::open_release_page(&update, cx);
                                            }),
                                        )
                                    }),
                            ),
                    ),
            )
    }
}
