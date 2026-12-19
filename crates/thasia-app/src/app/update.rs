//! Startup check for a newer Thasia release.

use super::AppRoot;
use gpui_kit::*;
use thasia_runtime::updates::{self, AppUpdateInfo};

impl AppRoot {
    /// Look for a newer release in the background. Failures only reach the log:
    /// a missing connection must never interrupt the user.
    pub(crate) fn spawn_update_check(&self, cx: &mut Context<Self>) {
        self.spawn_backend(
            updates::check_for_update(),
            cx,
            |this, result, _| match result {
                Ok(Ok(update)) => this.available_update = update,
                Ok(Err(error)) => tracing::warn!(%error, "update check failed"),
                Err(lost) => tracing::warn!(%lost, "update check task lost"),
            },
        );
    }

    pub(crate) fn set_check_for_updates(&mut self, enabled: bool, cx: &mut Context<Self>) {
        if self.prefs.user.check_for_updates == enabled {
            return;
        }
        self.prefs.user.check_for_updates = enabled;
        self.commit_settings(cx);
        if enabled {
            self.spawn_update_check(cx);
        } else {
            self.available_update = None;
        }
    }
}

/// Open the release page of `update` in the default browser.
pub(crate) fn open_release_page(update: &AppUpdateInfo, cx: &mut App) {
    cx.open_url(&update.release_url);
}
