//! Permanent deletion of a tree through descriptors: links are removed, never
//! followed; a folder goes after its content, through its held parent; another file
//! system or a bind mount, inside or selected, is never entered. Pause and cancellation
//! are checked before each item. A folder found not empty after a pass that removed
//! something is listed again: FUSE and network listings can skip entries that go.
//! An item that cannot go is reported, and the rest goes without it.
use super::linux_mount_place::{status, status_of, Place};
use rustix::{
    fs::{AtFlags, FileType, Mode, OFlags},
    io::Errno,
};
use std::{
    collections::HashSet,
    ffi::{OsStr, OsString},
    fs::File,
    io,
    os::{
        fd::{AsFd, BorrowedFd, OwnedFd},
        unix::ffi::OsStrExt,
    },
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Mutex,
    },
};

/// `BTRFS_SUPER_MAGIC`: its tree locks serialise concurrent removals.
const BTRFS: i64 = 0x9123_683e;

type Checkpoint<'a> = &'a (dyn Fn() -> io::Result<()> + Sync);
/// Told each item that cannot go; its error ends the removal.
type Refused<'a> = &'a (dyn Fn(&Path, io::Error) -> io::Result<()> + Sync);

/// A folder being emptied, through a single descriptor: the open file limit bounds the
/// depth reached.
struct Frame {
    dir: rustix::fs::Dir,
    path: PathBuf,
    /// Something went since the listing last started.
    removed: bool,
    /// The children that stay, already reported.
    left: HashSet<OsString>,
}

impl Frame {
    fn fd(&self) -> io::Result<BorrowedFd<'_>> {
        self.dir.fd().map_err(|error| located(&self.path, error))
    }
}

enum Step {
    Removed,
    Skipped,
    Enter(Frame),
    /// A child that cannot go.
    Refused(OsString, io::Error),
    /// The folder cannot be listed further.
    Unlisted(io::Error),
    End,
}

/// Measured: on Btrfs, removing several folders at once is about 10 % slower than one
/// after the other; on ext4 it is 2.5 to 3 times faster.
pub(super) fn parallel(path: &Path) -> bool {
    let folder = path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
        .unwrap_or(path);
    rustix::fs::statfs(folder).map_or(true, |stat| stat.f_type != BTRFS)
}

fn located(path: &Path, error: impl Into<io::Error>) -> io::Error {
    let error = error.into();
    io::Error::new(error.kind(), format!("{}: {error}", path.display()))
}

fn not_entered(path: &Path) -> io::Error {
    io::Error::other(crate::models::error::MountNotEntered {
        path: path.to_string_lossy().into_owned(),
    })
}

/// A mount point inside the folder `frame` holds, from the mount table. A Btrfs subvolume
/// is not mounted: the walk itself stops at it.
fn mounted_inside(frame: &Frame) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    let own = std::fs::read_link(format!("/proc/self/fd/{}", frame.fd().ok()?.as_raw_fd())).ok()?;
    crate::platform::platform()
        .volumes()
        .mount_points()
        .into_iter()
        .map(PathBuf::from)
        .find(|point| point != &own && point.starts_with(&own))
}

/// Opens a child folder that `status` described, refusing a replacement or another mount.
fn enter(
    parent: BorrowedFd,
    name: &OsStr,
    path: &Path,
    place: Place,
    inode: u64,
) -> io::Result<Frame> {
    let flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC;
    let fd = rustix::fs::openat(parent, name, flags, Mode::empty())
        .map_err(|error| located(path, error))?;
    let opened = status_of(&fd).map_err(|error| located(path, error))?;
    if (opened.place, opened.inode) != (place, inode) {
        return Err(located(
            path,
            io::Error::other("folder changed during deletion"),
        ));
    }
    let dir = rustix::fs::Dir::new(fd).map_err(|error| located(path, error))?;
    Ok(Frame {
        dir,
        path: path.to_path_buf(),
        removed: false,
        left: HashSet::new(),
    })
}

/// Next child of `folder`: non-directories are removed in place, an ordinary subfolder
/// is opened and returned. Only the checkpoint is an error.
fn next_child(folder: &mut Frame, boundary: Place, checkpoint: Checkpoint) -> io::Result<Step> {
    let entry = match folder.dir.read() {
        Some(Ok(entry)) => entry,
        Some(Err(error)) => return Ok(Step::Unlisted(located(&folder.path, error))),
        None => return Ok(Step::End),
    };
    let name = OsString::from(OsStr::from_bytes(entry.file_name().to_bytes()));
    if name == "." || name == ".." || folder.left.contains(&name) {
        return Ok(Step::Skipped);
    }
    checkpoint()?;
    let fd = folder.fd()?;
    // What the listing tells is no folder goes without being asked about: a folder that took its
    // place is refused (`EISDIR`). Any failure takes the longer way, which explains it.
    if !matches!(entry.file_type(), FileType::Directory | FileType::Unknown)
        && rustix::fs::unlinkat(fd, name.as_os_str(), AtFlags::empty()).is_ok()
    {
        return Ok(Step::Removed);
    }
    let path = folder.path.join(&name);
    let refused = |error| Ok(Step::Refused(name.clone(), error));
    let item = match status(fd, name.as_os_str()) {
        Ok(item) => item,
        Err(Errno::NOENT) => return Ok(Step::Skipped),
        Err(error) => return refused(located(&path, error)),
    };
    if item.kind != FileType::Directory {
        return match rustix::fs::unlinkat(fd, name.as_os_str(), AtFlags::empty()) {
            Ok(()) => Ok(Step::Removed),
            Err(Errno::NOENT) => Ok(Step::Skipped),
            Err(error) => refused(located(&path, error)),
        };
    }
    if !boundary.holds(item.place) {
        return refused(not_entered(&path));
    }
    enter(fd, &name, &path, item.place, item.inode)
        .map_or_else(refused, |child| Ok(Step::Enter(child)))
}

/// Removes `root` and all that can go under it; `holder` is the held parent of `root`.
/// Whether `root` itself went: a folder stays with the items it still holds.
fn drain(
    root: Frame,
    holder: BorrowedFd,
    boundary: Place,
    checkpoint: Checkpoint,
    refused: Refused,
) -> io::Result<bool> {
    let mut stack = vec![root];
    loop {
        let top = stack.last_mut().expect("a frame");
        let gone = match next_child(top, boundary, checkpoint)? {
            Step::Enter(child) => {
                stack.push(child);
                continue;
            }
            Step::Removed => {
                top.removed = true;
                continue;
            }
            Step::Skipped => continue,
            Step::Refused(name, error) => {
                refused(&top.path.join(&name), error)?;
                top.left.insert(name);
                continue;
            }
            Step::Unlisted(error) => {
                refused(&top.path, error)?;
                false
            }
            // Listed again without what was reported, for the entries the listing passed.
            Step::End if !top.left.is_empty() && top.removed => {
                top.removed = false;
                top.dir.rewind();
                continue;
            }
            Step::End if !top.left.is_empty() => false,
            Step::End => {
                // The folder looks empty: remove it through its own parent.
                checkpoint()?;
                let done = stack.last().expect("a frame");
                let parent = match stack.len() {
                    1 => holder,
                    depth => stack[depth - 2].fd()?,
                };
                let name = done.path.file_name().expect("a named folder");
                match rustix::fs::unlinkat(parent, name, AtFlags::REMOVEDIR) {
                    Err(Errno::NOTEMPTY) if done.removed => {
                        let again = stack.last_mut().expect("a frame");
                        again.removed = false;
                        again.dir.rewind();
                        continue;
                    }
                    Err(error) => {
                        refused(&done.path, located(&done.path, error))?;
                        false
                    }
                    Ok(()) => true,
                }
            }
        };
        let done = stack.pop().expect("a frame");
        let Some(parent) = stack.last_mut() else {
            return Ok(gone);
        };
        if gone {
            parent.removed = true;
        } else {
            let name = done.path.file_name().expect("a named folder");
            parent.left.insert(name.to_os_string());
        }
    }
}

/// `parent` holds the folder of `path`; `path` itself may be a file, a link or a folder.
/// With several workers, the subfolders of a selected folder are removed in parallel.
/// A folder loses all it can: `refused` is told the items that stay, one by one, but not
/// the folders that stay because they hold them.
pub(super) fn remove(
    parent: &File,
    path: &Path,
    workers: usize,
    checkpoint: Checkpoint,
    refused: Refused,
) -> io::Result<()> {
    let parent = parent.as_fd();
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("Deletion path has no file name"))?;
    checkpoint()?;
    let item = status(parent, name).map_err(|error| located(path, error))?;
    if item.kind != FileType::Directory {
        return rustix::fs::unlinkat(parent, name, AtFlags::empty())
            .map_err(|error| located(path, error));
    }
    // A selected mount point would be emptied before its own removal fails.
    let holder = status_of(parent).map_err(|error| located(path, error))?;
    if item.place.mounted_on(holder.place) {
        return Err(not_entered(path));
    }
    let root = enter(parent, name, path, item.place, item.inode)?;
    // Refused before anything goes, rather than emptied around the mount.
    if let Some(inner) = mounted_inside(&root) {
        return Err(not_entered(&inner));
    }
    if workers <= 1 {
        return drain(root, parent, item.place, checkpoint, refused).map(|_| ());
    }
    remove_parallel(root, parent, item.place, workers, checkpoint, refused)
}

/// Removes all it can of `path`, held by `parent`, and leaves the items that cannot go
/// with the folders holding them; the error names the first of them. Links are removed,
/// never followed, and another file system or a bind mount inside is left unentered.
pub(super) fn remove_what_can_go(parent: &File, path: &Path) -> io::Result<()> {
    let parent = parent.as_fd();
    let name = path
        .file_name()
        .ok_or_else(|| io::Error::other("Deletion path has no file name"))?;
    let item = status(parent, name).map_err(|error| located(path, error))?;
    if item.kind != FileType::Directory {
        return rustix::fs::unlinkat(parent, name, AtFlags::empty())
            .map_err(|error| located(path, error));
    }
    let holder = status_of(parent).map_err(|error| located(path, error))?;
    if item.place.mounted_on(holder.place) {
        return Err(not_entered(path));
    }
    let root = enter(parent, name, path, item.place, item.inode)?;
    let first = Mutex::new(None);
    drain(root, parent, item.place, &|| Ok(()), &|_, error| {
        let mut first = first.lock().unwrap_or_else(|p| p.into_inner());
        first.get_or_insert(error);
        Ok(())
    })?;
    let first = first.into_inner().unwrap_or_else(|p| p.into_inner());
    first.map_or(Ok(()), Err)
}

/// The calling thread lists the selected folder, removing its files and opening each
/// subfolder; a bounded pool removes those subfolders. The selected folder goes last.
fn remove_parallel(
    mut root: Frame,
    holder: BorrowedFd,
    boundary: Place,
    workers: usize,
    checkpoint: Checkpoint,
    refused: Refused,
) -> io::Result<()> {
    // The workers remove their subfolders through a copy: the listing moves the original.
    let shared: OwnedFd = root
        .fd()?
        .try_clone_to_owned()
        .map_err(|error| located(&root.path, error))?;
    let stop = AtomicBool::new(false);
    let failure = Mutex::new(None::<io::Error>);
    // The subfolders that stay, found once the listing is over.
    let left = Mutex::new(HashSet::new());
    // Workers stop at their next checkpoint after any failure or cancellation.
    let guarded = || {
        if stop.load(Ordering::Relaxed) {
            return Err(io::Error::new(
                io::ErrorKind::Interrupted,
                "Deletion stopped",
            ));
        }
        checkpoint()
    };
    let (sender, receiver) = mpsc::sync_channel::<Frame>(workers);
    let receiver = Mutex::new(receiver);
    let result = std::thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let job = receiver.lock().unwrap_or_else(|p| p.into_inner()).recv();
                let Ok(frame) = job else { break };
                if stop.load(Ordering::Relaxed) {
                    continue; // Release the queued folders undeleted.
                }
                let name = frame.path.file_name().map(OsStr::to_os_string);
                match drain(frame, shared.as_fd(), boundary, &guarded, refused) {
                    Ok(true) => {}
                    Ok(false) => left.lock().unwrap_or_else(|p| p.into_inner()).extend(name),
                    Err(error) => {
                        stop.store(true, Ordering::Relaxed);
                        failure
                            .lock()
                            .unwrap_or_else(|p| p.into_inner())
                            .get_or_insert(error);
                    }
                }
            });
        }
        let result = (|| -> io::Result<bool> {
            loop {
                match next_child(&mut root, boundary, &guarded)? {
                    Step::Enter(child) => sender
                        .send(child)
                        .map_err(|_| io::Error::other("Deletion workers stopped"))?,
                    Step::Removed | Step::Skipped => {}
                    Step::Refused(name, error) => {
                        refused(&root.path.join(&name), error)?;
                        root.left.insert(name);
                    }
                    Step::Unlisted(error) => {
                        refused(&root.path, error)?;
                        return Ok(false);
                    }
                    Step::End => return Ok(true),
                }
            }
        })();
        if result.is_err() {
            stop.store(true, Ordering::Relaxed);
        }
        drop(sender);
        result
    });
    // Every worker has finished: report its first failure before the caller's.
    if let Some(error) = failure.into_inner().unwrap_or_else(|p| p.into_inner()) {
        if !matches!(&result, Err(own) if own.kind() != io::ErrorKind::Interrupted) {
            return Err(error);
        }
    }
    if !result? {
        return Ok(());
    }
    drop(shared);
    // Its listing is over: the selected folder goes, or is listed again if it is not empty.
    root.removed = true;
    root.left
        .extend(left.into_inner().unwrap_or_else(|p| p.into_inner()));
    drain(root, holder, boundary, checkpoint, refused).map(|_| ())
}

#[cfg(test)]
#[path = "linux_file_tree/tests/remove.rs"]
mod tests;
