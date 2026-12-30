//! Symbolic links transferred as links: always named relative to a held parent
//! and never followed.
use super::LinkTarget;
use rustix::{fs::AtFlags, io::Errno};
use std::{
    ffi::OsStr,
    fs::File,
    io,
    os::{fd::AsFd, unix::ffi::OsStrExt},
    path::Path,
    time::SystemTime,
};

fn leaf(path: &Path) -> io::Result<&OsStr> {
    path.file_name()
        .ok_or_else(|| io::Error::other("Link has no file name"))
}

fn staging_name() -> String {
    format!(".oxyde-link-{}", uuid::Uuid::new_v4())
}

/// Reads the target of the captured link itself: an `O_PATH` descriptor names
/// that object, so a link installed later under the same name is never read.
pub(super) fn target(link: &File) -> io::Result<LinkTarget> {
    let target = rustix::fs::readlinkat(link, "", Vec::new())?;
    Ok(LinkTarget::new(target.into_bytes(), 0))
}

fn make(parent: &File, name: &OsStr, target: &LinkTarget) -> io::Result<()> {
    rustix::fs::symlinkat(OsStr::from_bytes(target.data()), parent, name).map_err(|error| {
        match error {
            // FAT and exFAT, then the servers that know no link.
            Errno::PERM | Errno::OPNOTSUPP => io::Error::new(
                io::ErrorKind::Unsupported,
                crate::models::error::LINKS_NOT_HELD,
            ),
            _ => io::Error::from(error),
        }
    })?;
    if let Some(modified) = target.modified() {
        // The link leads where it should all the same.
        if let Err(error) = date(parent, name, modified) {
            log::debug!("Date of the link {} not kept: {error}", name.display());
        }
    }
    Ok(())
}

/// Dates the link itself.
fn date(parent: &File, name: &OsStr, modified: SystemTime) -> io::Result<()> {
    use rustix::fs::{Timespec, Timestamps, UTIME_OMIT};
    let time = |time: SystemTime| -> Option<Timespec> {
        let (since, before) = match time.duration_since(SystemTime::UNIX_EPOCH) {
            Ok(since) => (since, false),
            Err(error) => (error.duration(), true),
        };
        let seconds = i64::try_from(since.as_secs()).ok()?;
        let nanos = i64::from(since.subsec_nanos());
        let (tv_sec, nanos) = match (before, nanos) {
            (false, nanos) => (seconds, nanos),
            (true, 0) => (-seconds, 0),
            (true, nanos) => (-seconds - 1, 1_000_000_000 - nanos),
        };
        Some(Timespec {
            tv_sec,
            tv_nsec: nanos as _,
        })
    };
    let times = Timestamps {
        last_access: Timespec {
            tv_sec: 0,
            tv_nsec: UTIME_OMIT,
        },
        last_modification: time(modified).ok_or(io::ErrorKind::InvalidInput)?,
    };
    rustix::fs::utimensat(parent, name, &times, AtFlags::SYMLINK_NOFOLLOW)?;
    Ok(())
}

/// Opens the link itself in its held parent, never its target.
fn open(parent: &File, name: &OsStr) -> io::Result<File> {
    super::linux_source_selection::open(parent, Path::new(name), None)
}

/// Renames between held parents without replacing anything.
fn rename_exclusive(from_parent: &File, from: &OsStr, parent: &File, to: &OsStr) -> io::Result<()> {
    // No phone holds links: the object renamed is always the one held.
    super::linux_rename::exclusive(
        from_parent.as_fd(),
        Path::new(from),
        parent.as_fd(),
        Path::new(to),
    )
    .map(|_| ())
}

/// Moves the link itself between held parents of one volume and returns it.
/// `replace` swaps it in over an existing non-directory; another volume fails
/// with `CrossesDevices`.
pub(super) fn rename(
    source_parent: &File,
    source: &Path,
    parent: &File,
    destination: &Path,
    replace: bool,
) -> io::Result<File> {
    let (from, to) = (leaf(source)?, leaf(destination)?);
    if replace {
        rustix::fs::renameat(source_parent, from, parent, to)?;
    } else {
        rename_exclusive(source_parent, from, parent, to)?;
    }
    open(parent, to)
}

/// Creates the link exclusively, or swaps it in over an existing non-directory
/// destination in one rename. Returns the created link itself.
pub(super) fn create(
    parent: &File,
    path: &Path,
    target: &LinkTarget,
    replace: bool,
) -> io::Result<File> {
    let name = leaf(path)?;
    if replace {
        let staged = staging_name();
        make(parent, OsStr::new(&staged), target)?;
        if let Err(error) = rustix::fs::renameat(parent, &staged, parent, name) {
            let _ = rustix::fs::unlinkat(parent, &staged, AtFlags::empty());
            return Err(error.into());
        }
    } else {
        make(parent, name, target)?;
    }
    open(parent, name)
}

/// Removes a link only after `verify` accepts the object set aside under a
/// private name; a rejected object is put back under its own name.
pub(super) fn remove(
    parent: &File,
    path: &Path,
    verify: &mut dyn FnMut(&File) -> io::Result<()>,
) -> io::Result<()> {
    let name = leaf(path)?;
    let staged = staging_name();
    rename_exclusive(parent, name, parent, OsStr::new(&staged))?;
    let checked = open(parent, OsStr::new(&staged)).and_then(|link| {
        if !link.metadata()?.file_type().is_symlink() {
            return Err(io::Error::other(format!(
                "Not a symbolic link: {}",
                path.display()
            )));
        }
        verify(&link)
    });
    if let Err(error) = checked {
        if let Err(restore) = rename_exclusive(parent, OsStr::new(&staged), parent, name) {
            return Err(io::Error::new(
                error.kind(),
                format!("{error}; link retained as {staged}: {restore}"),
            ));
        }
        return Err(error);
    }
    rustix::fs::unlinkat(parent, &staged, AtFlags::empty()).map_err(io::Error::from)
}
