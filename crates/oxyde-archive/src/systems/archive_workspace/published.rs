//! An archive as Oxyde published it, checked again before each source it received goes: the
//! user may be asked about one for hours, while the archive is all that holds the others.
use crate::platform::{platform, FileIdentity};
use crate::systems::archive_unchanged::{State, Unchanged};
use std::{fs::File, io, path::PathBuf, time::SystemTime};

/// What Oxyde wrote of an archive, read before it is published: a rename changes neither.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct Written {
    length: u64,
    /// Windows may only date a file once the handle that wrote it is closed.
    modified: Option<SystemTime>,
}

impl Written {
    pub(super) fn of(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        Ok(Self {
            length: metadata.len(),
            modified: (!cfg!(windows)).then(|| metadata.modified().ok()).flatten(),
        })
    }
}

pub(crate) struct Published {
    path: PathBuf,
    /// None when the system did not tell it, or when it was already written since: nothing
    /// then proves the archive.
    known: Option<(FileIdentity, Written, Option<State>)>,
    /// Opened once published. On Windows, no program can then write to it nor remove it.
    held: Option<(File, Unchanged)>,
}

impl Published {
    /// `rebuilt`, which was `written`, was just renamed to `path`. exFAT, FAT and WebDAV
    /// identify a file by its place, and Linux dates the rename itself as a change: both are
    /// read now, and compared from here on.
    pub(super) fn of(path: PathBuf, rebuilt: &File, written: Written) -> Self {
        let known = || -> io::Result<_> {
            let state = (!cfg!(windows)).then(|| State::of(rebuilt)).transpose()?;
            let identity = platform().file_identity(rebuilt)?;
            Ok((Written::of(rebuilt)? == written).then_some((identity, written, state)))
        };
        let known = known().unwrap_or_else(|error| {
            log::warn!("Cannot identify {path:?}, just published: {error}");
            None
        });
        Self {
            path,
            known,
            held: None,
        }
    }

    /// Whether it is still at its place as it was published. Waits for nothing, as a source is
    /// removed on this answer.
    pub(crate) fn stands(&mut self) -> io::Result<bool> {
        if self.held.is_none() {
            let Some((identity, written, state)) = &self.known else {
                return Ok(false);
            };
            let file = match platform().open_archive_source(&self.path, false) {
                Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
                file => file?,
            };
            let content = Unchanged::since_now(&self.path, [&file])?;
            let same = platform().file_identity(&file)? == *identity
                && match state {
                    Some(state) => State::of(&file)? == *state,
                    None => Written::of(&file)? == *written,
                };
            if !same {
                return Ok(false);
            }
            self.held = Some((file, content));
        }
        let Some((file, content)) = &self.held else {
            return Ok(false);
        };
        Ok(content.holds()? && platform().leads_to(&self.path, file)?)
    }

    /// Holds it before any wait: what is done to it from here on is seen.
    pub(crate) fn hold(&mut self) {
        match self.stands() {
            Ok(true) => {}
            Ok(false) => log::warn!("{:?} is no longer the archive just published", self.path),
            Err(error) => log::warn!("Cannot hold {:?}, just published: {error}", self.path),
        }
    }

    /// Refuses to go on once it is gone or changed.
    #[cfg(any(not(target_os = "windows"), test))]
    pub(super) fn check(&mut self) -> io::Result<()> {
        if self.stands()? {
            return Ok(());
        }
        let gone = crate::models::error::MOVED_COPY_GONE;
        Err(io::Error::other(format!("{gone}: {:?}", self.path)))
    }
}
