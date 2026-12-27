//! Oxyde: lets the vsync thread rest while no window has a frame to draw.
//! Standard library only, so that its tests run without GPUI.
use std::{
    sync::{Condvar, Mutex, PoisonError},
    time::{Duration, Instant},
};

/// Time between two turns at rest. Uncloaking a window, e.g. by switching virtual
/// desktops, sends no message: this bounds how late the thread sees it. It also bounds
/// the delay of a frame no wake would have announced.
const REST: Duration = Duration::from_millis(100);

/// Full rate kept after a wake. It can come before the change it announces:
/// `WM_SHOWWINDOW` arrives while the window is still hidden. GPUI also keeps presenting
/// for a second after high-rate input.
const LINGER: Duration = Duration::from_secs(1);

/// Full rate kept after a requested frame. An animation requests its frames one by one:
/// the thread then never rests between them, and keeps the display's cadence.
const FRAME_LINGER: Duration = Duration::from_millis(100);

/// Wakes the vsync thread.
pub(crate) static VSYNC_WAKE: VSyncWake = VSyncWake::new();

pub(crate) struct VSyncWake {
    signals: Mutex<Signals>,
    signaled: Condvar,
}

/// Counts what was signaled, so that a signal sent before the wait is not lost, nor taken
/// by the thread of a previous windowing session.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Signals {
    wakes: u64,
    frames: u64,
}

impl VSyncWake {
    const fn new() -> Self {
        Self {
            signals: Mutex::new(Signals {
                wakes: 0,
                frames: 0,
            }),
            signaled: Condvar::new(),
        }
    }

    /// Input came, or a window may have become presentable.
    pub(crate) fn wake(&self) {
        self.signal(|signals| signals.wakes = signals.wakes.wrapping_add(1));
    }

    /// A window has a frame to draw. Without effect while none can be presented: a wake
    /// follows when one can.
    pub(crate) fn request_frame(&self) {
        self.signal(|signals| signals.frames = signals.frames.wrapping_add(1));
    }

    fn signal(&self, count: impl FnOnce(&mut Signals)) {
        count(&mut self.signals.lock().unwrap_or_else(PoisonError::into_inner));
        self.signaled.notify_all();
    }

    /// Waits at most `limit` for a signal that `ends` the wait, and returns the counts.
    fn wait_until(&self, limit: Duration, ends: impl Fn(Signals) -> bool) -> Signals {
        let signals = self.signals.lock().unwrap_or_else(PoisonError::into_inner);
        let (signals, _) = self
            .signaled
            .wait_timeout_while(signals, limit, |signals| !ends(*signals))
            .unwrap_or_else(PoisonError::into_inner);
        *signals
    }
}

/// The vsync thread's side of [`VSyncWake`].
pub(crate) struct VSyncRest<'a> {
    wake: &'a VSyncWake,
    seen: Signals,
    full_rate_until: Instant,
}

impl<'a> VSyncRest<'a> {
    pub(crate) fn new(wake: &'a VSyncWake) -> Self {
        Self {
            wake,
            seen: wake.wait_until(Duration::ZERO, |_| true),
            full_rate_until: Instant::now() + LINGER,
        }
    }

    /// Ends a turn of the vsync thread: returns at once at full rate, otherwise after
    /// [`REST`] or the next signal.
    pub(crate) fn end_turn(&mut self, any_presentable: bool) {
        let seen = self.seen;
        let awaited = |signals: Signals| {
            signals.wakes != seen.wakes || any_presentable && signals.frames != seen.frames
        };
        let limit = if Instant::now() < self.full_rate_until {
            Duration::ZERO
        } else {
            REST
        };
        let signals = self.wake.wait_until(limit, awaited);
        if awaited(signals) {
            let linger = if signals.wakes != seen.wakes {
                LINGER
            } else {
                FRAME_LINGER
            };
            self.full_rate_until = self.full_rate_until.max(Instant::now() + linger);
        }
        self.seen = signals;
    }
}

#[cfg(test)]
#[path = "tests/vsync_rest.rs"]
mod tests;
