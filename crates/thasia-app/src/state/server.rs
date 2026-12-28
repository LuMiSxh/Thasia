//! Pure state for the Discover server panel.

use std::path::PathBuf;
use thasia_runtime::state::DiscoverySettings;
use thasia_source::suwayomi::{InstallProgress, InstalledInfo};

#[derive(Debug, Clone, Default)]
pub(crate) struct ServerPanelState {
    pub(crate) settings: DiscoverySettings,
    pub(crate) installed: Option<InstalledInfo>,
    pub(crate) busy: Option<&'static str>,
    pub(crate) error: Option<String>,
    pub(crate) install_progress: f32,
    pub(crate) install_label: String,
    pub(crate) update_info: Option<String>,
    pub(crate) loaded: bool,
    /// Set by a failed save so the store inputs show their errors live while the user fixes them.
    pub(crate) show_store_errors: bool,
    /// The delete confirmation dialog is showing.
    pub(crate) confirm_uninstall: bool,
    /// Folder downloads go to, as the backend resolves it.
    pub(crate) download_root: Option<PathBuf>,
    /// Extension stores were saved while the server was running.
    pub(crate) restart_needed: bool,
}

impl ServerPanelState {
    /// Record an install lookup. Success clears an earlier lookup error.
    pub(crate) fn apply_installed_lookup(&mut self, lookup: Result<Option<InstalledInfo>, String>) {
        match lookup {
            Ok(info) => {
                self.installed = info;
                self.error = None;
            }
            Err(message) => {
                self.installed = None;
                self.error = Some(message);
            }
        }
    }

    /// End an uninstall. A failure keeps the install on record, since it is
    /// still on disk.
    pub(crate) fn finish_uninstall(&mut self, result: Result<(), String>) {
        self.busy = None;
        match result {
            Ok(()) => self.installed = None,
            Err(message) => self.error = Some(message),
        }
    }

    pub(crate) fn apply_install_progress(&mut self, progress: InstallProgress) {
        match progress {
            InstallProgress::Downloading { bytes, total } => {
                self.install_progress = match total {
                    Some(t) if t > 0 => (bytes as f32 / t as f32) * 100.0,
                    _ => 8.0,
                };
                self.install_label = match total {
                    Some(t) => format!("Downloading {} / {}", format_bytes(bytes), format_bytes(t)),
                    None => format!("Downloading {}", format_bytes(bytes)),
                };
            }
            InstallProgress::Verifying => {
                self.install_progress = self.install_progress.max(99.0);
                self.install_label = "Verifying checksum".into();
            }
            InstallProgress::Extracting => {
                self.install_progress = self.install_progress.max(99.5);
                self.install_label = "Extracting archive".into();
            }
            InstallProgress::Complete { version } => {
                self.install_progress = 100.0;
                self.install_label = format!("Installed {version}");
            }
        }
    }
}

/// Why an extension store URL cannot be saved, or `None` when it is fine.
pub(crate) fn store_url_error(url: &str) -> Option<&'static str> {
    let url = url.trim();
    if url.is_empty() {
        return Some("Enter a store URL or remove this row.");
    }
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"));
    match rest {
        Some(rest) if !rest.is_empty() && !rest.contains(char::is_whitespace) => None,
        _ => Some("Use an http:// or https:// URL."),
    }
}

pub(crate) fn format_bytes(bytes: u64) -> String {
    const UNITS: [&str; 4] = ["B", "KB", "MB", "GB"];
    if bytes == 0 {
        return "0 B".into();
    }
    let mut value = bytes as f64;
    let mut unit = 0usize;
    while value >= 1024.0 && unit < UNITS.len() - 1 {
        value /= 1024.0;
        unit += 1;
    }
    if value >= 10.0 || unit == 0 {
        format!("{value:.0} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installed(version: &str) -> Option<InstalledInfo> {
        Some(InstalledInfo {
            version: version.into(),
            size: 1,
        })
    }

    fn installed_version(panel: &ServerPanelState) -> Option<&str> {
        panel.installed.as_ref().map(|i| i.version.as_str())
    }

    #[test]
    fn failed_uninstall_keeps_the_install_on_record() {
        let mut panel = ServerPanelState {
            installed: installed("v2.4"),
            busy: Some("delete"),
            ..Default::default()
        };
        panel.finish_uninstall(Err("permission denied".into()));
        assert_eq!(installed_version(&panel), Some("v2.4"));
        assert_eq!(panel.busy, None);
        assert_eq!(panel.error.as_deref(), Some("permission denied"));

        panel.busy = Some("delete");
        panel.finish_uninstall(Ok(()));
        assert_eq!(installed_version(&panel), None);
    }

    #[test]
    fn successful_lookup_clears_an_earlier_lookup_error() {
        let mut panel = ServerPanelState::default();
        panel.apply_installed_lookup(Err("disk unreadable".into()));
        assert_eq!(panel.error.as_deref(), Some("disk unreadable"));

        panel.apply_installed_lookup(Ok(installed("v2.4")));
        assert_eq!(panel.error, None);
        assert_eq!(installed_version(&panel), Some("v2.4"));
    }

    #[test]
    fn store_urls_must_be_http() {
        assert_eq!(store_url_error("https://x.dev/index.pb"), None);
        assert_eq!(store_url_error("  http://x.dev/index.json "), None);
        assert_eq!(
            store_url_error(""),
            Some("Enter a store URL or remove this row.")
        );
        for bad in ["ftp://x.dev", "x.dev/index.pb", "https://", "https://a b"] {
            assert_eq!(
                store_url_error(bad),
                Some("Use an http:// or https:// URL."),
                "{bad}"
            );
        }
    }
}
