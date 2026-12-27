//! Oxyde: lets the vsync thread rest while no window can be presented.
//! Standard library only, so that its tests run without GPUI.
use std::{
    sync::{Condvar, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Time between two turns at rest. Uncloaking a window, e.g. by switching virtual
/// desktops, sends no message: this bounds how late the thread sees it.
const REST: Duration = Duration::from_millis(100);

/// Full rate kept after a window was presentable or a wake. A wake can come before
/// the change it announces: `WM_SHOWWINDOW` arrives while the window is still hidden.
const LINGER: Duration = Duration::from_millis(500);

/// Wakes the vsync thread: a window may have become presentable.
pub(crate) static VSYNC_WAKE: VSyncWake = VSyncWake::new();

pub(crate) struct VSyncWake {
    /// Counts the wakes, so that one sent before the wait is not lost, nor taken by
    /// the thread of a previous windowing session.
    count: Mutex<u64>,
    woken: Condvar,
}

impl VSyncWake {
    const fn new() -> Self {
        Self {
            count: Mutex::new(0),
            woken: Condvar::new(),
        }
    }

    pub(crate) fn wake(&self) {
        let mut count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        *count = count.wrapping_add(1);
        self.woken.notify_all();
    }

    /// Waits for a wake after `seen`, at most `limit`, and returns the current count.
    fn wait_past(&self, seen: u64, limit: Duration) -> u64 {
        let count = self.count.lock().unwrap_or_else(PoisonError::into_inner);
        let (count, _) = self
            .woken
            .wait_timeout_while(count, limit, |count| *count == seen)
            .unwrap_or_else(PoisonError::into_inner);
        *count
    }
}

/// The vsync thread's side of [`VSyncWake`].
pub(crate) struct VSyncRest<'a> {
    wake: &'a VSyncWake,
    seen: u64,
    full_rate_until: Instant,
}

impl<'a> VSyncRest<'a> {
    pub(crate) fn new(wake: &'a VSyncWake) -> Self {
        Self {
            wake,
            seen: wake.wait_past(0, Duration::ZERO),
            full_rate_until: Instant::now() + LINGER,
        }
    }

    /// Ends a turn of the vsync thread: returns at once at full rate, otherwise
    /// after [`REST`] or the next wake.
    pub(crate) fn end_turn(&mut self, any_presentable: bool) {
        let now = Instant::now();
        if any_presentable {
            self.full_rate_until = now + LINGER;
            return;
        }
        let limit = if now < self.full_rate_until {
            Duration::ZERO
        } else {
            REST
        };
        let count = self.wake.wait_past(self.seen, limit);
        if count != self.seen {
            self.seen = count;
            self.full_rate_until = Instant::now() + LINGER;
        }
    }
}

#[cfg(test)]
#[path = "tests/vsync_rest.rs"]
mod tests;
