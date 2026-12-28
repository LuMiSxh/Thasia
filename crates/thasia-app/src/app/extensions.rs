//! Extensions tab controller methods on `AppRoot`.

use crate::app::AppRoot;
use crate::app::backend::settle;
use crate::state::extensions::ExtensionFailure;
use gpui_kit::*;

impl AppRoot {
    /// Refetch the list. The old one stays visible meanwhile.
    pub(crate) fn discover_load_extensions(&mut self, cx: &mut Context<Self>) {
        self.discover.extensions.loading = true;
        self.discover.extensions.generation += 1;
        let generation = self.discover.extensions.generation;
        self.discover.extensions.error = None;
        cx.notify();

        let services = self.services.clone();
        self.spawn_backend(
            async move { services.discovery().list_available_extensions().await },
            cx,
            move |this, res, _| {
                if this.discover.extensions.generation != generation {
                    return;
                }
                this.discover.extensions.loading = false;
                match settle(res) {
                    Ok(list) => this.discover.extensions.list = list,
                    Err(err) => this.discover.extensions.error = Some(err),
                }
            },
        );
    }

    pub(crate) fn discover_toggle_extension(&mut self, pkg: String, cx: &mut Context<Self>) {
        let extensions = &mut self.discover.extensions;
        if extensions.busy.is_some() {
            return;
        }
        let Some(extension) = extensions.list.iter().find(|e| e.pkg_name == pkg) else {
            return;
        };
        let name = extension.name.clone();
        let removing = extension.installed;
        extensions.busy = Some(pkg.clone());
        extensions.failure = None;
        extensions.installed_notice = None;
        cx.notify();

        let services = self.services.clone();
        self.spawn_backend(
            async move {
                if removing {
                    services.discovery().uninstall_extension(&pkg).await
                } else {
                    services.discovery().install_extension(&pkg).await
                }
            },
            cx,
            move |this, res, cx| {
                this.discover.extensions.busy = None;
                match settle(res) {
                    Err(message) => {
                        this.discover.extensions.failure = Some(ExtensionFailure {
                            name,
                            removing,
                            message,
                        });
                    }
                    Ok(()) if !removing => {
                        this.discover.extensions.installed_notice = Some(name);
                    }
                    Ok(()) => {}
                }
                this.discover_load_extensions(cx);
                this.discover_load_sources(cx);
            },
        );
    }
}
