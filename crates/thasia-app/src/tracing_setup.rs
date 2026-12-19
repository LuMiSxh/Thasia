//! Tracing initialisation and panic reporting.
//!
//! Logs go to daily-rotated files in the app log directory through a
//! non-blocking writer; debug builds also print to stderr. The returned guard
//! must live as long as the program so the worker thread can flush.

use std::backtrace::Backtrace;
use std::path::Path;

use tracing_appender::non_blocking::WorkerGuard;
use tracing_appender::rolling::{RollingFileAppender, Rotation};
use tracing_subscriber::{EnvFilter, fmt, prelude::*};

const LOG_FILE_PREFIX: &str = "thasia";
const LOG_FILE_SUFFIX: &str = "log";
const LOG_MAX_FILES: usize = 14;

/// Workspace crates that log at the build's own level; everything else stays
/// at `warn`. The app's binary target is named `thasia`, which is its tracing
/// target.
const OWN_CRATES: [&str; 7] = [
    "thasia",
    "thasia_core",
    "thasia_packager",
    "thasia_parser",
    "thasia_processor",
    "thasia_runtime",
    "thasia_source",
];

/// Install the global subscriber and the panic hook. `RUST_LOG` replaces the
/// default filter entirely.
pub(crate) fn init(log_dir: &Path) -> Option<WorkerGuard> {
    let filter = EnvFilter::try_from_default_env()
        .unwrap_or_else(|_| EnvFilter::new(default_filter(cfg!(debug_assertions))));

    let file = open_file_writer(log_dir);
    let (file_writer, guard, file_error) = match file {
        Ok((writer, guard)) => (Some(writer), Some(guard), None),
        Err(error) => (None, None, Some(error)),
    };

    tracing_subscriber::registry()
        .with(filter)
        .with(file_writer.map(|writer| fmt::layer().with_writer(writer).with_ansi(false)))
        .with(
            cfg!(debug_assertions)
                .then(|| fmt::layer().with_writer(std::io::stderr).with_ansi(true)),
        )
        .init();
    install_panic_hook();

    if let Some(error) = file_error {
        tracing::warn!(%error, dir = %log_dir.display(), "file logging is unavailable");
    }
    guard
}

fn open_file_writer(
    log_dir: &Path,
) -> Result<(tracing_appender::non_blocking::NonBlocking, WorkerGuard), String> {
    std::fs::create_dir_all(log_dir).map_err(|error| error.to_string())?;
    let appender = RollingFileAppender::builder()
        .rotation(Rotation::DAILY)
        .filename_prefix(LOG_FILE_PREFIX)
        .filename_suffix(LOG_FILE_SUFFIX)
        .max_log_files(LOG_MAX_FILES)
        .build(log_dir)
        .map_err(|error| error.to_string())?;
    Ok(tracing_appender::non_blocking(appender))
}

/// Own crates at `debug` in dev builds and `info` in release builds, the rest
/// at `warn`.
///
/// gpui-component probes platform monospace fonts by resolving a family that
/// cannot exist, and gpui reports that expected miss as a warning from
/// `gpui::text_system`. Real font failures there are errors and stay visible.
fn default_filter(debug: bool) -> String {
    let level = if debug { "debug" } else { "info" };
    let own = OWN_CRATES.map(|name| format!("{name}={level}")).join(",");
    format!("warn,{own},gpui::text_system=error")
}

/// Log panics (message, location, backtrace) before the default hook prints
/// them, so a crash leaves a trace in the log file.
fn install_panic_hook() {
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let location = info
            .location()
            .map_or_else(|| "unknown".to_owned(), ToString::to_string);
        tracing::error!(
            %location,
            message = info.payload_as_str().unwrap_or("non-string panic payload"),
            backtrace = %Backtrace::force_capture(),
            "panic"
        );
        default_hook(info);
    }));
}

#[cfg(test)]
mod tests {
    use super::default_filter;

    #[test]
    fn default_filter_raises_only_own_crates() {
        assert_eq!(
            default_filter(false),
            "warn,thasia=info,thasia_core=info,thasia_packager=info,thasia_parser=info,thasia_processor=info,thasia_runtime=info,thasia_source=info,gpui::text_system=error"
        );
        assert!(default_filter(true).contains("thasia=debug"));
    }
}
