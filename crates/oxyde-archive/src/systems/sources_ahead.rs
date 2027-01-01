//! Opens the next small sources of a new archive ahead of their turn, and closes them at once.
//!
//! On Windows, the first opening of a file just written waits for the antivirus, which reads it
//! whole. Several files at once, this wait is shared, and the opening at their turn has none.
//! Nothing else comes out of it: at its turn a source is opened, checked and read as ever, so a
//! change or a failure is seen no later and no less.
use super::{compression_sources::Entry, kept_handles::HandleRoom};
use crate::platform::{platform, SharedBrokerIo};
use std::{
    collections::HashSet,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard,
    },
    time::{Duration, Instant},
};

const HELPERS: usize = 4;
/// How many entries past the one being compressed.
const WINDOW: usize = 16;
/// A larger file is read for longer than it is waited for.
const LARGEST: u64 = 256 * 1024;
/// An opening that nothing holds up takes a tenth of it.
const SLOW: Duration = Duration::from_millis(1);
/// How many entries past a slow one are taken for slow too.
const LIKELY: usize = 64;

#[derive(Default)]
struct Progress {
    /// The first entry whose turn has not come.
    reached: usize,
    /// The first that no helper took.
    next: usize,
    /// The first not known to be worth it: files opened before are opened at once.
    likely: usize,
    ended: bool,
}

pub(super) struct Ahead<'a> {
    entries: &'a [Entry],
    /// The operation is paused, or cancelled.
    held: [Arc<AtomicBool>; 2],
    watch: SharedBrokerIo,
    room: HandleRoom,
    progress: Mutex<Progress>,
    moved: Condvar,
}

impl<'a> Ahead<'a> {
    /// None where it would gain nothing: outside Windows, or on a disk that reads one file at a
    /// time. A server is left alone too. Called on the thread whose I/O is watched.
    pub fn new(
        entries: &'a [Entry],
        sources: &[PathBuf],
        held: [Arc<AtomicBool>; 2],
    ) -> Option<Self> {
        let folders: HashSet<&Path> = sources
            .iter()
            .map(|source| source.parent().unwrap_or(source))
            .collect();
        // One question to the system for each of them.
        const MOST_FOLDERS: usize = 64;
        let worth = cfg!(target_os = "windows")
            && (1..=MOST_FOLDERS).contains(&folders.len())
            && entries.iter().filter(|entry| small(entry)).count() > HELPERS
            && folders
                .into_iter()
                .all(|folder| platform().volumes().is_ssd(folder));
        worth.then(|| Self {
            entries,
            held,
            watch: platform().share_broker_io(),
            room: HandleRoom::counted(),
            progress: Mutex::default(),
            moved: Condvar::new(),
        })
    }

    /// Opens the entry `id`, whose turn has come, with `open`.
    pub fn turn<T>(&self, id: usize, open: impl FnOnce() -> T) -> T {
        self.progress().reached = id + 1;
        self.moved.notify_all();
        self.timed(id, open)
    }

    fn timed<T>(&self, id: usize, open: impl FnOnce() -> T) -> T {
        let started = Instant::now();
        let opened = open();
        if started.elapsed() >= SLOW {
            let mut progress = self.progress();
            progress.likely = progress.likely.max(id + LIKELY);
            self.moved.notify_all();
        }
        opened
    }

    fn progress(&self) -> MutexGuard<'_, Progress> {
        self.progress
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// The next entry to open now, if any.
    fn take(&self, progress: &mut Progress) -> Option<(usize, &'a Entry)> {
        if self.held.iter().any(|flag| flag.load(Ordering::Relaxed)) {
            return None;
        }
        let end = progress.likely.min(progress.reached + WINDOW);
        let first = progress.next.max(progress.reached);
        let found = (first..end.min(self.entries.len())).find(|id| small(&self.entries[*id]));
        progress.next = found.map_or(first.max(end), |id| id + 1);
        found.map(|id| (id, &self.entries[id]))
    }

    /// The next entry to open, waited for. None once the work has ended.
    fn next(&self) -> Option<(usize, &'a Entry)> {
        let mut progress = self.progress();
        while !progress.ended {
            let taken = self.take(&mut progress);
            if taken.is_some() {
                return taken;
            }
            // A pause is followed by the turn of another entry.
            progress = self
                .moved
                .wait(progress)
                .unwrap_or_else(|poisoned| poisoned.into_inner());
        }
        None
    }

    fn help(&self) {
        let Ok(_watched) = self.watch.enter() else {
            return;
        };
        while let Some((id, entry)) = self.next() {
            if let Ok(_handle) = self.room.keep() {
                // What refuses it is told at its turn.
                let _ = self.timed(id, || entry.open(None));
            }
        }
    }
}

fn small(entry: &Entry) -> bool {
    !entry.source.is_dir() && entry.link.is_none() && entry.size() <= LARGEST
}

/// Runs `work` while the sources are opened ahead: no helper outlives it.
pub(super) fn alongside<T>(ahead: Option<&Ahead<'_>>, work: impl FnOnce() -> T) -> T {
    struct End<'a>(&'a Ahead<'a>);
    impl Drop for End<'_> {
        fn drop(&mut self) {
            self.0.progress().ended = true;
            self.0.moved.notify_all();
        }
    }
    let Some(ahead) = ahead else {
        return work();
    };
    std::thread::scope(|scope| {
        let _end = End(ahead);
        for _ in 0..HELPERS {
            let helper = std::thread::Builder::new().name("archive-source".into());
            // Without a thread, the sources only wait for their turn.
            if helper.spawn_scoped(scope, || ahead.help()).is_err() {
                break;
            }
        }
        work()
    })
}

#[cfg(all(test, target_os = "windows"))]
#[path = "sources_ahead/tests/turns.rs"]
mod tests;
