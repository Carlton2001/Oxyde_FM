//! BLAKE3 of a copy's output, or of a move's source before its removal, read back by
//! position. A large file is read on a helper thread while this one hashes; on
//! Windows an output's hash follows the native copy, reading only what it reports
//! written, and ends during its final flush.
use super::copy_stages::{self, CopyStages};
use crate::platform::{apply_thread_priority, current_thread_priority, platform};
use std::fs::File;
use std::io;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

/// Below this size a helper thread costs more than reading and hashing in turn.
const PIPELINE_MIN: u64 = 8 << 20;
const SMALL_BLOCK: usize = 128 << 10;
const BLOCK: usize = 1 << 20;
/// Blocks in flight between the reader and the hasher.
const BLOCKS: usize = 3;
/// Written before deciding whether the hash follows the copy.
const FOLLOW_PROBE: u64 = 32 << 20;
/// The copy rate past which its writes land in the system cache. Slower, they go
/// through to the device (removable media, quick removal policy), and reading
/// behind them would contend with each write: the hash then waits for the end.
const FOLLOW_RATE: f64 = 1.5 * (1u64 << 30) as f64;

/// The hash of `file`'s main stream and the length it covered. `check` runs before
/// each block: it may wait for a pause or stop the hash with an error. The bytes
/// hashed count as verified for this thread's operation.
pub(super) fn hash(
    file: &File,
    check: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<(String, u64)> {
    hash_written(file, None, check, &mut copy_stages::verified)
}

/// `hash`, reading no further than `written` allows while the copy goes on, and
/// reporting each block hashed.
fn hash_written(
    file: &File,
    written: Option<&Written>,
    check: &mut dyn FnMut() -> io::Result<()>,
    report: &mut dyn FnMut(u64),
) -> io::Result<(String, u64)> {
    let mut hasher = blake3::Hasher::new();
    let mut length = 0;
    check()?;
    if written.is_none() && file.metadata()?.len() < PIPELINE_MIN {
        let mut block = vec![0; SMALL_BLOCK];
        loop {
            let count = platform().read_output_at(file, &mut block, length)?;
            if count == 0 {
                break;
            }
            hasher.update(&block[..count]);
            length += count as u64;
            report(count as u64);
            check()?;
        }
    } else {
        pipelined(file, written, &mut hasher, &mut length, check, report)?;
    }
    Ok((hasher.finalize().to_hex().to_string(), length))
}

/// Reads on a scoped thread, at this thread's priority, while this one hashes.
fn pipelined(
    file: &File,
    written: Option<&Written>,
    hasher: &mut blake3::Hasher,
    length: &mut u64,
    check: &mut dyn FnMut() -> io::Result<()>,
    report: &mut dyn FnMut(u64),
) -> io::Result<()> {
    let priority = current_thread_priority();
    std::thread::scope(|scope| {
        let (full_sender, full) = mpsc::sync_channel::<io::Result<(Vec<u8>, usize)>>(BLOCKS);
        let (empty_sender, empty) = mpsc::sync_channel::<Vec<u8>>(BLOCKS);
        for _ in 0..BLOCKS {
            let _ = empty_sender.send(vec![0; BLOCK]);
        }
        scope.spawn(move || {
            if let Some(priority) = priority {
                apply_thread_priority(priority);
            }
            let mut offset = 0;
            // Ends at the end of the file, or once the hasher has stopped.
            while let Ok(mut block) = empty.recv() {
                let readable = match written {
                    Some(written) => match written.past(offset) {
                        Some(readable) => readable,
                        None => break,
                    },
                    None => u64::MAX,
                };
                let size = block
                    .len()
                    .min(usize::try_from(readable).unwrap_or(usize::MAX));
                match platform().read_output_at(file, &mut block[..size], offset) {
                    Ok(0) => break,
                    Ok(count) => {
                        offset += count as u64;
                        if full_sender.send(Ok((block, count))).is_err() {
                            break;
                        }
                    }
                    Err(error) => {
                        let _ = full_sender.send(Err(error));
                        break;
                    }
                }
            }
        });
        let result = (|| {
            for item in &full {
                let (block, count) = item?;
                hasher.update(&block[..count]);
                *length += count as u64;
                report(count as u64);
                check()?;
                let _ = empty_sender.send(block);
            }
            Ok(())
        })();
        // Releases a reader still waiting for a block or for room.
        drop(full);
        drop(empty_sender);
        result
    })
}

/// How much of the main stream the native copy reports written.
#[derive(Default)]
struct Progress {
    bytes: u64,
    whole: bool,
    stopped: bool,
    /// Whether the hash reads behind the copy, once decided.
    follow: Option<bool>,
}

#[derive(Default)]
struct Written {
    progress: Mutex<Progress>,
    changed: Condvar,
}

impl Written {
    /// The bytes readable at `offset`, waiting until there are some: all that
    /// remains once the stream is whole. None once stopped.
    fn past(&self, offset: u64) -> Option<u64> {
        let mut progress = self.progress.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            if progress.stopped {
                return None;
            }
            if progress.whole {
                return Some(u64::MAX);
            }
            if progress.follow == Some(true) && progress.bytes > offset {
                return Some(progress.bytes - offset);
            }
            progress = self
                .changed
                .wait(progress)
                .unwrap_or_else(|e| e.into_inner());
        }
    }

    fn update(&self, change: impl FnOnce(&mut Progress)) {
        change(&mut self.progress.lock().unwrap_or_else(|e| e.into_inner()));
        self.changed.notify_all();
    }
}

/// A hash on its own thread that follows the native copy through a duplicate of
/// its creation handle, reading only the bytes reported written. Dropped, it
/// stops and is joined, and the bytes it verified no longer count unless its hash
/// was kept.
pub(super) struct EarlyHash {
    written: Arc<Written>,
    started: std::time::Instant,
    stop: Arc<AtomicBool>,
    result: mpsc::Receiver<io::Result<(String, u64)>>,
    thread: Option<std::thread::JoinHandle<()>>,
    stages: Option<Arc<CopyStages>>,
    reported: Arc<AtomicU64>,
    kept: bool,
}

impl EarlyHash {
    /// None for an output too small to gain from it, or one the platform does not
    /// verify through its creation handle.
    pub fn start(writer: &File, size: u64) -> Option<Self> {
        if size < PIPELINE_MIN || !platform().copy_writer_verifies(writer) {
            return None;
        }
        let file = writer.try_clone().ok()?;
        let written = Arc::new(Written::default());
        let followed = written.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::channel();
        let priority = current_thread_priority();
        let stopped = stop.clone();
        let stages = copy_stages::current();
        let reported = Arc::new(AtomicU64::new(0));
        let (counted, counted_stages) = (reported.clone(), stages.clone());
        let thread = std::thread::Builder::new()
            .name("copy-hash".into())
            .spawn(move || {
                if let Some(priority) = priority {
                    apply_thread_priority(priority);
                }
                let hashed = hash_written(
                    &file,
                    Some(&followed),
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
                let _ = sender.send(hashed);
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

    /// The hash, once it covered `length` bytes: called once the native copy has
    /// returned, its whole output written. `check` runs while it is awaited, as for
    /// a hash on this thread. None when it failed or covered another length: the
    /// caller hashes again.
    pub fn finish(
        mut self,
        length: u64,
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Option<String>> {
        self.advance(length, true);
        loop {
            match self.result.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok((hash, hashed))) => {
                    self.kept = hashed == length;
                    return Ok(self.kept.then_some(hash));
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
