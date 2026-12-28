//! Suwayomi Server panel controller methods on `AppRoot`.

use crate::app::AppRoot;
use crate::app::backend::settle;
use crate::state::server::store_url_error;
use gpui_kit::component::input::InputState;
use gpui_kit::*;
use thasia_runtime::AppServices;
use thasia_runtime::events::RuntimeState;
use thasia_runtime::state::{DEFAULT_EXTENSION_STORE, DiscoverySettings};
use thasia_source::suwayomi::InstallProgress;
use tokio::sync::mpsc;

impl AppRoot {
    pub(crate) fn server_refresh(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let services = self.services.clone();
        self.spawn_backend_in(
            async move {
                let settings = services.discovery().settings().await;
                let installed = services.discovery().installed_info().await;
                let status = services.discovery().status().await.ok();
                (settings, installed, status)
            },
            window,
            cx,
            |this, res, window, cx| {
                this.discover.server.loaded = true;
                match res {
                    Ok((settings, installed, status)) => {
                        this.discover.server.settings = settings;
                        this.discover
                            .server
                            .apply_installed_lookup(installed.map_err(|err| err.to_string()));
                        if let Some(st) = status {
                            this.suwayomi = st;
                        }
                        this.rebuild_store_inputs(window, cx);
                        this.server_refresh_download_root(cx);
                    }
                    Err(lost) => this.discover.server.error = Some(lost.to_string()),
                }
            },
        );
    }

    fn rebuild_store_inputs(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.discover.server.show_store_errors = false;
        let stores = self.discover.server.settings.extension_stores.clone();
        self.discover_store_inputs = stores
            .into_iter()
            .map(|url| {
                cx.new(|cx| {
                    InputState::new(window, cx)
                        .placeholder("https://example.com/extensions/index.pb")
                        .default_value(url)
                })
            })
            .collect();
    }

    fn server_persist_settings(&mut self, next: DiscoverySettings, cx: &mut Context<Self>) {
        // A running server only reads its extension stores when it starts.
        let needs_restart = matches!(self.suwayomi, RuntimeState::Ready { .. })
            && next.extension_stores != self.discover.server.settings.extension_stores;
        self.discover.server.settings = next.clone();
        self.discover.server.error = None;
        cx.notify();

        let services = self.services.clone();
        self.spawn_backend(
            async move { services.discovery().set_settings(next).await },
            cx,
            move |this, res, cx| match settle(res) {
                Ok(()) => {
                    this.discover.server.restart_needed |= needs_restart;
                    this.server_refresh_download_root(cx);
                }
                Err(err) => this.discover.server.error = Some(err),
            },
        );
    }

    fn server_refresh_download_root(&mut self, cx: &mut Context<Self>) {
        let services = self.services.clone();
        self.spawn_backend(
            async move { services.discovery().download_root().await },
            cx,
            |this, res, _| {
                if let Ok(root) = res {
                    this.discover.server.download_root = Some(root);
                }
            },
        );
    }

    /// Whether Discover starts its server together with Thasia.
    pub(crate) fn server_set_autostart(&mut self, on: bool, cx: &mut Context<Self>) {
        let mut next = self.discover.server.settings.clone();
        next.enabled = on;
        next.auto_start = on;
        self.server_persist_settings(next, cx);
    }

    pub(crate) fn server_add_store(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let input = cx.new(|cx| {
            InputState::new(window, cx).placeholder("https://example.com/extensions/index.pb")
        });
        self.discover_store_inputs.push(input);
        cx.notify();
    }

    pub(crate) fn server_remove_store(
        &mut self,
        idx: usize,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut stores: Vec<String> = self
            .discover_store_inputs
            .iter()
            .map(|input| input.read(cx).value().to_string())
            .collect();
        if idx < stores.len() {
            stores.remove(idx);
        }
        let mut next = self.discover.server.settings.clone();
        next.extension_stores = stores;
        self.server_persist_settings(next, cx);
        self.rebuild_store_inputs(window, cx);
        cx.notify();
    }

    pub(crate) fn server_save_stores(&mut self, cx: &mut Context<Self>) {
        let stores: Vec<String> = self
            .discover_store_inputs
            .iter()
            .map(|input| input.read(cx).value().trim().to_string())
            .collect();
        if stores.iter().any(|url| store_url_error(url).is_some()) {
            self.discover.server.show_store_errors = true;
            cx.notify();
            return;
        }
        self.discover.server.show_store_errors = false;
        let mut next = self.discover.server.settings.clone();
        next.extension_stores = stores;
        self.server_persist_settings(next, cx);
    }

    pub(crate) fn server_reset_stores(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut next = self.discover.server.settings.clone();
        next.extension_stores = vec![DEFAULT_EXTENSION_STORE.to_string()];
        self.server_persist_settings(next, cx);
        self.rebuild_store_inputs(window, cx);
        cx.notify();
    }

    pub(crate) fn server_choose_download_dir(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose Discovery download folder".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            if let Ok(Ok(Some(paths))) = rx.await
                && let Some(path) = paths.into_iter().next()
            {
                let _ = this.update(cx, |this, cx| {
                    let mut next = this.discover.server.settings.clone();
                    next.download_dir = Some(path.to_string_lossy().into_owned());
                    this.server_persist_settings(next, cx);
                });
            }
        })
        .detach();
    }

    pub(crate) fn server_use_system_downloads(&mut self, cx: &mut Context<Self>) {
        if let Some(dir) = dirs::download_dir() {
            let mut next = self.discover.server.settings.clone();
            next.download_dir = Some(dir.to_string_lossy().into_owned());
            self.server_persist_settings(next, cx);
        }
    }

    pub(crate) fn server_use_default_downloads(&mut self, cx: &mut Context<Self>) {
        let mut next = self.discover.server.settings.clone();
        next.download_dir = None;
        self.server_persist_settings(next, cx);
    }

    /// Claim the server panel for `op`. Returns false, leaving state alone,
    /// when another operation is already running.
    fn begin_server_op(&mut self, op: &'static str, cx: &mut Context<Self>) -> bool {
        if self.discover.server.busy.is_some() {
            return false;
        }
        self.discover.server.busy = Some(op);
        self.discover.server.error = None;
        cx.notify();
        true
    }

    /// Run a server lifecycle call as the exclusive panel operation `op`,
    /// surfacing a failure as the panel error.
    fn run_server_op<T, E, Fut>(
        &mut self,
        op: &'static str,
        call: impl FnOnce(AppServices) -> Fut,
        cx: &mut Context<Self>,
    ) where
        T: Send + 'static,
        E: std::fmt::Display + Send + 'static,
        Fut: Future<Output = Result<T, E>> + Send + 'static,
    {
        if !self.begin_server_op(op, cx) {
            return;
        }
        let services = self.services.clone();
        self.spawn_backend(call(services), cx, |this, res, _| {
            this.discover.server.busy = None;
            if let Err(err) = settle(res) {
                this.discover.server.error = Some(err);
            }
        });
    }

    pub(crate) fn server_install(&mut self, cx: &mut Context<Self>) {
        if !self.begin_server_op("install", cx) {
            return;
        }
        self.discover.server.install_progress = 0.0;
        self.discover.server.install_label = "Preparing download".into();

        let services = self.services.clone();
        let (prog_tx, mut prog_rx) = mpsc::unbounded_channel::<InstallProgress>();
        let done = self.run_on_backend(async move {
            let res = services.discovery().install(None, prog_tx).await;
            let info = services.discovery().installed_info().await;
            let settings = services.discovery().settings().await;
            (res, info, settings)
        });

        cx.spawn(async move |this, cx| {
            while let Some(prog) = prog_rx.recv().await {
                if this
                    .update(cx, |this, cx| {
                        this.discover.server.apply_install_progress(prog);
                        cx.notify();
                    })
                    .is_err()
                {
                    return;
                }
            }
            let out = done.await;
            let _ = this.update(cx, |this, cx| {
                this.discover.server.busy = None;
                match out {
                    Ok((res, info, settings)) => {
                        this.discover.server.settings = settings;
                        this.discover
                            .server
                            .apply_installed_lookup(info.map_err(|err| err.to_string()));
                        if let Err(err) = res {
                            this.discover.server.error = Some(err.to_string());
                        }
                    }
                    Err(lost) => this.discover.server.error = Some(lost.to_string()),
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub(crate) fn server_ask_uninstall(&mut self, cx: &mut Context<Self>) {
        self.discover.server.confirm_uninstall = true;
        cx.notify();
    }

    pub(crate) fn server_cancel_uninstall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.discover.server.confirm_uninstall = false;
        self.uninstall_dialog.restore(window, cx);
        cx.notify();
    }

    pub(crate) fn server_confirm_uninstall(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.server_cancel_uninstall(window, cx);
        self.server_uninstall(cx);
    }

    fn server_uninstall(&mut self, cx: &mut Context<Self>) {
        if !self.begin_server_op("delete", cx) {
            return;
        }
        let services = self.services.clone();
        self.spawn_backend(
            async move {
                let res = services.discovery().uninstall().await;
                let settings = services.discovery().settings().await;
                (res, settings)
            },
            cx,
            |this, out, _| match out {
                Ok((res, settings)) => {
                    this.discover.server.settings = settings;
                    this.discover
                        .server
                        .finish_uninstall(res.map_err(|err| err.to_string()));
                }
                Err(lost) => this.discover.server.finish_uninstall(Err(lost.to_string())),
            },
        );
    }

    pub(crate) fn server_check_update(&mut self, cx: &mut Context<Self>) {
        if !self.begin_server_op("check-update", cx) {
            return;
        }
        let services = self.services.clone();
        self.spawn_backend(
            async move { services.discovery().check_update().await },
            cx,
            |this, res, _| {
                this.discover.server.busy = None;
                match settle(res) {
                    Ok(info) => {
                        this.discover.server.update_info = Some(if info.available {
                            format!("Update available: {}", info.latest_version)
                        } else {
                            format!("Current release: {}", info.latest_version)
                        });
                    }
                    Err(err) => this.discover.server.error = Some(err),
                }
            },
        );
    }

    pub(crate) fn server_start(&mut self, cx: &mut Context<Self>) {
        self.run_server_op(
            "start",
            |services| async move { services.discovery().start().await },
            cx,
        );
    }

    pub(crate) fn server_stop(&mut self, cx: &mut Context<Self>) {
        self.run_server_op(
            "stop",
            |services| async move { services.discovery().stop().await },
            cx,
        );
    }

    pub(crate) fn server_restart(&mut self, cx: &mut Context<Self>) {
        self.run_server_op(
            "restart",
            |services| async move { services.discovery().restart().await },
            cx,
        );
    }
}
