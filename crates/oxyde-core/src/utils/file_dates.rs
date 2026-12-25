//! Dates of the files Oxyde writes.
use std::fs::{File, FileTimes};
use std::io;

/// Dates `file`. A volume that takes no date, such as a phone GVfs mounts on Linux, gives
/// its own: the file is none the less complete.
pub fn apply(file: &File, times: FileTimes) -> io::Result<()> {
    kept_where_supported(file.set_times(times))
}

fn kept_where_supported(result: io::Result<()>) -> io::Result<()> {
    match result {
        Err(error) if error.kind() == io::ErrorKind::Unsupported => Ok(()),
        result => result,
    }
}

#[cfg(test)]
#[path = "tests/file_dates.rs"]
mod tests;
