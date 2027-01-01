//! Changes in folders the user may not write in, by GVfs's `admin://`, as Nautilus and gedit
//! use it: polkit asks for the password, then a daemon of GVfs acts as root for this process
//! alone, for the few minutes the system sets.
//!
//! The daemon follows the path it is given. Only a folder whose every parent the user cannot
//! change is therefore named to it: elsewhere, another program of the user could put a link
//! under that name meanwhile and lead the administrator astray.
use super::super::{
    leads_to_system_folder, Administrator, AdministratorError, BatchControl, BatchOutcome,
    DirectoryAttributes, LinkTarget, ProtectedChange, ProtectedCopy, ProtectedRemoval,
};
use super::library::{gio, GError, Gio, Object};
use super::{cancellation, failure, file_for_uri, try_mount, Failure, MountRefusal, Owned};
use super::{RemoteAnswer, CANCELLED};
use std::ffi::{c_uint, CStr, CString};
use std::fs::{File, Metadata};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::{FileExt, MetadataExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

mod parents;

// GIOErrorEnum.
const NOT_FOUND: i32 = 1;
const EXISTS: i32 = 2;
const NOT_EMPTY: i32 = 5;
const FILENAME_TOO_LONG: i32 = 9;
const INVALID_FILENAME: i32 = 10;
const NO_SPACE: i32 = 12;
const PERMISSION_DENIED: i32 = 14;
const NOT_MOUNTED: i32 = 16;
const CLOSED: i32 = 18;
const READ_ONLY: i32 = 21;
const BROKEN_PIPE: i32 = 44;
/// `G_FILE_COPY_NOFOLLOW_SYMLINKS | G_FILE_COPY_NO_FALLBACK_FOR_MOVE`: renamed or refused.
const MOVE: c_uint = 4 | 16;
/// `MOVE` and `G_FILE_COPY_OVERWRITE`.
const REPLACE: c_uint = 1 | MOVE;
const CREATE_PRIVATE: c_uint = 1;
const NOFOLLOW: c_uint = 1;
const BLOCK: usize = 1 << 20;
/// How long polkit's question may wait for its answer.
const PROMPT_PATIENCE: Duration = Duration::from_secs(5 * 60);
/// How long one change, or one block written, may go unanswered.
const CHANGE_PATIENCE: Duration = Duration::from_secs(60);

/// How long the change of an item may go unanswered. GVfs has polkit agree to each, which asks
/// again once the system has forgotten the answer: in the middle of a batch, the question then
/// comes from the change itself. `asked` when it has just been agreed to.
fn patience(asked: bool) -> Duration {
    if asked {
        CHANGE_PATIENCE
    } else {
        PROMPT_PATIENCE
    }
}

/// Whether the user's rights alone refuse `change`, where GVfs can act as administrator.
pub(in super::super) fn reach(change: ProtectedChange<'_>) -> bool {
    use super::super::{linux_bulk_expand, linux_write_access};
    let Some(folder) = change.folder().filter(|folder| folder.is_absolute()) else {
        return false;
    };
    // Nothing goes to the trash as administrator.
    if matches!(change, ProtectedChange::RemoveHolder { .. }) {
        return false;
    }
    !rustix::process::geteuid().is_root()
        && linux_write_access::write_refusal(folder)
            .is_some_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
        && !linux_bulk_expand::skipped_type(folder)
        && !change.taken().is_some_and(leads_to_system_folder)
        && parents::resolved(folder).is_ok()
        && supported()
}

/// Whether GVfs knows `admin://`: asked once, without a prompt.
fn supported() -> bool {
    static SUPPORTED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *SUPPORTED.get_or_init(|| {
        let Some(gio) = gio() else {
            return false;
        };
        // SAFETY: the default GVfs lives as long as the process, with its list of schemes, which
        // ends with a null pointer.
        unsafe {
            let vfs = (gio.g_vfs_get_default)();
            if vfs.is_null() {
                return false;
            }
            let mut scheme = (gio.g_vfs_get_supported_uri_schemes)(vfs);
            while !scheme.is_null() && !(*scheme).is_null() {
                if CStr::from_ptr(*scheme) == c"admin" {
                    return true;
                }
                scheme = scheme.add(1);
            }
            false
        }
    })
}

/// Has polkit ask, and waits for the answer.
pub(in super::super) fn ask(
    folder: &Path,
    cancel: &Arc<AtomicBool>,
) -> Result<Arc<dyn Administrator>, AdministratorError> {
    let gio = gio().ok_or_else(|| AdministratorError::Unavailable("GIO unavailable".into()))?;
    let administrator = Gvfs {
        gio,
        cancel: cancel.clone(),
    };
    administrator.authorized(&parents::resolved(folder)?)?;
    Ok(Arc::new(administrator))
}

struct Gvfs {
    gio: &'static Gio,
    cancel: Arc<AtomicBool>,
}

/// Every byte outside a plain set is escaped: names need not be UTF-8.
fn admin_uri(path: &Path) -> String {
    use std::fmt::Write;
    let mut uri = String::from("admin://");
    for byte in path.as_os_str().as_bytes() {
        match byte {
            b'/' | b'-' | b'.' | b'_' | b'~' => uri.push(char::from(*byte)),
            byte if byte.is_ascii_alphanumeric() => uri.push(char::from(*byte)),
            byte => {
                let _ = write!(uri, "%{byte:02X}");
            }
        }
    }
    uri
}

fn changed(failure: Failure) -> AdministratorError {
    let errno = match failure.code {
        Some(PERMISSION_DENIED) => return AdministratorError::Refused(failure.message),
        // Given up once asked for: root may have made it.
        Some(CANCELLED | NOT_MOUNTED | CLOSED | BROKEN_PIPE) => {
            return AdministratorError::Lost(failure.message)
        }
        Some(NOT_FOUND) => rustix::io::Errno::NOENT,
        Some(EXISTS) => rustix::io::Errno::EXIST,
        Some(NOT_EMPTY) => rustix::io::Errno::NOTEMPTY,
        Some(FILENAME_TOO_LONG) => rustix::io::Errno::NAMETOOLONG,
        Some(INVALID_FILENAME) => rustix::io::Errno::INVAL,
        Some(NO_SPACE) => rustix::io::Errno::NOSPC,
        Some(READ_ONLY) => rustix::io::Errno::ROFS,
        _ => return io::Error::other(failure.message).into(),
    };
    io::Error::from(errno).into()
}

impl Gvfs {
    /// Itself, for a change that also takes back what an operation cancelled since had made:
    /// the cancellation is not about it.
    fn taking_back(&self) -> Self {
        let cancelled = self.cancel.load(Ordering::Acquire);
        Self {
            gio: self.gio,
            cancel: if cancelled {
                Default::default()
            } else {
                self.cancel.clone()
            },
        }
    }

    fn file(&self, path: &Path) -> Result<Owned, AdministratorError> {
        file_for_uri(self.gio, &admin_uri(path))
            .map_err(|error| AdministratorError::Unavailable(error.to_string()))
    }

    /// One call of GIO, given up with `cancel` or after `patience`: its value, or the error it
    /// filled.
    fn call<R>(
        &self,
        patience: Duration,
        run: impl FnOnce(Object, *mut *mut GError) -> R,
    ) -> Result<(R, Option<Failure>), AdministratorError> {
        cancellation::watched(self.gio, &self.cancel, Some(patience), |cancellable| {
            let mut error: *mut GError = std::ptr::null_mut();
            let value = run(cancellable, &mut error);
            // SAFETY: GIO filled the error, which is taken here.
            let failure = (!error.is_null()).then(|| unsafe { failure(self.gio, error) });
            (value, failure)
        })
        .map(|watched| {
            let (value, failure) = watched.result;
            // Not the user's choice: a daemon that no longer answers is as good as gone.
            let failure = failure.map(|failure| match failure.code {
                Some(CANCELLED) if watched.expired => Failure {
                    code: Some(CLOSED),
                    ..failure
                },
                _ => failure,
            });
            (value, failure)
        })
        .ok_or_else(|| AdministratorError::Unavailable("GIO unavailable".into()))
    }

    /// Mounts `admin://`, then reads the type of `folder`: polkit asks before either answers.
    /// GVfs gives the same error for a refusal of polkit and one of root's, so that only this
    /// harmless question tells a missing agreement from a change root may not make.
    fn authorized(&self, folder: &Path) -> Result<(), AdministratorError> {
        let root = self.file(Path::new("/"))?;
        let mut never = |_: &super::RemotePrompt| RemoteAnswer::Cancel;
        try_mount(
            self.gio,
            &root,
            &mut never,
            &self.cancel,
            Some(PROMPT_PATIENCE),
        )
        .map_err(|refusal| match refusal {
            MountRefusal::Declined => AdministratorError::Declined,
            MountRefusal::Failed(failure) => asked(failure),
            MountRefusal::Unsupported | MountRefusal::NoAnswer => {
                AdministratorError::Unavailable("GVfs did not answer".into())
            }
        })?;
        let file = self.file(folder)?;
        let (info, refusal) = self.call(PROMPT_PATIENCE, |cancellable, error| {
            // SAFETY: a live file; the information returned is released here.
            Owned::new(self.gio, unsafe {
                (self.gio.g_file_query_info)(
                    file.1,
                    c"standard::type".as_ptr(),
                    0,
                    cancellable,
                    error,
                )
            })
        })?;
        match (info, refusal) {
            (Some(_), _) => Ok(()),
            (None, Some(failure)) => Err(asked(failure)),
            (None, None) => Err(AdministratorError::Unavailable("No answer".into())),
        }
    }

    /// The entry `path`, once its folder is checked again and polkit agrees still.
    fn entry(&self, path: &Path) -> Result<PathBuf, AdministratorError> {
        let invalid = || io::Error::from(io::ErrorKind::InvalidInput);
        let name = path.file_name().ok_or_else(invalid)?;
        let folder = parents::resolved(path.parent().ok_or_else(invalid)?)?;
        self.authorized(&folder)?;
        Ok(folder.join(name))
    }

    /// One change that GIO answers with a boolean.
    fn change(
        &self,
        run: impl FnOnce(Object, *mut *mut GError) -> i32,
    ) -> Result<(), AdministratorError> {
        self.change_within(CHANGE_PATIENCE, run)
    }

    fn change_within(
        &self,
        patience: Duration,
        run: impl FnOnce(Object, *mut *mut GError) -> i32,
    ) -> Result<(), AdministratorError> {
        match self.call(patience, run)? {
            (done, _) if done != 0 => Ok(()),
            (_, Some(failure)) => Err(changed(failure)),
            (_, None) => Err(io::Error::other("Unknown failure").into()),
        }
    }

    fn delete(&self, file: &Owned, patience: Duration) -> Result<(), AdministratorError> {
        // SAFETY: a live file.
        self.change_within(patience, |cancellable, error| unsafe {
            (self.gio.g_file_delete)(file.1, cancellable, error)
        })
    }

    /// `written` is told of each block, and may stop there.
    fn fill(
        &self,
        stream: &Owned,
        contents: &mut dyn Read,
        written: &mut dyn FnMut(usize) -> io::Result<()>,
    ) -> Result<(), AdministratorError> {
        let mut block = vec![0u8; BLOCK];
        loop {
            let read = match contents.read(&mut block) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            };
            let mut sent = 0usize;
            // SAFETY: a live stream, and `read` bytes of the block.
            self.change(|cancellable, error| unsafe {
                (self.gio.g_output_stream_write_all)(
                    stream.1,
                    block.as_ptr().cast(),
                    read,
                    &mut sent,
                    cancellable,
                    error,
                )
            })?;
            written(read)?;
        }
        Ok(())
    }

    /// Creates `file`, at `path`, with what `contents` holds: all of it, or nothing. Only its
    /// creation waits for `patience`: polkit is not asked about what is written then.
    #[allow(clippy::too_many_arguments)]
    fn write_new(
        &self,
        file: &Owned,
        path: &Path,
        patience: Duration,
        private: bool,
        contents: Option<&mut dyn Read>,
        begun: &dyn Fn(&Path),
        written: &mut dyn FnMut(usize) -> io::Result<()>,
    ) -> Result<(), AdministratorError> {
        let flags = if private { CREATE_PRIVATE } else { 0 };
        let (stream, refusal) = self.call(patience, |cancellable, error| {
            // SAFETY: a live file; creation refuses a taken name. The stream is released here.
            Owned::new(self.gio, unsafe {
                (self.gio.g_file_create)(file.1, flags, cancellable, error)
            })
        })?;
        let Some(stream) = stream else {
            return Err(match refusal {
                Some(failure) => changed(failure),
                None => io::Error::other("Unknown failure").into(),
            });
        };
        begun(path);
        let filled = contents.map_or(Ok(()), |contents| self.fill(&stream, contents, written));
        // SAFETY: a live stream, closed whatever was written.
        let closed = self.change(|cancellable, error| unsafe {
            (self.gio.g_output_stream_close)(stream.1, cancellable, error)
        });
        filled.and(closed).map_err(|error| {
            // Created by this very call: a file cut short is not left behind.
            let partial = Self {
                gio: self.gio,
                cancel: Default::default(),
            };
            let Err(left) = partial.delete(file, CHANGE_PATIENCE) else {
                return error;
            };
            log::warn!("Cannot remove the partial {}: {left}", path.display());
            // GVfs ended in the middle of a write only breaks its stream: what is left tells.
            match error {
                AdministratorError::Lost(_) => error,
                error => AdministratorError::Lost(error.to_string()),
            }
        })
    }

    fn copy(
        &self,
        copy: &ProtectedCopy,
        folder: &Path,
        patience: Duration,
        control: &BatchControl,
    ) -> Result<(), AdministratorError> {
        let name = copy
            .path
            .file_name()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let metadata = copy.file.metadata()?;
        let kept = if copy.private { 0o700 } else { 0o777 };
        let mode = mode(copy.mode.unwrap_or_else(|| metadata.mode())) & kept;
        // Whom the source keeps out must not read its copy meanwhile either.
        let private = mode & 0o044 != 0o044;
        let file = self.file(&folder.join(name))?;
        let before = control.bytes.load(Ordering::Relaxed);
        self.write_new(
            &file,
            &copy.path,
            patience,
            private,
            Some(&mut FromStart(&copy.file, 0)),
            &|path| {
                if let Some(begun) = &control.begun {
                    begun(path);
                }
            },
            &mut |bytes| {
                control.bytes.fetch_add(bytes as u64, Ordering::Relaxed);
                if control.proceeds(&mut || {}) {
                    Ok(())
                } else {
                    Err(io::ErrorKind::Interrupted.into())
                }
            },
        )
        .inspect_err(|_| control.bytes.store(before, Ordering::Relaxed))?;
        let made = if private { 0o600 } else { 0o644 };
        self.dress(&file, &copy.path, (mode != made).then_some(mode), &metadata);
        Ok(())
    }

    /// Gives `file` the mode and the date of its source, where its volume keeps them.
    fn dress(&self, file: &Owned, path: &Path, mode: Option<u32>, source: &Metadata) {
        let mut kept = mode.map_or(Ok(()), |mode| self.set_small(file, c"unix::mode", mode));
        if let Ok(seconds) = u64::try_from(source.mtime()) {
            kept = kept.and(self.date(file, seconds, source.mtime_nsec() as u32));
        }
        if let Err(error) = kept {
            log::warn!("Attributes not kept for {}: {error}", path.display());
        }
    }

    fn set_small(&self, file: &Owned, name: &CStr, value: u32) -> Result<(), AdministratorError> {
        let small = |name: &CStr, value: u32| {
            // SAFETY: a live file, a name that ends with a null.
            self.change(|cancellable, error| unsafe {
                (self.gio.g_file_set_attribute_uint32)(
                    file.1,
                    name.as_ptr(),
                    value,
                    NOFOLLOW,
                    cancellable,
                    error,
                )
            })
        };
        small(name, value)
    }

    /// Dates the item itself, a link not being followed.
    fn date(&self, file: &Owned, seconds: u64, nanos: u32) -> Result<(), AdministratorError> {
        // SAFETY: a live file, a name that ends with a null.
        let seconds = self.change(|cancellable, error| unsafe {
            (self.gio.g_file_set_attribute_uint64)(
                file.1,
                c"time::modified".as_ptr(),
                seconds,
                NOFOLLOW,
                cancellable,
                error,
            )
        });
        seconds.and(self.set_small(file, c"time::modified-usec", nanos / 1000))
    }

    /// The real folder of `path`, checked and agreed once for the items of one folder that
    /// follow each other: `known` is the last one. Whether it served again.
    fn folder_of(
        &self,
        known: &mut Option<(PathBuf, PathBuf)>,
        path: &Path,
    ) -> Result<(PathBuf, bool), AdministratorError> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        if let Some((_, resolved)) = known.as_ref().filter(|(known, _)| known == parent) {
            return Ok((resolved.clone(), true));
        }
        let resolved = parents::resolved(parent)?;
        self.authorized(&resolved)?;
        *known = Some((parent.to_path_buf(), resolved.clone()));
        Ok((resolved, false))
    }

    /// Removes the item of `folder`, already checked, if it is still the one expected.
    fn remove(
        &self,
        removal: &ProtectedRemoval,
        folder: &Path,
        patience: Duration,
    ) -> Result<(), AdministratorError> {
        let name = removal.path.file_name();
        let name = name.ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let path = folder.join(name);
        let (found, expected) = (std::fs::symlink_metadata(&path)?, removal.file.metadata()?);
        if found.is_dir()
            || (found.dev(), found.ino()) != (expected.dev(), expected.ino())
            || !removal.unchanged(&found)
        {
            return Err(io::Error::from(io::ErrorKind::InvalidData).into());
        }
        self.delete(&self.file(&path)?, patience)
    }

    /// Renamed in its folder, neither copied nor followed: `flags` tell whether over a taken
    /// name.
    fn give_name(
        &self,
        path: &Path,
        destination: &Path,
        flags: c_uint,
    ) -> Result<(), AdministratorError> {
        let source = self.entry(path)?;
        let name = destination
            .file_name()
            .filter(|_| path.parent() == destination.parent())
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let target = self.file(&source.with_file_name(name))?;
        let source = self.file(&source)?;
        // SAFETY: two live files.
        self.change(|cancellable, error| unsafe {
            (self.gio.g_file_move)(
                source.1,
                target.1,
                flags,
                cancellable,
                None,
                std::ptr::null_mut(),
                error,
            )
        })
    }

    /// `run` on each item, up to the first that fails or the cancellation.
    fn each<T>(
        items: Vec<T>,
        control: &BatchControl,
        mut run: impl FnMut(&T) -> Result<PathBuf, AdministratorError>,
    ) -> Vec<BatchOutcome> {
        let mut stopped = false;
        let outcome = |item: &T| {
            if stopped || !control.proceeds(&mut || {}) {
                return BatchOutcome::NotReached;
            }
            match run(item) {
                Ok(path) => BatchOutcome::Done(path),
                Err(error) => {
                    stopped = true;
                    BatchOutcome::Failed(error)
                }
            }
        };
        items.iter().map(outcome).collect()
    }
}

/// The mode of a file root owns, copied from one of the user: never another's to change, nor
/// run with root's rights.
fn mode(source: u32) -> u32 {
    source & 0o755
}

/// Read by position: others share the handle.
struct FromStart<'a>(&'a File, u64);

impl Read for FromStart<'_> {
    fn read(&mut self, block: &mut [u8]) -> io::Result<usize> {
        let read = self.0.read_at(block, self.1)?;
        self.1 += read as u64;
        Ok(read)
    }
}

/// A failure before any change. GVfs answers the same for a question dismissed, a refusal of
/// polkit and a session without an agent to ask: silence would leave the last two unexplained.
fn asked(failure: Failure) -> AdministratorError {
    match failure.code {
        Some(CANCELLED) => AdministratorError::Declined,
        _ => AdministratorError::Unavailable(failure.message),
    }
}

impl Administrator for Gvfs {
    fn create_folder(&self, path: &Path) -> Result<PathBuf, AdministratorError> {
        let file = self.file(&self.entry(path)?)?;
        // SAFETY: a live file.
        self.change(|cancellable, error| unsafe {
            (self.gio.g_file_make_directory)(file.1, cancellable, error)
        })?;
        Ok(path.to_path_buf())
    }

    fn create_file(
        &self,
        path: &Path,
        contents: Option<&Path>,
    ) -> Result<PathBuf, AdministratorError> {
        // Opened with the user's rights, and first: root never reads it.
        let mut contents = contents.map(File::open).transpose()?;
        let file = self.file(&self.entry(path)?)?;
        let contents = contents.as_mut().map(|contents| contents as &mut dyn Read);
        let quiet = &|_: &Path| {};
        let written = &mut |_| Ok(());
        self.write_new(
            &file,
            path,
            CHANGE_PATIENCE,
            false,
            contents,
            quiet,
            written,
        )?;
        Ok(path.to_path_buf())
    }

    fn rename(
        &self,
        path: &Path,
        destination: &Path,
        _case_only: bool,
    ) -> Result<PathBuf, AdministratorError> {
        self.give_name(path, destination, MOVE)?;
        Ok(destination.to_path_buf())
    }

    fn remove_empty_folder(&self, path: &Path) -> Result<(), AdministratorError> {
        let side = self.taking_back();
        let path = side.entry(path)?;
        // GIO removes a file or a link the same way.
        if !std::fs::symlink_metadata(&path)?.is_dir() {
            return Err(io::Error::from(io::ErrorKind::NotADirectory).into());
        }
        let file = side.file(&path)?;
        side.delete(&file, CHANGE_PATIENCE)
    }

    fn copy_files(
        &self,
        files: Vec<ProtectedCopy>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        let mut known = None;
        Self::each(files, control, |copy| {
            let (folder, again) = self.folder_of(&mut known, &copy.path)?;
            self.copy(copy, &folder, patience(!again), control)?;
            Ok(copy.path.clone())
        })
    }

    fn remove_files(
        &self,
        files: Vec<ProtectedRemoval>,
        control: &Arc<BatchControl>,
    ) -> Vec<BatchOutcome> {
        // Also once the operation is cancelled: `control` tells for these.
        let side = Self {
            gio: self.gio,
            cancel: control.cancel.clone(),
        };
        let mut known = None;
        Self::each(files, control, |removal| {
            let (folder, again) = side.folder_of(&mut known, &removal.path)?;
            match side.remove(removal, &folder, patience(!again)) {
                // Nothing was done: the agreement may have ended since the first of them.
                Err(AdministratorError::Refused(_)) if again => {
                    side.authorized(&folder)?;
                    side.remove(removal, &folder, patience(true))?;
                }
                removed => removed?,
            }
            Ok(removal.path.clone())
        })
    }

    fn replace_file(&self, path: &Path, destination: &Path) -> Result<(), AdministratorError> {
        self.give_name(path, destination, REPLACE)
    }

    fn create_link(&self, path: &Path, target: &LinkTarget) -> Result<(), AdministratorError> {
        let value = CString::new(target.data())
            .map_err(|_| io::Error::from(io::ErrorKind::InvalidInput))?;
        let file = self.file(&self.entry(path)?)?;
        // SAFETY: a live file, a string that lives for the call; a taken name is refused.
        self.change(|cancellable, error| unsafe {
            (self.gio.g_file_make_symbolic_link)(file.1, value.as_ptr(), cancellable, error)
        })?;
        let modified = target.modified();
        let since = modified.and_then(|date| date.duration_since(SystemTime::UNIX_EPOCH).ok());
        if let Some(since) = since {
            if let Err(error) = self.date(&file, since.as_secs(), since.subsec_nanos()) {
                log::debug!("Date of the link {} not kept: {error}", path.display());
            }
        }
        Ok(())
    }

    fn restore_folder(
        &self,
        path: &Path,
        source: &DirectoryAttributes,
    ) -> Result<(), AdministratorError> {
        let entry = self.entry(path)?;
        if !std::fs::symlink_metadata(&entry)?.is_dir() {
            return Err(io::Error::from(io::ErrorKind::NotADirectory).into());
        }
        let mode = source.mode.map_or_else(
            || mode(source.metadata.mode()) | 0o700,
            // Root goes into a folder closed to its owner all the same.
            mode,
        );
        self.dress(&self.file(&entry)?, path, Some(mode), &source.metadata);
        Ok(())
    }

    fn read(
        &self,
        path: &Path,
        each: &mut dyn FnMut(&[u8]) -> io::Result<()>,
    ) -> Result<(), AdministratorError> {
        let side = self.taking_back();
        let file = side.file(&side.entry(path)?)?;
        let (stream, refusal) = side.call(CHANGE_PATIENCE, |cancellable, error| {
            // SAFETY: a live file. The stream is released here.
            Owned::new(side.gio, unsafe {
                (side.gio.g_file_read)(file.1, cancellable, error)
            })
        })?;
        let stream = stream.ok_or_else(|| match refusal {
            Some(failure) => changed(failure),
            None => io::Error::other("Unknown failure").into(),
        })?;
        let mut block = vec![0u8; BLOCK];
        loop {
            let (read, refusal) = side.call(CHANGE_PATIENCE, |cancellable, error| {
                // SAFETY: a live stream, and a block of that size.
                unsafe {
                    (side.gio.g_input_stream_read)(
                        stream.1,
                        block.as_mut_ptr().cast(),
                        BLOCK,
                        cancellable,
                        error,
                    )
                }
            })?;
            match (read, refusal) {
                (_, Some(failure)) => return Err(changed(failure)),
                (0, None) => return Ok(()),
                (read, None) => each(&block[..usize::try_from(read).unwrap_or_default()])?,
            }
        }
    }
}

#[cfg(test)]
#[path = "administrator/tests/changes.rs"]
mod tests;
