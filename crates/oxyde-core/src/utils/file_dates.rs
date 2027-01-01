//! Dates of the files Oxyde writes.
use std::fs::{File, FileTimes};
use std::io;

/// Dates `file`. A volume that takes no date, such as a phone GVfs mounts on Linux, or a
/// share whose files belong to someone else, gives its own: the file is none the less
/// complete.
pub fn apply(file: &File, times: FileTimes) -> io::Result<()> {
    refused(file, times).map(drop)
}

/// As `apply`, giving the error of a volume that takes no date.
pub fn refused(file: &File, times: FileTimes) -> io::Result<Option<io::Error>> {
    match file.set_times(times) {
        Err(error) if without_dates(&error) => Ok(Some(error)),
        #[cfg(unix)]
        Err(error) if kept_for_owner(file, &error) => Ok(Some(error)),
        result => result.map(|()| None),
    }
}

/// Whether a date or a mode was refused because `file` belongs to another user, usually
/// root: a volume without owners (FAT, exFAT, NTFS, a share) mounted writable by all gives
/// one to all its files, those just created included.
#[cfg(unix)]
pub fn kept_for_owner(file: &File, error: &io::Error) -> bool {
    use std::os::unix::fs::MetadataExt;
    error.raw_os_error() == Some(libc::EPERM)
        // SAFETY: reads the identity of the process, and cannot fail.
        && file.metadata().is_ok_and(|status| status.uid() != unsafe { libc::geteuid() })
}

fn without_dates(error: &io::Error) -> bool {
    error.kind() == io::ErrorKind::Unsupported
}

#[cfg(test)]
#[path = "tests/file_dates.rs"]
mod tests;
