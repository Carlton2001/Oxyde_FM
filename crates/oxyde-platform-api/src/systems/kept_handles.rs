//! The handles archive operations keep on purpose, for each file and folder, until its
//! cleanup or its publication. They are counted one by one, apart from the handles a leak
//! would pile up, and bounded for the whole process: beyond, the operation is refused with
//! a message of its own instead of exhausting the machine. A deletion, a plain
//! copy and an Undo count their own here too, outside that bound: they are never refused, nor
//! take the place of an archive (`keep_unbounded`).
use oxyde_core::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
use std::fs::File;
use std::io;
use std::sync::atomic::{AtomicUsize, Ordering};

/// What decoding the largest archive accepted needs: 100,000 entries, with two handles for
/// a folder and one for a file. On Windows a kept file costs about 3 KB of kernel memory
/// and a folder 8 KB: 300 MB for as many files, 800 MB for as many folders.
pub const CEILING: usize = 2 * 100_000;

static LIMIT: AtomicUsize = AtomicUsize::new(CEILING);
/// Counted against the ceiling: the handles open of bounded operations, and those set aside.
static CLAIMED: AtomicUsize = AtomicUsize::new(0);
static OPEN: AtomicUsize = AtomicUsize::new(0);

/// A system that allows a process fewer open files brings the ceiling down.
pub fn lower_ceiling(limit: usize) {
    LIMIT.fetch_min(limit, Ordering::Relaxed);
}

/// The ceiling in force.
pub fn limit() -> usize {
    LIMIT.load(Ordering::Relaxed)
}

/// How many handles are kept now, those only set aside left out.
pub fn open() -> usize {
    OPEN.load(Ordering::Relaxed)
}

fn claim(count: usize) -> io::Result<()> {
    let limit = limit();
    CLAIMED
        .try_update(Ordering::Relaxed, Ordering::Relaxed, |claimed| {
            claimed.checked_add(count).filter(|total| *total <= limit)
        })
        .map(|_| ())
        .map_err(|_| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                ArchiveLimitFailure {
                    kind: ArchiveLimitKind::OpenFiles,
                    limit: limit as u64,
                },
            )
        })
}

/// The count of one kept handle, for as long as it is open.
#[derive(Debug)]
pub struct KeptHandle {
    counted: bool,
    claimed: bool,
}

impl Drop for KeptHandle {
    fn drop(&mut self) {
        if self.counted {
            OPEN.fetch_sub(1, Ordering::Relaxed);
        }
        if self.claimed {
            CLAIMED.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// A file or folder kept open, with its count. Shared rather than duplicated.
#[derive(Debug)]
pub struct KeptFile {
    // Closed before it leaves the count.
    file: File,
    _handle: KeptHandle,
}

impl KeptFile {
    pub fn new(file: File, handle: KeptHandle) -> Self {
        Self {
            file,
            _handle: handle,
        }
    }
}

/// Outside the count, so left to the leak guard.
impl From<File> for KeptFile {
    fn from(file: File) -> Self {
        Self::new(file, HandleRoom::default().keep_unbounded())
    }
}

impl std::ops::Deref for KeptFile {
    type Target = File;
    fn deref(&self) -> &File {
        &self.file
    }
}

/// Where an operation counts its handles. It can set some aside, to be refused before it
/// changes anything rather than midway. By default nothing is counted nor bounded: the handles
/// are left to the leak guard.
#[derive(Debug, Default)]
pub struct HandleRoom {
    counted: bool,
    bounded: bool,
    aside: AtomicUsize,
}

impl HandleRoom {
    pub fn counted() -> Self {
        Self {
            counted: true,
            bounded: true,
            aside: AtomicUsize::new(0),
        }
    }
    /// Every handle is kept as by `keep_unbounded`.
    pub fn unbounded() -> Self {
        Self {
            counted: true,
            bounded: false,
            aside: AtomicUsize::new(0),
        }
    }
    pub fn set_aside(&self, count: usize) -> io::Result<()> {
        if self.bounded {
            claim(count)?;
            self.aside.fetch_add(count, Ordering::Relaxed);
        }
        Ok(())
    }
    /// To call before opening: one handle set aside, or one more of the process.
    pub fn keep(&self) -> io::Result<KeptHandle> {
        if !self.bounded {
            return Ok(self.keep_unbounded());
        }
        if self.take_aside(1) == 0 {
            claim(1)?;
        }
        OPEN.fetch_add(1, Ordering::Relaxed);
        Ok(KeptHandle {
            counted: true,
            claimed: true,
        })
    }
    /// As `keep`, for an operation never refused for its handles, which leaves the whole
    /// ceiling to the others.
    pub fn keep_unbounded(&self) -> KeptHandle {
        if self.counted {
            OPEN.fetch_add(1, Ordering::Relaxed);
        }
        KeptHandle {
            counted: self.counted,
            claimed: false,
        }
    }
    /// `count` handles for one part of the operation, which the rest cannot use up: first
    /// those set aside, then others of the process.
    pub fn share(&self, count: usize) -> io::Result<Self> {
        let own = self.take_aside(count);
        let part = Self {
            counted: self.counted,
            bounded: self.bounded,
            aside: AtomicUsize::new(own),
        };
        part.set_aside(count - own)?;
        Ok(part)
    }
    fn take_aside(&self, count: usize) -> usize {
        let mut taken = 0;
        let _ = self
            .aside
            .try_update(Ordering::Relaxed, Ordering::Relaxed, |aside| {
                taken = aside.min(count);
                Some(aside - taken)
            });
        taken
    }
}

impl Drop for HandleRoom {
    fn drop(&mut self) {
        CLAIMED.fetch_sub(*self.aside.get_mut(), Ordering::Relaxed);
    }
}

#[cfg(test)]
#[path = "kept_handles/tests/counting.rs"]
mod tests;
