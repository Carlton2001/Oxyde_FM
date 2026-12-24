//! Shares requests between the sessions of one kind: each caller takes a free session and
//! gives it back. The first ones serve before the others, so few files start few processes.
use std::io;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

pub(super) struct Lanes {
    busy: Mutex<u32>,
    changed: Condvar,
}

pub(super) struct Lane<'a> {
    lanes: &'a Lanes,
    pub(super) index: usize,
}

impl Lanes {
    pub(super) const fn new() -> Self {
        Self {
            busy: Mutex::new(0),
            changed: Condvar::new(),
        }
    }

    /// Waits for one of the first `count` sessions, as long as `checkpoint` allows it.
    pub(super) fn take(
        &self,
        count: usize,
        checkpoint: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<Lane<'_>> {
        loop {
            checkpoint()?;
            let mut busy = self.busy.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(index) = (0..count).find(|index| *busy & (1 << index) == 0) {
                *busy |= 1 << index;
                return Ok(Lane { lanes: self, index });
            }
            let _ = self.changed.wait_timeout(busy, Duration::from_millis(100));
        }
    }
}

impl Drop for Lane<'_> {
    fn drop(&mut self) {
        *self
            .lanes
            .busy
            .lock()
            .unwrap_or_else(PoisonError::into_inner) &= !(1 << self.index);
        self.lanes.changed.notify_one();
    }
}

#[cfg(test)]
#[path = "tests/lanes.rs"]
mod tests;
