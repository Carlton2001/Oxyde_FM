//! BLAKE3 of a copy's output, read back by position. A large output is read on a
//! helper thread while this one hashes; on Windows its hash may start as soon as
//! the native copy has written the main stream, while it flushes and finishes.
use crate::platform::{apply_thread_priority, current_thread_priority, platform};
use std::fs::File;
use std::io;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::Arc;
use std::time::Duration;

/// Below this size a helper thread costs more than reading and hashing in turn.
const PIPELINE_MIN: u64 = 8 << 20;
const SMALL_BLOCK: usize = 128 << 10;
const BLOCK: usize = 1 << 20;
/// Blocks in flight between the reader and the hasher.
const BLOCKS: usize = 3;

/// The hash of `file`'s main stream and the length it covered. `check` runs before
/// each block: it may wait for a pause or stop the hash with an error.
pub(super) fn hash(
    file: &File,
    check: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<(String, u64)> {
    let mut hasher = blake3::Hasher::new();
    let mut length = 0;
    check()?;
    if file.metadata()?.len() < PIPELINE_MIN {
        let mut block = vec![0; SMALL_BLOCK];
        loop {
            let count = platform().read_output_at(file, &mut block, length)?;
            if count == 0 {
                break;
            }
            hasher.update(&block[..count]);
            length += count as u64;
            check()?;
        }
    } else {
        pipelined(file, &mut hasher, &mut length, check)?;
    }
    Ok((hasher.finalize().to_hex().to_string(), length))
}

/// Reads on a scoped thread, at this thread's priority, while this one hashes.
fn pipelined(
    file: &File,
    hasher: &mut blake3::Hasher,
    length: &mut u64,
    check: &mut dyn FnMut() -> io::Result<()>,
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
                match platform().read_output_at(file, &mut block, offset) {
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

/// A hash started on its own thread once the native copy has written the main
/// stream, through a duplicate of its creation handle. Dropped, it stops at the
/// next block and is joined.
pub(super) struct EarlyHash {
    stop: Arc<AtomicBool>,
    result: mpsc::Receiver<io::Result<(String, u64)>>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl EarlyHash {
    /// None for an output too small to gain from it, or one the platform does not
    /// verify through its creation handle.
    pub fn start(writer: &File) -> Option<Self> {
        if !platform().copy_writer_verifies(writer) || writer.metadata().ok()?.len() < PIPELINE_MIN
        {
            return None;
        }
        let file = writer.try_clone().ok()?;
        let stop = Arc::new(AtomicBool::new(false));
        let (sender, result) = mpsc::channel();
        let priority = current_thread_priority();
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("copy-hash".into())
            .spawn(move || {
                if let Some(priority) = priority {
                    apply_thread_priority(priority);
                }
                let _ = sender.send(hash(&file, &mut || {
                    if stopped.load(Ordering::Relaxed) {
                        Err(io::ErrorKind::Interrupted.into())
                    } else {
                        Ok(())
                    }
                }));
            })
            .ok()?;
        Some(Self {
            stop,
            result,
            thread: Some(thread),
        })
    }

    /// The hash, once it covered `length` bytes. `check` runs while it is awaited,
    /// as for a hash on this thread. None when it failed or covered another length:
    /// the caller hashes again.
    pub fn finish(
        self,
        length: u64,
        check: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Option<String>> {
        loop {
            match self.result.recv_timeout(Duration::from_millis(50)) {
                Ok(Ok((hash, hashed))) => return Ok((hashed == length).then_some(hash)),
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
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[cfg(test)]
#[path = "copy_hash/tests/pipeline.rs"]
mod tests;
