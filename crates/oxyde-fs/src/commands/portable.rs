//! What is done at once on a phone or a camera, and the copy an application opens. The
//! device answers these blocking calls; transfers are operations.
use crate::models::error::PORTABLE_DEVICE_GONE;
use crate::models::{CommandError, FileEntry};
use crate::platform::{platform, NewPortableFile, PortableContent};
use crate::systems::file_ops::portable::{local, open};
use crate::utils::portable_path;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, TryLockError};
use std::time::{Duration, SystemTime};

mod excerpt;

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

/// How long copies stay on the computer, and how much they may take.
struct Kept {
    time: Duration,
    bytes: u64,
}

const DAY: Duration = Duration::from_secs(24 * 60 * 60);
const OPENED: Kept = Kept {
    time: DAY.saturating_mul(7),
    bytes: 2 * 1024 * 1024 * 1024,
};
/// Only spare another transfer to a file looked at again.
const SHOWN: Kept = Kept {
    time: DAY,
    bytes: VIEWED_BYTES,
};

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
    let (folder, copy) = place(base, &entry);
    let complete = finished(&copy).is_some_and(|length| length == entry.size);
    if let Err(error) = clean(base, &folder, entry.size, &OPENED) {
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

/// Another content is another copy: an application may still hold the previous one.
fn place(base: &Path, entry: &FileEntry) -> (PathBuf, PathBuf) {
    let version = format!("{}\0{}\0{}", entry.path, entry.size, entry.modified);
    let version = blake3::hash(version.as_bytes()).to_hex();
    let folder = base.join(&version.as_str()[..NAME_LENGTH]);
    let copy = folder.join(local(&entry.name));
    (folder, copy)
}

/// The length of a copy marked as whole.
fn finished(copy: &Path) -> Option<u64> {
    let copied = std::fs::metadata(copy).ok()?;
    (copied.is_file() && copied.permissions().readonly()).then_some(copied.len())
}

/// The largest picture copied to be hovered, as the decoders read no more.
pub const PREVIEW_BYTES: u64 = 64 * 1024 * 1024;
/// The largest file copied to be viewed, half a minute for a Pixel 7.
pub const VIEWED_BYTES: u64 = 1024 * 1024 * 1024;
/// The largest picture read whole for its thumbnail, half a second for a Pixel 7. Smaller
/// ones take it less time than their thumbnail, which it often lacks, and which is that of
/// the camera: not turned upright.
pub const WHOLE_BYTES: u64 = 16 * 1024 * 1024;
/// A thumbnail takes some 10 KB.
const THUMBNAIL_BYTES: u64 = 2 * 1024 * 1024;

fn previews() -> io::Result<PathBuf> {
    Ok(platform()
        .protected_temporary_dir()?
        .join("oxyde-portable-previews"))
}

/// Copies the file at `path` where what shows it can read it, unless it is already there or
/// larger than `limit`. `copied` counts its bytes; setting `cancel` gives up.
pub fn preview_copy(
    path: &str,
    limit: u64,
    cancel: Arc<AtomicBool>,
    copied: &AtomicU64,
) -> Result<PathBuf, CommandError> {
    // The Viewer and a hover may ask for one picture together.
    static ONE_BY_ONE: Mutex<()> = Mutex::new(());
    let _turn = loop {
        match ONE_BY_ONE.try_lock() {
            Ok(turn) => break turn,
            Err(TryLockError::Poisoned(turn)) => break turn.into_inner(),
            Err(TryLockError::WouldBlock) => std::thread::sleep(Duration::from_millis(20)),
        }
        // A video being copied takes long.
        if cancel.load(Ordering::Acquire) {
            return Err(command_error(io::ErrorKind::Interrupted.into()));
        }
    };
    let entry = platform().portable_entry(path).map_err(command_error)?;
    if entry.size > limit {
        return Err(command_error(io::ErrorKind::FileTooLarge.into()));
    }
    preview_copy_in(&previews()?, &entry, |copy| {
        let whole = PortableContent::Whole;
        platform().read_portable(path, whole, limit, cancel, &mut |bytes| {
            copy.write_all(bytes)?;
            copied.fetch_add(bytes.len() as u64, Ordering::Relaxed);
            Ok(())
        })
    })
}

fn preview_copy_in(
    base: &Path,
    entry: &FileEntry,
    read: impl FnOnce(&mut std::fs::File) -> io::Result<()>,
) -> Result<PathBuf, CommandError> {
    let (folder, copy) = place(base, entry);
    // Whatever its length: an iPhone that converts a photo announces that of the original.
    if finished(&copy).is_some() {
        return Ok(copy);
    }
    if let Err(error) = clean(base, &folder, entry.size, &SHOWN) {
        log::warn!("Old previews of phone files not removed: {error}");
    }
    discard(&folder)?;
    std::fs::create_dir_all(&folder)?;
    let read = std::fs::File::create(&copy).and_then(|mut file| read(&mut file));
    if let Err(error) = read {
        if let Err(left) = discard(&folder) {
            log::debug!("Unfinished preview kept: {left}");
        }
        return Err(command_error(error));
    }
    set_read_only(&copy, true)?;
    Ok(copy)
}

/// What the thumbnail of a file of a device is made from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ThumbnailSource {
    /// The file, up to `WHOLE_BYTES`.
    Whole,
    /// The tags of a song.
    Cover,
    /// The first seconds of a video.
    Frame,
    /// The picture the device keeps, when it has one.
    Device,
}

/// The copy a thumbnail is made from, on the computer until dropped.
pub struct Thumbnail(PathBuf);

impl Thumbnail {
    pub fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Thumbnail {
    fn drop(&mut self) {
        if let Some(Err(error)) = self.0.parent().map(discard) {
            log::debug!("Thumbnail of a phone file not removed: {error}");
        }
    }
}

/// Reads what the thumbnail of the file at `path` is made from. A cover and the image of a
/// video take the few parts that hold them, or the `Whole` file from a device that gives none.
pub fn thumbnail(
    path: &str,
    source: ThumbnailSource,
    cancel: Arc<AtomicBool>,
) -> Result<Thumbnail, CommandError> {
    static NUMBER: AtomicU64 = AtomicU64::new(0);
    // Named like the other copies: `clean` removes it should Oxyde stop meanwhile.
    let number = NUMBER.fetch_add(1, Ordering::Relaxed) as u32;
    let folder = previews()?.join(format!("{:08x}{number:08x}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let name = match source {
        ThumbnailSource::Device => "thumbnail".into(),
        _ => local(path.rsplit('/').next().unwrap_or_default()),
    };
    // Dropped after `copy`, which would prevent its removal.
    let thumbnail = Thumbnail(folder.join(name));
    let mut copy = std::fs::File::create(thumbnail.path())?;
    read_thumbnail(path, source, cancel, &mut copy).map_err(command_error)?;
    Ok(thumbnail)
}

fn read_thumbnail(
    path: &str,
    source: ThumbnailSource,
    cancel: Arc<AtomicBool>,
    copy: &mut std::fs::File,
) -> io::Result<()> {
    let wanted = match source {
        ThumbnailSource::Cover => Some(excerpt::Wanted::Cover),
        ThumbnailSource::Frame => Some(excerpt::Wanted::Frame),
        ThumbnailSource::Whole | ThumbnailSource::Device => None,
    };
    if let Some(wanted) = wanted {
        platform().leave_holes(copy)?;
        let size = platform().portable_entry(path)?.size;
        let mut part = |offset, length| {
            let mut bytes = Vec::with_capacity(length as usize);
            let part = PortableContent::Part { offset, length };
            platform().read_portable(path, part, length, cancel.clone(), &mut |piece| {
                bytes.extend_from_slice(piece);
                Ok(())
            })?;
            Ok(bytes)
        };
        match excerpt::copy(wanted, size, &mut part, copy) {
            Err(error) if error.kind() == io::ErrorKind::Unsupported => copy.set_len(0)?,
            copied => return copied,
        }
    }
    let (content, limit) = match source {
        ThumbnailSource::Device => (PortableContent::Thumbnail, THUMBNAIL_BYTES),
        _ => (PortableContent::Whole, WHOLE_BYTES),
    };
    platform().read_portable(path, content, limit, cancel, &mut |piece| {
        copy.write_all(piece)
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
fn clean(base: &Path, current: &Path, incoming: u64, kept: &Kept) -> io::Result<()> {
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
            // A thumbnail may be dropped at this moment.
            let Ok(created) = std::fs::metadata(&folder).and_then(|folder| folder.modified())
            else {
                continue;
            };
            let bytes = std::fs::read_dir(&folder)
                .into_iter()
                .flatten()
                .filter_map(|file| file.ok()?.metadata().ok())
                .map(|file| file.len())
                .sum();
            copies.push((created, bytes, folder));
        }
    }
    for folder in outdated(copies, SystemTime::now(), incoming, kept) {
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
    kept: &Kept,
) -> Vec<PathBuf> {
    copies.sort();
    let mut total = copies.iter().map(|(_, bytes, _)| bytes).sum::<u64>() + incoming;
    copies.retain(|(created, bytes, _)| {
        let expired = now
            .duration_since(*created)
            .is_ok_and(|age| age >= kept.time);
        let dropped = expired || total > kept.bytes;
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
