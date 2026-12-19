//! Wizard controller methods on `AppRoot` (file pickers, scan, page editor, conversion).

use crate::app::backend::settle;
use crate::app::{AppRoot, PagePreviewState, Route};
use crate::images;
use crate::state::wizard::{ConversionPhase, ConversionRunState, EditingVolume, WizardStepId};
use crate::views::encoding::EncodingTarget;
use gpui_kit::*;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::{Duration, Instant};
use thasia_core::BundleMode;
use thasia_core::models::{ImageFormat, OutputFormat};
use thasia_runtime::ExtractProgress;
use thasia_runtime::events::ConversionEvent;
use thasia_runtime::scan::ScanReport;
use thasia_runtime::state::{ConvertOptions, VolumeEdit};
use tokio::sync::{mpsc, oneshot};

const RUN_CLOCK_TICK: Duration = Duration::from_millis(500);

impl AppRoot {
    pub(crate) fn sync_wizard_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let name = self.wizard.output_name.clone();
        let sep = self.wizard.volume_separator.clone();
        let mw = self.wizard.max_width.map_or_default(|v| v.to_string());
        let pad = self.wizard.crop_padding.to_string();

        self.wizard_output_name_input
            .update(cx, |s, cx| s.set_value(name, window, cx));
        self.wizard_separator_input
            .update(cx, |s, cx| s.set_value(sep, window, cx));
        self.wizard_max_width_input
            .update(cx, |s, cx| s.set_value(mw, window, cx));
        self.wizard_crop_padding_input
            .update(cx, |s, cx| s.set_value(pad, window, cx));
    }

    pub(crate) fn wizard_pick_source_folder(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select manga source folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.wizard
                        .apply_source_path(path.to_string_lossy().into_owned());
                    this.thumbnails.clear();
                    this.sync_wizard_inputs(window, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn wizard_pick_source_archive(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Select ZIP or CBZ file (CBR/RAR is not supported)".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.wizard
                        .apply_source_path(path.to_string_lossy().into_owned());
                    this.thumbnails.clear();
                    this.sync_wizard_inputs(window, cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn wizard_pick_output_dir(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select output folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.wizard.output_dir = path.to_string_lossy().into_owned();
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn wizard_goto_step(
        &mut self,
        step: WizardStepId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.wizard.jump_to(step) {
            self.page_editor_hide_preview(cx);
            self.refresh_existing_outputs_on_review(window, cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn wizard_go_back(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wizard.go_back() {
            self.page_editor_hide_preview(cx);
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
    }

    pub(crate) fn wizard_try_next(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.wizard.can_advance() {
            return;
        }
        let step = self.wizard.current_step;
        if step == WizardStepId::Source && !self.wizard.is_scanned() {
            self.wizard_scan_and_advance(window, cx);
            return;
        }
        if step == WizardStepId::PageEditor {
            self.page_editor_hide_preview(cx);
        }
        if self.wizard.advance_validated().is_none() {
            return;
        }
        if step == WizardStepId::Review {
            self.prefs.sidebar_collapsed = true;
            self.prefs.last_output_dir = self.wizard.output_dir.clone();
            self.persist();
            self.wizard_start_conversion(window, cx);
        }
        self.refresh_existing_outputs_on_review(window, cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    /// Ask the backend which volumes already have an output at the destination,
    /// so the Review step can warn before they are replaced or skipped.
    fn refresh_existing_outputs_on_review(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.wizard.current_step != WizardStepId::Review {
            return;
        }
        let options = self.wizard.build_convert_options();
        let edits = self.wizard.build_volume_edits();
        let services = self.services.clone();
        self.spawn_backend_in(
            async move { services.existing_outputs(options, edits).await },
            window,
            cx,
            |this, result, _, _| {
                this.wizard.existing_outputs = settle(result).unwrap_or_else(|error| {
                    tracing::warn!(%error, "could not check for existing outputs");
                    Vec::new()
                });
            },
        );
    }

    pub(crate) fn set_skip_existing(&mut self, skip: bool, cx: &mut Context<Self>) {
        self.wizard.skip_existing = skip;
        self.prefs.user.skip_existing = skip;
        self.persist();
        cx.notify();
    }

    /// Take a finished scan: reset cached thumbnails, seed the volume edits and
    /// name the unit the add-volume field counts.
    fn adopt_scan(&mut self, report: ScanReport, window: &mut Window, cx: &mut Context<Self>) {
        self.thumbnails.clear();
        self.wizard.set_scan_result(report.volumes);
        self.wizard.scan_warnings = report.warnings;
        let placeholder = format!("# of {}s", self.wizard.volume_unit());
        self.wizard_new_volume_input.update(cx, |input, cx| {
            input.set_placeholder(placeholder, window, cx)
        });
    }

    fn wizard_scan_and_advance(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wizard.scanning = true;
        self.wizard.scan_error = None;
        self.wizard.scan_progress = None;
        self.wizard.scan_cancelling = false;
        cx.notify();

        let source_path = PathBuf::from(self.wizard.source_path.clone());
        let services = self.services.clone();
        let (progress_tx, mut progress_rx) = mpsc::unbounded_channel::<ExtractProgress>();
        let done = self
            .run_on_backend(async move { services.scan_source(source_path, progress_tx).await });

        cx.spawn_in(window, async move |this, cx| {
            while let Some(progress) = progress_rx.recv().await {
                let updated = this.update_in(cx, |this, _, cx| {
                    this.wizard.note_scan_progress(progress);
                    cx.notify();
                });
                if updated.is_err() {
                    return;
                }
            }
            let result = settle(done.await);
            let _ = this.update_in(cx, |this, window, cx| {
                this.wizard.scanning = false;
                this.wizard.scan_progress = None;
                // A cancelled scan drops whatever it produced, even a folder scan too quick to stop.
                if std::mem::take(&mut this.wizard.scan_cancelling) {
                    cx.notify();
                    return;
                }
                match result {
                    Ok(report) if report.volumes.is_empty() => {
                        this.wizard.scan_error =
                            Some("No supported images were found in this source.".into());
                    }
                    Ok(report) => {
                        this.adopt_scan(report, window, cx);
                        this.wizard.advance_to_next();
                        window.focus(&this.focus_handle, cx);
                    }
                    Err(error) => this.wizard.scan_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Stop the running scan (Escape or the Cancel button). Returns whether there was one to stop.
    pub(crate) fn wizard_cancel_scan(&mut self, cx: &mut Context<Self>) -> bool {
        if !self.wizard.scanning || self.wizard.scan_cancelling {
            return false;
        }
        self.wizard.scan_cancelling = true;
        if let Err(err) = self.services.cancel_scan() {
            tracing::warn!(error = %err, "could not request scan cancel");
            self.wizard.scan_cancelling = false;
        }
        cx.notify();
        true
    }

    pub(crate) fn begin_edit_volume_size(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(&count) = self.wizard.volume_sizes.get(idx) else {
            return;
        };
        self.wizard.editing_volume = Some(EditingVolume {
            idx,
            original: count,
        });
        self.wizard_edit_volume_input.update(cx, |s, cx| {
            s.set_value(count.to_string(), window, cx);
            s.focus(window, cx);
        });
        cx.notify();
    }

    pub(crate) fn wizard_add_volume(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let raw = self.wizard_new_volume_input.read(cx).value().to_string();
        if let Ok(n) = raw.trim().parse::<usize>()
            && n > 0
        {
            self.wizard.volume_sizes.push(n);
            self.wizard_new_volume_input
                .update(cx, |s, cx| s.set_value("", window, cx));
            cx.notify();
        }
    }

    // Page editor helpers
    pub(crate) fn page_editor_select_volume(&mut self, idx: usize, cx: &mut Context<Self>) {
        if idx < self.wizard.page_edits.len() {
            self.wizard.active_volume_idx = idx;
            self.page_editor_hide_preview(cx);
            self.page_grid_scroll
                .scroll_to_item(0, gpui_kit::ScrollStrategy::Top);
            cx.notify();
        }
    }

    pub(crate) fn page_editor_add_images(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: true,
            prompt: Some("Add custom images".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && !paths.is_empty()
            {
                let _ = this.update(cx, |this, cx| {
                    this.wizard.add_custom_pages(paths);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn ensure_thumbnail_loaded(&mut self, path: PathBuf, cx: &mut Context<Self>) {
        if self.thumbnails.get(&path).is_some() {
            return;
        }
        self.thumbnails.mark_loading(path.clone());
        let (tx, rx) = oneshot::channel();
        let decode_path = path.clone();
        self.backend.spawn_blocking(move || {
            let res = images::decode_local_image(&decode_path, Some(260));
            let _ = tx.send(res);
        });
        cx.spawn(async move |this, cx| {
            if let Ok(res) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    this.thumbnails.insert_result(path, res);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    pub(crate) fn page_editor_note_scroll(&mut self, cx: &mut Context<Self>) {
        self.page_grid_scrolling = true;
        self.page_editor_hide_preview(cx);
        self.page_scroll_cooldown_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(180))
                .await;
            let _ = this.update(cx, |this, _cx| {
                this.page_grid_scrolling = false;
            });
        }));
    }

    pub(crate) fn page_editor_schedule_preview(
        &mut self,
        path: PathBuf,
        file_name: String,
        page_number: usize,
        excluded: bool,
        custom: bool,
        cx: &mut Context<Self>,
    ) {
        if self.page_grid_scrolling {
            return;
        }
        let backend = self.backend.clone();
        self.page_preview_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let (tx, rx) = oneshot::channel();
            backend.spawn_blocking(move || {
                let res = images::decode_local_image(&path, Some(1000));
                let _ = tx.send(res);
            });
            if let Ok(Ok(image)) = rx.await {
                let _ = this.update(cx, |this, cx| {
                    if !this.page_grid_scrolling {
                        this.page_preview = Some(PagePreviewState {
                            file_name,
                            page_number,
                            excluded,
                            custom,
                            image,
                        });
                        cx.notify();
                    }
                });
            }
        }));
    }

    /// Escape: close the hover preview or abandon a volume-size edit.
    /// Returns whether there was anything to cancel.
    pub(crate) fn wizard_cancel_transient(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let had_preview = self.page_preview.is_some();
        self.page_editor_hide_preview(cx);
        let was_editing = self.wizard.cancel_volume_edit();
        if was_editing {
            window.focus(&self.focus_handle, cx);
            cx.notify();
        }
        had_preview || was_editing
    }

    pub(crate) fn page_editor_hide_preview(&mut self, cx: &mut Context<Self>) {
        self.page_preview_task = None;
        if self.page_preview.take().is_some() {
            cx.notify();
        }
    }

    // Conversion execution
    pub(crate) fn wizard_start_conversion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.wizard.build_convert_options();
        let edits = self.wizard.build_volume_edits();
        self.run_conversion(
            options,
            edits,
            ConversionRunState::converting(BTreeSet::new()),
            window,
            cx,
        );
    }

    /// Run the conversion again for exactly the volumes that did not finish,
    /// rewriting them even when an older output of the same name exists.
    pub(crate) fn wizard_retry_conversion(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let options = self.wizard.build_retry_options();
        let edits = self.wizard.build_retry_edits();
        let run = ConversionRunState::converting(self.wizard.run.settled.clone());
        self.run_conversion(options, edits, run, window, cx);
    }

    fn run_conversion(
        &mut self,
        options: ConvertOptions,
        edits: Vec<VolumeEdit>,
        run: ConversionRunState,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        tracing::info!(
            skip_existing = options.skip_existing,
            volumes = edits.len(),
            "conversion requested from the wizard"
        );
        self.wizard.run = run;
        self.wizard.converting = true;
        self.run_clock_task = Some(Self::tick_run_clock(Instant::now(), cx));
        cx.notify();

        let services = self.services.clone();
        let (event_tx, mut event_rx) = mpsc::unbounded_channel::<ConversionEvent>();
        let done =
            self.run_on_backend(async move { services.convert(options, edits, event_tx).await });

        cx.spawn_in(window, async move |this, cx| {
            while let Some(event) = event_rx.recv().await {
                let ok = this.update_in(cx, |this, _, cx| {
                    match event {
                        ConversionEvent::Planned(ev) => this.wizard.run.on_planned(ev),
                        ConversionEvent::VolumeStarted(ev) => this.wizard.run.on_volume_started(ev),
                        ConversionEvent::ImageProgress(ev) => this.wizard.run.on_image_progress(ev),
                        ConversionEvent::VolumeCompleted(ev) => {
                            this.wizard.run.on_volume_completed(ev)
                        }
                    }
                    cx.notify();
                });
                if ok.is_err() {
                    return;
                }
            }
            let result = settle(done.await);
            let _ = this.update_in(cx, |this, window, cx| {
                if std::mem::take(&mut this.wizard.run.confirm_cancel) {
                    this.cancel_dialog.restore(window, cx);
                }
                this.wizard.converting = false;
                match result {
                    Ok(summary) => this.wizard.run.apply_summary(summary),
                    Err(err) => {
                        this.wizard.run.phase = ConversionPhase::Error;
                        this.wizard.run.error_message = Some(err);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Keeps `elapsed_secs` moving from `started` while pages are still encoding.
    /// Replacing the stored task drops the previous run's clock.
    fn tick_run_clock(started: Instant, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(RUN_CLOCK_TICK).await;
                let running = this.update(cx, |this, cx| {
                    let run = &mut this.wizard.run;
                    if run.phase != ConversionPhase::Converting {
                        return false;
                    }
                    run.elapsed_secs = started.elapsed().as_secs_f64();
                    cx.notify();
                    true
                });
                if !running.unwrap_or(false) {
                    return;
                }
            }
        })
    }

    /// Open the confirmation before a running conversion is stopped.
    /// Returns whether the dialog opened.
    pub(crate) fn wizard_ask_cancel_conversion(&mut self, cx: &mut Context<Self>) -> bool {
        let run = &mut self.wizard.run;
        if run.phase != ConversionPhase::Converting || run.cancelling || run.confirm_cancel {
            return false;
        }
        run.confirm_cancel = true;
        cx.notify();
        true
    }

    pub(crate) fn wizard_dismiss_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wizard.run.confirm_cancel = false;
        self.cancel_dialog.restore(window, cx);
        cx.notify();
    }

    pub(crate) fn wizard_confirm_cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wizard_dismiss_cancel(window, cx);
        self.wizard_cancel_conversion(cx);
    }

    fn wizard_cancel_conversion(&mut self, cx: &mut Context<Self>) {
        if self.wizard.run.cancelling {
            return;
        }
        self.wizard.run.cancelling = true;
        self.wizard.run.cancel_error = None;
        if let Err(err) = self.services.cancel_conversion() {
            tracing::warn!(error = %err, "could not request conversion cancel");
            self.wizard.run.cancel_error = Some(err.to_string());
            self.wizard.run.cancelling = false;
        }
        cx.notify();
    }

    pub(crate) fn wizard_open_last_output(&mut self, cx: &mut Context<Self>) {
        self.wizard.run.open_error = None;
        match self.services.last_output_dir() {
            Ok(Some(dir)) => cx.open_with_system(&dir),
            Ok(None) => {
                self.wizard.run.open_error = Some("No output folder recorded yet.".into());
            }
            Err(err) => {
                self.wizard.run.open_error = Some(err.to_string());
            }
        }
        cx.notify();
    }

    pub(crate) fn wizard_back_from_run(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wizard.converting = false;
        self.wizard.current_step = WizardStepId::Review;
        self.refresh_existing_outputs_on_review(window, cx);
        window.focus(&self.focus_handle, cx);
        cx.notify();
    }

    pub(crate) fn wizard_start_over(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.wizard
            .reset(&self.prefs.user, &self.prefs.last_output_dir);
        self.wizard_scroll = Default::default();
        self.thumbnails.clear();
        self.page_editor_hide_preview(cx);
        self.sync_wizard_inputs(window, cx);
        self.navigate(Route::Home, window, cx);
    }

    /// Hand off downloaded chapters from Discover into the Convert wizard.
    pub(crate) fn handoff_discovery_to_convert(
        &mut self,
        series_title: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.discovery_handoff_loading = true;
        self.discovery_handoff_error = None;
        self.wizard
            .reset(&self.prefs.user, &self.prefs.last_output_dir);
        self.wizard.source_path = "Downloaded from Discover".into();
        self.wizard.container = OutputFormat::Cbz;
        if !series_title.trim().is_empty() {
            self.wizard.set_output_name(series_title);
        }
        self.sync_wizard_inputs(window, cx);
        self.route = Route::Convert;
        cx.notify();

        let services = self.services.clone();
        self.spawn_backend_in(
            async move { services.scan_current_source().await },
            window,
            cx,
            |this, result, window, cx| {
                this.discovery_handoff_loading = false;
                match settle(result) {
                    Ok(report) => {
                        this.adopt_scan(report, window, cx);
                        this.wizard.current_step = WizardStepId::Source;
                        window.focus(&this.focus_handle, cx);
                    }
                    Err(err) => this.discovery_handoff_error = Some(err),
                }
            },
        );
    }

    pub(crate) fn handle_wizard_shortcut_letter(
        &mut self,
        key: char,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.wizard.current_step {
            WizardStepId::Source => match key {
                'o' => self.wizard_pick_source_folder(window, cx),
                'z' => self.wizard_pick_source_archive(window, cx),
                'd' => self.wizard_pick_output_dir(window, cx),
                _ => {}
            },
            WizardStepId::Format => match key {
                'a' => {
                    self.set_encoding_format(EncodingTarget::Wizard, ImageFormat::Avif, window, cx)
                }
                'w' => {
                    self.set_encoding_format(EncodingTarget::Wizard, ImageFormat::Webp, window, cx)
                }
                'o' => self.set_encoding_format(
                    EncodingTarget::Wizard,
                    ImageFormat::Original,
                    window,
                    cx,
                ),
                'c' => {
                    self.wizard.container = OutputFormat::Cbz;
                    cx.notify();
                }
                'e' => {
                    self.wizard.container = OutputFormat::Epub;
                    cx.notify();
                }
                'r' => {
                    self.wizard.container = OutputFormat::Raw;
                    cx.notify();
                }
                'b' => {
                    self.wizard.bundle = BundleMode::Auto;
                    cx.notify();
                }
                'f' => {
                    self.wizard.bundle = BundleMode::Flatten;
                    cx.notify();
                }
                _ => {}
            },
            _ => {}
        }
    }
}
