//! A copy's source read back and compared with what was written: a copy read back alone
//! only proves that the device keeps the bytes it was given. A small source is compared
//! while its output is read; a large one is read behind the native copy, on the pages just
//! brought into memory, and compared by hash.
use super::copy_hash::{self, Beside, EarlyHash, Verified};
use crate::models::content::{FileStamp, SharedContent};
use crate::platform::platform;
use std::cell::{Cell, RefCell};
use std::fs::File;
use std::io;
use std::time::SystemTime;

/// What a copy does of its source once written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Compare {
    /// Nothing: the caller knows the expected content, or compares it later.
    No,
    /// Compares both; the source may be open in a program that writes to it.
    Copy,
    /// Compares both and keeps the proof for the source's removal.
    Move,
    /// As `Copy`, from a temporary view that goes with the operation: only a hash can
    /// prove the copy later.
    View,
}

/// What any write to a file changes, the change time above all. Windows has only the
/// modification date here: its moves hold their source closed to writers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) struct State {
    length: u64,
    modified: Option<SystemTime>,
    changed: Option<(i64, i64)>,
}

impl State {
    pub fn of(file: &File) -> io::Result<Self> {
        let metadata = file.metadata()?;
        Ok(Self {
            length: metadata.len(),
            modified: metadata.modified().ok(),
            #[cfg(unix)]
            changed: {
                use std::os::unix::fs::MetadataExt;
                Some((metadata.ctime(), metadata.ctime_nsec()))
            },
            #[cfg(not(unix))]
            changed: None,
        })
    }
}

/// A source's hash, with the state that shows the file unchanged since before its read.
#[derive(Debug)]
pub(super) struct SourceRead {
    pub hash: String,
    pub state: State,
}

/// The read of a source, started before its copy.
pub(super) struct Reading<'a> {
    source: &'a File,
    compare: Compare,
    before: State,
    /// The read of a large source, once its copy has begun.
    following: RefCell<Option<EarlyHash>>,
    tried: Cell<bool>,
}

impl<'a> Reading<'a> {
    /// None when the copy compares nothing.
    pub fn start(source: Option<&'a File>, compare: Compare) -> io::Result<Option<Self>> {
        let (Some(source), true) = (source, compare != Compare::No) else {
            return Ok(None);
        };
        let before = State::of(source)?;
        Ok(Some(Self {
            source,
            compare,
            before,
            following: RefCell::new(None),
            tried: Cell::new(false),
        }))
    }

    /// The source, to compare with an output of `length` bytes while that is read. None for
    /// a large one: read in turn, both would send a disk back and forth.
    pub fn beside(&self, length: u64) -> Option<Beside<'a>> {
        (length < copy_hash::PIPELINE_MIN).then(|| self.source())
    }

    fn source(&self) -> Beside<'a> {
        Beside {
            source: self.source,
            counted: self.compare == Compare::Move,
        }
    }

    /// The native copy went through `bytes` of the source's `size`.
    pub fn advance(&self, bytes: u64, size: u64) {
        let mut following = self.following.borrow_mut();
        if following.is_none() && !self.tried.replace(true) {
            *following = EarlyHash::source(&self.source(), size);
        }
        if let Some(following) = following.as_ref() {
            following.advance(bytes, bytes == size);
        }
    }

    /// Both files, when `output` shares the source's own blocks and nothing wrote either
    /// since: reading them would compare those blocks with themselves. None where that
    /// cannot be told, or when a hash is wanted all the same.
    pub fn shared_with(&self, output: &File) -> io::Result<Option<SharedContent>> {
        if self.compare == Compare::View {
            return Ok(None);
        }
        let stamps = (FileStamp::of(self.source)?, FileStamp::of(output)?);
        let (Some(source), Some(copy)) = stamps else {
            return Ok(None);
        };
        Ok(
            (copy.dated_as(&source) && State::of(self.source)? == self.before)
                .then_some(SharedContent { source, copy }),
        )
    }

    /// The copy shares the source's own blocks: reading both would compare them with
    /// themselves. `hash` is theirs, if nothing wrote the source since.
    pub fn shared(self, hash: &str) -> io::Result<Option<SourceRead>> {
        Ok(
            (State::of(self.source)? == self.before).then(|| SourceRead {
                hash: hash.to_string(),
                state: self.before,
            }),
        )
    }

    /// Compares the source with `output`, read back as `verified`. None when the source
    /// was being written meanwhile: the copy is one of its states, as any program's copy
    /// of an open file, and a move will not remove it. A copy that differs from a source
    /// nobody touched is refused.
    pub fn compare(
        self,
        output: &File,
        verified: &Verified,
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Option<SourceRead>> {
        let Self {
            source,
            compare,
            before,
            following,
            ..
        } = self;
        let unchanged = || State::of(source).map(|after| after == before);
        let written = verified.hash.as_str();
        // The output's bytes and no more, unless the length of the source moved.
        if verified.same_source && verified.length == before.length {
            return Ok(unchanged()?.then(|| SourceRead {
                hash: written.to_string(),
                state: before,
            }));
        }
        let _stage = (compare == Compare::Move)
            .then(|| super::copy_stages::enter(super::copy_stages::CopyStage::VerifyingSource));
        let read = match following.into_inner() {
            Some(following) => following.finish(before.length, check)?,
            None => None,
        };
        let first = match read {
            Some(read) => read.hash,
            None if compare == Compare::Move => copy_hash::hash(source, check)?.0,
            None => copy_hash::hash_uncounted(source, check)?.0,
        };
        if first == written {
            return Ok(unchanged()?.then_some(SourceRead {
                hash: first,
                state: before,
            }));
        }
        // Read both again: a source being written gives another content or state, while a
        // damaged copy stays different from a source that does not move.
        let second = copy_hash::hash_uncounted(source, check)?.0;
        let output = copy_hash::hash_uncounted(output, check)?.0;
        if output == written
            && (second != first || !unchanged()? || platform().open_for_writing(source))
        {
            log::warn!("Copy source written during its copy");
            return Ok(None);
        }
        Err(io::Error::new(
            io::ErrorKind::InvalidData,
            crate::models::error::COPY_DIFFERS_FROM_SOURCE,
        ))
    }
}

#[cfg(test)]
#[path = "source_reading/tests/comparison.rs"]
mod tests;
