//! What is done at once on a phone or a camera, and the copy an application opens. The
//! device answers these blocking calls; transfers are operations.
use crate::models::error::PORTABLE_DEVICE_GONE;
use crate::models::CommandError;
use crate::platform::{platform, NewPortableFile};
use crate::systems::file_ops::portable::{local, open};
use crate::utils::portable_path;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

fn command_error(error: io::Error) -> CommandError {
    match error.kind() {
        // The interface recognizes the refusals of the computer's disks by these.
        io::ErrorKind::AlreadyExists => CommandError::IoError("already exists".into()),
        io::ErrorKind::NotFound => CommandError::PathNotFound(error.to_string()),
        io::ErrorKind::PermissionDenied => CommandError::AccessDenied(error.to_string()),
        io::ErrorKind::InvalidInput => CommandError::PathError(error.to_string()),
        io::ErrorKind::NotConnected => {
            log::warn!("Portable device lost: {error}");
            CommandError::SystemError(PORTABLE_DEVICE_GONE.into())
        }
        _ => CommandError::SystemError(error.to_string()),
    }
}

/// Creates a folder or an empty file under the first of `names` that is free. Its path.
pub fn create(
    folder: &str,
    is_dir: bool,
    names: impl Iterator<Item = String>,
) -> Result<String, CommandError> {
    let mut device = open(folder).map_err(command_error)?;
    for name in names {
        let created = if is_dir {
            device.create_folder(folder, &name)
        } else {
            let file = NewPortableFile {
                folder,
                name: &name,
                size: 0,
                modified: None,
            };
            device.write(&file, &mut |_| Ok(0))
        };
        match created {
            Ok(()) => return Ok(portable_path::child(folder, &name)),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(command_error(error)),
        }
    }
    Err(command_error(io::ErrorKind::AlreadyExists.into()))
}

/// Renames in its folder. A name with a separator is refused: a path would write another.
pub fn rename(path: &str, new_path: &str) -> Result<(), CommandError> {
    let moved = || CommandError::PathError("Rename must stay in the folder".into());
    let (folder, _) = portable_path::split(path).ok_or_else(moved)?;
    let (new_folder, name) = portable_path::split(new_path).ok_or_else(moved)?;
    if !portable_path::same_path(&folder, &new_folder) {
        return Err(moved());
    }
    open(path)
        .and_then(|mut device| device.rename(path, &name))
        .map_err(command_error)
}

/// The copy an application opens in place of a file of a device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenedCopy {
    /// Holds nothing else: where the file is to be copied.
    pub folder: PathBuf,
    pub path: PathBuf,
    /// Already there from an earlier opening, for the file as it still is.
    pub complete: bool,
}

const KEPT_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);
const KEPT_BYTES: u64 = 2 * 1024 * 1024 * 1024;

/// Prepares the copy of the file at `path`, and drops the old ones.
pub fn prepare_opening(path: &str) -> Result<OpenedCopy, CommandError> {
    let base = platform()
        .protected_temporary_dir()?
        .join("oxyde-portable-open");
    prepare_opening_in(&base, path)
}

fn prepare_opening_in(base: &Path, path: &str) -> Result<OpenedCopy, CommandError> {
    let entry = open(path)
        .and_then(|mut device| device.entry(path))
        .map_err(command_error)?;
    // Another content is another copy: an application may still hold the previous one.
    let version = format!("{}\0{}\0{}", entry.path, entry.size, entry.modified);
    let version = blake3::hash(version.as_bytes()).to_hex();
    let folder = base.join(&version.as_str()[..NAME_LENGTH]);
    let copy = folder.join(local(&entry.name));
    let complete = std::fs::metadata(&copy).is_ok_and(|copied| {
        copied.is_file() && copied.len() == entry.size && copied.permissions().readonly()
    });
    if let Err(error) = clean(base, &folder, entry.size) {
        log::warn!("Old copies of phone files not removed: {error}");
    }
    if !complete {
        discard(&folder)?;
        std::fs::create_dir_all(&folder)?;
    }
    Ok(OpenedCopy {
        folder,
        path: copy,
        complete,
    })
}

/// Marks the copy as whole. Read-only, so that the application says at once that what is
/// written in it does not reach the phone.
pub fn finish_opening(copy: &OpenedCopy) -> io::Result<()> {
    set_read_only(&copy.path, true)
}

/// Length of the names of the folders, taken from a hash.
const NAME_LENGTH: usize = 16;

fn set_read_only(path: &Path, read_only: bool) -> io::Result<()> {
    let mut permissions = std::fs::metadata(path)?.permissions();
    if permissions.readonly() == read_only {
        return Ok(());
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        permissions.set_mode(if read_only { 0o400 } else { 0o600 });
    }
    #[cfg(not(unix))]
    permissions.set_readonly(read_only);
    std::fs::set_permissions(path, permissions)
}

/// Removes the folder of a copy, which holds files only.
fn discard(folder: &Path) -> io::Result<()> {
    let files = match std::fs::read_dir(folder) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        files => files?,
    };
    for file in files {
        let file = file?.path();
        set_read_only(&file, false)?;
        std::fs::remove_file(&file)?;
    }
    std::fs::remove_dir(folder)
}

/// Drops the copies too old, then the oldest until `incoming` bytes fit with the others.
/// One still open in an application stays: the system refuses to remove it.
fn clean(base: &Path, current: &Path, incoming: u64) -> io::Result<()> {
    let folders = match std::fs::read_dir(base) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        folders => folders?,
    };
    let mut copies = Vec::new();
    for folder in folders {
        let folder = folder?;
        let ours = folder.file_type()?.is_dir()
            && folder.file_name().to_str().is_some_and(|name| {
                name.len() == NAME_LENGTH && name.bytes().all(|byte| byte.is_ascii_hexdigit())
            });
        let folder = folder.path();
        if ours && folder != current {
            let created = std::fs::metadata(&folder)?.modified()?;
            let bytes = std::fs::read_dir(&folder)?
                .filter_map(|file| file.ok()?.metadata().ok())
                .map(|file| file.len())
                .sum();
            copies.push((created, bytes, folder));
        }
    }
    for folder in outdated(copies, SystemTime::now(), incoming) {
        if let Err(error) = discard(&folder) {
            log::debug!("Copy kept in {}: {error}", folder.display());
        }
    }
    Ok(())
}

/// Among `copies`, with their date and size, those to drop.
fn outdated(
    mut copies: Vec<(SystemTime, u64, PathBuf)>,
    now: SystemTime,
    incoming: u64,
) -> Vec<PathBuf> {
    copies.sort();
    let mut total = copies.iter().map(|(_, bytes, _)| bytes).sum::<u64>() + incoming;
    copies.retain(|(created, bytes, _)| {
        let expired = now
            .duration_since(*created)
            .is_ok_and(|age| age >= KEPT_FOR);
        let dropped = expired || total > KEPT_BYTES;
        if dropped {
            total -= bytes;
        }
        dropped
    });
    copies.into_iter().map(|(_, _, folder)| folder).collect()
}

#[cfg(test)]
#[path = "portable/tests/actions.rs"]
mod tests;
