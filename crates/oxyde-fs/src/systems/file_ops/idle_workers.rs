//! Workers the normal speed leaves idle: they watch for Turbo, and end with the work.
use std::sync::{Condvar, Mutex};
use std::time::Duration;

/// How soon an idle worker follows a change of speed, or a stop.
const WATCH: Duration = Duration::from_millis(20);

#[derive(Default)]
pub(super) struct IdleWorkers {
    ended: Mutex<bool>,
    changed: Condvar,
}

impl IdleWorkers {
    /// Waits a moment. True once a worker found nothing left to take: the operation ends
    /// with its last worker, which must not sleep past it.
    pub fn wait(&self) -> bool {
        let ended = self.ended.lock().unwrap_or_else(|e| e.into_inner());
        *self
            .changed
            .wait_timeout_while(ended, WATCH, |ended| !*ended)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }

    /// The items are all taken, or the operation stops.
    pub fn end(&self) {
        *self.ended.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.changed.notify_all();
    }
}

#[cfg(test)]
#[path = "tests/idle_workers.rs"]
mod tests;
