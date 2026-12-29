//! A file that an administrator gone midway left incomplete: known again by its identity, and
//! removed by the next administrator the user agrees to, as long as nothing wrote it since.
//! Until then a note has the next start name it.
use super::copy_output::with_sharing_retries;
use super::kept_handles::KeptFile;
use super::path_parents::HeldParents;
use super::staging_journal;
use crate::platform::{
    platform, Administrator, AdministratorError, BatchOutcome, ProtectedRemoval,
};
use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, SystemTime};

type Note = Option<staging_journal::Entry>;

#[derive(Debug)]
pub struct Partial {
    path: PathBuf,
    /// None once removed: on Windows, its name may stay as long as it is held.
    file: Mutex<Option<Arc<File>>>,
    /// Its length and modification date when it was left.
    left: Option<(u64, SystemTime)>,
    /// Kept as long as the file is there.
    note: Mutex<Note>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

fn state(file: &File) -> io::Result<(u64, SystemTime)> {
    let metadata = file.metadata()?;
    Ok((metadata.len(), metadata.modified()?))
}

impl Partial {
    /// The file `file` at `path`, in `folder`.
    pub(crate) fn new(folder: &File, path: &Path, file: File) -> Self {
        // What was writing it may still be ending, and its date comes last.
        drop(with_sharing_retries(|| {
            platform().open_copied_output(folder, path)
        }));
        Self {
            path: path.to_path_buf(),
            left: state(&file).ok(),
            file: Mutex::new(Some(Arc::new(file))),
            note: Mutex::new(note(folder, path)),
        }
    }

    /// What an administrator gone since `started` left at `output`, a name free just before.
    pub(crate) fn left_since(
        parents: &HeldParents,
        output: &Path,
        started: SystemTime,
    ) -> Option<Self> {
        let file = platform()
            .track_source_item(parents.directory(), output)
            .ok()?;
        let metadata = file.metadata().ok()?;
        // Its date is the volume's, less precise.
        let recent = started - Duration::from_secs(2);
        (metadata.is_file() && metadata.created().is_ok_and(|made| made >= recent))
            .then(|| Self::new(parents.directory(), output, file))
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }

    /// The file, unless it is removed.
    fn held(&self) -> Option<Arc<File>> {
        locked(&self.file).clone()
    }

    fn unwritten(&self, file: &File) -> bool {
        self.left.is_some() && state(file).ok() == self.left
    }

    /// Whether `path` leads to it, as it was left.
    pub(crate) fn still_at(&self, path: &Path) -> bool {
        self.held().is_some_and(|file| {
            self.unwritten(&file) && platform().leads_to(path, &file).unwrap_or(false)
        })
    }

    fn removed(&self) {
        *locked(&self.file) = None;
        *locked(&self.note) = None;
    }

    /// Removes it with the user's rights, where they now allow it.
    pub(crate) fn discard_as_user(&self) -> io::Result<()> {
        let Some(known) = self.held().filter(|_| self.still_at(&self.path)) else {
            return Ok(());
        };
        let parents = HeldParents::new(&self.path)?;
        let file = platform().open_copied_file(parents.directory(), &self.path)?;
        if platform().file_identity(&file)? != platform().file_identity(&known)? {
            return Ok(());
        }
        platform().remove_copied_file(&file, &self.path)?;
        self.removed();
        Ok(())
    }

    /// Has `side` remove it. Written since, it is no longer Oxyde's: it stays, unnoted.
    pub(crate) fn discard(&self, side: &dyn Administrator) -> Result<(), AdministratorError> {
        let Some(file) = self.held() else {
            return Ok(());
        };
        if !self.unwritten(&file) {
            *locked(&self.note) = None;
            let written = format!("{} was written since", self.path.display());
            return Err(io::Error::new(io::ErrorKind::InvalidData, written).into());
        }
        let removal = ProtectedRemoval {
            path: self.path.clone(),
            file,
            checked: None,
        };
        let removed = side.remove_files(vec![removal], &Arc::default());
        match removed.into_iter().next() {
            Some(BatchOutcome::Done(_)) => {}
            Some(BatchOutcome::Failed(AdministratorError::Failed(error)))
                if error.kind() == io::ErrorKind::NotFound => {}
            Some(BatchOutcome::Failed(error)) => return Err(error),
            Some(BatchOutcome::NotReached) | None => {
                return Err(io::Error::other("The change was not begun").into());
            }
        }
        self.removed();
        Ok(())
    }
}

impl Drop for Partial {
    fn drop(&mut self) {
        // Nobody removes it any more in this session: the next start names it.
        if let Some(note) = locked(&self.note).take() {
            note.leave();
        }
    }
}

/// What tells the next start of a file this program leaves incomplete.
pub(crate) fn note(folder: &File, path: &Path) -> Note {
    let file = platform().track_source_item(folder, path).ok()?;
    let identity = platform().file_identity(&file).ok()?;
    let created = file.metadata().ok()?.created().ok();
    staging_journal::record_file(path, identity, created)
}

/// The notes of the files a batch has begun, for a crash or a power cut meanwhile.
#[derive(Default)]
pub(crate) struct Begun(Arc<Mutex<HashMap<PathBuf, staging_journal::Entry>>>);

impl Begun {
    /// What `BatchControl::begun` calls, each file being in its folder of `folders`.
    pub(crate) fn told(
        &self,
        folders: HashMap<PathBuf, Arc<KeptFile>>,
    ) -> Box<dyn Fn(&Path) + Send + Sync> {
        let notes = self.0.clone();
        Box::new(move |path| {
            let folder = folders.get(path);
            if let Some(note) = folder.and_then(|folder| note(folder, path)) {
                locked(&notes).insert(path.to_path_buf(), note);
            }
        })
    }

    pub(crate) fn take(&self, path: &Path) -> Note {
        locked(&self.0).remove(path)
    }
}
