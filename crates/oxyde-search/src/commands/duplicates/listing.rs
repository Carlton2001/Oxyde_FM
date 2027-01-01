//! The files a duplicate search may compare, as their folders list them.
use super::{
    results::milliseconds,
    scope::Scope,
    turns::{Turn, Turns},
    Member,
};
use crate::commands::search::disk_turns::{Disks, MAX_READERS};
use crate::models::file_entry::{is_cloud_placeholder, unix_mode, FileEntry, FileStamp};
use crate::utils::{path_text, visibility::DirectoryAttributes};
use std::{
    cell::LazyCell,
    ffi::OsStr,
    fs::Metadata,
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Condvar, Mutex, MutexGuard, PoisonError,
    },
    thread,
    time::SystemTime,
};

struct Folder {
    path: PathBuf,
    /// `None` where the system does not tell: its walks then enter no other volume.
    device: Option<u64>,
    /// Whether its disk takes several readers of folders.
    several: bool,
    /// For the contents of its files.
    turn: Turn,
}

/// What a search without content comparison shows of a file, kept for each file met: the
/// metadata themselves would take twice as much.
struct Details {
    size: u64,
    modified: Option<SystemTime>,
    created: Option<SystemTime>,
    mode: Option<u32>,
    hidden: bool,
    system: bool,
    cloud_placeholder: bool,
}

/// A file as its folder lists it, which costs no opening on Windows. The size and the date
/// may be late there: NTFS writes them under the one name a file is written through, once it
/// is closed. No content is compared on the strength of them.
pub(super) struct ListedFile {
    folder: Arc<Folder>,
    name: Box<OsStr>,
    details: Details,
}

impl Details {
    fn of(metadata: &Metadata, name: &str) -> Self {
        let (hidden, system, _) = crate::platform::platform().file_attributes(metadata, name);
        Self {
            size: metadata.len(),
            modified: metadata.modified().ok(),
            created: metadata.created().ok(),
            mode: unix_mode(metadata),
            hidden,
            system,
            cloud_placeholder: is_cloud_placeholder(metadata),
        }
    }
}

impl ListedFile {
    pub(super) fn path(&self) -> PathBuf {
        self.folder.path.join(&*self.name)
    }

    pub(super) fn name(&self) -> &OsStr {
        &self.name
    }

    pub(super) fn size(&self) -> u64 {
        self.details.size
    }

    /// Whether reading it would download it. Windows tells some of these files only in the
    /// listing of their folder.
    pub(super) fn is_online_only(&self) -> bool {
        self.details.cloud_placeholder
    }
}

impl Member for &ListedFile {
    /// The same entry as `file_entry_from_metadata` makes. The file is not asked again: the
    /// walk has just ended, and nothing was read of it since.
    fn entry(&self) -> Option<FileEntry> {
        let details = &self.details;
        let created = details
            .created
            .and_then(|date| date.duration_since(SystemTime::UNIX_EPOCH).ok());
        Some(FileEntry {
            name: self.name.to_string_lossy().into_owned(),
            path: path_text::encode(&self.path()),
            size: details.size,
            modified: milliseconds(details.modified),
            created: created.and_then(|elapsed| elapsed.as_millis().try_into().ok()),
            content_stamp: details.modified.map(|modified| FileStamp {
                length: details.size,
                modified,
            }),
            mode: details.mode,
            is_hidden: details.hidden,
            is_system: details.system,
            is_cloud_placeholder: details.cloud_placeholder,
            ..FileEntry::default()
        })
    }

    fn entry_turn(&self) -> Option<&Turn> {
        None
    }

    fn turn(&self) -> &Turn {
        &self.folder.turn
    }

    fn path(&self) -> PathBuf {
        ListedFile::path(self)
    }
}

/// The folders a walk has still to read. Files are kept in no order, unlike those of the
/// other searches: no thread waits for the folder of another one.
#[derive(Default)]
struct Left {
    shared: Vec<Folder>,
    /// On the disks that take one reader, the calling thread.
    alone: Vec<Folder>,
    /// Folders being read, which may hold others.
    reading: usize,
    /// Cancelled, or a thread panicked: what is left will not be read.
    over: bool,
}

struct Walk<'a> {
    disks: &'a Disks,
    turns: &'a Turns,
    scope: Scope,
    cancel: &'a AtomicBool,
    count: &'a (dyn Fn() + Sync),
    left: Mutex<Left>,
    /// A folder was left to read, none is being read any more, or the walk is over.
    changed: Condvar,
}

/// Ends the reading of a folder, a panic included: nobody then waits for what it held.
struct Reading<'a>(&'a Walk<'a>);

impl Drop for Reading<'_> {
    fn drop(&mut self) {
        let mut left = self.0.left();
        left.reading -= 1;
        left.over |= thread::panicking();
        if left.reading == 0 || left.over {
            self.0.changed.notify_all();
        }
    }
}

impl Walk<'_> {
    fn left(&self) -> MutexGuard<'_, Left> {
        self.left.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Reads folders until none is left, and returns their files.
    fn work(&self, calling: bool) -> Vec<ListedFile> {
        let mut files = Vec::new();
        while let Some(folder) = self.next(calling) {
            let _reading = Reading(self);
            let folder = Arc::new(folder);
            if let Err(error) = self.read(&folder, &mut files) {
                log::debug!("Duplicate search leaves out {:?}: {error}", folder.path);
            }
        }
        files
    }

    fn next(&self, calling: bool) -> Option<Folder> {
        let mut left = self.left();
        loop {
            if self.cancel.load(Ordering::Relaxed) {
                left.over = true;
                self.changed.notify_all();
            }
            if left.over {
                return None;
            }
            let alone = if calling { left.alone.pop() } else { None };
            if let Some(folder) = alone.or_else(|| left.shared.pop()) {
                left.reading += 1;
                return Some(folder);
            }
            if left.reading == 0 && left.alone.is_empty() {
                return None;
            }
            left = self
                .changed
                .wait(left)
                .unwrap_or_else(PoisonError::into_inner);
        }
    }

    fn read(&self, folder: &Arc<Folder>, files: &mut Vec<ListedFile>) -> io::Result<()> {
        let attributes = LazyCell::new(|| DirectoryAttributes::load(&folder.path));
        for entry in std::fs::read_dir(&folder.path)? {
            // A folder that fails halfway gives what it could: it may fail for ever.
            let entry = entry?;
            if self.cancel.load(Ordering::Relaxed) {
                break;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            // Neither a link nor a device.
            if !kind.is_dir() && !kind.is_file() {
                continue;
            }
            if kind.is_dir() && !self.scope.enters(&entry.path()) {
                continue;
            }
            // From the listing on Windows, a system call elsewhere.
            let metadata = entry.metadata();
            let name = entry.file_name();
            let shown = |metadata: &Metadata| {
                self.scope
                    .shows(&attributes, metadata, &name.to_string_lossy())
            };
            if kind.is_dir() {
                if metadata.as_ref().map_or(true, shown) {
                    self.leave(self.inside(folder, entry.path(), metadata.ok().as_ref()));
                }
            } else if let Some(metadata) = metadata.ok().filter(shown) {
                files.push(ListedFile {
                    details: Details::of(&metadata, &name.to_string_lossy()),
                    folder: folder.clone(),
                    name: name.into(),
                });
                (self.count)();
            }
        }
        Ok(())
    }

    /// The folder at `path`, met in `parent`.
    fn inside(&self, parent: &Folder, path: PathBuf, metadata: Option<&Metadata>) -> Folder {
        let device = metadata.map_or(parent.device, device);
        let (several, turn) = if device == parent.device {
            (parent.several, parent.turn.clone())
        } else {
            (self.disks.folder_takes_several(&path), self.turns.of(&path))
        };
        Folder {
            path,
            device,
            several,
            turn,
        }
    }

    /// Leaves a folder to the threads its disk allows.
    fn leave(&self, folder: Folder) {
        let mut left = self.left();
        if folder.several {
            left.shared.push(folder);
            self.changed.notify_one();
        } else {
            left.alone.push(folder);
            self.changed.notify_all();
        }
    }
}

/// The device holding a file. Windows tells none: a folder where a volume is mounted is a
/// link there.
fn device(metadata: &Metadata) -> Option<u64> {
    #[cfg(unix)]
    return Some(std::os::unix::fs::MetadataExt::dev(metadata));
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

/// The files under `root` the search may compare, links not followed; `count` is told of each.
/// Those met so far once cancelled. An internal solid-state disk is read by several threads,
/// any other by this one alone.
pub(super) fn list_files(
    root: &Path,
    disks: &Disks,
    turns: &Turns,
    scope: Scope,
    cancel: &AtomicBool,
    count: &(dyn Fn() + Sync),
) -> Vec<ListedFile> {
    let walk = Walk {
        disks,
        turns,
        scope,
        cancel,
        count,
        left: Mutex::default(),
        changed: Condvar::new(),
    };
    let several = disks.reads_several();
    walk.leave(Folder {
        path: root.to_path_buf(),
        device: std::fs::metadata(root).ok().as_ref().and_then(device),
        several,
        turn: turns.of(root),
    });
    let threads = thread::available_parallelism().map_or(1, usize::from);
    let others = if several {
        threads.min(MAX_READERS) - 1
    } else {
        0
    };
    thread::scope(|scope| {
        let others: Vec<_> = (0..others)
            .map(|_| scope.spawn(|| walk.work(false)))
            .collect();
        let mut files = walk.work(true);
        for other in others {
            match other.join() {
                Ok(mut more) => files.append(&mut more),
                Err(panic) => std::panic::resume_unwind(panic),
            }
        }
        files
    })
}

#[cfg(test)]
#[path = "tests/listing.rs"]
mod tests;
