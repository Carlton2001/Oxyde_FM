//! What the servers of mapped drives tell, asked apart: a server gone without notice
//! holds each question for the network's timeout, which the other drives must not wait.
use std::collections::HashMap;
use std::sync::{Arc, Condvar, LazyLock, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// How long a listing waits for a server, from the moment it was asked.
const LIMIT: Duration = Duration::from_millis(2500);

/// What its server tells of a mapped drive.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(super) struct ShareDetails {
    pub label: String,
    pub file_system: Option<String>,
    pub total_bytes: u64,
    pub free_bytes: u64,
}

/// A mapped drive: its root and the share it stands for.
pub(super) type Share = (String, Option<String>);

#[derive(Default)]
struct Entry {
    /// When the question still without an answer was asked. No other is asked meanwhile,
    /// so that a dead server holds one thread at most.
    asked: Option<Instant>,
    known: ShareDetails,
}

#[derive(Clone)]
pub(super) struct Shares(Arc<(Mutex<HashMap<Share, Entry>>, Condvar)>, Duration);

pub(super) static SHARES: LazyLock<Shares> = LazyLock::new(|| Shares::new(LIMIT));

impl Shares {
    fn new(limit: Duration) -> Self {
        Self(Arc::default(), limit)
    }

    fn entries(&self) -> MutexGuard<'_, HashMap<Share, Entry>> {
        let entries = &self.0 .0;
        entries
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Asks the server of `share` through `read`, on a thread of its own.
    pub(super) fn ask(&self, share: &Share, read: impl FnOnce() -> ShareDetails + Send + 'static) {
        {
            let mut entries = self.entries();
            // Shares no longer mapped there are forgotten, once their servers answered.
            entries.retain(|(root, remote), entry| {
                *root != share.0 || *remote == share.1 || entry.asked.is_some()
            });
            let entry = entries.entry(share.clone()).or_default();
            if entry.asked.is_some() {
                return;
            }
            entry.asked = Some(Instant::now());
        }
        let (shares, asked) = (self.clone(), share.clone());
        let spawned = std::thread::Builder::new()
            .name("share-details".into())
            .spawn(move || {
                let details = std::panic::catch_unwind(std::panic::AssertUnwindSafe(read)).ok();
                shares.settle(&asked, details);
            });
        if let Err(error) = spawned {
            log::warn!("Cannot ask the server of {}: {error}", share.0);
            self.settle(share, None);
        }
    }

    fn settle(&self, share: &Share, details: Option<ShareDetails>) {
        if let Some(entry) = self.entries().get_mut(share) {
            entry.asked = None;
            if let Some(details) = details {
                entry.known = details;
            }
        }
        self.0 .1.notify_all();
    }

    /// The answer of `share`, or its previous one when the server was asked long enough ago.
    pub(super) fn answer(&self, share: &Share) -> ShareDetails {
        let mut entries = self.entries();
        loop {
            let Some(entry) = entries.get(share) else {
                return ShareDetails::default();
            };
            let left = entry
                .asked
                .and_then(|asked| self.1.checked_sub(asked.elapsed()))
                .filter(|left| !left.is_zero());
            let Some(left) = left else {
                return entry.known.clone();
            };
            entries = self
                .0
                 .1
                .wait_timeout(entries, left)
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .0;
        }
    }
}

#[cfg(test)]
#[path = "tests/shares.rs"]
mod tests;
