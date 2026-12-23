use std::cell::Cell;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThreadPriority {
    /// Normal processor priority; the disk serves others first where the system can do
    /// that without ever stalling the thread (Linux). The same as `Normal` on Windows.
    LowIo,
    Normal,
    High,
}

thread_local! {
    // Last priority applied through this module; `None` means untouched.
    static APPLIED: Cell<Option<ThreadPriority>> = const { Cell::new(None) };
}

/// Applies an absolute priority to the current thread, skipping a native call
/// when the thread already holds it.
pub fn apply_thread_priority(priority: ThreadPriority) {
    APPLIED.with(|applied| {
        if applied.get() != Some(priority) {
            super::platform().set_thread_priority(priority);
            applied.set(Some(priority));
        }
    });
}

/// The priority this module last applied to the current thread, for helper threads
/// that work on its behalf; `None` when untouched.
pub fn current_thread_priority() -> Option<ThreadPriority> {
    APPLIED.with(Cell::get)
}

/// Without Turbo, discretion comes from fewer threads, never from a lower processor
/// priority: below normal, a thread stops as soon as other programs fill every core.
pub fn follow_turbo_priority(turbo: bool, turbo_priority: ThreadPriority) {
    apply_thread_priority(if turbo {
        turbo_priority
    } else {
        ThreadPriority::LowIo
    });
}

/// Restores normal priority when a worker scope ends, including on early return.
pub struct RestoreNormalPriority;

impl Drop for RestoreNormalPriority {
    fn drop(&mut self) {
        // Pool threads are reused: never leave them in another mode.
        if APPLIED
            .with(Cell::get)
            .is_some_and(|priority| priority != ThreadPriority::Normal)
        {
            apply_thread_priority(ThreadPriority::Normal);
        }
    }
}
