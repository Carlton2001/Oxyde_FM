//! Whether a main window can be seen: what Oxyde reads again at regular intervals, a safety
//! net behind the system's notifications, is read less often while none can, and at once when
//! one can again.

use super::OxydeApp;
use gpui::{Context, Window, WindowId};
use std::time::Duration;
use tokio::sync::watch;

/// How old a reading may be when a window can be seen again.
pub(crate) const FRESH: Duration = Duration::from_secs(5);

/// Tells the tasks that read again whether a main window can be seen.
pub(crate) struct Presence(watch::Sender<bool>);

impl Presence {
    /// Seen until a window says otherwise: the first one is about to open.
    pub(crate) fn new() -> Self {
        Self(watch::Sender::new(true))
    }

    fn set(&self, seen: bool) {
        self.0
            .send_if_modified(|current| std::mem::replace(current, seen) != seen);
    }

    pub(crate) fn follow(&self) -> PresenceChanges {
        PresenceChanges(self.0.subscribe())
    }
}

/// One task's view of [`Presence`].
pub(crate) struct PresenceChanges(watch::Receiver<bool>);

impl PresenceChanges {
    pub(crate) fn seen(&mut self) -> bool {
        *self.0.borrow_and_update()
    }

    /// Waits for a change since [`Self::seen`].
    pub(crate) async fn changed(&mut self) {
        if self.0.changed().await.is_err() {
            // Oxyde is ending, and the waiting task with it.
            std::future::pending::<()>().await;
        }
    }
}

impl OxydeApp {
    /// Follows whether `window` can be seen: neither minimized, nor on another virtual
    /// desktop, nor suspended by a Wayland compositor. A covered window counts as seen on
    /// Windows.
    pub(crate) fn follow_presence(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = window.window_handle().window_id();
        let visibility = cx.observe_window_visibility(window, move |app, visibility, _, _| {
            app.main_window_seen(id, visibility.is_visible())
        });
        self.follow_main_window(id, visibility);
        self.main_window_seen(id, window.is_visible());
    }

    fn main_window_seen(&mut self, window: WindowId, seen: bool) {
        if let Some(main) = self
            .main_windows
            .iter_mut()
            .find(|main| main.handle.window_id() == window)
        {
            main.seen = seen;
        }
        self.refresh_presence();
    }

    /// To call when a window comes, goes, or can be seen or no longer.
    pub(super) fn refresh_presence(&self) {
        self.presence
            .set(self.main_windows.iter().any(|main| main.seen));
    }
}

#[cfg(test)]
#[path = "tests/presence.rs"]
mod tests;
