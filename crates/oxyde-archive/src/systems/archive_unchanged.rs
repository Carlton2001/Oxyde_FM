//! Whether an archive held open is still the same after a wait, which may last hours.
use crate::{models::content::FileStamp, platform::platform};
use std::{fs::File, io, path::Path, time::SystemTime};

#[derive(PartialEq, Eq)]
pub(crate) struct State {
    length: u64,
    /// Windows may only date a file once the handle that wrote it is closed.
    modified: Option<SystemTime>,
    /// With the change time, on a local file system of Linux: a program that puts the date
    /// back moves it too.
    stamp: Option<FileStamp>,
}

impl State {
    pub fn of(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        Ok(Self {
            length: metadata.len(),
            modified: metadata.modified().ok(),
            stamp: FileStamp::of(file)?,
        })
    }
}

pub(crate) struct Unchanged {
    files: Vec<File>,
    states: Vec<State>,
    /// Windows lets no program write to a file of this computer opened without sharing it: a
    /// new date is then no new content. Elsewhere it counts as one.
    closed: bool,
}

impl Unchanged {
    /// `files` as they are now, opened by `Platform::open_archive_source`, `path` being one of
    /// them.
    pub fn since_now<'a>(
        path: &Path,
        files: impl IntoIterator<Item = &'a File>,
    ) -> io::Result<Self> {
        let files = files
            .into_iter()
            .map(File::try_clone)
            .collect::<io::Result<Vec<_>>>()?;
        let states = files
            .iter()
            .map(State::of)
            .collect::<io::Result<Vec<_>>>()?;
        Ok(Self {
            closed: cfg!(windows) && files.iter().all(|file| of_this_computer(file, path)),
            files,
            states,
        })
    }

    /// Whether they are still so. Reads none of them.
    pub fn holds(&self) -> io::Result<bool> {
        if self.closed {
            return Ok(true);
        }
        for (file, state) in self.files.iter().zip(&self.states) {
            if State::of(file)? != *state {
                return Ok(false);
            }
        }
        Ok(true)
    }
}

/// Where `file` itself is: a link on a local drive may lead to a share. False when the system
/// does not tell.
fn of_this_computer(file: &File, path: &Path) -> bool {
    let place = platform().retained_file_path(file, path);
    place.is_ok_and(|place| !platform().is_network_path(&place))
}

#[cfg(all(test, windows))]
#[path = "archive_unchanged/tests/shares.rs"]
mod tests;
