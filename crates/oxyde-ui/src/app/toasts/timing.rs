//! How long a card shows, and which one leaves when there are too many.
use super::{Toast, ToastKind};
use crate::app::OxydeApp;
use gpui::{Context, WindowId};
use std::time::Duration;

/// Cards shown at once.
const MAX_TOASTS: usize = 5;
/// What a card held under the pointer keeps showing once the pointer has left it.
const AFTER_HOVER: Duration = Duration::from_millis(1500);
/// A reader's pace, after the time to notice the card.
const NOTICED: Duration = Duration::from_secs(1);
const PER_CHARACTER: Duration = Duration::from_millis(60);
const LONGEST: Duration = Duration::from_secs(20);

/// The time a message takes to notice and read.
pub(in crate::app) fn reading_time(text: &str) -> Duration {
    let characters = u32::try_from(text.chars().count()).unwrap_or(u32::MAX);
    (NOTICED + PER_CHARACTER.saturating_mul(characters)).min(LONGEST)
}

impl ToastKind {
    pub(super) fn shown_at_least(self) -> Duration {
        Duration::from_secs(if self == Self::Info { 2 } else { 5 })
    }

    /// Waits for the user to be back, and never leaves for good news.
    fn tells_a_problem(self) -> bool {
        matches!(self, Self::Warning | Self::Error)
    }
}

/// The card that leaves once the last one came: the oldest that tells no problem, then the
/// oldest problem if the last one is a problem too, so good news may show as a sixth card.
/// A card that waits to be read goes last.
fn surplus(toasts: &[Toast]) -> Option<usize> {
    let (last, older) = toasts.split_last()?;
    if older.len() < MAX_TOASTS {
        return None;
    }
    let oldest = |problem: bool| {
        older
            .iter()
            .position(|toast| !toast.persistent() && toast.kind.tells_a_problem() == problem)
    };
    oldest(false).or_else(|| {
        let problem = last.kind.tells_a_problem();
        (problem || older.len() > MAX_TOASTS).then(|| oldest(true).unwrap_or(0))
    })
}

impl OxydeApp {
    /// Makes room for the card just added.
    pub(super) fn limit_toasts(&mut self) {
        if let Some(index) = surplus(&self.toasts) {
            self.toasts.remove(index);
        }
    }

    /// Lets the card `id` leave after `delay`, whatever it was given before.
    pub(super) fn expire_toast_in(&mut self, id: u64, delay: Duration, cx: &mut Context<Self>) {
        let Some(toast) = self.toasts.iter_mut().find(|toast| toast.id == id) else {
            return;
        };
        if toast.persistent() {
            return;
        }
        toast.due = false;
        toast.delays += 1;
        let given = toast.delays;
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(delay).await;
            let _ = this.update(cx, |this, cx| {
                let current = |toast: &&Toast| toast.id == id && toast.delays == given;
                if this.toasts.iter().any(|toast| current(&toast)) {
                    this.toast_expired(id, cx);
                }
            });
        })
        .detach();
    }

    fn toast_expired(&mut self, id: u64, cx: &mut Context<Self>) {
        let active = cx.active_window().map(|window| window.window_id());
        let Some(toast) = self.toasts.iter().find(|toast| toast.id == id) else {
            return;
        };
        let unseen = toast.kind.tells_a_problem() && {
            let shown = self.report_window(toast.window);
            shown.is_none_or(|window| Some(window.window_id()) != active)
        };
        if !toast.hovered && !unseen {
            self.dismiss_toast(id, cx);
        } else if let Some(toast) = self.toasts.iter_mut().find(|toast| toast.id == id) {
            toast.due = true;
        }
    }

    pub(super) fn toast_hovered(&mut self, id: u64, hovered: bool, cx: &mut Context<Self>) {
        let Some(toast) = self.toasts.iter_mut().find(|toast| toast.id == id) else {
            return;
        };
        toast.hovered = hovered;
        if !hovered && toast.due {
            self.expire_toast_in(id, AFTER_HOVER, cx);
        }
    }

    /// The user is back in `window`: the problems it kept showing get their time again.
    pub(in crate::app) fn toasts_seen(&mut self, window: WindowId, cx: &mut Context<Self>) {
        let due: Vec<_> = self
            .toasts
            .iter()
            .filter(|toast| toast.due && !toast.hovered)
            .filter(|toast| {
                let shown = self.report_window(toast.window);
                shown.is_some_and(|shown| shown.window_id() == window)
            })
            .map(|toast| (toast.id, toast.time))
            .collect();
        for (id, time) in due {
            self.expire_toast_in(id, time, cx);
        }
    }
}

#[cfg(test)]
#[path = "tests/timing.rs"]
mod tests;
