//! What each transfer under way still writes for sure on a volume, whose free space the next
//! one cannot count on.
use super::{FileOperation, FileOperationManager};
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};

pub(super) type Operations = Mutex<HashMap<String, Arc<Mutex<FileOperation>>>>;

#[derive(Clone, Debug, Default)]
pub(super) struct Promises {
    /// By volume, once compared with its free space.
    volumes: HashMap<u64, u64>,
    /// The files begun, wherever they go: their room may be taken already, although little
    /// of them is written.
    begun: Arc<AtomicU64>,
    /// The operations queued with this one, itself included.
    beside: Weak<Operations>,
}

impl Promises {
    pub(super) fn queued_in(&mut self, operations: &Arc<Operations>) {
        self.beside = Arc::downgrade(operations);
    }

    /// Whether other operations may ask for them.
    pub(super) fn matter(&self) -> bool {
        self.beside.strong_count() > 0
    }

    pub(super) fn make(&mut self, volumes: HashMap<u64, u64>) {
        self.volumes = volumes;
    }

    /// A file of `size` bytes is about to be written.
    pub(super) fn begin(&self, size: u64) {
        self.begun.fetch_add(size, Ordering::Relaxed);
    }

    fn left(&self, volume: u64) -> u64 {
        let promised = self.volumes.get(&volume).copied().unwrap_or(0);
        promised.saturating_sub(self.begun.load(Ordering::Relaxed))
    }

    /// What the operations beside `op` still write on `volume`.
    pub(super) fn of_others(op: &Arc<Mutex<FileOperation>>, volume: u64) -> u64 {
        let Some(beside) = op.lock().unwrap().promises.beside.upgrade() else {
            return 0;
        };
        // None is locked while another one is.
        let others: Vec<_> = beside.lock().unwrap().values().cloned().collect();
        let others = others.iter().filter(|other| !Arc::ptr_eq(other, op));
        others
            .map(|other| {
                let other = other.lock().unwrap();
                if FileOperationManager::is_final(&other.status) {
                    0
                } else {
                    other.promises.left(volume)
                }
            })
            .fold(0, u64::saturating_add)
    }
}
