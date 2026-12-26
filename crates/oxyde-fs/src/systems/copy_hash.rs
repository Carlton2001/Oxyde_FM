//! BLAKE3 of a copy's output or of its source, read back by position. A large file is read
//! on a helper thread while this one hashes, or behind the native copy: only what it
//! reports written, ending during its final flush.
use super::copy_stages::{self, CopyStages};
use crate::platform::{apply_thread_priority, current_thread_priority, platform};
use std::fs::File;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Below this size a helper thread costs more than reading and hashing in turn.
pub(super) const PIPELINE_MIN: u64 = 8 << 20;
const SMALL_BLOCK: usize = 128 << 10;
const BLOCK: usize = 1 << 20;
/// Read and hashed in turn behind a copy: fits a core's own cache.
const FOLLOW_BLOCK: usize = 256 << 10;
/// Blocks in flight between the reader and the hasher.
const BLOCKS: usize = 3;
/// Written before deciding whether the hash follows the copy.
const FOLLOW_PROBE: u64 = 32 << 20;
/// The copy rate past which its writes land in the system cache. Slower, they go
/// through to the device (removable media, quick removal policy), and reading
/// behind them would contend with each write: the hash then waits for the end.
const FOLLOW_RATE: f64 = 1.5 * (1u64 << 30) as f64;

/// A copy's source, read beside its output.
pub(super) struct Beside<'a> {
    pub source: &'a File,
    /// Whether the operation's progress counts its bytes too.
    pub counted: bool,
}

/// A file read back.
#[derive(Debug)]
pub(super) struct Verified {
    pub hash: String,
    pub length: u64,
    /// Whether the source beside it gave the same bytes over that length: it may be longer.
    pub same_source: bool,
}

/// The hash of `file`'s main stream and the length it covered. `check` runs before
/// each block: it may wait for a pause or stop the hash with an error. The bytes
/// hashed count as verified for this thread's operation.
pub(super) fn hash(
    file: &File,
    check: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<(String, u64)> {
    let read = read(file, None, None, check, &mut copy_stages::verified)?;
    Ok((read.hash, read.length))
}

/// `hash`, for a read the operation's progress does not count.
pub(super) fn hash_uncounted(
    file: &File,
    check: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<(String, u64)> {
    let read = read(file, None, None, check, &mut |_| {})?;
    Ok((read.hash, read.length))
}

/// `hash` of a copy's output at rest, compared with its source.
pub(super) fn hash_beside(
    output: &File,
    beside: Option<&Beside<'_>>,
    check: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<Verified> {
    read(output, None, beside, check, &mut copy_stages::verified)
}

/// Reads and hashes `file`, no further than `copy` allows while it goes on, comparing it
/// with the source beside it and reporting the bytes verified.
fn read(
    file: &File,
    copy: Option<&Written>,
    beside: Option<&Beside<'_>>,
    check: &mut dyn FnMut() -> io::Result<()>,
    report: &mut dyn FnMut(u64),
) -> io::Result<Verified> {
    check()?;
    let brought = match copy {
        Some(_) => None,
        None => platform().bring_whole(file),
    };
    let file = brought.as_ref().unwrap_or(file);
    let brought_source = beside.and_then(|beside| platform().bring_whole(beside.source));
    let beside = beside.map(|beside| Beside {
        source: brought_source.as_ref().unwrap_or(beside.source),
        counted: beside.counted,
    });
    let beside = beside.as_ref();
    let mut blocks = Blocks {
        file,
        copy,
        beside,
        other: Vec::new(),
        offset: 0,
    };
    let mut hasher = blake3::Hasher::new();
    // Behind a copy, the bytes come from memory faster than one thread hashes them, and
    // stay in its own cache: a reader beside it only took memory bandwidth from the copy.
    let block = match copy {
        Some(_) => Some(FOLLOW_BLOCK),
        None => {
            let length = file.metadata()?.len();
            (length < PIPELINE_MIN).then_some(SMALL_BLOCK.min(length as usize + 1))
        }
    };
    let mut ended = false;
    if let Some(block) = block {
        let mut block = vec![0; block];
        loop {
            let Some(read) = blocks.next(&mut block)? else {
                ended = true;
                break;
            };
            hasher.update(&block[..read.count]);
            report(read.verified);
            check()?;
            // The copy is over: nothing left to spare, the rest is read beside the hash.
            if copy.is_some_and(Written::is_whole) {
                break;
            }
        }
    }
    if !ended {
        blocks = pipelined(blocks, &mut hasher, check, report)?;
    }
    Ok(Verified {
        hash: hasher.finalize().to_hex().to_string(),
        length: blocks.offset,
        same_source: blocks.beside.is_some(),
    })
}

/// The blocks of a file in order.
struct Blocks<'a> {
    file: &'a File,
    copy: Option<&'a Written>,
    /// None once the source gave other bytes.
    beside: Option<&'a Beside<'a>>,
    other: Vec<u8>,
    offset: u64,
}

struct Block {
    count: usize,
    /// Bytes to count as verified, the source's included.
    verified: u64,
}

impl Blocks<'_> {
    /// None at the end of the file, or once the copy it follows has stopped.
    fn next(&mut self, block: &mut [u8]) -> io::Result<Option<Block>> {
        let readable = match self.copy {
            Some(copy) => match copy.past(self.offset) {
                Some(readable) => usize::try_from(readable).unwrap_or(usize::MAX),
                None => return Ok(None),
            },
            None => usize::MAX,
        };
        let size = block.len().min(readable);
        let count = platform().read_output_at(self.file, &mut block[..size], self.offset)?;
        if count == 0 {
            return Ok(None);
        }
        let mut verified = count as u64;
        if let Some(beside) = self.beside {
            if self.source_gives(beside.source, &block[..count])? {
                verified += if beside.counted { count as u64 } else { 0 };
            } else {
                self.beside = None;
            }
        }
        self.offset += count as u64;
        Ok(Some(Block { count, verified }))
    }

    fn source_gives(&mut self, source: &File, expected: &[u8]) -> io::Result<bool> {
        if self.other.len() < expected.len() {
            self.other.resize(expected.len(), 0);
        }
        let other = &mut self.other[..expected.len()];
        let mut read = 0;
        while read < other.len() {
            let count =
                platform().read_output_at(source, &mut other[read..], self.offset + read as u64)?;
            if count == 0 {
                return Ok(false);
            }
            read += count;
        }
        Ok(other == expected)
    }
}

/// Reads the remaining blocks on a scoped thread, at this thread's priority, while this
/// one hashes.
fn pipelined<'a>(
    mut blocks: Blocks<'a>,
    hasher: &mut blake3::Hasher,
    check: &mut dyn FnMut() -> io::Result<()>,
    report: &mut dyn FnMut(u64),
) -> io::Result<Blocks<'a>> {
    let priority = current_thread_priority();
    std::thread::scope(|scope| {
        let (full_sender, full) = mpsc::sync_channel::<io::Result<(Vec<u8>, Block)>>(BLOCKS);
        let (empty_sender, empty) = mpsc::sync_channel::<Vec<u8>>(BLOCKS);
        for _ in 0..BLOCKS {
            let _ = empty_sender.send(vec![0; BLOCK]);
        }
        let reader = scope.spawn(move || {
            if let Some(priority) = priority {
                apply_thread_priority(priority);
            }
            // Ends at the end of the file, or once the hasher has stopped.
            while let Ok(mut buffer) = empty.recv() {
                let read = match blocks.next(&mut buffer) {
                    Ok(Some(block)) => Ok((buffer, block)),
                    Ok(None) => break,
                    Err(error) => Err(error),
                };
                let failed = read.is_err();
                if full_sender.send(read).is_err() || failed {
                    break;
                }
            }
            blocks
        });
        let result = (|| {
            for item in &full {
                let (buffer, block) = item?;
                hasher.update(&buffer[..block.count]);
                report(block.verified);
                check()?;
                let _ = empty_sender.send(buffer);
            }
            Ok(())
        })();
        // Releases a reader still waiting for a block or for room.
        drop(full);
        drop(empty_sender);
        let blocks = reader
            .join()
            .map_err(|_| io::Error::other("Copy verification reader panicked"))?;
        result.map(|()| blocks)
    })
}

/// How much of the main stream the native copy reports written.
#[derive(Default)]
struct Progress {
    bytes: u64,
    whole: bool,
    stopped: bool,
    /// Whether the output is read behind the copy, once decided.
    follow: Option<bool>,
}

#[derive(Default)]
struct Written {
    progress: Mutex<Progress>,
    changed: Condvar,
}

impl Written {
    /// The first answer of `ready`, or None once stopped.
    fn wait<T>(&self, ready: impl Fn(&Progress) -> Option<T>) -> Option<T> {
        let mut progress = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if progress.stopped {
                return None;
            }
            if let Some(answer) = ready(&progress) {
                return Some(answer);
            }
            progress = self
                .changed
                .wait(progress)
                .unwrap_or_else(|e| e.into_inner());
        }
    }

    /// The bytes readable at `offset`, waiting until there are some: all that
    /// remains once the stream is whole. None once stopped.
    fn past(&self, offset: u64) -> Option<u64> {
        self.wait(|progress| {
            if progress.whole {
                Some(u64::MAX)
            } else {
                (progress.bytes > offset).then(|| progress.bytes - offset)
            }
        })
    }

    /// Waits for the end of the stream. None once stopped.
    fn whole(&self) -> Option<()> {
        self.wait(|progress| progress.whole.then_some(()))
    }

    /// Whether the output is read behind its copy: it lands in the system cache. Otherwise
    /// its writes go through to the device, or it ended first. None once stopped.
    fn follows(&self) -> Option<bool> {
        self.wait(|progress| progress.follow.or(progress.whole.then_some(false)))
    }

    fn is_whole(&self) -> bool {
        self.progress
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .whole
    }

    fn update(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut self.progress.lock().unwrap_or_else(|e| e.into_inner()));
        self.changed.notify_all();
    }
}

/// A hash on its own thread that follows the native copy, reading only the bytes reported
/// written. Dropped, it stops and is joined, and the bytes it verified no longer count
/// unless its hash was kept.
pub(super) struct EarlyHash {
    written: Arc<Written>,
    started: std::time::Instant,
    stop: Arc<AtomicBool>,
    result: mpsc::Receiver<io::Result<Verified>>,
    thread: Option<std::thread::JoinHandle<()>>,
    stages: Option<Arc<CopyStages>>,
    reported: Arc<AtomicU64>,
    kept: bool,
}

impl EarlyHash {
    /// The output's, through a duplicate of its creation handle. None for one too small to
    /// gain from it, or that the platform does not verify through that handle.
    pub fn start(writer: &File, size: u64) -> Option<Self> {
        if size < PIPELINE_MIN || !platform().output_reads_while_written(writer) {
            return None;
        }
        Self::spawn(
            writer,
            copy_stages::current(),
            |output, written, check, report| {
                let stopped = || io::Error::from(io::ErrorKind::Interrupted);
                let copy = if written.follows().ok_or_else(stopped)? {
                    Some(written)
                } else {
                    written.whole().ok_or_else(stopped)?;
                    None
                };
                read(output, copy, None, check, report)
            },
        )
    }

    /// The source's, whatever the rate of the copy: it reads again the pages just brought
    /// into memory. None when it is better read with its output.
    pub fn source(beside: &Beside<'_>, size: u64) -> Option<Self> {
        if size < PIPELINE_MIN {
            return None;
        }
        let stages = beside.counted.then(copy_stages::current).flatten();
        Self::spawn(beside.source, stages, |source, written, check, report| {
            read(source, Some(written), None, check, report)
        })
    }

    fn spawn(
        file: &File,
        stages: Option<Arc<CopyStages>>,
        verify: impl FnOnce(
                &File,
                &Written,
                &mut dyn FnMut() -> io::Result<()>,
                &mut dyn FnMut(u64),
            ) -> io::Result<Verified>
            + Send
            + 'static,
    ) -> Option<Self> {
        let file = file.try_clone().ok()?;
        let written = Arc::new(Written::default());
        let followed = written.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::channel();
        let priority = current_thread_priority();
        let stopped = stop.clone();
        let reported = Arc::new(AtomicU64::new(0));
        let (counted, counted_stages) = (reported.clone(), stages.clone());
        let thread = std::thread::Builder::new()
            .name("copy-hash".into())
            .spawn(move || {
                if let Some(priority) = priority {
                    apply_thread_priority(priority);
                }
                let verified = verify(
                    &file,
                    &followed,
                    &mut || {
                        if stopped.load(Ordering::Relaxed) {
                            Err(io::ErrorKind::Interrupted.into())
                        } else {
                            Ok(())
                        }
                    },
                    &mut |bytes| {
                        counted.fetch_add(bytes, Ordering::Relaxed);
                        if let Some(stages) = &counted_stages {
                            stages.add_verified(bytes);
                        }
                    },
                );
                let _ = sender.send(verified);
            })
            .ok()?;
        Some(Self {
            written,
            started: std::time::Instant::now(),
            stop,
            result,
            thread: Some(thread),
            stages,
            reported,
            kept: false,
        })
    }

    /// The native copy has written `bytes` of the main stream, all of it if `whole`.
    pub fn advance(&self, bytes: u64, whole: bool) {
        let elapsed = self.started.elapsed().as_secs_f64();
        self.written.update(|progress| {
            progress.bytes = progress.bytes.max(bytes);
            progress.whole |= whole;
            if progress.follow.is_none() && progress.bytes >= FOLLOW_PROBE {
                progress.follow = Some(progress.bytes as f64 >= FOLLOW_RATE * elapsed);
            }
        });
    }

    /// What it read, once it covered `length` bytes: called once the native copy has
    /// returned, its whole output written. `check` runs while it is awaited, as for
    /// a hash on this thread. None when it failed or covered another length: the
    /// caller hashes again.
    pub fn finish(
        mut self,
        length: u64,
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Option<Verified>> {
        self.advance(length, true);
        loop {
            match self.result.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok(verified)) => {
                    self.kept = verified.length == length;
                    return Ok(self.kept.then_some(verified));
                }
                Ok(Err(error)) => {
                    log::debug!("Early copy verification failed: {error}");
                    return Ok(None);
                }
                Err(RecvTimeoutError::Disconnected) => return Ok(None),
                Err(RecvTimeoutError::Timeout) => check()?,
            }
        }
    }
}

impl Drop for EarlyHash {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        self.written.update(|progress| progress.stopped = true);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        if let (false, Some(stages)) = (self.kept, &self.stages) {
            stages.remove_verified(self.reported.load(Ordering::Relaxed));
        }
    }
}

#[cfg(test)]
#[path = "copy_hash/tests/pipeline.rs"]
mod tests;
