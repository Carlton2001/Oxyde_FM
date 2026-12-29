//! Changes in folders the user may not write in, by GVfs's `admin://`, as Nautilus and gedit
//! use it: polkit asks for the password, then a daemon of GVfs acts as root for this process
//! alone, for the few minutes the system sets.
//!
//! The daemon follows the path it is given. Only a folder whose every parent the user cannot
//! change is therefore named to it: elsewhere, another program of the user could put a link
//! under that name meanwhile and lead the administrator astray.
use super::super::{Administrator, AdministratorError, ProtectedChange};
use super::library::{gio, GError, Gio, Object};
use super::{cancellation, failure, file_for_uri, try_mount, Failure, MountRefusal, Owned};
use super::{RemoteAnswer, CANCELLED};
use std::ffi::{c_uint, CStr};
use std::io::{self, Read};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::Arc;
use std::time::Duration;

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
const MOVE: c_uint = 2 | 8;
const BLOCK: usize = 1 << 20;
/// How long polkit's question may wait for its answer.
const PROMPT_PATIENCE: Duration = Duration::from_secs(5 * 60);
/// How long one change, or one block written, may go unanswered.
const CHANGE_PATIENCE: Duration = Duration::from_secs(60);

/// Whether the user's rights alone refuse `change`, where GVfs can act as administrator.
pub(in super::super) fn reach(change: ProtectedChange<'_>) -> bool {
    use super::super::{linux_bulk_expand, linux_write_access};
    let Some(folder) = change.folder().filter(|folder| folder.is_absolute()) else {
        return false;
    };
    !rustix::process::geteuid().is_root()
        && linux_write_access::write_refusal(folder)
            .is_some_and(|error| error.kind() == io::ErrorKind::PermissionDenied)
        && !linux_bulk_expand::skipped_type(folder)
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
        match self.call(CHANGE_PATIENCE, run)? {
            (done, _) if done != 0 => Ok(()),
            (_, Some(failure)) => Err(changed(failure)),
            (_, None) => Err(io::Error::other("Unknown failure").into()),
        }
    }

    fn delete(&self, file: &Owned) -> Result<(), AdministratorError> {
        // SAFETY: a live file.
        self.change(|cancellable, error| unsafe {
            (self.gio.g_file_delete)(file.1, cancellable, error)
        })
    }

    fn fill(&self, stream: &Owned, contents: &mut dyn Read) -> Result<(), AdministratorError> {
        let mut block = vec![0u8; BLOCK];
        loop {
            let read = match contents.read(&mut block) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(error.into()),
            };
            let mut written = 0usize;
            // SAFETY: a live stream, and `read` bytes of the block.
            self.change(|cancellable, error| unsafe {
                (self.gio.g_output_stream_write_all)(
                    stream.1,
                    block.as_ptr().cast(),
                    read,
                    &mut written,
                    cancellable,
                    error,
                )
            })?;
        }
        Ok(())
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
        let mut contents = contents.map(std::fs::File::open).transpose()?;
        let file = self.file(&self.entry(path)?)?;
        let (stream, refusal) = self.call(CHANGE_PATIENCE, |cancellable, error| {
            // SAFETY: a live file; creation refuses a taken name. The stream is released here.
            Owned::new(self.gio, unsafe {
                (self.gio.g_file_create)(file.1, 0, cancellable, error)
            })
        })?;
        let Some(stream) = stream else {
            return Err(match refusal {
                Some(failure) => changed(failure),
                None => io::Error::other("Unknown failure").into(),
            });
        };
        let filled = contents
            .as_mut()
            .map_or(Ok(()), |contents| self.fill(&stream, contents));
        // SAFETY: a live stream, closed whatever was written.
        let closed = self.change(|cancellable, error| unsafe {
            (self.gio.g_output_stream_close)(stream.1, cancellable, error)
        });
        if let Err(error) = filled.and(closed) {
            // Created by this very call: a file cut short is not left behind.
            let partial = Self {
                gio: self.gio,
                cancel: Default::default(),
            };
            if let Err(left) = partial.delete(&file) {
                log::warn!("Cannot remove the partial {}: {left}", path.display());
            }
            return Err(error);
        }
        Ok(path.to_path_buf())
    }

    fn rename(
        &self,
        path: &Path,
        destination: &Path,
        _case_only: bool,
    ) -> Result<PathBuf, AdministratorError> {
        let source = self.entry(path)?;
        let name = destination
            .file_name()
            .filter(|_| path.parent() == destination.parent())
            .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
        let target = self.file(&source.with_file_name(name))?;
        let source = self.file(&source)?;
        // SAFETY: two live files; neither is copied nor followed, and a taken name is refused.
        self.change(|cancellable, error| unsafe {
            (self.gio.g_file_move)(
                source.1,
                target.1,
                MOVE,
                cancellable,
                None,
                std::ptr::null_mut(),
                error,
            )
        })?;
        Ok(destination.to_path_buf())
    }

    fn remove_empty_folder(&self, path: &Path) -> Result<(), AdministratorError> {
        let path = self.entry(path)?;
        // GIO removes a file or a link the same way.
        if !std::fs::symlink_metadata(&path)?.is_dir() {
            return Err(io::Error::from(io::ErrorKind::NotADirectory).into());
        }
        let file = self.file(&path)?;
        self.delete(&file)
    }
}

#[cfg(test)]
#[path = "administrator/tests/changes.rs"]
mod tests;
