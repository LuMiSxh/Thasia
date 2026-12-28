//! Application startup: theme, key bindings, menus and the main window.

use super::*;
use crate::http::ReqwestHttpClient;
use crate::theme;
use thasia_runtime::settings::SavedWindowBounds;

const DEFAULT_WIDTH: f32 = 1120.;
const DEFAULT_HEIGHT: f32 = 760.;
const MIN_WIDTH: f32 = 900.;
const MIN_HEIGHT: f32 = 620.;

pub(crate) fn launch(
    cx: &mut App,
    services: AppServices,
    backend: Handle,
    prefs: UiPreferences,
    prefs_path: PathBuf,
) {
    gpui_kit::init(cx);
    cx.set_app_identity("com.lumisxh.thasia", "Thasia");
    cx.set_http_client(ReqwestHttpClient::new(backend.clone()));

    let system_dark = matches!(
        cx.window_appearance(),
        WindowAppearance::Dark | WindowAppearance::VibrantDark
    );
    let dark = prefs.theme.is_dark(system_dark);
    theme::load_fonts(cx);
    theme::apply(cx, dark);

    bind_keys(cx);
    ui::bind_dialog_keys(cx);
    cx.on_action(|_: &Quit, cx| cx.quit());
    cx.set_menus(vec![Menu {
        name: "Thasia".into(),
        items: vec![MenuItem::action("Quit Thasia", Quit)],
        disabled: false,
    }]);

    let window_bounds = prefs.window_bounds.map_or_else(
        || {
            WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(DEFAULT_WIDTH), px(DEFAULT_HEIGHT)),
                cx,
            ))
        },
        restored_window_bounds,
    );

    let options = WindowOptions {
        window_bounds: Some(window_bounds),
        window_min_size: Some(size(px(MIN_WIDTH), px(MIN_HEIGHT))),
        app_id: Some(thasia_runtime::paths::APP_IDENTIFIER.to_string()),
        ..TitleBar::window_options()
    };

    open_window(options, cx, move |window, cx| {
        let root =
            cx.new(|cx| AppRoot::new(window, cx, services, backend, prefs, prefs_path, dark));
        let should_close_root = root.downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let bounds = saved_window_bounds(window.window_bounds());
            if let Some(root) = should_close_root.upgrade() {
                root.update(cx, |this, _cx| this.persist_window_bounds(bounds));
            }
            true
        });
        root
    })
    .detach_and_log_err(cx);

    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
}

fn bind_keys(cx: &mut App) {
    let mac = cx.platform_info().is_mac();
    cx.bind_keys([
        KeyBinding::new(if mac { "cmd-q" } else { "ctrl-q" }, Quit, None),
        KeyBinding::new(
            if mac { "cmd-1" } else { "ctrl-1" },
            GoHome,
            Some(ROOT_CONTEXT),
        ),
        KeyBinding::new(
            if mac { "cmd-2" } else { "ctrl-2" },
            GoConvert,
            Some(ROOT_CONTEXT),
        ),
        KeyBinding::new(
            if mac { "cmd-3" } else { "ctrl-3" },
            GoDiscover,
            Some(ROOT_CONTEXT),
        ),
        KeyBinding::new(
            if mac { "cmd-4" } else { "ctrl-4" },
            GoSettings,
            Some(ROOT_CONTEXT),
        ),
        KeyBinding::new(
            if mac { "cmd-b" } else { "ctrl-b" },
            ToggleSidebar,
            Some(ROOT_CONTEXT),
        ),
        KeyBinding::new(
            if mac { "cmd-s" } else { "ctrl-s" },
            SaveSettings,
            Some(ROOT_CONTEXT),
        ),
        // Bound before the wizard's escape, which therefore wins on Convert.
        KeyBinding::new("escape", DiscoverBack, Some(ROOT_CONTEXT)),
        KeyBinding::new("shift-right", WizardNext, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("shift-left", WizardBack, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("enter", WizardEnter, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("escape", WizardEscape, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("left", WizardPrevVolume, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("right", WizardNextVolume, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("o", WizardKeyO, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("z", WizardKeyZ, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("d", WizardKeyD, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("a", WizardKeyA, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("w", WizardKeyW, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("c", WizardKeyC, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("e", WizardKeyE, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("r", WizardKeyR, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("b", WizardKeyB, Some(WIZARD_SHORTCUTS_CONTEXT)),
        KeyBinding::new("f", WizardKeyF, Some(WIZARD_SHORTCUTS_CONTEXT)),
    ]);
}

fn restored_window_bounds(saved: SavedWindowBounds) -> WindowBounds {
    let width = saved.width.max(MIN_WIDTH);
    let height = saved.height.max(MIN_HEIGHT);
    let bounds = Bounds {
        origin: point(px(saved.x), px(saved.y)),
        size: size(px(width), px(height)),
    };
    if saved.maximized {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    }
}

fn saved_window_bounds(bounds: WindowBounds) -> SavedWindowBounds {
    let maximized = matches!(bounds, WindowBounds::Maximized(_));
    let bounds = bounds.get_bounds();
    SavedWindowBounds {
        x: f32::from(bounds.origin.x),
        y: f32::from(bounds.origin.y),
        width: f32::from(bounds.size.width),
        height: f32::from(bounds.size.height),
        maximized,
    }
}
