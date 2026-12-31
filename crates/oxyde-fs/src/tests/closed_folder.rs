//! A folder closed to the user, and an administrator that opens it for the time of a change.
use crate::platform::{
    Administrator, AdministratorError, BatchControl, BatchOutcome, LinkTarget, ProtectedCopy,
    ProtectedRemoval,
};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

pub(crate) struct Closed {
    /// Dropped first: it opens the folder again.
    #[cfg(target_os = "windows")]
    rights: crate::platform::windows_closed_folder_tests::ClosedFolder,
    pub(crate) root: tempfile::TempDir,
    /// One change at a time, of any side: the folder is opened and closed again.
    turn: Mutex<()>,
}

impl Closed {
    pub(crate) fn new() -> Arc<Self> {
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("closed");
        fs::create_dir(&folder).unwrap();
        let closed = Self {
            #[cfg(target_os = "windows")]
            rights: crate::platform::windows_closed_folder_tests::ClosedFolder::new(&folder),
            root,
            turn: Default::default(),
        };
        closed.set(true);
        Arc::new(closed)
    }

    pub(crate) fn folder(&self) -> PathBuf {
        self.root.path().join("closed")
    }

    /// Where its administrators recycle.
    pub(crate) fn bin(&self) -> PathBuf {
        let bin = self.root.path().join("bin");
        fs::create_dir_all(&bin).unwrap();
        bin
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn set(&self, closed: bool) {
        use crate::platform::windows_closed_folder_tests::{CLOSED, OPEN};
        self.rights.set(if closed { CLOSED } else { OPEN });
    }

    #[cfg(not(target_os = "windows"))]
    pub(crate) fn set(&self, closed: bool) {
        use std::os::unix::fs::PermissionsExt;
        let mode = if closed { 0o555 } else { 0o755 };
        let set = fs::set_permissions(self.folder(), fs::Permissions::from_mode(mode));
        // Removed meanwhile, it has no rights any more.
        if self.folder().exists() {
            set.unwrap();
        }
    }

    pub(crate) fn opened<R>(&self, run: impl FnOnce() -> R) -> R {
        self.set(false);
        let result = run();
        self.set(true);
        result
    }

    /// Adds to the file `name` in place: it keeps its identity.
    pub(crate) fn append(&self, name: &str, bytes: &[u8]) {
        let mut options = fs::File::options();
        // Nothing gives a file of the folder new attributes on Windows.
        #[cfg(windows)]
        std::os::windows::fs::OpenOptionsExt::access_mode(&mut options, 0x0010_0004);
        let mut file = options.append(true).open(self.folder().join(name)).unwrap();
        io::Write::write_all(&mut file, bytes).unwrap();
    }

    pub(crate) fn names(&self) -> Vec<String> {
        let mut names: Vec<_> = fs::read_dir(self.folder())
            .unwrap()
            .map(|entry| entry.unwrap().file_name().into_string().unwrap())
            .collect();
        names.sort();
        names
    }
}

impl Drop for Closed {
    fn drop(&mut self) {
        self.set(false);
    }
}

/// An account no folder is closed to proves nothing where the user's rights must refuse.
pub(crate) fn everywhere_at_home() -> bool {
    let closed = Closed::new();
    fs::create_dir(closed.folder().join("probe")).is_ok()
}

/// What happens as an item is about to be changed: what is returned becomes of it.
type Incident = Box<dyn FnMut(&Path) -> Option<AdministratorError> + Send>;

/// Acts in the folder of `closed`, as Windows does: a taken name is numbered.
pub(crate) struct Side {
    pub(crate) closed: Arc<Closed>,
    changes: AtomicUsize,
    /// Takes this name just before the next change.
    pub(crate) rival: Mutex<Option<&'static str>>,
    /// Its next copy does not hold what its source does, or it recycles into the bin of another account.
    pub(crate) spoiled: Mutex<bool>,
    /// A folder above was moved during a removal.
    pub(crate) moved: AtomicBool,
    incident: Mutex<Option<Incident>>,
    /// It stops answering once it has changed the item of this name.
    pub(crate) last: Mutex<Option<&'static str>>,
    /// It stopped answering, its last copy half written.
    gone: AtomicBool,
}

impl Side {
    pub(crate) fn new(closed: &Arc<Closed>) -> Self {
        Self {
            closed: closed.clone(),
            changes: Default::default(),
            rival: Default::default(),
            spoiled: Default::default(),
            moved: Default::default(),
            incident: Default::default(),
            last: Default::default(),
            gone: Default::default(),
        }
    }

    pub(crate) fn with(
        self,
        incident: impl FnMut(&Path) -> Option<AdministratorError> + Send + 'static,
    ) -> Self {
        *self.incident.lock().unwrap() = Some(Box::new(incident));
        self
    }

    pub(crate) fn changes(&self) -> usize {
        self.changes.load(Ordering::Relaxed)
    }

    fn change<R>(
        &self,
        path: &Path,
        run: impl FnOnce() -> io::Result<R>,
    ) -> Result<R, AdministratorError> {
        self.change_or(path, &|| {}, run)
    }

    /// `half` is what a side that disappears leaves.
    fn change_or<R>(
        &self,
        path: &Path,
        half: &dyn Fn(),
        run: impl FnOnce() -> io::Result<R>,
    ) -> Result<R, AdministratorError> {
        let _turn = self.closed.turn.lock().unwrap();
        if self.gone.load(Ordering::Relaxed) {
            return Err(AdministratorError::Lost("gone".into()));
        }
        let incident = self.incident.lock().unwrap().as_mut().map(|it| it(path));
        if let Some(error) = incident.flatten() {
            if matches!(error, AdministratorError::Lost(_)) {
                self.closed.opened(half);
                self.gone.store(true, Ordering::Relaxed);
            }
            return Err(error);
        }
        self.changes.fetch_add(1, Ordering::Relaxed);
        let rival = self.rival.lock().unwrap().take();
        let result = self.closed.opened(|| {
            if let Some(name) = rival {
                fs::write(self.closed.folder().join(name), b"rival").unwrap();
            }
            run()
        })?;
        if self
            .last
            .lock()
            .unwrap()
            .is_some_and(|name| path.ends_with(name))
        {
            self.gone.store(true, Ordering::Relaxed);
            return Err(AdministratorError::Lost("gone once done".into()));
        }
        Ok(result)
    }

    fn each<T>(
        items: Vec<T>,
        control: &BatchControl,
        mut run: impl FnMut(&T) -> Result<PathBuf, AdministratorError>,
    ) -> Vec<BatchOutcome> {
        let mut stopped = false;
        let mut outcome = |item: &T| {
            if stopped || !control.proceeds(&mut || {}) {
                return BatchOutcome::NotReached;
            }
            run(item).map_or_else(
                |error| {
                    stopped = true;
                    BatchOutcome::Failed(error)
                },
                BatchOutcome::Done,
            )
        };
        items.iter().map(&mut outcome).collect()
    }
}

/// As Windows may do: the name stays as long as any handle holds the file.
#[cfg(windows)]
fn remove(path: &Path) -> io::Result<()> {
    use std::os::windows::fs::{FileTypeExt, OpenOptionsExt};
    if fs::symlink_metadata(path)?.file_type().is_symlink_dir() {
        return fs::remove_dir(path);
    }
    const DELETE: u32 = 0x0001_0000;
    const DELETE_ON_CLOSE: u32 = 0x0400_0000;
    const THE_LINK_ITSELF: u32 = 0x0020_0000;
    let mut options = fs::File::options();
    options.access_mode(DELETE);
    options.custom_flags(DELETE_ON_CLOSE | THE_LINK_ITSELF);
    options.open(path).map(drop)
}

#[cfg(not(windows))]
fn remove(path: &Path) -> io::Result<()> {
    fs::remove_file(path)
}

fn free(path: &Path) -> PathBuf {
    let name = path.file_name().unwrap().to_str().unwrap().to_owned();
    std::iter::once(name.clone())
        .chain((2..).map(|number| format!("{name} ({number})")))
        .map(|name| path.with_file_name(name))
        .find(|path| path.symlink_metadata().is_err())
        .unwrap()
}

impl Administrator for Side {
    fn create_folder(&self, path: &Path) -> Result<PathBuf, AdministratorError> {
        self.change(path, || {
            let path = free(path);
            fs::create_dir(&path).map(|()| path)
        })
    }
    fn create_file(
        &self,
        path: &Path,
        contents: Option<&Path>,
    ) -> Result<PathBuf, AdministratorError> {
        self.change(path, || {
            let path = free(path);
            let bytes = contents.map(fs::read).transpose()?.unwrap_or_default();
            fs::write(&path, bytes).map(|()| path)
        })
    }
    fn rename(
        &self,
        path: &Path,
        destination: &Path,
        case_only: bool,
    ) -> Result<PathBuf, AdministratorError> {
        self.change(path, || {
            let to = if case_only {
                destination.to_path_buf()
            } else {
                free(destination)
            };
            fs::rename(path, &to).map(|()| to)
        })
    }
    fn remove_empty_folder(&self, path: &Path) -> Result<(), AdministratorError> {
        let elsewhere = self.closed.root.path().join("elsewhere");
        if fs::rename(self.closed.folder(), &elsewhere).is_ok() {
            self.moved.store(true, Ordering::Relaxed);
            fs::rename(&elsewhere, self.closed.folder()).unwrap();
        }
        self.change(path, || fs::remove_dir(path))
    }
    fn copy_files(
        &self,
        files: Vec<ProtectedCopy>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        Self::each(files, control, |copy| {
            let half = || {
                let bytes = fs::read(&copy.source).unwrap();
                fs::write(&copy.path, &bytes[..bytes.len() / 2]).unwrap();
            };
            self.change_or(&copy.path, &half, || {
                let path = free(&copy.path);
                let mut bytes = fs::read(&copy.source)?;
                if std::mem::take(&mut *self.spoiled.lock().unwrap()) {
                    bytes[0] ^= 1;
                }
                let count = bytes.len() as u64;
                fs::write(&path, bytes)?;
                #[cfg(unix)]
                if let Some(mode) = copy.mode {
                    use std::os::unix::fs::PermissionsExt;
                    fs::set_permissions(&path, fs::Permissions::from_mode(mode))?;
                }
                control.bytes.fetch_add(count, Ordering::Relaxed);
                Ok(path)
            })
        })
    }
    fn remove_files(
        &self,
        files: Vec<ProtectedRemoval>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        Self::each(files, control, |removal| {
            self.change(&removal.path, || {
                let found = fs::symlink_metadata(&removal.path)?;
                if !removal.unchanged(&found) {
                    return Err(io::ErrorKind::InvalidData.into());
                }
                remove(&removal.path)?;
                Ok(removal.path.clone())
            })
        })
    }
    fn recycle(
        &self,
        items: Vec<ProtectedRemoval>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        let bin = self.closed.bin();
        Self::each(items, control, |item| {
            self.change(&item.path, || {
                let name = item.path.file_name().unwrap();
                let another = std::mem::take(&mut *self.spoiled.lock().unwrap());
                let bin = if another {
                    self.closed.root.path()
                } else {
                    bin.as_path()
                };
                fs::rename(&item.path, bin.join(name))?;
                // Nothing tells whose bin it is.
                Ok(self.closed.bin().join(name))
            })
        })
    }
    fn replace_file(&self, path: &Path, destination: &Path) -> Result<(), AdministratorError> {
        self.change(destination, || fs::rename(path, destination))
    }
    #[cfg(unix)]
    fn create_link(&self, path: &Path, target: &LinkTarget) -> Result<(), AdministratorError> {
        use std::os::unix::ffi::OsStrExt;
        let target = std::ffi::OsStr::from_bytes(target.data());
        self.change(path, || std::os::unix::fs::symlink(target, path))
    }
    /// The folder is another user's: one that others may not enter is closed to this one.
    #[cfg(unix)]
    fn restore_folder(
        &self,
        path: &Path,
        source: &crate::platform::DirectoryAttributes,
    ) -> Result<(), AdministratorError> {
        use std::os::unix::fs::PermissionsExt;
        if let Some(mode) = source.mode {
            let given = fs::Permissions::from_mode(mode);
            return self.change(path, || fs::set_permissions(path, given));
        }
        if source.metadata.permissions().mode() & 1 == 1 {
            return Ok(());
        }
        let closed = fs::Permissions::from_mode(0o000);
        self.change(path, || fs::set_permissions(path, closed))
    }
    /// Whatever its permissions, as its owner.
    #[cfg(unix)]
    fn read(
        &self,
        path: &Path,
        each: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), AdministratorError> {
        use std::os::unix::fs::PermissionsExt;
        let given = fs::metadata(path)?.permissions();
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
        let bytes = fs::read(path);
        fs::set_permissions(path, given)?;
        Ok(each(&bytes?)?)
    }
    #[cfg(not(unix))]
    fn create_link(&self, _: &Path, _: &LinkTarget) -> Result<(), AdministratorError> {
        Err(io::Error::from(io::ErrorKind::Unsupported).into())
    }
}
