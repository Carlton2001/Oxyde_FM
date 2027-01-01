//! Puts new thumbnails on disk after they are shown: one thread and a bounded queue. Past
//! it, the thread that made a thumbnail writes it itself: none is left out, as it would be
//! decoded again at each visit.
use super::{Key, Pixels};
use std::collections::VecDeque;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, OnceLock, PoisonError};
use std::time::Duration;

/// 256 thumbnails of the grid, or some twenty of a wide column of the gallery.
const MAX_PENDING: usize = 256;
const MAX_PENDING_BYTES: usize = 16 * 1024 * 1024;
const CLOSING_TIME: Duration = Duration::from_secs(2);
static WRITER: OnceLock<Option<Writer>> = OnceLock::new();

struct Job {
    key: Key,
    pixels: Pixels,
}

impl Job {
    fn bytes(&self) -> usize {
        self.pixels.bgra.as_raw().len()
    }
}

#[derive(Default)]
struct State {
    pending: VecDeque<Arc<Job>>,
    bytes: usize,
    /// Being written, by the writer or by those who found the queue full.
    active: Vec<Arc<Job>>,
    /// Changes when the cache is cleared: what was read before it is not written after.
    generation: u64,
    pauses: usize,
    closed: bool,
    done: bool,
}

impl State {
    fn forget_pending(&mut self) {
        self.pending.clear();
        self.bytes = 0;
    }
}

type Publish = dyn Fn(&Key, &Pixels) + Send + Sync;

struct Shared {
    publish: Box<Publish>,
    state: Mutex<State>,
    changed: Condvar,
    entries: usize,
    bytes: usize,
}

impl Shared {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
    fn wait<'a>(&self, state: MutexGuard<'a, State>) -> MutexGuard<'a, State> {
        self.changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner)
    }
    /// Writes a job already among the active ones.
    fn write(&self, job: Arc<Job>) {
        // One refused picture must not strand the next ones, nor a clear or an exit.
        let written = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            (self.publish)(&job.key, &job.pixels)
        }));
        if written.is_err() {
            log::warn!("Writing a thumbnail to the cache panicked");
        }
        let mut state = self.state();
        state.active.retain(|active| !Arc::ptr_eq(active, &job));
        self.changed.notify_all();
    }
}

struct Writer(Arc<Shared>);

impl Writer {
    fn start(
        entries: usize,
        bytes: usize,
        publish: impl Fn(&Key, &Pixels) + Send + Sync + 'static,
    ) -> std::io::Result<Self> {
        let shared = Arc::new(Shared {
            publish: Box::new(publish),
            state: Mutex::default(),
            changed: Condvar::new(),
            entries,
            bytes,
        });
        let worker = shared.clone();
        std::thread::Builder::new()
            .name("thumbnail-cache-writer".into())
            .spawn(move || loop {
                let job = {
                    let mut state = worker.state();
                    let job = loop {
                        if let Some(job) = state.pending.pop_front() {
                            break job;
                        }
                        if state.closed {
                            state.done = true;
                            worker.changed.notify_all();
                            return;
                        }
                        state = worker.wait(state);
                    };
                    state.bytes -= job.bytes();
                    state.active.push(job.clone());
                    job
                };
                worker.write(job);
            })?;
        Ok(Self(shared))
    }

    /// None while the cache is being cleared.
    fn generation(&self) -> Option<u64> {
        let state = self.0.state();
        (state.pauses == 0 && !state.closed).then_some(state.generation)
    }

    /// False for what was made before the cache was cleared, or while Oxyde closes.
    fn enqueue(&self, generation: u64, key: Key, pixels: Pixels) -> bool {
        let job = Arc::new(Job { key, pixels });
        let length = job.bytes();
        let mut state = self.0.state();
        if state.closed || state.generation != generation {
            return false;
        }
        if state.pending.len() < self.0.entries
            && state
                .bytes
                .checked_add(length)
                .is_some_and(|bytes| bytes <= self.0.bytes)
        {
            state.bytes += length;
            state.pending.push_back(job);
            self.0.changed.notify_all();
        } else {
            state.active.push(job.clone());
            drop(state);
            self.0.write(job);
        }
        true
    }

    /// A thumbnail on its way to this file of the cache.
    fn pending(&self, file: &Path) -> Option<Pixels> {
        let job = {
            let state = self.0.state();
            let mut jobs = state.pending.iter().chain(&state.active);
            jobs.find(|job| job.key.file == file)?.clone()
        };
        Some(job.pixels.clone())
    }

    fn pause(&self) -> Pause {
        let mut state = self.0.state();
        state.pauses += 1;
        state.generation = state.generation.wrapping_add(1);
        state.forget_pending();
        self.0.changed.notify_all();
        while !state.active.is_empty() {
            state = self.0.wait(state);
        }
        Pause(Some(self.0.clone()))
    }

    /// Writes what is left, for `timeout` at most.
    fn close(&self, timeout: Duration) -> bool {
        let mut state = self.0.state();
        state.closed = true;
        self.0.changed.notify_all();
        let (mut state, _) = self
            .0
            .changed
            .wait_timeout_while(state, timeout, |state| !state.done)
            .unwrap_or_else(PoisonError::into_inner);
        state.forget_pending();
        state.done
    }
}

/// While held, no thumbnail is written.
pub(crate) struct Pause(Option<Arc<Shared>>);

impl Drop for Pause {
    fn drop(&mut self) {
        if let Some(shared) = &self.0 {
            shared.state().pauses -= 1;
        }
    }
}

fn writer() -> Option<&'static Writer> {
    WRITER
        .get_or_init(|| {
            Writer::start(MAX_PENDING, MAX_PENDING_BYTES, Key::write)
                .inspect_err(|error| log::warn!("Cannot start thumbnail cache writer: {error}"))
                .ok()
        })
        .as_ref()
}

/// To read before decoding, and give back to `enqueue`.
pub(super) fn generation() -> Option<u64> {
    writer()?.generation()
}

pub(super) fn enqueue(generation: Option<u64>, key: Key, pixels: Pixels) {
    if let Some((writer, generation)) = writer().zip(generation) {
        writer.enqueue(generation, key, pixels);
    }
}

pub(super) fn pending(file: &Path) -> Option<Pixels> {
    WRITER.get()?.as_ref()?.pending(file)
}

/// Forgets what waits and lets the current writes end, before the cache is cleared. Blocking.
pub(crate) fn pause() -> Pause {
    writer().map_or(Pause(None), Writer::pause)
}

pub(crate) fn close() {
    if let Some(Some(writer)) = WRITER.get() {
        if !writer.close(CLOSING_TIME) {
            log::warn!("Thumbnail cache writer exceeded its closing time");
        }
    }
}

#[cfg(test)]
#[path = "tests/writer.rs"]
mod tests;
