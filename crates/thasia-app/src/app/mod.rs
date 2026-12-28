mod backend;
mod discover;
mod downloads;
mod extensions;
mod server;
mod shell;
pub(crate) mod update;
mod wizard;

pub(crate) use shell::launch;

use crate::images::ThumbnailCache;
use crate::state::discover::{DiscoverState, DiscoverTab};
use crate::state::wizard::{ConversionPhase, WizardState, WizardStepId};
use crate::theme::{self, ActiveLumi as _};
use crate::views::encoding::{EncodingMut, EncodingTarget};
use crate::views::ui;
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::component::{TitleBar, VirtualListScrollHandle, h_flex, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use thasia_core::models::{ImageFormat, QualityProfile};
use thasia_runtime::AppServices;
use thasia_runtime::events::RuntimeState;
use thasia_runtime::settings::{SavedWindowBounds, ThemePreference, UiPreferences};
use thasia_runtime::updates::AppUpdateInfo;
use tokio::runtime::Handle;
use tokio::sync::mpsc;

actions!(
    thasia,
    [
        Quit,
        GoHome,
        GoConvert,
        GoDiscover,
        GoSettings,
        DiscoverBack,
        ToggleSidebar,
        ToggleTheme,
        SaveSettings,
        WizardNext,
        WizardBack,
        WizardEnter,
        WizardEscape,
        WizardPrevVolume,
        WizardNextVolume,
        WizardKeyO,
        WizardKeyZ,
        WizardKeyD,
        WizardKeyA,
        WizardKeyW,
        WizardKeyC,
        WizardKeyE,
        WizardKeyR,
        WizardKeyB,
        WizardKeyF,
    ]
);

pub(crate) const ROOT_CONTEXT: &str = "Thasia";
pub(crate) const WIZARD_SHORTCUTS_CONTEXT: &str = "ThasiaWizard";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Route {
    Home,
    Convert,
    Discover,
    Settings,
}

#[derive(Clone)]
pub(crate) struct PagePreviewState {
    pub(crate) file_name: String,
    pub(crate) page_number: usize,
    pub(crate) excluded: bool,
    pub(crate) custom: bool,
    pub(crate) image: Arc<RenderImage>,
}

pub(crate) struct AppRoot {
    pub(crate) services: AppServices,
    pub(crate) backend: Handle,
    pub(crate) prefs_path: PathBuf,
    pub(crate) prefs: UiPreferences,
    pub(crate) route: Route,
    pub(crate) dark: bool,
    pub(crate) suwayomi: RuntimeState,
    /// A newer release than the running app, once the startup check found one.
    pub(crate) available_update: Option<AppUpdateInfo>,
    pub(crate) focus_handle: FocusHandle,

    // Settings UI state
    pub(crate) settings_advanced_open: bool,
    pub(crate) settings_saved_pulse: bool,
    pub(crate) settings_pulse_task: Option<Task<()>>,
    /// Ticks the progress screen's elapsed time while a conversion runs.
    pub(crate) run_clock_task: Option<Task<()>>,
    pub(crate) settings_separator_input: Entity<InputState>,
    pub(crate) settings_max_width_input: Entity<InputState>,
    pub(crate) settings_crop_padding_input: Entity<InputState>,

    // Wizard state + inputs + page editor caches
    pub(crate) wizard: WizardState,
    pub(crate) wizard_output_name_input: Entity<InputState>,
    pub(crate) wizard_separator_input: Entity<InputState>,
    pub(crate) wizard_max_width_input: Entity<InputState>,
    pub(crate) wizard_crop_padding_input: Entity<InputState>,
    pub(crate) wizard_new_volume_input: Entity<InputState>,
    pub(crate) wizard_edit_volume_input: Entity<InputState>,
    pub(crate) page_grid_scroll: VirtualListScrollHandle,
    /// One scroll offset per wizard step, indexed by `WizardStepId as usize`.
    pub(crate) wizard_scroll: [ScrollHandle; WizardStepId::ALL.len()],
    pub(crate) thumbnails: ThumbnailCache,
    pub(crate) page_preview: Option<PagePreviewState>,
    pub(crate) page_preview_task: Option<Task<()>>,
    pub(crate) page_scroll_cooldown_task: Option<Task<()>>,
    pub(crate) page_grid_scrolling: bool,
    pub(crate) discovery_handoff_loading: bool,
    pub(crate) discovery_handoff_error: Option<String>,

    // Discover state + inputs
    pub(crate) discover: DiscoverState,
    pub(crate) discover_search_input: Entity<InputState>,
    pub(crate) discover_ext_search_input: Entity<InputState>,
    pub(crate) discover_store_inputs: Vec<Entity<InputState>>,
    pub(crate) discover_grid_scroll: ScrollHandle,
    pub(crate) extensions_scroll: UniformListScrollHandle,
    pub(crate) uninstall_dialog: ui::DialogFocus,
    pub(crate) cancel_dialog: ui::DialogFocus,

    pub(crate) _subscriptions: Vec<Subscription>,
    pub(crate) _tasks: Vec<Task<()>>,
}

impl AppRoot {
    fn new(
        window: &mut Window,
        cx: &mut Context<Self>,
        services: AppServices,
        backend: Handle,
        prefs: UiPreferences,
        prefs_path: PathBuf,
        dark: bool,
    ) -> Self {
        let focus_handle = cx.focus_handle().tab_stop(true);
        let wizard = WizardState::from_settings(&prefs.user, &prefs.last_output_dir);

        let settings_separator_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(" - ")
                .default_value(prefs.user.volume_separator.clone())
        });
        let settings_max_width_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("1920")
                .default_value(prefs.user.max_width.map_or_default(|v| v.to_string()))
        });
        let settings_crop_padding_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("0")
                .default_value(prefs.user.crop_padding.to_string())
        });

        let wizard_output_name_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("output")
                .default_value(wizard.output_name.clone())
        });
        let wizard_separator_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder(" - ")
                .default_value(wizard.volume_separator.clone())
        });
        let wizard_max_width_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("1920")
                .default_value(wizard.max_width.map_or_default(|v| v.to_string()))
        });
        let wizard_crop_padding_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("0")
                .default_value(wizard.crop_padding.to_string())
        });
        let wizard_new_volume_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("# of pages"));
        let wizard_edit_volume_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("count"));

        let discover_search_input = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("Search series")
                .default_value(prefs.discover.query.clone())
        });
        let discover_ext_search_input =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search extensions"));

        let discover = DiscoverState::remembered(
            prefs.discover.source_id.clone(),
            prefs.discover.query.clone(),
        );

        let (status_tx, mut status_rx) = mpsc::unbounded_channel::<RuntimeState>();
        let mut watch = services.discovery().runtime();
        backend.spawn(async move {
            if status_tx.send(watch.borrow_and_update().clone()).is_err() {
                return;
            }
            while watch.changed().await.is_ok() {
                let state = watch.borrow_and_update().clone();
                if status_tx.send(state).is_err() {
                    break;
                }
            }
        });

        let mut this = Self {
            services,
            backend,
            prefs_path,
            prefs,
            route: Route::Home,
            dark,
            suwayomi: RuntimeState::NotRunning,
            available_update: None,
            focus_handle,
            settings_advanced_open: false,
            settings_saved_pulse: false,
            settings_pulse_task: None,
            run_clock_task: None,
            settings_separator_input,
            settings_max_width_input,
            settings_crop_padding_input,
            wizard,
            wizard_output_name_input,
            wizard_separator_input,
            wizard_max_width_input,
            wizard_crop_padding_input,
            wizard_new_volume_input,
            wizard_edit_volume_input,
            page_grid_scroll: VirtualListScrollHandle::new(),
            wizard_scroll: Default::default(),
            thumbnails: ThumbnailCache::new(160),
            page_preview: None,
            page_preview_task: None,
            page_scroll_cooldown_task: None,
            page_grid_scrolling: false,
            discovery_handoff_loading: false,
            discovery_handoff_error: None,
            discover,
            discover_search_input,
            discover_ext_search_input,
            discover_store_inputs: Vec::new(),
            discover_grid_scroll: ScrollHandle::new(),
            extensions_scroll: UniformListScrollHandle::new(),
            uninstall_dialog: ui::DialogFocus::new(cx),
            cancel_dialog: ui::DialogFocus::new(cx),
            _subscriptions: Vec::new(),
            _tasks: Vec::new(),
        };

        this.wire_input_subscriptions(window, cx);
        if this.prefs.user.check_for_updates {
            this.spawn_update_check(cx);
        }

        this._tasks.push(cx.spawn(async move |this, cx| {
            while let Some(state) = status_rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        let changed = this.suwayomi != state;
                        let became_ready = changed && matches!(state, RuntimeState::Ready { .. });
                        this.suwayomi = state;
                        if became_ready && this.route == Route::Discover {
                            this.discover_load_tab(cx);
                        }
                        if !matches!(this.suwayomi, RuntimeState::Ready { .. }) {
                            this.discover.server.restart_needed = false;
                        }
                        if changed {
                            cx.notify();
                        }
                    })
                    .is_err()
                {
                    break;
                }
            }
        }));

        window.focus(&this.focus_handle, cx);
        this
    }

    fn wire_input_subscriptions(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Settings inputs
        self._subscriptions.push(cx.subscribe(
            &self.settings_separator_input,
            |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let val = input.read(cx).value().to_string();
                    if this.prefs.user.volume_separator != val {
                        this.prefs.user.volume_separator = val;
                        this.commit_settings(cx);
                    }
                }
            },
        ));
        self._subscriptions.push(cx.subscribe(
            &self.settings_max_width_input,
            |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Ok(parsed) = input.read(cx).value().trim().parse::<u32>()
                {
                    this.prefs.user.max_width = Some(parsed.clamp(400, 4000));
                    this.commit_settings(cx);
                }
            },
        ));
        self._subscriptions.push(cx.subscribe(
            &self.settings_crop_padding_input,
            |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Ok(parsed) = input.read(cx).value().trim().parse::<u32>()
                {
                    this.prefs.user.crop_padding = parsed.min(200);
                    this.commit_settings(cx);
                }
            },
        ));

        // Wizard inputs
        self._subscriptions.push(cx.subscribe(
            &self.wizard_output_name_input,
            |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    let val = input.read(cx).value().to_string();
                    this.wizard.set_output_name(val);
                    cx.notify();
                }
            },
        ));
        self._subscriptions.push(cx.subscribe(
            &self.wizard_separator_input,
            |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.wizard.volume_separator = input.read(cx).value().to_string();
                    cx.notify();
                }
            },
        ));
        self._subscriptions.push(cx.subscribe(
            &self.wizard_max_width_input,
            |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Ok(parsed) = input.read(cx).value().trim().parse::<u32>()
                {
                    this.wizard.max_width = Some(parsed.clamp(400, 4000));
                    cx.notify();
                }
            },
        ));
        self._subscriptions.push(cx.subscribe(
            &self.wizard_crop_padding_input,
            |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change)
                    && let Ok(parsed) = input.read(cx).value().trim().parse::<u32>()
                {
                    this.wizard.crop_padding = parsed.min(200);
                    cx.notify();
                }
            },
        ));
        for input in [
            &self.wizard_output_name_input,
            &self.wizard_separator_input,
            &self.wizard_max_width_input,
            &self.wizard_crop_padding_input,
        ] {
            self._subscriptions.push(cx.subscribe_in(
                input,
                window,
                |this, _input, event: &InputEvent, window, cx| {
                    if matches!(event, InputEvent::PressEnter { .. }) {
                        this.wizard_try_next(window, cx);
                    }
                },
            ));
        }
        self._subscriptions.push(cx.subscribe_in(
            &self.wizard_new_volume_input,
            window,
            |this, _input, event: &InputEvent, window, cx| {
                if matches!(event, InputEvent::PressEnter { .. }) {
                    this.wizard_add_volume(window, cx);
                }
            },
        ));
        self._subscriptions.push(cx.subscribe(
            &self.wizard_edit_volume_input,
            |this, input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    let text = input.read(cx).value().to_string();
                    this.wizard.apply_volume_edit_text(&text);
                    cx.notify();
                }
                InputEvent::Blur | InputEvent::PressEnter { .. } => {
                    this.wizard.finish_volume_edit();
                    cx.notify();
                }
                _ => {}
            },
        ));

        // Discover inputs
        self._subscriptions.push(cx.subscribe(
            &self.discover_search_input,
            |this, input, event: &InputEvent, cx| match event {
                InputEvent::Change => {
                    this.discover.query = input.read(cx).value().to_string();
                    cx.notify();
                }
                InputEvent::PressEnter { .. } => {
                    this.discover_search(cx);
                }
                _ => {}
            },
        ));
        self._subscriptions.push(cx.subscribe(
            &self.discover_ext_search_input,
            |this, input, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    this.discover.extensions.query = input.read(cx).value().to_string();
                    this.extensions_scroll
                        .scroll_to_item(0, ScrollStrategy::Top);
                    cx.notify();
                }
            },
        ));
    }

    pub(crate) fn persist(&self) {
        match self.prefs.save(&self.prefs_path) {
            Ok(()) => tracing::debug!(path = %self.prefs_path.display(), "UI preferences saved"),
            Err(error) => {
                tracing::warn!(%error, path = %self.prefs_path.display(), "failed to save UI preferences");
            }
        }
    }

    pub(crate) fn commit_settings(&mut self, cx: &mut Context<Self>) {
        self.prefs.user.sanitize();
        self.persist();
        self.wizard.apply_settings(&self.prefs.user);
        self.settings_saved_pulse = true;
        self.settings_pulse_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(Duration::from_millis(1500))
                .await;
            let _ = this.update(cx, |this, cx| {
                this.settings_saved_pulse = false;
                cx.notify();
            });
        }));
        cx.notify();
    }

    pub(crate) fn persist_window_bounds(&mut self, bounds: SavedWindowBounds) {
        self.prefs.window_bounds = Some(bounds);
        self.persist();
    }

    pub(crate) fn navigate(&mut self, route: Route, window: &mut Window, cx: &mut Context<Self>) {
        if self.wizard.converting {
            return;
        }
        if self.route != route {
            tracing::debug!(from = ?self.route, to = ?route, "route changed");
            self.route = route;
            if route == Route::Discover {
                self.discover_load_tab(cx);
                if !self.discover.server.loaded {
                    self.server_refresh(window, cx);
                }
            }
            cx.notify();
        }
        window.focus(&self.focus_handle, cx);
    }

    pub(crate) fn set_dark_theme(&mut self, dark: bool, cx: &mut Context<Self>) {
        if self.dark == dark {
            return;
        }
        self.dark = dark;
        self.prefs.theme = if dark {
            ThemePreference::Dark
        } else {
            ThemePreference::Light
        };
        theme::apply(cx, dark);
        self.persist();
        cx.notify();
    }

    pub(crate) fn toggle_theme(&mut self, cx: &mut Context<Self>) {
        self.set_dark_theme(!self.dark, cx);
    }

    pub(crate) fn set_show_key_hints(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.prefs.user.show_key_hints != show {
            self.prefs.user.show_key_hints = show;
            self.commit_settings(cx);
        }
    }

    pub(crate) fn toggle_sidebar(&mut self, cx: &mut Context<Self>) {
        self.prefs.sidebar_collapsed.toggle();
        self.persist();
        cx.notify();
    }

    pub(crate) fn clear_default_output_dir(
        &mut self,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.prefs.user.default_output_dir.clear();
        self.commit_settings(cx);
    }

    pub(crate) fn on_browse_default_output_dir(
        &mut self,
        _: &ClickEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Select default output folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    this.prefs.user.default_output_dir = path.to_string_lossy().into_owned();
                    this.commit_settings(cx);
                });
            }
        })
        .detach();
    }

    // Shared encoding mutation helpers for Settings + Wizard Output step
    pub(crate) fn set_encoding_format(
        &mut self,
        target: EncodingTarget,
        format: ImageFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match target {
            EncodingTarget::Settings => {
                self.prefs.user.image_format = format;
                self.prefs.user.sanitize();
                if format == ImageFormat::Original {
                    self.settings_advanced_open = false;
                    self.settings_max_width_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    self.settings_crop_padding_input
                        .update(cx, |s, cx| s.set_value("0", window, cx));
                }
                self.commit_settings(cx);
            }
            EncodingTarget::Wizard => {
                self.wizard.select_image_format(format);
                if format == ImageFormat::Original {
                    self.wizard_max_width_input
                        .update(cx, |s, cx| s.set_value("", window, cx));
                    self.wizard_crop_padding_input
                        .update(cx, |s, cx| s.set_value("0", window, cx));
                }
                cx.notify();
            }
        }
    }

    pub(crate) fn set_encoding_quality(
        &mut self,
        target: EncodingTarget,
        quality: QualityProfile,
        cx: &mut Context<Self>,
    ) {
        match target {
            EncodingTarget::Settings => {
                self.prefs.user.quality_profile = quality;
                self.commit_settings(cx);
            }
            EncodingTarget::Wizard => {
                self.wizard.quality_profile = quality;
                cx.notify();
            }
        }
    }

    pub(crate) fn set_encoding_max_width(
        &mut self,
        target: EncodingTarget,
        value: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = value.map_or_default(|v| v.to_string());
        match target {
            EncodingTarget::Settings => {
                self.prefs.user.max_width = value;
                self.settings_max_width_input
                    .update(cx, |s, cx| s.set_value(text, window, cx));
                self.commit_settings(cx);
            }
            EncodingTarget::Wizard => {
                self.wizard.max_width = value;
                self.wizard_max_width_input
                    .update(cx, |s, cx| s.set_value(text, window, cx));
                cx.notify();
            }
        }
    }

    pub(crate) fn mutate_encoding(
        &mut self,
        target: EncodingTarget,
        cx: &mut Context<Self>,
        f: impl FnOnce(&mut EncodingMut<'_>),
    ) {
        match target {
            EncodingTarget::Settings => {
                let mut enc = EncodingMut {
                    force_reencode: &mut self.prefs.user.force_reencode,
                    clean_tones: &mut self.prefs.user.clean_tones,
                    color_enhance: &mut self.prefs.user.color_enhance,
                    sharpen: &mut self.prefs.user.sharpen,
                    auto_crop: &mut self.prefs.user.auto_crop,
                    moire_reduction: &mut self.prefs.user.moire_reduction,
                    eink_dither: &mut self.prefs.user.eink_dither,
                    split_double_page: &mut self.prefs.user.split_double_page,
                };
                f(&mut enc);
                self.commit_settings(cx);
            }
            EncodingTarget::Wizard => {
                let mut enc = EncodingMut {
                    force_reencode: &mut self.wizard.force_reencode,
                    clean_tones: &mut self.wizard.clean_tones,
                    color_enhance: &mut self.wizard.color_enhance,
                    sharpen: &mut self.wizard.sharpen,
                    auto_crop: &mut self.wizard.auto_crop,
                    moire_reduction: &mut self.wizard.moire_reduction,
                    eink_dither: &mut self.wizard.eink_dither,
                    split_double_page: &mut self.wizard.split_double_page,
                };
                f(&mut enc);
                cx.notify();
            }
        }
    }

    fn active_key_hints(&self, cx: &App) -> Vec<(String, &'static str)> {
        let primary = if cx.platform_info().is_mac() {
            "⌘"
        } else {
            "Ctrl+"
        };
        let mut hints: Vec<(String, &'static str)> = Vec::new();

        if self.route == Route::Convert {
            if self.wizard.current_step != WizardStepId::Convert {
                hints.push(("⇧→".into(), "Next step"));
            }
            if self.wizard.can_go_back() {
                hints.push(("⇧←".into(), "Back"));
            }
            if self.wizard.can_advance() {
                hints.push((
                    "Enter".into(),
                    if self.wizard.current_step == WizardStepId::Review {
                        "Start converting"
                    } else {
                        "Next"
                    },
                ));
            }
            if self.page_preview.is_some() {
                hints.push(("Esc".into(), "Close preview"));
            } else if self.wizard.editing_volume.is_some() {
                hints.push(("Esc".into(), "Cancel edit"));
            }
            match self.wizard.current_step {
                WizardStepId::Source => {
                    hints.push(("O".into(), "Folder"));
                    hints.push(("Z".into(), "Archive"));
                    hints.push(("D".into(), "Destination"));
                }
                WizardStepId::Format => {
                    hints.push(("A".into(), "AVIF"));
                    hints.push(("W".into(), "WebP"));
                    hints.push(("O".into(), "Original"));
                    hints.push(("C".into(), "CBZ"));
                    hints.push(("E".into(), "EPUB"));
                    hints.push(("R".into(), "Raw"));
                    hints.push(("B".into(), "Auto"));
                    hints.push(("F".into(), "Flatten"));
                }
                WizardStepId::PageEditor => {
                    hints.push(("←".into(), "Prev vol"));
                    hints.push(("→".into(), "Next vol"));
                }
                WizardStepId::Convert
                    if matches!(
                        self.wizard.run.phase,
                        ConversionPhase::Done | ConversionPhase::Partial
                    ) =>
                {
                    hints.push(("Enter".into(), "Start over"));
                }
                _ => {}
            }
        }

        if self.shows_series_page() {
            hints.push(("Esc".into(), "Back to results"));
        }

        if !self.wizard.converting {
            for (route, key, label) in [
                (Route::Home, "1", "Home"),
                (Route::Convert, "2", "Convert"),
                (Route::Discover, "3", "Discover"),
                (Route::Settings, "4", "Settings"),
            ] {
                if self.route != route {
                    hints.push((format!("{primary}{key}"), label));
                }
            }
        }
        hints.push((format!("{primary}B"), "Sidebar"));
        hints
    }

    fn shows_series_page(&self) -> bool {
        self.route == Route::Discover
            && self.discover.active_tab == DiscoverTab::Search
            && self.discover.series.is_some()
    }

    fn on_action_discover_back(
        &mut self,
        _: &DiscoverBack,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shows_series_page() {
            self.discover_close_series(cx);
        } else {
            cx.propagate();
        }
    }

    fn any_text_input_focused(&self, window: &Window, cx: &App) -> bool {
        let inputs = [
            &self.settings_separator_input,
            &self.settings_max_width_input,
            &self.settings_crop_padding_input,
            &self.wizard_output_name_input,
            &self.wizard_separator_input,
            &self.wizard_max_width_input,
            &self.wizard_crop_padding_input,
            &self.wizard_new_volume_input,
            &self.wizard_edit_volume_input,
            &self.discover_search_input,
            &self.discover_ext_search_input,
        ];
        if inputs
            .iter()
            .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
        {
            return true;
        }
        self.discover_store_inputs
            .iter()
            .any(|input| input.read(cx).focus_handle(cx).is_focused(window))
    }

    fn on_action_go_home(&mut self, _: &GoHome, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(Route::Home, window, cx);
    }
    fn on_action_go_convert(&mut self, _: &GoConvert, window: &mut Window, cx: &mut Context<Self>) {
        self.navigate(Route::Convert, window, cx);
    }
    fn on_action_go_discover(
        &mut self,
        _: &GoDiscover,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate(Route::Discover, window, cx);
    }
    fn on_action_go_settings(
        &mut self,
        _: &GoSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.navigate(Route::Settings, window, cx);
    }
    fn on_action_toggle_sidebar(
        &mut self,
        _: &ToggleSidebar,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.toggle_sidebar(cx);
    }
    fn on_action_toggle_theme(&mut self, _: &ToggleTheme, _: &mut Window, cx: &mut Context<Self>) {
        self.toggle_theme(cx);
    }
    fn on_action_save_settings(
        &mut self,
        _: &SaveSettings,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route == Route::Settings {
            self.commit_settings(cx);
        }
    }
    fn on_action_wizard_next(
        &mut self,
        _: &WizardNext,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route == Route::Convert && self.wizard.current_step != WizardStepId::Convert {
            self.wizard_try_next(window, cx);
        }
    }
    fn on_action_wizard_back(
        &mut self,
        _: &WizardBack,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route == Route::Convert {
            self.wizard_go_back(window, cx);
        }
    }
    fn on_action_wizard_enter(
        &mut self,
        _: &WizardEnter,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route != Route::Convert || self.any_text_input_focused(window, cx) {
            cx.propagate();
            return;
        }
        if self.wizard.current_step == WizardStepId::Convert {
            if self.wizard.run.phase == ConversionPhase::Done {
                self.wizard_start_over(window, cx);
            }
        } else {
            self.wizard_try_next(window, cx);
        }
    }
    fn on_action_wizard_escape(
        &mut self,
        _: &WizardEscape,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.route != Route::Convert
            || !(self.wizard_cancel_transient(window, cx)
                || self.wizard_cancel_scan(cx)
                || self.wizard_ask_cancel_conversion(cx))
        {
            cx.propagate();
        }
    }
    fn on_action_prev_vol(
        &mut self,
        _: &WizardPrevVolume,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.any_text_input_focused(window, cx)
            && self.route == Route::Convert
            && self.wizard.current_step == WizardStepId::PageEditor
            && self.wizard.active_volume_idx > 0
        {
            self.page_editor_select_volume(self.wizard.active_volume_idx - 1, cx);
        } else {
            cx.propagate();
        }
    }
    fn on_action_next_vol(
        &mut self,
        _: &WizardNextVolume,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.any_text_input_focused(window, cx)
            && self.route == Route::Convert
            && self.wizard.current_step == WizardStepId::PageEditor
            && self.wizard.active_volume_idx + 1 < self.wizard.page_edits.len()
        {
            self.page_editor_select_volume(self.wizard.active_volume_idx + 1, cx);
        } else {
            cx.propagate();
        }
    }
    fn on_wizard_letter(&mut self, key: char, window: &mut Window, cx: &mut Context<Self>) {
        // macOS matches bindings before text input, so a focused field only
        // receives the letter if this handler lets the keystroke through.
        if self.route != Route::Convert || self.any_text_input_focused(window, cx) {
            cx.propagate();
            return;
        }
        self.handle_wizard_shortcut_letter(key, window, cx);
    }
}

impl Render for AppRoot {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let palette = cx.lumi();

        let content: AnyElement = match self.route {
            Route::Home => self.render_home(cx).into_any_element(),
            Route::Convert => self.render_convert(window, cx),
            Route::Discover => self.render_discover(window, cx),
            Route::Settings => self.render_settings(window, cx).into_any_element(),
        };

        let show_hints = self.prefs.user.show_key_hints;
        let hints = if show_hints {
            self.active_key_hints(cx)
        } else {
            Vec::new()
        };

        v_flex()
            .id("app-root")
            .role(Role::Group)
            .size_full()
            .bg(palette.bg)
            .text_color(palette.text)
            .track_focus(&self.focus_handle)
            .key_context(if self.route == Route::Convert {
                "Thasia ThasiaWizard"
            } else {
                ROOT_CONTEXT
            })
            .on_action(cx.listener(Self::on_action_go_home))
            .on_action(cx.listener(Self::on_action_go_convert))
            .on_action(cx.listener(Self::on_action_go_discover))
            .on_action(cx.listener(Self::on_action_go_settings))
            .on_action(cx.listener(Self::on_action_discover_back))
            .on_action(cx.listener(Self::on_action_toggle_sidebar))
            .on_action(cx.listener(Self::on_action_toggle_theme))
            .on_action(cx.listener(Self::on_action_save_settings))
            .on_action(cx.listener(Self::on_action_wizard_next))
            .on_action(cx.listener(Self::on_action_wizard_back))
            .on_action(cx.listener(Self::on_action_wizard_enter))
            .on_action(cx.listener(Self::on_action_wizard_escape))
            .on_action(cx.listener(Self::on_action_prev_vol))
            .on_action(cx.listener(Self::on_action_next_vol))
            .on_action(cx.listener(|this, _: &WizardKeyO, w, cx| this.on_wizard_letter('o', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyZ, w, cx| this.on_wizard_letter('z', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyD, w, cx| this.on_wizard_letter('d', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyA, w, cx| this.on_wizard_letter('a', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyW, w, cx| this.on_wizard_letter('w', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyC, w, cx| this.on_wizard_letter('c', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyE, w, cx| this.on_wizard_letter('e', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyR, w, cx| this.on_wizard_letter('r', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyB, w, cx| this.on_wizard_letter('b', w, cx)))
            .on_action(cx.listener(|this, _: &WizardKeyF, w, cx| this.on_wizard_letter('f', w, cx)))
            .child(
                TitleBar::new()
                    .h(px(32.))
                    .bg(palette.raised)
                    .text_color(palette.text_muted)
                    .child(
                        div()
                            .text_size(px(13.))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Thasia"),
                    ),
            )
            .child(
                h_flex()
                    .flex_1()
                    .min_h_0()
                    .w_full()
                    .child(self.render_sidebar(cx))
                    .child(
                        v_flex()
                            .flex_1()
                            .min_w_0()
                            .h_full()
                            .overflow_hidden()
                            .child(ui::motion::fade_in(
                                div()
                                    .flex_1()
                                    .min_h_0()
                                    .w_full()
                                    .overflow_hidden()
                                    .child(content),
                                ("route-content", self.route as usize),
                            ))
                            .when(show_hints && !hints.is_empty(), |col| {
                                col.child(ui::KeyHintBar::new(hints))
                            }),
                    ),
            )
    }
}
