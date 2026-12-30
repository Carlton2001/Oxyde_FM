//! The administrator an operation acts as where the user may not write, once they agreed: asked
//! at most once, whatever the number of items and of threads, and let go when the operation
//! ends. Nothing here is held during a call to the system.
use crate::platform::{platform, Administrator, AdministratorError, BatchOutcome, ProtectedChange};
use crate::systems::administered_partial::Partial;
#[cfg(target_os = "windows")]
use crate::systems::history_delete::PreparedDelete;
use crate::systems::path_parents::HeldParents;
use std::collections::{HashMap, HashSet};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Who tells what an administrator could do, and has the user asked: the system.
pub(super) trait Authority: Send + Sync {
    fn reach(&self, change: ProtectedChange<'_>) -> bool {
        platform().administrator_reach(change)
    }
    fn ask(
        &self,
        folder: &Path,
        owner: Option<u64>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<Arc<dyn Administrator>, AdministratorError> {
        platform().administrator(folder, owner, cancel)
    }
    /// Whether what they recycle goes to this user's own bin.
    #[cfg(target_os = "windows")]
    fn recycles(&self) -> bool {
        platform().administrator_recycles()
    }
    /// Whether `item`, gone from its place, is in this user's bin.
    #[cfg(target_os = "windows")]
    fn binned(&self, item: &PreparedDelete) -> bool {
        let items = platform().list_trash_items().unwrap_or_else(|error| {
            log::warn!("The Recycle Bin could not be listed: {error}");
            Vec::new()
        });
        items.iter().any(|found| item.is_at(Path::new(&found.id)))
    }
}

struct System;
impl Authority for System {}

/// Where no administrator is asked for.
struct Nobody;
impl Authority for Nobody {
    fn reach(&self, _: ProtectedChange<'_>) -> bool {
        false
    }
}

#[derive(Default)]
struct State {
    side: Option<Arc<dyn Administrator>>,
    /// Whether each folder already asked about takes new items from an administrator alone, for
    /// files, folders and links.
    closed: HashMap<(PathBuf, u8), bool>,
    /// The folders an administrator created.
    created: HashSet<PathBuf>,
    /// What administrators that stopped answering left.
    left: Vec<Partial>,
}

pub(super) struct Agreement {
    authority: Arc<dyn Authority>,
    state: Mutex<State>,
    used: AtomicBool,
}

impl Default for Agreement {
    fn default() -> Self {
        Self::under(Arc::new(System))
    }
}

impl std::fmt::Debug for Agreement {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let granted = self.state().side.is_some();
        write!(formatter, "Agreement {{ granted: {granted} }}")
    }
}

impl Agreement {
    pub(super) fn under(authority: Arc<dyn Authority>) -> Self {
        Self {
            authority,
            state: Mutex::default(),
            used: AtomicBool::new(false),
        }
    }

    /// Never asks: the operation keeps the user's rights.
    pub(super) fn none() -> Self {
        Self::under(Arc::new(Nobody))
    }

    /// For another operation, where nothing is agreed yet.
    pub(super) fn anew(&self) -> Self {
        Self::under(self.authority.clone())
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(|error| error.into_inner())
    }

    /// Whether the user's rights refuse `change` and an administrator could make it.
    pub(super) fn needed(&self, change: ProtectedChange<'_>) -> bool {
        let key = match change {
            ProtectedChange::AddFile { folder } => (folder.to_path_buf(), 0),
            ProtectedChange::AddFolder { folder } => (folder.to_path_buf(), 1),
            ProtectedChange::AddLink { folder } => (folder.to_path_buf(), 2),
            ProtectedChange::Rename { .. }
            | ProtectedChange::Remove { .. }
            | ProtectedChange::RemoveHolder { .. } => {
                return self.authority.reach(change);
            }
        };
        if let Some(known) = self.state().closed.get(&key) {
            return *known;
        }
        let closed = self.authority.reach(change);
        self.state().closed.insert(key, closed);
        closed
    }

    /// The administrator to make `change` with, where one is needed and the user agreed.
    pub(super) fn side_for(&self, change: ProtectedChange<'_>) -> Option<Arc<dyn Administrator>> {
        let side = self.state().side.clone()?;
        self.needed(change).then_some(side)
    }

    #[cfg(target_os = "windows")]
    pub(super) fn recycles(&self) -> bool {
        self.authority.recycles()
    }

    #[cfg(target_os = "windows")]
    pub(super) fn binned(&self, item: &PreparedDelete) -> bool {
        self.authority.binned(item)
    }

    pub(super) fn granted(&self) -> bool {
        self.state().side.is_some()
    }

    /// Has the system ask the user, waits for the answer, and has what the one before left
    /// removed. Another thread keeps what it was granted meanwhile.
    pub(super) fn ask(
        &self,
        folder: &Path,
        owner: Option<u64>,
        cancel: &Arc<AtomicBool>,
    ) -> Result<(), AdministratorError> {
        let side = self.authority.ask(folder, owner, cancel)?;
        self.used.store(true, Ordering::Relaxed);
        self.discard_left(&*side)?;
        let previous = self.state().side.replace(side);
        // Closing it may wait for its process.
        drop(previous);
        Ok(())
    }

    /// It stopped answering: the next change asks again.
    pub(super) fn release(&self) {
        let side = self.state().side.take();
        drop(side);
    }

    /// The operation ends, and what is still left waits for the next start.
    pub(super) fn end(&self) {
        self.release();
        let left = std::mem::take(&mut self.state().left);
        drop(left);
    }

    /// Keeps `partial` until another administrator is there to remove it.
    pub(super) fn left(&self, partial: Option<Partial>) {
        self.state().left.extend(partial);
    }

    fn discard_left(&self, side: &dyn Administrator) -> Result<(), AdministratorError> {
        let left = std::mem::take(&mut self.state().left);
        let mut left = left.into_iter();
        while let Some(partial) = left.next() {
            match partial.discard(side) {
                Err(AdministratorError::Lost(detail)) => {
                    self.state()
                        .left
                        .extend(std::iter::once(partial).chain(left));
                    return Err(AdministratorError::Lost(detail));
                }
                Err(error) => log::warn!("{} was left: {error}", partial.path().display()),
                Ok(()) => {}
            }
        }
        Ok(())
    }

    /// Whether the operation had an administrator: its effects are not the user's to redo.
    pub(super) fn used(&self) -> bool {
        self.used.load(Ordering::Relaxed)
    }

    pub(super) fn folder_created(&self, folder: &Path) {
        self.state().created.insert(folder.to_path_buf());
    }

    pub(super) fn created(&self, folder: &Path) -> bool {
        self.state().created.contains(folder)
    }

    /// Whether the user may no longer enter a folder it created, as only its owner could enter
    /// the source: Undo would not find what is in it.
    pub(super) fn closed_to_user(&self) -> bool {
        let created: Vec<_> = self.state().created.iter().cloned().collect();
        created.iter().any(|folder| {
            let within = folder.join("within");
            let found = HeldParents::new(&within)
                .and_then(|parents| platform().track_source_item(parents.directory(), &within));
            found.is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
        })
    }

    /// What became of one change of a batch, for the transfer.
    pub(super) fn outcome(&self, outcome: Option<BatchOutcome>) -> io::Result<PathBuf> {
        match outcome {
            Some(BatchOutcome::Done(path)) => Ok(path),
            Some(BatchOutcome::Failed(error)) => Err(self.refusal(error)),
            Some(BatchOutcome::NotReached) | None => {
                Err(io::Error::other("The change was not begun"))
            }
        }
    }

    /// What `error` is for the transfer. Never a missing right, which would ask the user again
    /// for what they agreed to.
    pub(super) fn refusal(&self, error: AdministratorError) -> io::Error {
        match error {
            AdministratorError::Failed(error)
                if error.kind() != io::ErrorKind::PermissionDenied =>
            {
                error
            }
            AdministratorError::Failed(error) => {
                io::Error::other(AdministratorError::Refused(error.to_string()))
            }
            error => {
                if matches!(error, AdministratorError::Lost(_)) {
                    self.release();
                }
                io::Error::other(error)
            }
        }
    }
}

/// Whether what acted as administrator is gone: the user may agree again.
pub(super) fn lost(error: &io::Error) -> bool {
    error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<AdministratorError>())
        .is_some_and(|error| matches!(error, AdministratorError::Lost(_)))
}

/// Stands in for the system in tests that run the real archive programs: `side` acts below
/// `folder`, as if the user could not and had agreed.
#[cfg(feature = "test-support")]
mod stand_in {
    use super::*;
    use crate::systems::file_ops::FileOperation;

    struct StandIn {
        folder: PathBuf,
        side: Arc<dyn Administrator>,
    }

    impl Authority for StandIn {
        fn reach(&self, change: ProtectedChange<'_>) -> bool {
            let links = cfg!(unix) || !matches!(change, ProtectedChange::AddLink { .. });
            let folder = change.folder().and_then(|it| it.canonicalize().ok());
            links && folder.is_some_and(|folder| folder.starts_with(&self.folder))
        }
        fn ask(
            &self,
            _: &Path,
            _: Option<u64>,
            _: &Arc<AtomicBool>,
        ) -> Result<Arc<dyn Administrator>, AdministratorError> {
            Ok(self.side.clone())
        }
    }

    impl FileOperation {
        pub fn administered_by(self, folder: &Path, side: Arc<dyn Administrator>) -> Self {
            let operation = self.administered_once_asked(folder, side.clone());
            operation.agreement.state().side = Some(side);
            operation
        }
        /// The user has yet to agree.
        pub fn administered_once_asked(
            mut self,
            folder: &Path,
            side: Arc<dyn Administrator>,
        ) -> Self {
            let folder = folder.canonicalize().expect("a folder");
            self.agreement = Arc::new(Agreement::under(Arc::new(StandIn { folder, side })));
            self.asking_about_failures()
        }
    }
}
