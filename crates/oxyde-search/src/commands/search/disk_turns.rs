//! Paces content reads on each physical disk, for every search at once.
use crate::utils::hardware::{get_physical_disk_id, is_internal_ssd};
use std::{
    collections::{BTreeMap, VecDeque},
    path::{Path, PathBuf},
    sync::{Condvar, Mutex, MutexGuard, OnceLock, PoisonError},
    time::Duration,
};

/// Files read at once on one disk, all searches together, and content threads of one search.
pub(in crate::commands) const MAX_READERS: usize = 8;

/// Longest wait before the cancellation is checked again.
pub(super) const CANCELLATION_CHECK: Duration = Duration::from_millis(10);

static ADMISSION: Admission = Admission::new();

/// What a read needs before it starts, granted all at once: a request that waits holds
/// nothing, so that no two reads can wait for each other.
#[derive(Clone, Copy)]
struct Request {
    disk: Disk,
    /// One Office document at a time for the whole application: each starts a confined
    /// worker, whose own admission counts its wait against the time allowed for the document.
    office: bool,
}

#[derive(Default)]
struct Readers {
    count: usize,
    alone: bool,
}

struct State {
    disks: BTreeMap<u64, Readers>,
    office: bool,
    /// Oldest first.
    waiting: VecDeque<(u64, Request)>,
    /// Numbers of the requests granted, until their thread notices.
    granted: Vec<u64>,
    next: u64,
}

struct Admission {
    state: Mutex<State>,
    changed: Condvar,
}

/// Held while reading.
struct Turn<'a>(&'a Admission, Request);

impl State {
    /// Grants every request that can start. First come, first served on each disk; an Office
    /// document whose disk is busy leaves the permit to the documents of the other disks.
    fn grant(&mut self) {
        // Disks whose next turn belongs to an older request.
        let mut reserved = Vec::new();
        // A shared turn kept for the next document while another one is being read.
        let mut kept = None;
        let mut next_document = true;
        let mut index = 0;
        while let Some(&(number, request)) = self.waiting.get(index) {
            let disk = request.disk;
            let (count, alone) = self
                .disks
                .get(&disk.number)
                .map_or((0, false), |readers| (readers.count, readers.alone));
            let count = count + usize::from(kept == Some(disk.number));
            let disk_ready = !reserved.contains(&disk.number)
                && if disk.several {
                    !alone && count < MAX_READERS
                } else {
                    count == 0
                };
            if disk_ready && !(request.office && self.office) {
                let readers = self.disks.entry(disk.number).or_default();
                readers.count += 1;
                readers.alone = !disk.several;
                self.office |= request.office;
                self.waiting.remove(index);
                self.granted.push(number);
                continue;
            }
            // A document that would wait for the permit anyway delays nobody, except the
            // next to get it: its disk is ready for it when the permit comes back. Those
            // before it wait for their disks, which may be stalled.
            if !request.office || !self.office || next_document {
                if disk_ready && disk.several {
                    kept = Some(disk.number);
                } else {
                    reserved.push(disk.number);
                }
            }
            next_document &= !(request.office && disk_ready);
            index += 1;
        }
    }
}

impl Admission {
    const fn new() -> Self {
        Self {
            state: Mutex::new(State {
                disks: BTreeMap::new(),
                office: false,
                waiting: VecDeque::new(),
                granted: Vec::new(),
                next: 0,
            }),
            changed: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for a turn, `None` once cancelled.
    fn take(&self, request: Request, cancelled: &dyn Fn() -> bool) -> Option<Turn<'_>> {
        if cancelled() {
            return None;
        }
        let mut state = self.state();
        let number = state.next;
        state.next += 1;
        state.waiting.push_back((number, request));
        // Older requests cannot start any sooner: only this one may be granted here.
        state.grant();
        loop {
            if let Some(index) = state.granted.iter().position(|&granted| granted == number) {
                state.granted.swap_remove(index);
                return Some(Turn(self, request));
            }
            if cancelled() {
                state.waiting.retain(|&(waiting, _)| waiting != number);
                // What it reserved goes to the others.
                state.grant();
                self.changed.notify_all();
                return None;
            }
            state = self
                .changed
                .wait_timeout(state, CANCELLATION_CHECK)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }
}

impl Drop for Turn<'_> {
    fn drop(&mut self) {
        let Request { disk, office } = self.1;
        let mut state = self.0.state();
        if let Some(readers) = state.disks.get_mut(&disk.number) {
            readers.count -= 1;
            readers.alone = false;
            if readers.count == 0 {
                state.disks.remove(&disk.number);
            }
        }
        state.office &= !office;
        state.grant();
        let granted = !state.granted.is_empty();
        drop(state);
        if granted {
            self.0.changed.notify_all();
        }
    }
}

/// Reads with a turn of `disk`, and the Office permit for a document; `None` once cancelled.
pub(super) fn with_turn<T>(
    disk: Disk,
    office: bool,
    cancelled: &dyn Fn() -> bool,
    read: impl FnOnce() -> T,
) -> Option<T> {
    let _turn = ADMISSION.take(Request { disk, office }, cancelled)?;
    // The search may have ended while the turn was coming.
    (!cancelled()).then(read)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct Disk {
    number: u64,
    /// Whether it takes several readers together.
    several: bool,
}

#[cfg(feature = "test-support")]
static INTERNAL_DISKS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Every later search of the process takes its files for those of an internal solid-state
/// disk, so that tests read several at once wherever their folder is.
#[cfg(feature = "test-support")]
#[doc(hidden)]
pub fn search_as_on_an_internal_ssd_for_tests() {
    INTERNAL_DISKS.store(true, std::sync::atomic::Ordering::Relaxed);
}

/// What one search knows of the disks it reads.
pub(in crate::commands) struct Disks {
    /// The searched folder, and where it really is: the walk enters it through a link, the
    /// ones below are not followed.
    root: PathBuf,
    real_root: PathBuf,
    /// The number of the disk holding a path, 0 when unknown.
    number: fn(&Path) -> u64,
    internal: fn(&Path) -> bool,
    root_disk: OnceLock<Disk>,
    /// The last folder asked for and its disk. Files come folder by folder: without it,
    /// every thread would query the system for the same new folder at the same time.
    folder: Mutex<Option<(PathBuf, Disk)>>,
}

impl Disks {
    pub(in crate::commands) fn new(root: &Path) -> Self {
        #[cfg(feature = "test-support")]
        if INTERNAL_DISKS.load(std::sync::atomic::Ordering::Relaxed) {
            return Self::with(root, |_| 1 << 41, |_| true);
        }
        Self::with(root, get_physical_disk_id, is_internal_ssd)
    }

    pub(in crate::commands) fn with(
        root: &Path,
        number: fn(&Path) -> u64,
        internal: fn(&Path) -> bool,
    ) -> Self {
        Self {
            root: root.to_path_buf(),
            real_root: std::fs::canonicalize(root).unwrap_or_else(|_| root.to_path_buf()),
            number,
            internal,
            root_disk: OnceLock::new(),
            folder: Mutex::default(),
        }
    }

    /// Several files at once only on an internal solid-state disk: a hard disk, a network
    /// share, a removable drive or an unknown medium reads one file at a time.
    pub(in crate::commands) fn reads_several(&self) -> bool {
        self.disk_of_root().several
    }

    /// The disk of the searched folder, asked for once: its volume holds most files, and the
    /// system takes longer to tell the disk of a folder than to read a small file.
    pub(super) fn disk_of_root(&self) -> Disk {
        *self
            .root_disk
            .get_or_init(|| self.disk_of_target(&self.real_root))
    }

    /// The same for a folder of the walk, which may be on another disk than the searched one.
    pub(in crate::commands) fn folder_takes_several(&self, folder: &Path) -> bool {
        self.disk_of_target(&self.real(folder)).several
    }

    /// Where a path of the walk really is.
    fn real(&self, path: &Path) -> PathBuf {
        path.strip_prefix(&self.root)
            .map_or_else(|_| path.to_path_buf(), |below| self.real_root.join(below))
    }

    /// The disk of a path without links, as `canonicalize` returns them.
    pub(super) fn disk_of_target(&self, target: &Path) -> Disk {
        let number = (self.number)(target);
        // Asked for each path: a volume on several disks has the number of one of them, which
        // another volume may hold alone. 0 stands for every unknown disk.
        let several = number != 0 && (self.internal)(target);
        Disk { number, several }
    }

    /// The disk of a file of the walk that is not a link: the files of a folder share it.
    /// Held during the query, so that the threads waiting for the same folder share it.
    pub(super) fn disk_of_file(&self, path: &Path) -> Disk {
        let mut last = self.folder.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some((folder, disk)) = &*last {
            if path.parent() == Some(folder) {
                return *disk;
            }
        }
        let disk = self.disk_of_target(&self.real(path));
        *last = path.parent().map(|folder| (folder.to_path_buf(), disk));
        disk
    }
}

#[cfg(test)]
#[path = "tests/disk_turns.rs"]
mod tests;
