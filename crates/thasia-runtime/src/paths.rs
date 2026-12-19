//! Application data locations shared by the GUI and runtime services.

use std::io::Write;
use std::path::{Path, PathBuf};

/// Bundle identifier shared with the earlier Tauri builds, so existing Suwayomi
/// data and `discovery.json` stay readable.
pub const APP_IDENTIFIER: &str = "com.lumisxh.thasia";

/// Platform data directory for Thasia (e.g. `~/Library/Application Support/com.lumisxh.thasia`).
///
/// `THASIA_DATA_DIR` overrides it for development and tests.
pub fn app_data_dir() -> Option<PathBuf> {
    if let Some(override_dir) = std::env::var_os("THASIA_DATA_DIR") {
        return Some(PathBuf::from(override_dir));
    }
    dirs::data_dir().map(|dir| dir.join(APP_IDENTIFIER))
}

/// Rolling log directory, kept on the historical `com.thasia/logs` path.
pub fn log_dir() -> Option<PathBuf> {
    dirs::data_dir().map(|dir| dir.join("com.thasia").join("logs"))
}

/// Path of the persisted UI settings file inside the app data directory.
pub fn settings_path(data_dir: &Path) -> PathBuf {
    data_dir.join("ui-settings.json")
}

/// Write `bytes` to `path` through a synced temporary file in the same
/// directory, so a crash never leaves a truncated file behind.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().ok_or_else(|| {
        std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "target path has no parent directory",
        )
    })?;
    std::fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file_mut().sync_all()?;
    staged.persist(path).map_err(|error| error.error)?;
    Ok(())
}
