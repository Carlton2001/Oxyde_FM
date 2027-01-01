//! A note per file being written (`copy_output::Output`), kept beside the
//! configuration until the file is kept or cleaned, so a process ended during an
//! operation (crash, kill, closing mid-copy) does not leave its partial output behind
//! for good: the next start removes the files whose notes no live process still holds.
//!
//! Each note stays locked by its owner; a note that can be locked again belongs to
//! an ended process. A note whose file was kept is emptied rather than removed and
//! serves the thread's next file: creating and removing a note per file cost about as
//! much as copying a small file. An empty note proves nothing and recovery removes it. A file is removed only when it is still the one created (same
//! identity and creation date); anything else stays, as an in-session cleanup does.
//! Notes of the staging folders earlier versions wrote are still recovered: a folder
//! goes only when it is still the one created (same identity, same `.pin` marker),
//! and only its `output` and marker.
//! A private folder of Oxyde (`private_folder`) goes with all it holds, without a word: nothing
//! in it was ever the user's.
use crate::platform::{platform, FileIdentity};
use std::fs::File;
use std::io::{self, Read, Seek, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

#[cfg(test)]
#[path = "staging_journal/tests/recovery.rs"]
mod tests;

/// Off until the application turns it on: tests and tools write no notes.
static ENABLED: AtomicBool = AtomicBool::new(false);

const FOLDER: &str = "interrupted";
const PREFIX: &str = ".oxyde-";
/// Emptied notes a thread keeps locked for its next files, once the disk has them empty: a
/// file being written rarely overlaps more than one other on the same thread.
const SPARE_NOTES: usize = 4;

/// An emptied note, still locked, removed when its thread ends.
struct Spare {
    lock: Option<File>,
    path: PathBuf,
    /// Whether the disk may still have what it held.
    unsettled: bool,
}

impl Drop for Spare {
    fn drop(&mut self) {
        drop(self.lock.take());
        let _ = std::fs::remove_file(&self.path);
    }
}

thread_local! {
    static SPARES: std::cell::RefCell<Vec<Spare>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// An emptied note of `folder` this thread holds, if any.
fn take_spare(folder: &Path) -> Option<(File, PathBuf)> {
    SPARES
        .try_with(|spares| {
            let mut spares = spares.borrow_mut();
            let index = spares
                .iter()
                .position(|spare| spare.path.parent() == Some(folder))?;
            let mut spare = spares.swap_remove(index);
            let lock = spare.lock.take().expect("spare note is held");
            Some((lock, std::mem::take(&mut spare.path)))
        })
        .ok()
        .flatten()
}

/// Keeps an emptied note for this thread's next file. All of them, until `settle_spares`: one
/// removed before would leave on the disk, after a power cut, the name of a whole file.
fn keep_spare(lock: &mut Option<File>, path: &Path) -> bool {
    SPARES
        .try_with(|spares| {
            spares.borrow_mut().push(Spare {
                lock: lock.take(),
                path: path.to_path_buf(),
                unsettled: true,
            });
        })
        .is_ok()
}

/// Waits until the disk has the notes this thread emptied, before the sources of their files
/// are removed from another volume, whose log is not ordered with that of the notes.
pub(crate) fn settle_spares() -> io::Result<()> {
    SPARES.with(|spares| {
        let mut spares = spares.borrow_mut();
        for spare in spares.iter_mut().filter(|spare| spare.unsettled) {
            if let Some(lock) = &spare.lock {
                lock.sync_all()?;
            }
            spare.unsettled = false;
        }
        spares.truncate(SPARE_NOTES);
        Ok(())
    })
}

/// Notes the files written from now on in this process.
pub fn enable() {
    ENABLED.store(true, Ordering::Relaxed);
}

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
#[serde(untagged)]
enum Record {
    /// A file written under its own name, or as the temporary of a replacement.
    File {
        #[serde(with = "path_as_text")]
        file: PathBuf,
        identity: FileIdentity,
        /// Absent where the file system keeps no creation date: the identity alone
        /// does not prove the file, whose number a later one may reuse.
        created: Option<SystemTime>,
        /// Its length and modification date when a start first named it, in a folder closed to
        /// the user: from then on it is theirs, and nothing removes it.
        #[serde(default)]
        told: Option<(u64, SystemTime)>,
    },
    /// A staging folder of an earlier version.
    Folder {
        #[serde(with = "path_as_text")]
        path: PathBuf,
        directory: FileIdentity,
        pin: FileIdentity,
    },
    /// A private folder and all it holds.
    Private {
        #[serde(with = "path_as_text")]
        private: PathBuf,
        identity: FileIdentity,
        /// Absent where the file system keeps none: its name is Oxyde's alone.
        created: Option<SystemTime>,
    },
}

/// Those that are not valid Unicode included.
mod path_as_text {
    use crate::utils::path_text::{decode, encode};
    use serde::{Deserialize, Deserializer, Serializer};
    use std::path::{Path, PathBuf};

    pub fn serialize<S: Serializer>(path: &Path, output: S) -> Result<S::Ok, S::Error> {
        output.serialize_str(&encode(path))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(input: D) -> Result<PathBuf, D::Error> {
        String::deserialize(input).map(|text| decode(&text))
    }
}

impl Record {
    fn path(&self) -> &Path {
        match self {
            Self::File { file, .. } => file,
            Self::Folder { path, .. } => path,
            Self::Private { private, .. } => private,
        }
    }
}

/// A written file's note, removed once the file is kept or cleaned.
#[derive(Debug)]
pub(crate) struct Entry {
    lock: Option<File>,
    path: PathBuf,
    /// What the note holds, to rewrite it; none for a note recovery removes.
    record: Option<Record>,
}

impl Entry {
    /// Notes the creation date the file ended with: a native copy applies the source's
    /// date after the note was written, and a note left with the first one would keep
    /// a finished copy after a crash. A rewrite that fails leaves an unreadable note,
    /// which recovery discards without removing the file.
    pub(crate) fn update_created(&mut self, created: Option<SystemTime>) {
        let Some(Record::File { created: noted, .. }) = &mut self.record else {
            return;
        };
        if *noted == created {
            return;
        }
        *noted = created;
        let result = match self.lock.as_mut() {
            Some(lock) => store(lock, self.record.as_ref().expect("noted file")),
            None => return,
        };
        if let Err(error) = result {
            log::warn!("Cannot update output note {}: {error}", self.path.display());
        }
    }
}

impl Entry {
    /// Empties the note, its file being complete, and waits until the disk has it.
    pub(crate) fn settle(&mut self) -> io::Result<()> {
        match &self.lock {
            Some(lock) => lock.set_len(0).and_then(|()| lock.sync_all()),
            None => Ok(()),
        }
    }

    /// Lets the next start find the note: its file stays when this process ends.
    pub(crate) fn leave(self) {
        std::mem::forget(self);
    }
}

impl Drop for Entry {
    fn drop(&mut self) {
        // A note of this process, emptied, serves again; a note recovery read goes.
        if self.record.is_some() {
            if let Some(lock) = self.lock.as_mut() {
                if lock.set_len(0).is_ok() && keep_spare(&mut self.lock, &self.path) {
                    return;
                }
            }
        }
        // Windows refuses to delete a file its own exclusive handle holds.
        drop(self.lock.take());
        if let Err(error) = std::fs::remove_file(&self.path) {
            if error.kind() != io::ErrorKind::NotFound {
                log::warn!("Cannot remove output note {}: {error}", self.path.display());
            }
        }
    }
}

fn folder() -> Option<PathBuf> {
    crate::app_paths::config_dir().map(|config| config.join(FOLDER))
}

/// Notes the file just created at `path` with its identity and creation date; a
/// failure only loses the recovery of this file.
pub(crate) fn record_file(
    path: &Path,
    identity: FileIdentity,
    created: Option<SystemTime>,
) -> Option<Entry> {
    noted(path, |folder| write_file(folder, path, identity, created))
}

/// As `record_file`, for the private folder just created at `path`.
pub(crate) fn record_private(path: &Path) -> Option<Entry> {
    noted(path, |folder| write_private(folder, path))
}

fn noted(path: &Path, write: impl FnOnce(&Path) -> io::Result<Entry>) -> Option<Entry> {
    if !ENABLED.load(Ordering::Relaxed) {
        return None;
    }
    let result = folder()
        .ok_or_else(|| io::Error::other("No configuration folder"))
        .and_then(|folder| write(&folder));
    match result {
        Ok(entry) => Some(entry),
        Err(error) => {
            log::warn!("Cannot note output {}: {error}", path.display());
            None
        }
    }
}

fn write_private(folder: &Path, path: &Path) -> io::Result<Entry> {
    let (_, identity, created) = private_at(path)?;
    let record = Record::Private {
        private: path.to_path_buf(),
        identity,
        created,
    };
    write(folder, &format!("folder-{}", uuid::Uuid::new_v4()), &record)
}

/// The folder at `path`, not a link to one, with what proves it.
fn private_at(path: &Path) -> io::Result<(PathBuf, FileIdentity, Option<SystemTime>)> {
    let parents = super::path_parents::HeldParents::new(path)?;
    let resolved = parents.resolved_path(path)?;
    let directory = platform().track_operation_directory(parents.directory(), &resolved)?;
    let created = directory.metadata()?.created().ok();
    Ok((resolved, platform().file_identity(&directory)?, created))
}

fn write_file(
    folder: &Path,
    path: &Path,
    identity: FileIdentity,
    created: Option<SystemTime>,
) -> io::Result<Entry> {
    let record = Record::File {
        file: path.to_path_buf(),
        identity,
        created,
        told: None,
    };
    write(folder, &format!("file-{}", uuid::Uuid::new_v4()), &record)
}

/// The note of `file`, created at `path`, among those of a test.
#[cfg(test)]
pub(super) fn note_in(notes: &Path, path: &Path, file: &File) -> Entry {
    let identity = platform().file_identity(file).unwrap();
    let created = file.metadata().unwrap().created().ok();
    write_file(notes, path, identity, created).unwrap()
}

/// The note of an earlier version's staging folder.
#[cfg(test)]
fn write_folder(folder: &Path, staging: &Path, directory: &File, pin: &File) -> io::Result<Entry> {
    let name = staging
        .file_name()
        .ok_or_else(|| io::Error::other("Staging has no name"))?;
    let record = Record::Folder {
        path: staging.to_path_buf(),
        directory: platform().file_identity(directory)?,
        pin: platform().file_identity(pin)?,
    };
    // Named after the folder, without its leading dot.
    write(
        folder,
        name.to_string_lossy().trim_start_matches('.'),
        &record,
    )
}

fn write(folder: &Path, name: &str, record: &Record) -> io::Result<Entry> {
    if let Some((lock, path)) = take_spare(folder) {
        let mut entry = Entry {
            lock: Some(lock),
            path,
            record: Some(record.clone()),
        };
        store(entry.lock.as_mut().expect("held note"), record)?;
        return Ok(entry);
    }
    std::fs::create_dir_all(folder)?;
    let path = folder.join(format!("{name}.json"));
    let lock = platform().lock_cache_file(&path)?;
    // From here, dropping the entry removes a note left incomplete.
    let mut entry = Entry {
        lock: Some(lock),
        path,
        record: Some(record.clone()),
    };
    store(entry.lock.as_mut().expect("held note"), record)?;
    Ok(entry)
}

/// Replaces the content of the held note with `record`.
fn store(lock: &mut File, record: &Record) -> io::Result<()> {
    let bytes = serde_json::to_vec(record).map_err(io::Error::other)?;
    lock.set_len(0)?;
    lock.rewind()?;
    lock.write_all(&bytes)
}

/// What a start found left by ended processes.
#[derive(Debug, Default)]
pub struct Recovered {
    /// Partial files removed, and staging folders removed with their partial output.
    pub removed: Vec<PathBuf>,
    /// Left in place: changed since, unproven, or a folder holding more than its output.
    pub kept: Vec<PathBuf>,
    /// Partial files an administrator wrote, which the user's rights could not remove at first.
    /// Named ones are only named again, as the user may have completed them since.
    pub closed: Vec<PathBuf>,
}

/// Removes the partial files and staging folders of ended processes. Blocking: call
/// it off the UI thread.
pub fn recover() -> Recovered {
    folder()
        .map(|folder| recover_in(&folder))
        .unwrap_or_default()
}

fn recover_in(folder: &Path) -> Recovered {
    let mut recovered = Recovered::default();
    let Ok(notes) = std::fs::read_dir(folder) else {
        return recovered;
    };
    for note in notes.flatten() {
        let path = note.path();
        if path.extension().is_none_or(|extension| extension != "json") {
            continue;
        }
        // Still held: its process runs, possibly an Oxyde ending or a worker.
        let Ok(mut lock) = platform().lock_cache_file(&path) else {
            continue;
        };
        let mut text = String::new();
        let record = lock
            .read_to_string(&mut text)
            .ok()
            .and_then(|_| serde_json::from_str::<Record>(&text).ok());
        if record.is_some_and(|record| settle(record, &mut lock, &path, &mut recovered)) {
            continue;
        }
        drop(Entry {
            lock: Some(lock),
            path,
            record: None,
        });
    }
    recovered
}

/// Settles what the `note` left by an ended process holds. Whether a later start still needs it.
fn settle(mut record: Record, lock: &mut File, note: &Path, recovered: &mut Recovered) -> bool {
    let target = record.path().to_path_buf();
    if let Record::File {
        told: Some(told), ..
    } = record
    {
        return match seen(&record) {
            Some(now) if now == told && !expired(note) => {
                // Its name alone passes for a whole file.
                recovered.closed.push(target);
                true
            }
            None if !parent_reachable(&target) => !expired(note),
            _ => {
                log::info!("No longer named: {}", target.display());
                false
            }
        };
    }
    let cleaned = match &record {
        Record::File {
            file,
            identity,
            created,
            ..
        } => clean_file(file, *identity, *created),
        Record::Folder {
            path,
            directory,
            pin,
        } => clean_folder(path, *directory, *pin),
        Record::Private {
            private,
            identity,
            created,
        } => {
            let left = clean_private(private, *identity, *created);
            if let Err(error) = &left {
                log::warn!("Private folder left at {}: {error}", private.display());
            }
            return left.is_err() && !expired(note);
        }
    };
    match cleaned {
        Ok(Cleaned::Removed) => recovered.removed.push(target),
        Ok(Cleaned::Gone) => {}
        // A USB key unplugged since: the note waits for a start that reaches it,
        // unless it has waited long enough for the volume to be given up.
        Ok(Cleaned::Unreachable) if !expired(note) => {
            log::info!(
                "Interrupted output out of reach for now: {}",
                target.display()
            );
            return true;
        }
        Ok(Cleaned::Unreachable) => {}
        Err(error) => {
            log::warn!("Interrupted output kept at {}: {error}", target.display());
            let refused = error.kind() == io::ErrorKind::PermissionDenied && !expired(note);
            let Some(now) = refused.then(|| seen(&record)).flatten() else {
                recovered.kept.push(target);
                return false;
            };
            recovered.closed.push(target);
            if let Record::File { told, .. } = &mut record {
                *told = Some(now);
            }
            // Without it, a later start could not tell whether it was completed since.
            let stored = store(lock, &record);
            if let Err(error) = &stored {
                log::warn!("Cannot update {}: {error}", note.display());
            }
            return stored.is_ok();
        }
    }
    false
}

/// How long a note waits for its unreachable volume to come back, or for an administrator.
const NOTE_KEPT: std::time::Duration = std::time::Duration::from_secs(90 * 24 * 60 * 60);

fn expired(note: &Path) -> bool {
    std::fs::metadata(note)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|written| written.elapsed().ok())
        .is_some_and(|age| age > NOTE_KEPT)
}

enum Cleaned {
    Removed,
    /// The item no longer exists where its parent still does.
    Gone,
    /// Neither the item nor its parent can be reached (volume unplugged).
    Unreachable,
}

/// The length and the modification date of the noted file, read without any right on it. None
/// when it is not the one created.
fn seen(record: &Record) -> Option<(u64, SystemTime)> {
    let Record::File {
        file: path,
        identity,
        created: Some(created),
        ..
    } = record
    else {
        return None;
    };
    let found = || {
        let parents = super::path_parents::HeldParents::new(path)?;
        let file = platform().track_source_item(parents.directory(), path)?;
        let metadata = file.metadata()?;
        let same = (platform().file_identity(&file)?, metadata.created()?);
        Ok::<_, io::Error>((same, (metadata.len(), metadata.modified()?)))
    };
    let (same, state) = found().ok()?;
    (same == (*identity, *created)).then_some(state)
}

fn parent_reachable(path: &Path) -> bool {
    path.parent().is_some_and(Path::exists)
}

/// Removes the noted file if it is still the one created.
fn clean_file(
    path: &Path,
    identity: FileIdentity,
    created: Option<SystemTime>,
) -> io::Result<Cleaned> {
    let parents = match super::path_parents::HeldParents::new(path) {
        Ok(parents) => parents,
        Err(_) if !parent_reachable(path) => return Ok(Cleaned::Unreachable),
        Err(error) => return Err(error),
    };
    let resolved = parents.resolved_path(path)?;
    let file = match platform().open_copied_file(parents.directory(), &resolved) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Cleaned::Gone),
        Err(error) => return Err(error),
    };
    if platform().file_identity(&file)? != identity {
        return Err(io::Error::other("Partial file was replaced"));
    }
    let created =
        created.ok_or_else(|| io::Error::other("No creation date proves the partial file"))?;
    if file.metadata()?.created().ok() != Some(created) {
        return Err(io::Error::other("Partial file was replaced"));
    }
    platform().remove_copied_file(&file, &resolved)?;
    Ok(Cleaned::Removed)
}

/// Removes the noted private folder with all it holds, if it is still the one created.
fn clean_private(
    path: &Path,
    identity: FileIdentity,
    created: Option<SystemTime>,
) -> io::Result<()> {
    let found = match private_at(path) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        found => found?,
    };
    if (found.1, found.2) != (identity, created) {
        log::warn!("{} is another folder: it stays", path.display());
        return Ok(());
    }
    // Links go, not what they lead to.
    std::fs::remove_dir_all(found.0)
}

/// Removes the noted staging folder if it is still the one created.
fn clean_folder(
    path: &Path,
    directory_identity: FileIdentity,
    pin_identity: FileIdentity,
) -> io::Result<Cleaned> {
    let named = path
        .file_name()
        .and_then(|name| name.to_str())
        .is_some_and(|name| name.starts_with(PREFIX));
    if !named {
        return Err(io::Error::other("Not a staging folder"));
    }
    let directory = match platform().open_copy_staging(path) {
        Ok(directory) => directory,
        Err(_) if !parent_reachable(path) => return Ok(Cleaned::Unreachable),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Cleaned::Gone),
        Err(error) => return Err(error),
    };
    if platform().file_identity(&directory)? != directory_identity {
        return Err(io::Error::other("Staging folder was replaced"));
    }
    let marker = path.join(".pin");
    let pin = platform().open_copied_file(&directory, &marker)?;
    if platform().file_identity(&pin)? != pin_identity {
        return Err(io::Error::other("Staging marker was replaced"));
    }
    let output = path.join("output");
    match platform().open_copied_file(&directory, &output) {
        Ok(file) => platform().remove_copied_file(&file, &output)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }
    platform().remove_copy_staging(&directory, pin, path)?;
    Ok(Cleaned::Removed)
}
