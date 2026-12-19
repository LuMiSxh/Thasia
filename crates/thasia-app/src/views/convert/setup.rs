use super::{NextAction, StepFooter, blocker_for, inline_note};
use crate::app::AppRoot;
use crate::state::wizard::BlockedField;
use crate::theme::ActiveLumi as _;
use crate::views::ui;
use gpui_kit::assets::IconName;
use gpui_kit::component::{Icon, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

impl AppRoot {
    /// Extraction progress of the running scan, with the way to stop it.
    fn render_scan_progress(&self, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let wizard = &self.wizard;
        let (label, fraction) = match wizard.scan_progress {
            Some(progress) => (
                format!(
                    "Extracting archive… {} of {} images",
                    progress.done, progress.total
                ),
                progress.done as f32 / progress.total.max(1) as f32,
            ),
            None => ("Scanning…".to_string(), 0.),
        };
        v_flex()
            .gap_2()
            .child(
                h_flex()
                    .items_center()
                    .justify_between()
                    .gap_4()
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .line_height(px(20.))
                            .text_color(palette.text_muted)
                            .child(label),
                    )
                    .child(
                        ui::Button::danger("setup-cancel-scan", "Cancel")
                            .sm()
                            .busy(wizard.scan_cancelling.then_some("Stopping…"))
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.wizard_cancel_scan(cx);
                            })),
                    ),
            )
            .child(ui::ProgressBar::new(
                "setup-scan-progress",
                fraction,
                palette.accent,
            ))
            .into_any_element()
    }

    pub(crate) fn render_step_setup(&self, window: &Window, cx: &mut Context<Self>) -> AnyElement {
        let palette = cx.lumi();
        let weak_mkdir = cx.entity().downgrade();
        let wizard = &self.wizard;
        let blockers = wizard.current_blockers();
        let source_note = blocker_for(&blockers, BlockedField::Source);
        let dir_note = blocker_for(&blockers, BlockedField::OutputDir);
        let name_note = blocker_for(&blockers, BlockedField::OutputName);

        let source_section = ui::Section::new("Source")
            .description("Choose the folder or archive to convert.")
            .child(
                v_flex()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(
                                ui::PathDisplay::new(
                                    wizard.source_path.clone(),
                                    "No source selected",
                                )
                                .h(px(36.))
                                .rounded(px(8.)),
                            )
                            .child(
                                h_flex()
                                    .flex_none()
                                    .gap_1p5()
                                    .child(
                                        ui::Button::secondary("setup-pick-folder", "Folder")
                                            .sm()
                                            .icon(IconName::FolderOpen)
                                            .icon_size(px(13.))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.wizard_pick_source_folder(window, cx);
                                            })),
                                    )
                                    .child(
                                        ui::Button::secondary("setup-pick-archive", "Archive")
                                            .sm()
                                            .icon(IconName::FileArchive)
                                            .icon_size(px(13.))
                                            .on_click(cx.listener(|this, _, window, cx| {
                                                this.wizard_pick_source_archive(window, cx);
                                            })),
                                    ),
                            ),
                    )
                    .when_some(source_note, |col, note| {
                        col.child(inline_note(note.message.clone(), palette.warning.fg))
                    }),
            );

        let folder_row = h_flex()
            .w_full()
            .items_start()
            .gap_2()
            .child(
                ui::IconLabel::new(IconName::FolderOpen, "Folder")
                    .w(px(96.))
                    .flex_none()
                    .pt_2(),
            )
            .child(
                v_flex()
                    .min_w_0()
                    .flex_1()
                    .gap_2()
                    .child(
                        h_flex()
                            .w_full()
                            .items_center()
                            .gap_2()
                            .child(
                                ui::PathDisplay::new(
                                    wizard.output_dir.clone(),
                                    "No folder selected",
                                )
                                .error(dir_note.is_some())
                                .h(px(36.))
                                .rounded(px(8.)),
                            )
                            .child(
                                ui::Button::secondary("setup-pick-output-dir", "Browse…")
                                    .sm()
                                    .on_click(cx.listener(|this, _, window, cx| {
                                        this.wizard_pick_output_dir(window, cx);
                                    })),
                            ),
                    )
                    .when_some(dir_note, |col, note| {
                        col.child(inline_note(note.message.clone(), palette.danger.fg))
                    }),
            );

        let name_row = h_flex()
            .w_full()
            .items_start()
            .gap_2()
            .child(
                ui::IconLabel::new(IconName::Tag, "Name")
                    .w(px(96.))
                    .flex_none()
                    .pt_2(),
            )
            .child(
                div().min_w_0().flex_1().child(
                    ui::InputField::new(&self.wizard_output_name_input)
                        .hint("Volume numbers are appended automatically")
                        .when_some(name_note, |field, note| field.error(note.message.clone())),
                ),
            );

        let subdir_row = h_flex()
            .w_full()
            .items_center()
            .justify_between()
            .gap_4()
            .child(
                h_flex()
                    .min_w_0()
                    .items_center()
                    .gap_2()
                    .child(
                        Icon::from(IconName::FolderPlus)
                            .size(px(14.))
                            .flex_none()
                            .text_color(palette.text_muted),
                    )
                    .child(
                        div()
                            .text_size(px(14.))
                            .line_height(px(20.))
                            .font_weight(FontWeight::MEDIUM)
                            .child("Create subdirectory"),
                    ),
            )
            .child(
                ui::Toggle::new("setup-create-subdir", wizard.create_directory).on_change(
                    move |checked, _, cx| {
                        if let Some(root) = weak_mkdir.upgrade() {
                            root.update(cx, |this, cx| {
                                this.wizard.create_directory = checked;
                                cx.notify();
                            });
                        }
                    },
                ),
            );

        let dest_section = ui::Section::new("Destination")
            .description("Where the converted output should be written.")
            .child(folder_row)
            .child(name_row)
            .child(subdir_row);

        let body = ui::Sections::new()
            .child(source_section)
            .when(wizard.scanning, |col| {
                col.child(self.render_scan_progress(cx))
            })
            .child(dest_section)
            .children(self.scan_warning_alerts(cx))
            .when_some(wizard.scan_error.clone(), |col, error| {
                col.child(
                    ui::Alert::new(palette.danger)
                        .title("Scan failed")
                        .body(error),
                )
            });

        self.wizard_step_shell(
            "Setup",
            "Choose input and where the converted output should be written.",
            StepFooter::Nav(
                NextAction::secondary("Next").loading_while(wizard.scanning, "Scanning…"),
            ),
            body,
            window,
            cx,
        )
    }
}
