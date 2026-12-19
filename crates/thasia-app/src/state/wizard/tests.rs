use super::*;
use std::collections::BTreeSet;
use thasia_runtime::events::PlannedVolume;
use thasia_runtime::state::PageMeta;

fn sample_scans() -> Vec<VolumeMeta> {
    vec![
        VolumeMeta {
            volume_num: 1,
            source_volume_num: 1,
            pages: vec![
                PageMeta {
                    volume_num: 1,
                    page_index: 0,
                    path: PathBuf::from("/manga/ch1/001.png"),
                    file_name: "001.png".into(),
                },
                PageMeta {
                    volume_num: 1,
                    page_index: 1,
                    path: PathBuf::from("/manga/ch1/002.png"),
                    file_name: "002.png".into(),
                },
            ],
        },
        VolumeMeta {
            volume_num: 2,
            source_volume_num: 1,
            pages: vec![PageMeta {
                volume_num: 2,
                page_index: 0,
                path: PathBuf::from("/manga/ch2/001.png"),
                file_name: "001.png".into(),
            }],
        },
        VolumeMeta {
            volume_num: 3,
            source_volume_num: 2,
            pages: vec![PageMeta {
                volume_num: 3,
                page_index: 0,
                path: PathBuf::from("/manga/ch3/001.png"),
                file_name: "001.png".into(),
            }],
        },
    ]
}

#[test]
fn flatten_skips_volume_review_step() {
    let mut w = WizardState::default();
    assert_eq!(w.active_steps().len(), 6);
    assert!(w.is_step_enabled(WizardStepId::VolumeReview));

    w.bundle = BundleMode::Flatten;
    assert_eq!(
        w.active_steps(),
        vec![
            WizardStepId::Source,
            WizardStepId::Format,
            WizardStepId::PageEditor,
            WizardStepId::Review,
            WizardStepId::Convert,
        ]
    );
}

#[test]
fn select_original_format_resets_transforms() {
    let mut w = WizardState {
        max_width: Some(1600),
        force_reencode: true,
        clean_tones: true,
        color_enhance: ColorEnhanceMode::Strong,
        sharpen: SharpenMode::Mild,
        auto_crop: true,
        crop_padding: 20,
        moire_reduction: true,
        eink_dither: true,
        split_double_page: true,
        ..Default::default()
    };

    w.select_image_format(ImageFormat::Original);
    assert_eq!(w.image_format, ImageFormat::Original);
    assert_eq!(w.max_width, None);
    assert!(!w.force_reencode);
    assert!(!w.clean_tones);
    assert_eq!(w.color_enhance, ColorEnhanceMode::Off);
    assert_eq!(w.sharpen, SharpenMode::Off);
    assert!(!w.auto_crop);
    assert_eq!(w.crop_padding, 0);
    assert!(!w.moire_reduction);
    assert!(!w.eink_dither);
    assert!(!w.split_double_page);
}

fn messages(blockers: Vec<Blocker>) -> Vec<String> {
    blockers.into_iter().map(|b| b.message).collect()
}

#[test]
fn volume_grouping_validation_and_commit() {
    let mut w = WizardState::default();
    w.set_scan_result(sample_scans());
    // Chapters 1 & 2 share source_volume_num=1, chapter 3 has source_volume_num=2.
    assert_eq!(w.volume_sizes, vec![2, 1]);
    assert!(w.blockers(WizardStepId::VolumeReview).is_empty());

    w.volume_sizes = vec![1];
    assert_eq!(
        messages(w.blockers(WizardStepId::VolumeReview)),
        vec!["Assign the remaining 2 chapters to a volume."]
    );

    w.volume_sizes = vec![2, 2];
    assert_eq!(
        messages(w.blockers(WizardStepId::VolumeReview)),
        vec!["Reduce the volume sizes — 1 chapter over the total."]
    );

    w.volume_sizes = vec![];
    assert_eq!(
        messages(w.blockers(WizardStepId::VolumeReview)),
        vec!["Add at least one output volume."]
    );

    w.volume_sizes = vec![3, 0];
    assert_eq!(
        messages(w.blockers(WizardStepId::VolumeReview)),
        vec!["Each volume must contain at least one item."]
    );

    w.volume_sizes = vec![2, 1];
    w.commit_volume_assignment();
    assert_eq!(w.page_edits.len(), 2);
    assert_eq!(w.page_edits[0].volume_num, 1);
    assert_eq!(w.page_edits[0].pages.len(), 3);
    assert_eq!(w.page_edits[1].volume_num, 2);
    assert_eq!(w.page_edits[1].pages.len(), 1);
}

#[test]
fn setup_blockers_name_each_missing_field() {
    let mut w = WizardState {
        output_dir: String::new(),
        output_name: "  ".into(),
        ..Default::default()
    };
    assert_eq!(
        w.blockers(WizardStepId::Source),
        vec![
            Blocker::new(BlockedField::Source, "Choose a source folder or archive"),
            Blocker::new(BlockedField::OutputDir, "Choose an output folder"),
            Blocker::new(BlockedField::OutputName, "Enter an output name"),
        ]
    );
    assert!(!w.can_advance());
    assert_eq!(
        blocker_summary(&w.current_blockers()).as_deref(),
        Some("Choose a source folder or archive (+2 more)")
    );

    w.source_path = "/manga/Berserk".into();
    w.output_dir = "/out".into();
    w.output_name = "Berserk".into();
    assert!(w.blockers(WizardStepId::Source).is_empty());
    assert!(w.can_advance());
    w.scanning = true;
    assert!(!w.can_advance());
}

#[test]
fn review_blockers_flag_empty_volumes() {
    let mut w = WizardState::default();
    assert_eq!(
        messages(w.blockers(WizardStepId::Review)),
        vec!["There are no volumes to convert."]
    );

    w.set_scan_result(sample_scans());
    w.commit_volume_assignment();
    assert!(w.blockers(WizardStepId::Review).is_empty());

    for page in &mut w.page_edits[1].pages {
        page.excluded = true;
    }
    assert_eq!(
        messages(w.blockers(WizardStepId::Review)),
        vec!["Volume 2 has no included pages."]
    );
    assert!(w.blockers(WizardStepId::Format).is_empty());
    assert!(w.blockers(WizardStepId::PageEditor).is_empty());
}

fn scanned_wizard() -> WizardState {
    let mut w = WizardState {
        source_path: "/manga".into(),
        output_dir: "/out".into(),
        ..Default::default()
    };
    w.set_scan_result(sample_scans());
    w
}

#[test]
fn jumping_forward_commits_the_steps_it_passes() {
    let mut w = scanned_wizard();
    for _ in 0..4 {
        w.advance_validated().expect("each step is valid");
    }
    assert_eq!(w.current_step, WizardStepId::Review);
    assert!(w.jump_to(WizardStepId::Source));

    assert_eq!(w.step_access(WizardStepId::Source), StepAccess::Current);
    assert_eq!(w.step_access(WizardStepId::Review), StepAccess::Reachable);
    assert!(w.jump_to(WizardStepId::Review));
    assert_eq!(w.current_step, WizardStepId::Review);
}

#[test]
fn step_access_explains_locked_steps() {
    let mut w = scanned_wizard();
    w.advance_validated();
    assert_eq!(w.current_step, WizardStepId::Format);

    assert_eq!(w.step_access(WizardStepId::Source), StepAccess::Reachable);
    assert_eq!(
        w.step_access(WizardStepId::PageEditor),
        StepAccess::Locked("Reach this step with Next first".into())
    );
    assert_eq!(
        w.step_access(WizardStepId::Convert),
        StepAccess::Locked("Starts when you press Start Converting".into())
    );

    w.bundle = BundleMode::Flatten;
    assert_eq!(
        w.step_access(WizardStepId::VolumeReview),
        StepAccess::Locked("Skipped while volumes are merged into one".into())
    );

    w.converting = true;
    assert_eq!(
        w.step_access(WizardStepId::Source),
        StepAccess::Locked("Unavailable while a conversion is running".into())
    );
    assert!(!w.jump_to(WizardStepId::Source));
}

#[test]
fn forward_jump_waits_for_a_valid_current_step() {
    let mut w = scanned_wizard();
    for _ in 0..3 {
        w.advance_validated();
    }
    assert_eq!(w.current_step, WizardStepId::PageEditor);
    w.jump_to(WizardStepId::VolumeReview);
    w.volume_sizes = vec![1];

    assert_eq!(
        w.step_access(WizardStepId::PageEditor),
        StepAccess::Locked(
            "Finish this step first: Assign the remaining 2 chapters to a volume.".into()
        )
    );
    assert_eq!(w.step_access(WizardStepId::Format), StepAccess::Reachable);
}

#[test]
fn changing_the_source_invalidates_later_steps() {
    let mut w = scanned_wizard();
    w.advance_validated();
    w.jump_to(WizardStepId::Source);
    w.apply_source_path("/other".into());

    assert_eq!(
        w.step_access(WizardStepId::Format),
        StepAccess::Locked("Reach this step with Next first".into())
    );
    assert_eq!(w.advance_validated(), None);
}

#[test]
fn typed_volume_sizes_are_applied_and_committed() {
    let mut w = scanned_wizard();
    assert_eq!(w.volume_sizes, vec![2, 1]);

    assert_eq!(w.begin_volume_edit(0), Some(2));
    w.apply_volume_edit_text(" 1 ");
    w.finish_volume_edit();
    assert_eq!(w.begin_volume_edit(1), Some(1));
    w.apply_volume_edit_text("2");
    w.finish_volume_edit();

    assert_eq!(w.volume_sizes, vec![1, 2]);
    assert_eq!(w.volume_assignment_blocker(), None);
    w.commit_volume_assignment();
    let pages: Vec<usize> = w.page_edits.iter().map(|v| v.pages.len()).collect();
    assert_eq!(pages, vec![2, 2]);
}

#[test]
fn cancelling_a_volume_edit_restores_the_size() {
    let mut w = scanned_wizard();
    w.editing_volume = Some(EditingVolume {
        idx: 0,
        original: 2,
    });
    w.volume_sizes[0] = 7;

    assert!(w.cancel_volume_edit());
    assert_eq!(w.volume_sizes, vec![2, 1]);
    assert_eq!(w.editing_volume, None);
    assert!(!w.cancel_volume_edit());
}

#[test]
fn page_editor_reorder_exclude_and_custom_add() {
    let mut w = WizardState::default();
    w.set_scan_result(sample_scans());
    w.commit_volume_assignment();

    w.reorder_page(2, 0);
    assert_eq!(w.page_edits[0].pages[0].source_volume_num, Some(2));
    w.toggle_page_excluded(0);
    assert!(w.page_edits[0].pages[0].excluded);

    w.add_custom_pages(vec![PathBuf::from("/tmp/cover.png")]);
    assert_eq!(w.page_edits[0].pages.len(), 4);
    assert_eq!(
        w.page_edits[0].pages[0].custom_path,
        Some(PathBuf::from("/tmp/cover.png"))
    );
}

#[test]
fn infer_output_name_strips_archive_extension() {
    assert_eq!(infer_output_name("/manga/Berserk.cbz"), "Berserk");
    assert_eq!(infer_output_name("/manga/Vagabond.ZIP"), "Vagabond");
    assert_eq!(infer_output_name("/manga/Monster"), "Monster");
}

#[test]
fn repicking_the_source_keeps_the_chosen_transforms() {
    let mut w = WizardState::default();
    w.apply_source_path("/manga/Panels".into());
    w.set_scan_result(sample_scans());
    w.clean_tones = true;
    w.auto_crop = true;
    w.crop_padding = 12;
    w.split_double_page = true;

    w.apply_source_path("/manga/src".into());

    let labels = active_transform_labels(&TransformFlags {
        force_reencode: w.force_reencode,
        clean_tones: w.clean_tones,
        color_enhance: w.color_enhance,
        sharpen: w.sharpen,
        auto_crop: w.auto_crop,
        crop_padding: w.crop_padding,
        moire_reduction: w.moire_reduction,
        eink_dither: w.eink_dither,
        split_double_page: w.split_double_page,
    });
    assert_eq!(labels, ["Tone cleanup", "Crop +12px", "Split spreads"]);
}

#[test]
fn repicking_the_source_renames_an_auto_filled_output() {
    let mut w = WizardState::default();
    w.apply_source_path("/manga/Panels".into());
    assert_eq!(w.output_name, "Panels");

    w.apply_source_path("/manga/src".into());
    assert_eq!(w.output_name, "src");
}

#[test]
fn repicking_the_source_keeps_a_hand_typed_output_name() {
    let mut w = WizardState::default();
    w.apply_source_path("/manga/Panels".into());
    w.set_output_name("My Series".into());

    w.apply_source_path("/manga/src".into());
    assert_eq!(w.output_name, "My Series");
}

#[test]
fn rar_and_7z_sources_are_blocked_with_an_explicit_message() {
    let mut w = WizardState {
        output_dir: "/out".into(),
        ..Default::default()
    };
    for (path, message) in [
        (
            "/manga/Berserk.CBR",
            "CBR/RAR isn't supported; extract it and choose the folder",
        ),
        (
            "/manga/Berserk.rar",
            "CBR/RAR isn't supported; extract it and choose the folder",
        ),
        (
            "/manga/Berserk.7z",
            "7z/CB7 isn't supported; extract it and choose the folder",
        ),
    ] {
        w.source_path = path.into();
        assert_eq!(
            w.blockers(WizardStepId::Source),
            vec![Blocker::new(BlockedField::Source, message)],
            "{path}"
        );
    }

    w.source_path = "/manga/Berserk.cbz".into();
    assert!(w.blockers(WizardStepId::Source).is_empty());
}

#[test]
fn start_over_keeps_the_last_output_folder_but_a_launch_prefers_the_default() {
    let with_default = UserSettings {
        default_output_dir: "/library".into(),
        ..UserSettings::default()
    };

    let launched = WizardState::from_settings(&with_default, "/last");
    assert_eq!(launched.output_dir, "/library");
    let launched = WizardState::from_settings(&UserSettings::default(), "/last");
    assert_eq!(launched.output_dir, "/last");

    let mut w = WizardState::from_settings(&with_default, "");
    w.reset(&with_default, "/last");
    assert_eq!(w.output_dir, "/last");
    w.reset(&with_default, "");
    assert_eq!(w.output_dir, "/library");
}

#[test]
fn clearing_the_default_folder_keeps_the_folder_already_chosen() {
    let mut w = WizardState {
        output_dir: "/chosen".into(),
        ..Default::default()
    };
    w.apply_settings(&UserSettings::default());
    assert_eq!(w.output_dir, "/chosen");
    w.apply_settings(&UserSettings {
        default_output_dir: "/library".into(),
        ..UserSettings::default()
    });
    assert_eq!(w.output_dir, "/library");
}

#[test]
fn skip_existing_follows_settings_into_the_convert_options() {
    let off = UserSettings {
        skip_existing: false,
        ..UserSettings::default()
    };
    assert!(WizardState::default().build_convert_options().skip_existing);
    assert!(
        !WizardState::from_settings(&off, "")
            .build_convert_options()
            .skip_existing
    );
}

#[test]
fn a_cancel_would_discard_the_first_volume_without_a_result() {
    let mut run = ConversionRunState::default();
    run.on_planned(plan(&[(1, "Series - 1", 10), (2, "Series - 2", 10)]));
    for (volume_num, name) in [(1, "Series - 1"), (2, "Series - 2")] {
        run.on_volume_started(VolumeStartEvent {
            volume_num,
            volume_name: name.into(),
            total_volumes: 2,
        });
    }
    run.on_volume_completed(VolumeCompleteEvent {
        volume_num: 1,
        status: VolumeStatus::Skipped,
        error: None,
        output_path: None,
    });

    assert_eq!(
        run.in_progress_volume().map(|v| v.name.as_str()),
        Some("Series - 2")
    );
    assert_eq!(run.skipped_count(), 1);
}

fn plan(volumes: &[(u32, &str, u32)]) -> ConversionPlanEvent {
    ConversionPlanEvent {
        volumes: volumes
            .iter()
            .map(|&(volume_num, name, total_pages)| PlannedVolume {
                volume_num,
                volume_name: name.into(),
                total_pages,
            })
            .collect(),
    }
}

#[test]
fn the_plan_lists_every_volume_and_page_before_any_page_finishes() {
    let mut run = ConversionRunState::converting(BTreeSet::new());
    run.on_planned(plan(&[
        (1, "Series - 1", 40),
        (2, "Series - 2", 40),
        (3, "Series - 3", 40),
    ]));
    run.on_volume_started(VolumeStartEvent {
        volume_num: 1,
        volume_name: "Series - 1".into(),
        total_volumes: 3,
    });

    assert_eq!(run.volumes.len(), 3);
    assert_eq!((run.current_pages(), run.total_pages()), (0, 120));
    assert_eq!(
        run.volumes.iter().map(|v| v.started).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert_eq!(
        run.in_progress_volume().map(|v| v.name.as_str()),
        Some("Series - 1")
    );
}

#[test]
fn skipped_volumes_leave_the_page_total() {
    let mut run = ConversionRunState::converting(BTreeSet::new());
    run.on_planned(plan(&[(1, "Series - 1", 40), (2, "Series - 2", 40)]));
    finish(&mut run, 1, VolumeStatus::Skipped);

    assert_eq!(run.total_pages(), 40);
}

fn finish(run: &mut ConversionRunState, volume_num: u32, status: VolumeStatus) {
    run.on_volume_completed(VolumeCompleteEvent {
        volume_num,
        status,
        error: None,
        output_path: None,
    });
}

#[test]
fn retry_targets_failed_and_unstarted_volumes_and_rewrites_their_old_outputs() {
    let mut w = scanned_wizard();
    assert!(w.build_convert_options().skip_existing);
    finish(&mut w.run, 1, VolumeStatus::Completed);
    finish(&mut w.run, 2, VolumeStatus::Failed);

    let volumes: Vec<u32> = w.build_retry_edits().iter().map(|e| e.volume_num).collect();

    assert_eq!(volumes, vec![2, 3]);
    assert!(!w.build_retry_options().skip_existing);
}

#[test]
fn a_second_retry_still_leaves_volumes_finished_in_earlier_runs_alone() {
    let mut w = scanned_wizard();
    finish(&mut w.run, 1, VolumeStatus::Completed);
    finish(&mut w.run, 2, VolumeStatus::Skipped);
    w.run = ConversionRunState::converting(w.run.settled.clone());
    finish(&mut w.run, 3, VolumeStatus::Cancelled);

    let volumes: Vec<u32> = w.build_retry_edits().iter().map(|e| e.volume_num).collect();

    assert_eq!(volumes, vec![3]);
}
