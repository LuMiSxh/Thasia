mod app;
mod http;
mod images;
mod state;
mod theme;
mod tracing_setup;
mod views;

use std::sync::Arc;
use thasia_runtime::AppServices;
use thasia_runtime::paths::{app_data_dir, log_dir, settings_path};
use thasia_runtime::settings::UiPreferences;

const SINGLE_INSTANCE_KEY: &str = "com.lumisxh.thasia";

fn main() {
    let platform_data_dir = app_data_dir();
    let data_dir = platform_data_dir
        .clone()
        .unwrap_or_else(|| std::path::PathBuf::from("."));
    let logs = log_dir(&data_dir);
    let _log_guard = tracing_setup::init(&logs);
    if platform_data_dir.is_none() {
        tracing::warn!("no platform data directory; using the working directory");
    }
    tracing::info!(
        version = env!("CARGO_PKG_VERSION"),
        os = std::env::consts::OS,
        arch = std::env::consts::ARCH,
        log_dir = %logs.display(),
        data_dir = %data_dir.display(),
        "Thasia starting"
    );
    if let Err(error) = std::fs::create_dir_all(&data_dir) {
        tracing::warn!(%error, path = %data_dir.display(), "could not create the data directory");
    }
    let lock_key = data_dir
        .join(SINGLE_INSTANCE_KEY)
        .to_string_lossy()
        .into_owned();
    let instance = match single_instance::SingleInstance::new(&lock_key) {
        Ok(instance) => instance,
        Err(error) => {
            tracing::error!(%error, "could not acquire single-instance lock");
            return;
        }
    };
    if !instance.is_single() {
        tracing::info!("another Thasia instance is already running; exiting");
        return;
    }

    let prefs_path = settings_path(&data_dir);
    let prefs = UiPreferences::load(&prefs_path);

    let services = match AppServices::new(data_dir) {
        Ok(services) => services,
        Err(error) => {
            tracing::error!(%error, "could not initialize application services");
            return;
        }
    };

    let runtime = Arc::new(
        tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .thread_name("thasia-backend")
            .build()
            .expect("failed to build Tokio runtime"),
    );
    let backend = runtime.handle().clone();

    {
        let services = services.clone();
        backend.spawn(async move {
            if let Err(error) = services.discovery().startup().await {
                tracing::error!(%error, "failed to initialize Suwayomi on launch");
            }
        });
    }

    let app_services = services.clone();
    gpui_kit::application()
        .with_assets(gpui_kit::assets::AllAssets)
        .run(move |cx| {
            // On macOS quitting exits the process without returning from `run`,
            // so Suwayomi has to be stopped here. The wait blocks on purpose:
            // GPUI abandons pending quit futures after 200 ms.
            let quit_backend = backend.clone();
            cx.on_app_quit(move |_| {
                let services = services.clone();
                let backend = quit_backend.clone();
                async move { backend.block_on(services.discovery().shutdown()) }
            })
            .detach();
            app::launch(cx, app_services, backend, prefs, prefs_path);
        });
    drop(instance);
}
