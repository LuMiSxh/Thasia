//! Run backend (tokio) work from `AppRoot` and apply its result on the UI thread.

use super::AppRoot;
use gpui_kit::*;
use std::fmt::{self, Display};
use tokio::runtime::Handle;
use tokio::sync::oneshot;

/// The backend task ended without a result: it panicked or the runtime shut down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BackendLost;

impl Display for BackendLost {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("The background task stopped unexpectedly.")
    }
}

/// Flatten a fallible backend call and a lost task into one error message.
pub(crate) fn settle<T, E: Display>(res: Result<Result<T, E>, BackendLost>) -> Result<T, String> {
    match res {
        Ok(Ok(value)) => Ok(value),
        Ok(Err(err)) => Err(err.to_string()),
        Err(lost) => {
            tracing::error!(%lost, "backend task ended without a result");
            Err(lost.to_string())
        }
    }
}

/// Spawn `work` on `backend`; the future resolves with its output, or
/// [`BackendLost`] if the task dies first.
pub(crate) fn run_on<T, F>(
    backend: &Handle,
    work: F,
) -> impl Future<Output = Result<T, BackendLost>> + use<T, F>
where
    T: Send + 'static,
    F: Future<Output = T> + Send + 'static,
{
    let (tx, rx) = oneshot::channel();
    backend.spawn(async move {
        let _ = tx.send(work.await);
    });
    async move { rx.await.map_err(|_| BackendLost) }
}

impl AppRoot {
    /// Run `work` on the backend runtime, then call `apply` with its output on
    /// the UI thread and notify. `apply` also runs with [`BackendLost`] when
    /// the task dies, so callers can always clear their pending state. Nothing
    /// is applied if the root is gone first.
    pub(crate) fn spawn_backend<T>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mut Self, Result<T, BackendLost>, &mut Context<Self>) + 'static,
    ) where
        T: Send + 'static,
    {
        let done = self.run_on_backend(work);
        cx.spawn(async move |this, cx| {
            let out = done.await;
            let _ = this.update(cx, |this, cx| {
                apply(this, out, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Like [`Self::spawn_backend`], for results that need the window.
    pub(crate) fn spawn_backend_in<T>(
        &self,
        work: impl Future<Output = T> + Send + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mut Self, Result<T, BackendLost>, &mut Window, &mut Context<Self>) + 'static,
    ) where
        T: Send + 'static,
    {
        let done = self.run_on_backend(work);
        cx.spawn_in(window, async move |this, cx| {
            let out = done.await;
            let _ = this.update_in(cx, |this, window, cx| {
                apply(this, out, window, cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Spawn work whose progress is streamed over a channel the caller owns;
    /// await the returned future for the final result.
    pub(crate) fn run_on_backend<T, F>(
        &self,
        work: F,
    ) -> impl Future<Output = Result<T, BackendLost>> + use<T, F>
    where
        T: Send + 'static,
        F: Future<Output = T> + Send + 'static,
    {
        run_on(&self.backend, work)
    }
}

#[cfg(test)]
mod tests {
    use super::{BackendLost, run_on, settle};
    use tokio::runtime::Builder;

    #[test]
    fn a_panicking_task_resolves_as_lost() {
        let rt = Builder::new_current_thread().build().unwrap();
        let lost = rt.block_on(run_on(rt.handle(), async { panic!("boom") }));
        assert_eq!(lost, Err::<(), _>(BackendLost));
        assert_eq!(
            settle::<(), String>(lost.map(Ok)),
            Err("The background task stopped unexpectedly.".to_string())
        );
    }

    #[test]
    fn a_finished_task_yields_its_output() {
        let rt = Builder::new_current_thread().build().unwrap();
        let out = rt.block_on(run_on(rt.handle(), async { 7 }));
        assert_eq!(out, Ok(7));
        assert_eq!(
            settle::<i32, String>(Ok(Err("bad".into()))),
            Err("bad".into())
        );
    }
}
