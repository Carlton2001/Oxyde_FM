//! Bounds how many tests of one binary run at once.
//!
//! These tests drive worker processes through a broker whose process-wide
//! monitor budget is small, and they assert on elapsed time. On a many-core
//! machine the default harness runs them all together, which exhausts that
//! budget and stretches the timings.
use std::sync::{Condvar, Mutex};

const MAX_CONCURRENT_TESTS: usize = 4;
static SLOTS: (Mutex<usize>, Condvar) = (Mutex::new(0), Condvar::new());

pub struct Slot(usize);

pub fn slot() -> Slot {
    let (count, freed) = &SLOTS;
    let mut active = count.lock().unwrap_or_else(|error| error.into_inner());
    while *active >= MAX_CONCURRENT_TESTS {
        active = freed
            .wait(active)
            .unwrap_or_else(|error| error.into_inner());
    }
    *active += 1;
    Slot(1)
}

/// Every slot: for a test another one's worker would disturb.
#[allow(dead_code)] // Not every binary that includes this file has one.
pub fn alone() -> Slot {
    let (count, freed) = &SLOTS;
    let mut active = count.lock().unwrap_or_else(|error| error.into_inner());
    while *active > 0 {
        active = freed
            .wait(active)
            .unwrap_or_else(|error| error.into_inner());
    }
    *active = MAX_CONCURRENT_TESTS;
    Slot(MAX_CONCURRENT_TESTS)
}

impl Drop for Slot {
    fn drop(&mut self) {
        let (count, freed) = &SLOTS;
        *count.lock().unwrap_or_else(|error| error.into_inner()) -= self.0;
        freed.notify_all();
    }
}
