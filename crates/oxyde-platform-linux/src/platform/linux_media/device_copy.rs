//! The video of a camera, received once. GVfs reads it whole from the camera when it is opened,
//! and drops it as soon as any program closes it: GStreamer, which opens a path three times,
//! would have it sent four times. Its copy has no name: it goes with the last program that has
//! it open, however Oxyde ends.
use std::fs::File;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

/// Larger videos are received again to be played again, rather than left on the disk.
const KEPT_BYTES: u64 = 512 << 20;
/// Left free on the disk.
const MARGIN: u64 = 1 << 30;

/// The last video received, for the Viewer that changes window or plays it again.
pub(super) struct Last {
    path: PathBuf,
    stamp: (u64, Option<SystemTime>),
    file: File,
}

/// The copy of the video at `path`, in `folder`. None if it cannot be made there, or once
/// `cancelled`, which the opening itself does not see. An error is one of the camera.
pub(super) fn of(
    path: &Path,
    folder: &Path,
    last: &mut Option<Last>,
    cancelled: impl Fn() -> bool,
) -> io::Result<Option<File>> {
    let metadata = std::fs::metadata(path)?;
    let stamp = (metadata.len(), metadata.modified().ok());
    if let Some(last) = last.as_ref() {
        if last.path == path && last.stamp == stamp {
            return last.file.try_clone().map(Some);
        }
    }
    // Its room is free before the next one takes some.
    *last = None;
    let mut copy = match place(folder, stamp.0) {
        Ok(copy) => copy,
        Err(error) => {
            log::warn!("No copy of a camera's video: {error}");
            return Ok(None);
        }
    };
    let mut source = super::super::linux_worker::open_document(path)?;
    let mut piece = vec![0; 1 << 20];
    loop {
        if cancelled() {
            return Ok(None);
        }
        let length = source.read(&mut piece)?;
        if length == 0 {
            break;
        }
        if let Err(error) = copy.write_all(&piece[..length]) {
            log::warn!("No copy of a camera's video: {error}");
            return Ok(None);
        }
    }
    if stamp.0 <= KEPT_BYTES {
        *last = Some(Last {
            path: path.to_owned(),
            stamp,
            file: copy.try_clone()?,
        });
    }
    Ok(Some(copy))
}

fn place(folder: &Path, size: u64) -> io::Result<File> {
    std::fs::create_dir_all(folder)?;
    let disk = rustix::fs::statvfs(folder)?;
    if disk.f_bavail.saturating_mul(disk.f_frsize) < size.saturating_add(MARGIN) {
        return Err(io::ErrorKind::StorageFull.into());
    }
    tempfile::tempfile_in(folder)
}

#[cfg(test)]
#[path = "tests/device_copy.rs"]
mod tests;
