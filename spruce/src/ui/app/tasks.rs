use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use gpui::{AppContext, Context};

use super::SpruceApp;

/// A monotonic request token used to discard stale async responses. Callers
/// advance the generation before starting work and compare with `is_current`
/// when the work finishes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(in crate::ui::app) struct RequestGeneration(u64);

impl RequestGeneration {
    pub(in crate::ui::app) fn current(&self) -> u64 {
        self.0
    }

    pub(in crate::ui::app) fn advance(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(1);
        self.0
    }

    pub(in crate::ui::app) fn is_current(&self, token: u64) -> bool {
        self.0 == token
    }
}

/// A cloneable cancellation flag for background loops such as the startup
/// restore guard.
#[derive(Clone, Debug, Default)]
pub(in crate::ui::app) struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub(in crate::ui::app) fn cancel(&self) {
        self.0.store(true, Ordering::Release);
    }

    pub(in crate::ui::app) fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }
}

/// Runs blocking backend work off the UI thread and delivers the result back
/// on the UI thread, notifying the view once the handler finishes.
pub(in crate::ui::app) fn spawn<T, F, H>(
    cx: &mut Context<SpruceApp>,
    work: F,
    done: H,
) where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
    H: FnOnce(&mut SpruceApp, T, &mut Context<SpruceApp>) + 'static,
{
    let task = cx.background_spawn(async move { work() });
    cx.spawn(async move |this, cx| {
        let result = task.await;
        let _ = this.update(cx, |this, cx| {
            done(this, result, cx);
            cx.notify();
        });
    })
    .detach();
}

/// Runs blocking backend work that has no UI callback (for example cache
/// writes).
pub(in crate::ui::app) fn spawn_silent<T, F>(cx: &mut Context<SpruceApp>, work: F)
where
    T: Send + 'static,
    F: FnOnce() -> T + Send + 'static,
{
    let task = cx.background_spawn(async move { work() });
    cx.spawn(async move |_this, _cx| {
        let _ = task.await;
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn request_generation_only_accepts_latest_token() {
        let mut generation = RequestGeneration::default();
        let first = generation.advance();
        assert!(generation.is_current(first));

        let second = generation.advance();
        assert_ne!(first, second);
        assert!(!generation.is_current(first));
        assert!(generation.is_current(second));
        assert_eq!(generation.current(), second);
    }

    #[test]
    fn cancel_token_is_shared_across_clones() {
        let token = CancelToken::default();
        let clone = token.clone();
        assert!(!token.is_cancelled());
        token.cancel();
        assert!(clone.is_cancelled());
    }
}
