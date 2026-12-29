//! Changes in folders the user may not write in, by Windows' own file operation run as
//! administrator: an `IFileOperation` elevated once by UAC, held by one thread for as long as
//! the `Administrator` lives. It is told what to create, copy, rename or remove, by path, one
//! change or a batch of one kind at a time; only its receipt for that very change counts. All it
//! reads is the user's files it copies, held meanwhile.
use super::windows_com::ComApartment;
use super::{
    Administrator, AdministratorError, BatchControl, BatchOutcome, ProtectedChange, ProtectedCopy,
    ProtectedRemoval,
};
use oxyde_platform_api::systems::path_parents::HeldParents;
use sink::{Awaited, Change, Receipt, Sink};
use source::HeldSource;
use std::collections::HashMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{mpsc, Arc, Mutex};
use std::time::Duration;
use windows::core::{w, HSTRING, PCWSTR};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_TIMEOUT, HWND};
use windows::Win32::Storage::FileSystem::{
    DELETE, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_NORMAL,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_WRITE_ATTRIBUTES, WRITE_DAC, WRITE_OWNER,
};
use windows::Win32::System::Com::{
    CoGetObject, BIND_OPTS, BIND_OPTS2, BIND_OPTS3, CLSCTX_LOCAL_SERVER,
};
use windows::Win32::UI::Shell::{
    IFileOperation, IFileOperationProgressSink, IShellItem, SHCreateItemFromParsingName,
    FILEOPERATION_FLAGS, FOFX_EARLYFAILURE, FOF_NOCONFIRMATION, FOF_NOCONFIRMMKDIR, FOF_NOERRORUI,
    FOF_NO_CONNECTED_ELEMENTS, FOF_RENAMEONCOLLISION, FOF_SILENT,
};

mod errors;
mod sink;
mod source;

/// The class of `FileOperation`, elevated.
const ELEVATED: PCWSTR = w!("Elevation:Administrator!new:{3ad05575-8857-4850-9277-11b85bdb8e09}");
/// How long the prompt may wait for its answer: Windows gives up sooner on its own.
const PROMPT_PATIENCE: Duration = Duration::from_secs(5 * 60);
/// How long a change may go without a word from the elevated side before it is given up.
const CHANGE_PATIENCE: Duration = Duration::from_secs(60);

/// Whether the user's rights alone refuse `change`, where Windows can act as administrator.
/// Not on a share, whose server decides, nor where Oxyde already runs as administrator.
pub(super) fn reach(change: ProtectedChange<'_>) -> bool {
    let Some(folder) = change.folder() else {
        return false;
    };
    if !folder.is_absolute() || super::windows_instance::elevated() || !refused(change) {
        return false;
    }
    let Ok(resolved) = super::windows_final_path::canonicalize(folder) else {
        return false;
    };
    resolved.is_dir()
        && !replaceable(&resolved, change)
        && !super::hardware::is_network_path(folder)
        && !super::hardware::is_network_path(&resolved)
        && !resolved
            .ancestors()
            .last()
            .is_some_and(super::windows_drives::volume_is_read_only)
}

/// A folder in use refuses its new name with the same error as a missing right: the rights
/// themselves are asked.
fn refused(change: ProtectedChange<'_>) -> bool {
    match change {
        ProtectedChange::AddFile { folder } => denied(folder, FILE_ADD_FILE.0),
        ProtectedChange::AddFolder { folder } => denied(folder, FILE_ADD_SUBDIRECTORY.0),
        // Its file operation makes none.
        ProtectedChange::AddLink { .. } => false,
        ProtectedChange::Remove { item } => denied(item, DELETE.0),
        ProtectedChange::Rename { item } => {
            let right = match std::fs::symlink_metadata(item) {
                Ok(metadata) if metadata.is_dir() => FILE_ADD_SUBDIRECTORY,
                _ => FILE_ADD_FILE,
            };
            denied(item, DELETE.0) || item.parent().is_some_and(|folder| denied(folder, right.0))
        }
    }
}

/// Whether the user could make `folder` itself lead elsewhere. An empty one becomes a junction
/// in place, which holding its parents does not prevent, and an item only keeps it from being
/// empty if the user cannot take it away.
fn replaceable(folder: &Path, change: ProtectedChange<'_>) -> bool {
    let yields = |path: &Path, rights: &[u32]| rights.iter().any(|right| !denied(path, *right));
    // Who can change the rights has them all.
    if yields(folder, &[WRITE_DAC.0, WRITE_OWNER.0]) {
        return true;
    }
    yields(folder, &[FILE_WRITE_ATTRIBUTES.0, FILE_ADD_FILE.0])
        && match change {
            ProtectedChange::Rename { item } | ProtectedChange::Remove { item } => {
                yields(item, &[DELETE.0, WRITE_DAC.0, WRITE_OWNER.0])
            }
            ProtectedChange::AddFile { .. }
            | ProtectedChange::AddFolder { .. }
            | ProtectedChange::AddLink { .. } => true,
        }
}

fn denied(path: &Path, access: u32) -> bool {
    open(path, access)
        .is_err_and(|error| error.raw_os_error() == Some(ERROR_ACCESS_DENIED.0 as i32))
}

/// The entry itself, to read what it is.
fn entry(path: &Path) -> std::io::Result<std::fs::File> {
    open(path, FILE_READ_ATTRIBUTES.0)
}

fn open(path: &Path, access: u32) -> std::io::Result<std::fs::File> {
    open_sharing(path, access, 7)
}

/// Holds the file to remove, closed to writers, if it still is as it was checked.
fn guard(removal: &ProtectedRemoval) -> std::io::Result<std::fs::File> {
    let shared = FILE_SHARE_READ.0 | FILE_SHARE_DELETE.0;
    let file = open_sharing(
        &removal.path,
        super::windows_source_selection::READ_CONTENTS,
        shared,
    )?;
    if removal.unchanged(&file.metadata()?) {
        Ok(file)
    } else {
        Err(std::io::ErrorKind::InvalidData.into())
    }
}

fn open_sharing(path: &Path, access: u32, shared: u32) -> std::io::Result<std::fs::File> {
    use std::os::windows::fs::OpenOptionsExt;
    std::fs::OpenOptions::new()
        .access_mode(access)
        .share_mode(shared)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | FILE_FLAG_OPEN_REPARSE_POINT.0)
        .open(path)
}

/// Shows the UAC prompt over `owner` and waits for its answer.
pub(super) fn ask(owner: Option<u64>) -> Result<Arc<dyn Administrator>, AdministratorError> {
    let administrator = Elevated::start(move || elevate(owner)).map_err(errors::not_started)?;
    Ok(Arc::new(administrator))
}

fn elevate(owner: Option<u64>) -> windows::core::Result<IFileOperation> {
    let options = BIND_OPTS3 {
        Base: BIND_OPTS2 {
            Base: BIND_OPTS {
                cbStruct: std::mem::size_of::<BIND_OPTS3>() as u32,
                ..Default::default()
            },
            dwClassContext: CLSCTX_LOCAL_SERVER.0,
            ..Default::default()
        },
        hwnd: HWND(owner.unwrap_or_default() as usize as *mut std::ffi::c_void),
    };
    // SAFETY: `cbStruct` tells Windows the whole structure, which outlives the call.
    unsafe { CoGetObject(ELEVATED, Some((&raw const options).cast())) }
}

type Job = Box<dyn FnOnce(&Session) + Send>;

/// The thread holding the operation, in the multithreaded apartment: it waits without
/// messages to pump, and the sink is called from COM's own threads.
struct Elevated {
    jobs: Mutex<mpsc::Sender<Job>>,
    receipt: Arc<Mutex<Receipt>>,
    /// One batch at a time: they share the receipt.
    turn: Mutex<()>,
    patience: Duration,
}

struct Session {
    operation: IFileOperation,
    receipt: Arc<Mutex<Receipt>>,
}

impl Elevated {
    fn start(
        create: impl FnOnce() -> windows::core::Result<IFileOperation> + Send + 'static,
    ) -> windows::core::Result<Self> {
        Self::start_within(PROMPT_PATIENCE, create)
    }

    fn start_within(
        patience: Duration,
        create: impl FnOnce() -> windows::core::Result<IFileOperation> + Send + 'static,
    ) -> windows::core::Result<Self> {
        let (jobs, queue) = mpsc::channel::<Job>();
        let receipt = Arc::new(Mutex::new(Receipt::default()));
        let shared = receipt.clone();
        let (ready, started) = mpsc::channel();
        std::thread::Builder::new()
            .name("administrator".into())
            .spawn(move || {
                let _com = match ComApartment::mta_or_existing() {
                    Ok(com) => com,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let session = match create().and_then(|operation| Session::new(operation, shared)) {
                    Ok(session) => session,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                // An answer nobody waits for any more is let go.
                if ready.send(Ok(())).is_ok() {
                    for job in queue {
                        job(&session);
                    }
                }
            })
            .map_err(|error| windows::core::Error::from(error))?;
        started.recv_timeout(patience).unwrap_or_else(|error| {
            Err(match error {
                mpsc::RecvTimeoutError::Timeout => ERROR_TIMEOUT.into(),
                mpsc::RecvTimeoutError::Disconnected => {
                    windows::Win32::Foundation::E_UNEXPECTED.into()
                }
            })
        })?;
        Ok(Self {
            jobs: Mutex::new(jobs),
            receipt,
            turn: Mutex::new(()),
            patience: CHANGE_PATIENCE,
        })
    }

    /// Waits for `work` as long as Windows tells of it. Given up, its thread stays with it:
    /// whether the change was made is not known, but one not begun never will be.
    fn run<R: Send + 'static>(
        &self,
        work: impl FnOnce(&Session) -> Result<R, AdministratorError> + Send + 'static,
    ) -> Result<R, AdministratorError> {
        let gone = || AdministratorError::Lost("its thread ended".into());
        let (answer, answered) = mpsc::channel();
        self.jobs
            .lock()
            .unwrap_or_else(|error| error.into_inner())
            .send(Box::new(move |session| {
                let _ = answer.send(work(session));
            }))
            .map_err(|_| gone())?;
        let asked = std::time::Instant::now();
        let mut wait = self.patience;
        loop {
            match answered.recv_timeout(wait) {
                Ok(result) => return result,
                Err(mpsc::RecvTimeoutError::Disconnected) => return Err(gone()),
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    let mut receipt = sink::locked(&self.receipt);
                    let heard = receipt.heard().map_or(asked, |heard| heard.max(asked));
                    wait = self.patience.saturating_sub(heard.elapsed());
                    if wait.is_zero() {
                        receipt.give_up();
                        return Err(AdministratorError::Lost("no answer".into()));
                    }
                }
            }
        }
    }

    /// `path`, whose folder is created in, renamed to or removed: what Windows named it.
    fn change(
        &self,
        path: &Path,
        change: Change,
        numbered: bool,
        queue: impl FnOnce(&IFileOperation) -> Result<(), AdministratorError> + Send + 'static,
    ) -> Result<PathBuf, AdministratorError> {
        let awaited = match change {
            Change::Remove => Awaited::EmptyFolder,
            _ => named(path, 0),
        };
        let batch = Batch {
            change,
            numbered,
            control: None,
            paths: vec![path.to_path_buf()],
            awaited: vec![awaited],
        };
        let queue = Some(queue);
        let mut queue = std::sync::Mutex::new(queue);
        let outcomes = self.batch(batch, move |operation, _| {
            let queue = queue.get_mut().unwrap_or_else(|error| error.into_inner());
            queue.take().map_or(Ok(()), |queue| queue(operation))
        });
        match outcomes.into_iter().next() {
            Some(BatchOutcome::Done(path)) => Ok(path),
            Some(BatchOutcome::Failed(error)) => Err(error),
            Some(BatchOutcome::NotReached) | None => {
                Err(std::io::Error::other("The change was not begun").into())
            }
        }
    }

    /// Makes the changes of `batch` in order, `queue` preparing each by its index.
    fn batch(
        &self,
        batch: Batch,
        mut queue: impl FnMut(&IFileOperation, usize) -> Result<(), AdministratorError> + Send + 'static,
    ) -> Vec<BatchOutcome> {
        let Batch {
            change,
            numbered,
            control,
            paths,
            awaited,
        } = batch;
        let length = paths.len();
        let _turn = self.turn.lock().unwrap_or_else(|error| error.into_inner());
        sink::locked(&self.receipt).forget();
        let answered = self.run(move |session| {
            sink::locked(&session.receipt).expect(change, awaited, control)?;
            Ok(session.perform(numbered, length, &mut queue))
        });
        let (performed, refused) = match answered {
            Ok((performed, refused)) => (Some(performed), refused),
            Err(error) => (None, Some(error)),
        };
        let mut outcomes = sink::locked(&self.receipt).outcomes(performed, &|index, name| {
            given(&paths[index], name, numbered)
        });
        follow_with(&mut outcomes, refused);
        outcomes.resize_with(length, || BatchOutcome::NotReached);
        outcomes
    }
}

/// Where the item asked at `path` is, now that Windows gave it `name`. Without one, it may be
/// `numbered`, and the item at `path` another program's.
fn given(
    path: &Path,
    name: Option<OsString>,
    numbered: bool,
) -> Result<PathBuf, AdministratorError> {
    match name {
        Some(name) => Ok(path.with_file_name(name)),
        None if !numbered => Ok(path.to_path_buf()),
        None => {
            let asked = oxyde_platform_api::platform::hardware_paths::plain_path(path);
            Err(AdministratorError::Unnamed(asked.into_owned()))
        }
    }
}

/// `refused` is why the change after these ones was not asked, once they are all done.
fn follow_with(outcomes: &mut Vec<BatchOutcome>, refused: Option<AdministratorError>) {
    let done = |outcome: &BatchOutcome| matches!(outcome, BatchOutcome::Done(_));
    if outcomes.iter().all(done) {
        outcomes.extend(refused.map(BatchOutcome::Failed));
    }
}

/// Changes of one kind, each with the path it creates, gives or removes.
struct Batch {
    change: Change,
    numbered: bool,
    control: Option<Arc<BatchControl>>,
    paths: Vec<PathBuf>,
    awaited: Vec<Awaited>,
}

fn named(path: &Path, size: u64) -> Awaited {
    Awaited::Named {
        name: path.file_name().map(OsString::from).unwrap_or_default(),
        size,
    }
}

/// Never a question nor an error box from the elevated side; the first failure ends it.
fn flags(numbered: bool) -> FILEOPERATION_FLAGS {
    // The folder of a saved web page is an item like any other.
    let flags = FOF_SILENT
        | FOF_NOCONFIRMATION
        | FOF_NOERRORUI
        | FOF_NOCONFIRMMKDIR
        | FOF_NO_CONNECTED_ELEMENTS;
    // Without confirmation a taken name is replaced, unless Windows numbers it.
    let taken = if numbered {
        FOF_RENAMEONCOLLISION.0 as u32
    } else {
        0
    };
    FILEOPERATION_FLAGS(flags.0 as u32 | taken | FOFX_EARLYFAILURE.0 as u32)
}

impl Session {
    fn new(operation: IFileOperation, receipt: Arc<Mutex<Receipt>>) -> windows::core::Result<Self> {
        let sink: IFileOperationProgressSink = Sink(receipt.clone()).into();
        // The registration goes with the operation.
        unsafe { operation.Advise(&sink)? };
        Ok(Self { operation, receipt })
    }

    /// Runs the `length` changes `queue` prepares, up to the first it cannot, whose error comes
    /// second.
    fn perform(
        &self,
        numbered: bool,
        length: usize,
        queue: &mut dyn FnMut(&IFileOperation, usize) -> Result<(), AdministratorError>,
    ) -> (windows::core::Result<()>, Option<AdministratorError>) {
        let mut ready = 0;
        let mut refused = unsafe { self.operation.SetOperationFlags(flags(numbered)) }
            .map_err(errors::failure)
            .err();
        while refused.is_none() && ready < length {
            match queue(&self.operation, ready) {
                Ok(()) => ready += 1,
                Err(error) => refused = Some(error),
            }
        }
        sink::locked(&self.receipt).shorten(ready);
        if ready == 0 {
            return (Ok(()), refused);
        }
        (unsafe { self.operation.PerformOperations() }, refused)
    }
}

/// An item by its literal path. Names the Shell would take for others are refused here,
/// before any effect: an ending space or dot, a stream, a device.
fn item(path: &Path) -> Result<IShellItem, AdministratorError> {
    let buffer = literal(path)?;
    unsafe { SHCreateItemFromParsingName(PCWSTR(buffer.as_ptr()), None) }.map_err(errors::failure)
}

fn literal(path: &Path) -> Result<Vec<u16>, AdministratorError> {
    super::windows_shell_delete::source_buffer(&[path.to_path_buf()])
        .map_err(|error| std::io::Error::new(std::io::ErrorKind::InvalidInput, error).into())
}

/// The folder and the name of an item to be, both checked.
fn placed(path: &Path) -> Result<(PathBuf, HSTRING), AdministratorError> {
    literal(path)?;
    match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => Ok((folder.to_path_buf(), HSTRING::from(name))),
        _ => Err(std::io::Error::from(std::io::ErrorKind::InvalidInput).into()),
    }
}

/// A folder item: a drive's root has no name of its own to check.
fn folder_item(folder: &Path) -> Result<IShellItem, AdministratorError> {
    if folder.file_name().is_some() {
        return item(folder);
    }
    let root = oxyde_platform_api::platform::hardware_paths::plain_path(folder);
    unsafe { SHCreateItemFromParsingName(&HSTRING::from(&*root), None) }.map_err(errors::failure)
}

impl Administrator for Elevated {
    fn create_folder(&self, path: &Path) -> Result<PathBuf, AdministratorError> {
        let (folder, name) = placed(path)?;
        self.change(path, Change::New, true, move |operation| {
            let folder = folder_item(&folder)?;
            unsafe { operation.NewItem(&folder, FILE_ATTRIBUTE_DIRECTORY.0, &name, None, None) }
                .map_err(errors::failure)
        })
    }

    fn create_file(
        &self,
        path: &Path,
        contents: Option<&Path>,
    ) -> Result<PathBuf, AdministratorError> {
        let (folder, name) = placed(path)?;
        let Some(contents) = contents.map(HeldSource::new).transpose()? else {
            return self.change(path, Change::New, true, move |operation| {
                let folder = folder_item(&folder)?;
                unsafe { operation.NewItem(&folder, FILE_ATTRIBUTE_NORMAL.0, &name, None, None) }
                    .map_err(errors::failure)
            });
        };
        // Held by the change itself too, which outlives this call when it is given up.
        let contents = Arc::new(contents);
        let source = contents.clone();
        let made = self.change(path, Change::Copy, true, move |operation| {
            let folder = folder_item(&folder)?;
            unsafe { operation.CopyItem(&item(source.path())?, &folder, &name, None) }
                .map_err(errors::failure)
        })?;
        contents.check_copy(&made)?;
        Ok(made)
    }

    fn rename(
        &self,
        path: &Path,
        destination: &Path,
        case_only: bool,
    ) -> Result<PathBuf, AdministratorError> {
        let (_, name) = placed(destination)?;
        let path = path.to_path_buf();
        // The entry's own name, spelled otherwise, is no collision.
        self.change(destination, Change::Rename, !case_only, move |operation| {
            unsafe { operation.RenameItem(&item(&path)?, &name, None) }.map_err(errors::failure)
        })
    }

    fn remove_empty_folder(&self, path: &Path) -> Result<(), AdministratorError> {
        let folder = path.to_path_buf();
        self.change(path, Change::Remove, false, move |operation| {
            unsafe { operation.DeleteItem(&item(&folder)?, None) }.map_err(errors::failure)
        })
        .map(drop)
    }

    fn copy_files(
        &self,
        files: Vec<ProtectedCopy>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        let length = files.len();
        let mut held = Vec::with_capacity(length);
        let mut refused = None;
        let mut parents: HashMap<PathBuf, Arc<HeldParents>> = HashMap::new();
        for copy in &files {
            let mut hold = || -> Result<_, AdministratorError> {
                let folder = copy.source.parent().unwrap_or(Path::new(""));
                let parents = match parents.get(folder) {
                    Some(parents) => parents.clone(),
                    None => {
                        let new = Arc::new(HeldParents::new(&copy.source)?);
                        parents.insert(folder.to_path_buf(), new.clone());
                        new
                    }
                };
                let source = HeldSource::below(parents, &copy.source)?;
                let (folder, name) = placed(&copy.path)?;
                Ok((source, folder, name))
            };
            match hold() {
                Ok(ready) => held.push(ready),
                Err(error) => {
                    refused = Some(error);
                    break;
                }
            }
        }
        let ready = held.len();
        let mut outcomes = Vec::with_capacity(length);
        if ready > 0 {
            let size = |copy: &ProtectedCopy| copy.file.metadata().map_or(0, |it| it.len());
            let batch = Batch {
                change: Change::Copy,
                numbered: true,
                control: Some(control.clone()),
                paths: files[..ready].iter().map(|it| it.path.clone()).collect(),
                awaited: files[..ready]
                    .iter()
                    .map(|copy| named(&copy.path, size(copy)))
                    .collect(),
            };
            // Held by the batch itself, which outlives this call when it is given up.
            outcomes = self.batch(batch, move |operation, index| {
                let (source, folder, name) = &held[index];
                let folder = folder_item(folder)?;
                unsafe { operation.CopyItem(&item(source.path())?, &folder, name, None) }
                    .map_err(errors::failure)
            });
        }
        follow_with(&mut outcomes, refused);
        outcomes.resize_with(length, || BatchOutcome::NotReached);
        outcomes
    }

    fn remove_files(
        &self,
        files: Vec<ProtectedRemoval>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        let length = files.len();
        let mut awaited = Vec::with_capacity(length);
        let mut refused = None;
        // Nobody writes in what was checked until it is gone.
        let mut guards = Vec::with_capacity(length);
        for removal in &files {
            let identity = super::platform().file_identity(&removal.file);
            match identity.and_then(|identity| {
                if removal.checked.is_some() {
                    guards.push(guard(removal)?);
                }
                Ok(identity)
            }) {
                Ok(identity) => awaited.push(Awaited::File(identity)),
                Err(error) => {
                    refused = Some(error);
                    break;
                }
            }
        }
        let paths: Vec<_> = files[..awaited.len()]
            .iter()
            .map(|removal| removal.path.clone())
            .collect();
        let mut outcomes = Vec::new();
        if !paths.is_empty() {
            let items = paths.clone();
            let batch = Batch {
                change: Change::Remove,
                numbered: false,
                control: Some(control.clone()),
                paths,
                awaited,
            };
            outcomes = self.batch(batch, move |operation, index| {
                let _held = &guards;
                unsafe { operation.DeleteItem(&item(&items[index])?, None) }
                    .map_err(errors::failure)
            });
        }
        follow_with(&mut outcomes, refused.map(AdministratorError::from));
        outcomes.resize_with(length, || BatchOutcome::NotReached);
        outcomes
    }

    fn replace_file(&self, path: &Path, destination: &Path) -> Result<(), AdministratorError> {
        let (_, name) = placed(destination)?;
        if path.parent() != destination.parent() {
            return Err(std::io::Error::from(std::io::ErrorKind::InvalidInput).into());
        }
        let path = path.to_path_buf();
        self.change(destination, Change::Rename, false, move |operation| {
            unsafe { operation.RenameItem(&item(&path)?, &name, None) }.map_err(errors::failure)
        })
        .map(drop)
    }
}

#[cfg(test)]
#[path = "windows_administrator/tests/changes.rs"]
mod tests;
