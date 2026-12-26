//! What a copy does to secure the data it wrote, shown while it runs: writing it to
//! the device, reading the copy back and, for a move, the source before removing
//! it. The copy layers have no operation of their own: a worker enters its
//! operation's stages for its thread, and the helper threads it starts carry them.
use std::cell::RefCell;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::Arc;

/// From the least advanced: the one shown is the first a worker is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyStage {
    /// The output's data going to the device.
    Writing,
    /// The output read back and compared.
    Verifying,
    /// A move's source read back and compared, before it is removed.
    VerifyingSource,
    /// A move's verified source removed.
    RemovingSource,
}

const STAGES: [CopyStage; 4] = [
    CopyStage::Writing,
    CopyStage::Verifying,
    CopyStage::VerifyingSource,
    CopyStage::RemovingSource,
];

/// One operation's stages: the workers in each, and the bytes read back so far.
#[derive(Default, Debug)]
pub struct CopyStages {
    active: [AtomicUsize; 4],
    verified: AtomicU64,
    uncompared: AtomicBool,
}

impl CopyStages {
    /// The least advanced stage a worker is in.
    pub fn stage(&self) -> Option<CopyStage> {
        STAGES
            .into_iter()
            .find(|stage| self.active[*stage as usize].load(Ordering::Relaxed) > 0)
    }

    pub fn verified(&self) -> u64 {
        self.verified.load(Ordering::Relaxed)
    }

    /// Whether every output is compared with its source, rather than read back alone.
    pub fn compared(&self) -> bool {
        !self.uncompared.load(Ordering::Relaxed)
    }

    pub fn read_back_alone(&self) {
        self.uncompared.store(true, Ordering::Relaxed);
    }

    /// A run starting over.
    pub fn reset(&self) {
        self.verified.store(0, Ordering::Relaxed);
        self.uncompared.store(false, Ordering::Relaxed);
    }

    pub fn add_verified(&self, bytes: u64) {
        self.verified.fetch_add(bytes, Ordering::Relaxed);
    }

    /// Bytes counted by a verification that is done again.
    pub fn remove_verified(&self, bytes: u64) {
        let mut verified = self.verified.load(Ordering::Relaxed);
        while let Err(current) = self.verified.compare_exchange_weak(
            verified,
            verified.saturating_sub(bytes),
            Ordering::Relaxed,
            Ordering::Relaxed,
        ) {
            verified = current;
        }
    }

    /// This operation in `stage` until the guard drops.
    pub fn enter(self: &Arc<Self>, stage: CopyStage) -> StageGuard {
        self.active[stage as usize].fetch_add(1, Ordering::Relaxed);
        StageGuard(Some((self.clone(), stage)))
    }
}

thread_local! {
    static CURRENT: RefCell<Option<Arc<CopyStages>>> = const { RefCell::new(None) };
}

/// The stages this thread's copies report to, until dropped.
pub struct Scope(Option<Arc<CopyStages>>);

impl Scope {
    pub fn enter(stages: Option<Arc<CopyStages>>) -> Self {
        Self(CURRENT.with(|current| current.replace(stages)))
    }
}

impl Drop for Scope {
    fn drop(&mut self) {
        CURRENT.with(|current| current.replace(self.0.take()));
    }
}

/// The stages this thread reports to, for a helper thread to carry.
pub fn current() -> Option<Arc<CopyStages>> {
    CURRENT.with(|current| current.borrow().clone())
}

/// This thread's operation in `stage` until the guard drops; nothing without one.
pub fn enter(stage: CopyStage) -> StageGuard {
    current().map_or(StageGuard(None), |stages| stages.enter(stage))
}

/// `bytes` more read back and found as written.
pub fn verified(bytes: u64) {
    CURRENT.with(|current| {
        if let Some(stages) = current.borrow().as_ref() {
            stages.add_verified(bytes);
        }
    });
}

pub struct StageGuard(Option<(Arc<CopyStages>, CopyStage)>);

impl Drop for StageGuard {
    fn drop(&mut self) {
        if let Some((stages, stage)) = self.0.take() {
            stages.active[stage as usize].fetch_sub(1, Ordering::Relaxed);
        }
    }
}

#[cfg(test)]
#[path = "copy_stages/tests/stages.rs"]
mod tests;
