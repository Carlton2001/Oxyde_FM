//! Transfers and deletions on phones and cameras, whose files no path of the system
//! opens: the engine reads and writes them through `PortableSession`, one request at a
//! time, on the thread of the operation. Every copy is read back and compared, as those
//! between folders are.
mod asking;
mod conflicts;
mod inside;
mod names;
mod receive;
mod remove;
mod send;

pub(crate) use conflicts::check_conflicts;
pub(crate) use names::local;

use super::decisions::Decisions;
use super::{FileOperation, FileOperationManager, OpStatus};
use crate::models::error::{COPY_DIFFERS_FROM_SOURCE, MOVED_COPY_GONE, PORTABLE_DEVICE_GONE};
use crate::models::{ConflictAction, FileEntry};
use crate::platform::PortableSession;
use crate::systems::copy_stages::{CopyStage, CopyStages, Scope};
use crate::systems::given_names::{GivenNames, Reason};
use crate::utils::portable_path;
use std::cell::Cell;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// What the user decided for the items whose name is taken, by source path.
type Resolutions = Option<HashMap<String, ConflictAction>>;

/// Whether `path` lies on a phone or a camera reached through its own protocol.
pub(crate) fn is_portable(path: &Path) -> bool {
    path.to_str().is_some_and(|path| {
        cfg!(test) && portable_path::segments(path).is_some()
            || crate::platform::platform().is_portable_path(path)
    })
}

/// Whether a transfer reads or writes a device.
pub(crate) fn reaches(sources: &[PathBuf], destination: &Path) -> bool {
    is_portable(destination) || sources.iter().any(|source| is_portable(source))
}

/// A path of a device, which is always text.
fn text(path: &Path) -> &str {
    path.to_str().unwrap_or_default()
}

pub(crate) fn open(path: &str) -> io::Result<Box<dyn PortableSession>> {
    #[cfg(test)]
    if let Some(device) = fake::installed() {
        return Ok(Box::new(device));
    }
    crate::platform::platform().portable_session(path)
}

/// The devices an operation reaches, each opened once.
#[derive(Default)]
pub(super) struct Devices(Vec<(String, Box<dyn PortableSession>)>);

impl Devices {
    fn holding(&mut self, path: &str) -> io::Result<&mut dyn PortableSession> {
        let known = self
            .0
            .iter()
            .position(|(root, _)| portable_path::is_within(path, root));
        let index = match known {
            Some(index) => index,
            None => {
                let device = portable_path::segments(path)
                    .and_then(|names| names.into_iter().next())
                    .ok_or(io::ErrorKind::NotFound)?;
                self.0.push((portable_path::root(&device), open(path)?));
                self.0.len() - 1
            }
        };
        Ok(self.0[index].1.as_mut())
    }

    pub(super) fn entry(&mut self, path: &str) -> io::Result<Option<FileEntry>> {
        match self.holding(path)?.entry(path) {
            Ok(entry) => Ok(Some(entry)),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// A free name of `names` for the item that would have gone to `wanted` on a device.
    fn give(
        &mut self,
        names: &GivenNames,
        wanted: &str,
        is_directory: bool,
        reason: Reason,
    ) -> io::Result<String> {
        let mut taken = |path: &Path| Ok(self.entry(text(path))?.is_some());
        let given = names.give(Path::new(wanted), is_directory, reason, &mut taken)?;
        Ok(text(&given).to_owned())
    }

    /// Whether the device holding `path` shows any file. Plugged in, a phone waits for its
    /// user to allow it: an Android then shows no storage, an iPhone an empty one.
    fn show_files(&mut self, path: &str) -> io::Result<bool> {
        let never = AtomicBool::new(false);
        let device = portable_path::segments(path).and_then(|names| names.into_iter().next());
        let root = portable_path::root(&device.ok_or(io::ErrorKind::NotFound)?);
        let session = self.holding(path)?;
        for storage in session.list(&root, &never)? {
            if !session.list(&storage.path, &never)?.is_empty() {
                return Ok(true);
            }
        }
        Ok(false)
    }
}

pub(super) fn shows_files(path: &Path) -> bool {
    Devices::default()
        .show_files(text(path))
        .unwrap_or_else(|error| {
            log::warn!("Device not reached again: {error}");
            false
        })
}

fn same_device(left: &str, right: &str) -> bool {
    let device = |path| portable_path::segments(path).and_then(|names| names.into_iter().next());
    match (device(left), device(right)) {
        (Some(left), Some(right)) => portable_path::same(&left, &right),
        _ => false,
    }
}

/// How many times a file is asked for when its destination keeps the device waiting.
const SLOW_TRIES: usize = 3;

/// An operation under way, as its steps see it.
struct Run {
    op: Arc<Mutex<FileOperation>>,
    cancel: Arc<AtomicBool>,
    examined: Arc<AtomicUsize>,
    stages: Arc<CopyStages>,
    /// The pauses waited out so far, and how many when a copy was last read back on a device.
    waits: Cell<usize>,
    copy_read: Cell<usize>,
    _scope: Scope,
}

impl Run {
    fn new(op: &Arc<Mutex<FileOperation>>) -> Self {
        let (cancel, examined, stages) = {
            let locked = op.lock().unwrap();
            (
                locked.cancel_flag.clone(),
                locked.examined.clone(),
                locked.copy_stages.clone(),
            )
        };
        Self {
            op: op.clone(),
            cancel,
            examined,
            _scope: Scope::enter(Some(stages.clone())),
            stages,
            waits: Cell::new(0),
            copy_read: Cell::new(0),
        }
    }

    /// Waits for the end of a pause, stops on cancellation.
    fn checkpoint(&self) -> io::Result<()> {
        let waited = FileOperationManager::waited_checkpoint(&self.op).map_err(|error| {
            if self.cancel.load(Ordering::Relaxed) {
                io::Error::new(io::ErrorKind::Interrupted, error)
            } else {
                io::Error::other(error)
            }
        })?;
        self.waits.set(self.waits.get() + usize::from(waited));
        Ok(())
    }

    /// Reads the file `path` of `device`. `take` is given its pieces, or None to begin again:
    /// a pause gives up a transfer in one piece, since an iPhone breaks one that waits for
    /// five seconds, and shows nothing of itself meanwhile. So does a destination as slow.
    fn read(
        &self,
        device: &mut dyn PortableSession,
        path: &str,
        take: &mut dyn FnMut(Option<&[u8]>) -> io::Result<()>,
    ) -> io::Result<()> {
        let pause = self.op.lock().unwrap().pause_flag.clone();
        let mut slow = 0;
        loop {
            let mut paused = false;
            let read = device.read(path, &mut |bytes| {
                paused = !bytes.is_empty() && pause.load(Ordering::Relaxed);
                if paused {
                    return Err(io::ErrorKind::WouldBlock.into());
                }
                self.checkpoint()?;
                take(Some(bytes))
            });
            match read {
                Err(error) if error.kind() == io::ErrorKind::WouldBlock => {
                    slow += usize::from(!paused);
                    if slow == SLOW_TRIES {
                        return Err(io::ErrorKind::TimedOut.into());
                    }
                    self.checkpoint()?;
                    take(None)?;
                }
                read => return read,
            }
        }
    }

    /// One more item was found while looking for all there is to do.
    fn found(&self) {
        self.examined.fetch_add(1, Ordering::Relaxed);
    }

    fn advance(&self, bytes: u64) {
        FileOperationManager::archive_progress(&self.op, bytes);
    }

    /// More work is known: `bytes` in `files`, and those read back.
    fn planned(&self, files: usize, bytes: u64, verified: u64) {
        let mut locked = self.op.lock().unwrap();
        locked.total_files += files;
        locked.total_bytes += bytes;
        locked.verification_total += verified;
        locked.status = if locked.pause_flag.load(Ordering::Relaxed) {
            OpStatus::Paused
        } else {
            OpStatus::Running
        };
    }

    fn started(&self, source: &Path) {
        let mut locked = self.op.lock().unwrap();
        locked.item_started(source);
        locked.current_file = Some(source.to_string_lossy().into_owned());
    }

    fn file_done(&self, source: &Path) {
        let mut locked = self.op.lock().unwrap();
        locked.item_done(source);
        locked.processed_files += 1;
    }

    /// Reads `path` on the device and compares it with what was copied. How many pauses came
    /// before what it read.
    fn read_back(
        &self,
        device: &mut dyn PortableSession,
        path: &str,
        expected: &str,
        stage: CopyStage,
    ) -> io::Result<usize> {
        let _reading = self.stages.enter(stage);
        let (mut hasher, mut verified) = (blake3::Hasher::new(), 0);
        let mut waits = self.waits.get();
        self.read(device, path, &mut |piece| {
            match piece {
                Some(bytes) => {
                    hasher.update(bytes);
                    verified += bytes.len() as u64;
                    self.stages.add_verified(bytes.len() as u64);
                }
                None => {
                    hasher.reset();
                    waits = self.waits.get();
                    self.stages.remove_verified(std::mem::take(&mut verified));
                }
            }
            Ok(())
        })?;
        if hasher.finalize().to_hex().as_str() != expected {
            return Err(io::Error::other(COPY_DIFFERS_FROM_SOURCE));
        }
        if stage == CopyStage::Verifying {
            self.copy_read.set(waits);
        }
        Ok(waits)
    }

    /// Reads the source of a moved file back by `source`, which tells the pauses before what it
    /// read, until no pause came since. A `copy` on a device, where nothing can be held, is then
    /// read again too: it may have been removed or replaced meanwhile.
    fn proved(
        &self,
        devices: &mut Devices,
        copy: Option<(&str, &str)>,
        source: &mut dyn FnMut(&mut Devices) -> io::Result<usize>,
    ) -> io::Result<()> {
        let before = self.stages.verified();
        let mut source_read = None;
        loop {
            if let Some((path, hash)) = copy.filter(|_| self.copy_read.get() != self.waits.get()) {
                let verified = self.stages.verified();
                let read = devices
                    .holding(path)
                    .and_then(|device| self.read_back(device, path, hash, CopyStage::Verifying));
                self.verified_again(verified);
                if let Err(error) = read {
                    let untold = [io::ErrorKind::Interrupted, io::ErrorKind::NotConnected];
                    if untold.contains(&error.kind()) {
                        return Err(error);
                    }
                    log::warn!("{path:?} no longer reads as its source: {error}");
                    return Err(io::Error::other(MOVED_COPY_GONE));
                }
            }
            if source_read != Some(self.waits.get()) {
                let counted = self.stages.verified();
                source_read = Some(source(devices)?);
                // Counted once, however many times it is read.
                if self.stages.verified() > counted {
                    self.stages.remove_verified(counted.saturating_sub(before));
                }
            }
            self.checkpoint()?;
            let waits = self.waits.get();
            if source_read == Some(waits) && (copy.is_none() || self.copy_read.get() == waits) {
                return Ok(());
            }
        }
    }

    /// Goes back to `before` bytes read back: what they were of is done again.
    fn verified_again(&self, before: u64) {
        let since = self.stages.verified().saturating_sub(before);
        self.stages.remove_verified(since);
    }

    /// Removes a moved file from the device once it still reads as the copy that stays: `copy`
    /// on a device, or the one `there` finds at its destination.
    fn remove_moved(
        &self,
        devices: &mut Devices,
        path: &str,
        expected: &str,
        copy: Option<&str>,
        there: &dyn Fn() -> io::Result<()>,
    ) -> io::Result<()> {
        self.proved(devices, copy.map(|copy| (copy, expected)), &mut |devices| {
            let device = devices.holding(path)?;
            self.read_back(device, path, expected, CopyStage::VerifyingSource)
        })?;
        there()?;
        let _removing = self.stages.enter(CopyStage::RemovingSource);
        devices.holding(path)?.remove(path)
    }

    /// Removes the folders a move emptied, the deepest first: one that still holds a file
    /// skipped or added meanwhile stays.
    fn remove_emptied(&self, devices: &mut Devices, folders: &[String]) -> io::Result<()> {
        let _removing = self.stages.enter(CopyStage::RemovingSource);
        for folder in folders.iter().rev() {
            self.checkpoint()?;
            let device = devices.holding(folder)?;
            if !device.list(folder, &self.cancel)?.is_empty() {
                continue;
            }
            match device.remove(folder) {
                Ok(()) => self
                    .op
                    .lock()
                    .unwrap()
                    .item_directory_removed(Path::new(folder)),
                Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// The detail an operation ends with, which the interface translates.
fn failure(error: io::Error, what: impl FnOnce() -> String) -> String {
    match error.kind() {
        io::ErrorKind::PermissionDenied => "error_access_denied".into(),
        io::ErrorKind::StorageFull => "error_disk_full".into(),
        io::ErrorKind::NotConnected => {
            log::warn!("Portable device lost: {error}");
            PORTABLE_DEVICE_GONE.into()
        }
        io::ErrorKind::Interrupted => error.to_string(),
        _ => format!("{}: {error}", what()),
    }
}

/// Where an item called `name` goes on a device: into `folder`, from `target`, when it is of a
/// folder transferred earlier.
fn place(target: &str, folder: Option<&PathBuf>, name: &str) -> String {
    let above = folder.into_iter().flat_map(|folder| folder.components());
    let folder = above.fold(target.to_owned(), |path, name| {
        portable_path::child(&path, &name.as_os_str().to_string_lossy())
    });
    portable_path::child(&folder, name)
}

/// The folders `source` was in when it was left out, with their place on the device, none of
/// which `folders` holds yet.
fn above(
    source: &Path,
    destination: &str,
    folder: Option<&PathBuf>,
    folders: &[(PathBuf, String)],
) -> Vec<(PathBuf, String)> {
    let Some(folder) = folder else {
        return Vec::new();
    };
    super::retry::moved_folders(source, Path::new(destination), folder)
        .into_iter()
        .map(|(source, place)| (source, text(&place).to_owned()))
        .filter(|(source, _)| folders.iter().all(|(known, _)| known != source))
        .collect()
}

fn copying(source: &Path, destination: &Path) -> impl FnOnce() -> String {
    let (source, destination) = (source.to_path_buf(), destination.to_path_buf());
    move || format!("Cannot copy {source:?} to {destination:?}")
}

/// Copies or moves `sources` when one of them or `destination` lies on a device.
pub(super) fn transfer(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: &Path,
    is_move: bool,
    resolutions: Resolutions,
    trash_entries: &[crate::platform::TrashTransferEntry],
) -> Result<(), String> {
    let run = Run::new(op);
    let retried = op.lock().unwrap().retried();
    let decisions = Decisions::new(resolutions.as_ref(), retried);
    let (from_devices, from_disk): (Vec<_>, Vec<_>) =
        sources.into_iter().partition(|source| is_portable(source));
    if !is_portable(destination) {
        return receive::run(&run, from_devices, destination, is_move, &decisions);
    }
    // Searches may gather files of the computer and of the phone in one selection.
    let mut devices = Devices::default();
    if !from_devices.is_empty() {
        inside::run(
            &run,
            &mut devices,
            from_devices,
            destination,
            is_move,
            &decisions,
        )?;
    }
    if from_disk.is_empty() {
        return Ok(());
    }
    send::run(
        &run,
        &mut devices,
        from_disk,
        destination,
        is_move,
        &decisions,
        trash_entries,
    )
}

pub(super) use remove::remove;

#[cfg(test)]
#[path = "portable/tests/fake.rs"]
pub(crate) mod fake;

#[cfg(test)]
#[path = "portable/tests/transfers.rs"]
mod transfer_tests;

#[cfg(test)]
#[path = "portable/tests/asked.rs"]
mod asked_tests;
#[cfg(test)]
#[path = "portable/tests/kept_both.rs"]
mod kept_both_tests;
