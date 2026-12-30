//! Finishes decoded files while the next ones are written.
//!
//! Each file waits for its device, then for its Internet mark: with a mark, that is most
//! of the time an extraction of small files takes. With Turbo, a few helper threads do
//! these two waits for several files at once. They receive an open file, its held folder
//! and the bytes of the mark, and decide nothing. The parent's thread keeps the rest, in
//! the archive's order: the checks between the two steps, the cache's proof, the count of
//! finished files and the first error. Without Turbo, everything runs there, one file
//! after the other.
use super::{
    archive_owned_tree::OwnedTree, file_ops::FileOperation, output_durability::Durability,
};
#[cfg(not(test))]
use crate::utils::archive_mutation_test::checkpoint;
use crate::{
    platform::platform,
    utils::{archive_io_protocol::MAX_BLOCK, archive_mutation_test::Stage},
};
use std::{
    collections::VecDeque,
    fs::File,
    io::{self, Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    thread::JoinHandle,
};

/// Files written but not finished: what the parent may be ahead of its devices.
const WINDOW: usize = 16;
const HELPERS: usize = 8;
/// Their bytes, together. A flush under way cannot be interrupted: this bounds what a
/// cancellation may have to wait for. A larger file is finished alone.
const WINDOW_BYTES: u64 = 64 << 20;
/// From this size, a file is finished alone on a rotating, USB or unknown disk: writing the
/// next one meanwhile would cost more head movements than it hides, as for copies.
const SLOW_DISK_ALONE: u64 = 1 << 20;

#[cfg(test)]
fn checkpoint(_: Stage, _: &Path, _: &Path) -> io::Result<()> {
    Ok(())
}

type Answer<T> = mpsc::Receiver<io::Result<T>>;

enum Step {
    Settling(Answer<Option<Stage>>),
    Marking(Answer<()>),
    Finished,
    Refused(io::Error),
}

struct Pending {
    path: PathBuf,
    file: Arc<File>,
    size: u64,
    content: Option<blake3::Hash>,
    step: Step,
}

impl Pending {
    /// Writes the file once more: after a flush that failed, another one that succeeds says
    /// nothing of what the first one lost, and the cache may no longer hold it. What is read
    /// is then compared with `content`, and the extraction begins again when it differs.
    fn rewrite(&self, checkpoint: &dyn Fn() -> io::Result<()>) -> io::Result<()> {
        let Some(content) = self.content else {
            return Ok(());
        };
        let mut file = self.file.as_ref();
        let metadata = file.metadata()?;
        let mut hasher = blake3::Hasher::new();
        let mut block = vec![0; MAX_BLOCK];
        let mut offset = 0;
        file.rewind()?;
        loop {
            checkpoint()?;
            let read = file.read(&mut block)?;
            if read == 0 {
                break;
            }
            hasher.update(&block[..read]);
            file.seek(SeekFrom::Start(offset))?;
            file.write_all(&block[..read])?;
            offset += read as u64;
        }
        if hasher.finalize() != content {
            log::warn!("{:?} lost what was written to it", self.path);
            return Err(FileOperation::begin_again());
        }
        let mut times = std::fs::FileTimes::new().set_modified(metadata.modified()?);
        if let Ok(accessed) = metadata.accessed() {
            times = times.set_accessed(accessed);
        }
        oxyde_core::utils::file_dates::apply(file, times)
    }
}

pub(crate) struct Completion {
    // Declared before the helpers: an abandoned answer never holds them back.
    queue: VecDeque<Pending>,
    helpers: Helpers,
    durability: Durability,
    provenance: Option<Arc<[u8]>>,
    refused: bool,
    /// The file already taken whose end last failed.
    failed: Option<Pending>,
    /// The bytes of the queue.
    waiting: u64,
    /// The largest file that may overlap others, once the disk was looked at.
    largest: Option<u64>,
}

impl Completion {
    pub fn new(durability: Durability, provenance: Option<Vec<u8>>) -> Self {
        Self {
            queue: VecDeque::new(),
            helpers: Helpers::default(),
            durability,
            provenance: provenance.map(Into::into),
            refused: false,
            failed: None,
            waiting: 0,
            largest: None,
        }
    }
    /// Only Windows has something to wait for: elsewhere files stay in the page cache. The
    /// proof of the open cache describes one unfinished file at a time.
    fn overlaps(&mut self, target: &OwnedTree, size: u64, turbo: bool) -> bool {
        turbo
            && cfg!(target_os = "windows")
            && (self.durability != Durability::Metadata || self.provenance.is_some())
            && !target.has_cache_proof()
            && size <= *self.largest.get_or_insert_with(|| largest(target.path()))
            && self.helpers.staffed(self.queue.len() + 1)
    }

    /// Takes a file of `size` bytes whose content and dates are written; `content` is its hash
    /// when `again` may follow a flush that failed. `finished` is called for each file once
    /// nothing is left to do for it, this one or an earlier one.
    pub fn add(
        &mut self,
        target: &OwnedTree,
        path: PathBuf,
        file: Arc<File>,
        (size, content): (u64, Option<blake3::Hash>),
        turbo: bool,
        finished: &mut dyn FnMut(),
    ) -> io::Result<()> {
        if !self.overlaps(target, size, turbo) {
            self.finish(target, finished)?;
            if let Err(error) = self.finish_alone(target, &path, &file) {
                self.refused = true;
                self.failed = Some(Pending {
                    path,
                    file,
                    size,
                    content,
                    step: Step::Finished,
                });
                return Err(error);
            }
            drop(file);
            finished();
            return Ok(());
        }
        while self.queue.len() >= WINDOW
            || !self.queue.is_empty() && self.waiting.saturating_add(size) > WINDOW_BYTES
        {
            self.finish_first(target, finished)?;
        }
        let durability = self.durability;
        let answer = self
            .helpers
            .run(file.clone(), move |file| durability.settle(file))?;
        self.waiting += size;
        self.queue.push_back(Pending {
            path,
            file,
            size,
            content,
            step: Step::Settling(answer),
        });
        // An earlier file that failed meanwhile is told by the next call: this one is taken.
        Ok(())
    }

    /// The file taken that a failure concerns, with its size.
    pub fn failed(&self) -> Option<(&Path, u64)> {
        self.failed
            .as_ref()
            .map(|file| (file.path.as_path(), file.size))
    }

    /// Writes and finishes once more the file that failed.
    pub fn again(
        &mut self,
        target: &OwnedTree,
        checkpoint: &dyn Fn() -> io::Result<()>,
        finished: &mut dyn FnMut(),
    ) -> io::Result<()> {
        if let Some(file) = &self.failed {
            file.rewrite(checkpoint)?;
            self.finish_alone(target, &file.path, &file.file)?;
            self.failed = None;
            finished();
        }
        Ok(())
    }

    /// Goes on without the file that failed, closed, for the caller to remove.
    pub fn leave(&mut self) -> Option<PathBuf> {
        self.failed.take().map(|file| file.path)
    }

    fn finish_alone(&self, target: &OwnedTree, path: &Path, file: &File) -> io::Result<()> {
        let stage = self.durability.settle(file)?;
        observe(target, path, stage)?;
        if let Some(data) = &self.provenance {
            target.mark(path, file, data)?;
        }
        target.complete_cache_write(path, file)
    }

    /// Goes on with every file whose current wait is over, without waiting for any.
    pub fn advance(&mut self, target: &OwnedTree, finished: &mut dyn FnMut()) -> io::Result<()> {
        self.mark_settled(target);
        loop {
            // A refusal is reported once the files before it are finished.
            if self
                .queue
                .iter()
                .any(|file| matches!(file.step, Step::Refused(_)))
            {
                return self.finish(target, finished);
            }
            let Some(first) = self.queue.front_mut() else {
                return Ok(());
            };
            if let Step::Marking(answer) = &first.step {
                first.step = match answer.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => return Ok(()),
                    Err(mpsc::TryRecvError::Disconnected) => Step::Refused(stopped()),
                    Ok(answer) => marked(answer),
                };
            }
            match &first.step {
                Step::Settling(_) | Step::Marking(_) => return Ok(()),
                Step::Finished | Step::Refused(_) => self.take_first(target, finished)?,
            }
        }
    }

    /// Waits for every file taken so far.
    pub fn finish(&mut self, target: &OwnedTree, finished: &mut dyn FnMut()) -> io::Result<()> {
        while !self.queue.is_empty() {
            self.finish_first(target, finished)?;
        }
        Ok(())
    }

    /// The error of an extraction that failed with `error`: files are finished in the
    /// archive's order, so one still pending that fails did so first. Nothing is waited
    /// for once the user or the deadline stopped the operation.
    pub fn first_error(
        &mut self,
        target: &OwnedTree,
        error: io::Error,
        cancelled: bool,
        finished: &mut dyn FnMut(),
    ) -> io::Error {
        let stopped = cancelled
            || matches!(
                error.kind(),
                io::ErrorKind::Interrupted | io::ErrorKind::TimedOut
            );
        if self.refused || stopped {
            return error;
        }
        self.finish(target, finished).err().unwrap_or(error)
    }

    fn finish_first(&mut self, target: &OwnedTree, finished: &mut dyn FnMut()) -> io::Result<()> {
        loop {
            self.mark_settled(target);
            let Some(first) = self.queue.front_mut() else {
                return Ok(());
            };
            match &first.step {
                Step::Settling(answer) => {
                    let answer = answer.recv().unwrap_or_else(|_| Err(stopped()));
                    first.step =
                        after_settling(&mut self.helpers, &self.provenance, target, first, answer);
                }
                Step::Marking(answer) => {
                    first.step = marked(answer.recv().unwrap_or_else(|_| Err(stopped())));
                }
                Step::Finished | Step::Refused(_) => return self.take_first(target, finished),
            }
        }
    }

    /// Checks the files on their device, in order, and has their mark written.
    fn mark_settled(&mut self, target: &OwnedTree) {
        for file in &mut self.queue {
            if let Step::Settling(answer) = &file.step {
                let answer = match answer.try_recv() {
                    Err(mpsc::TryRecvError::Empty) => return,
                    Err(mpsc::TryRecvError::Disconnected) => Err(stopped()),
                    Ok(answer) => answer,
                };
                file.step =
                    after_settling(&mut self.helpers, &self.provenance, target, file, answer);
            }
            if matches!(file.step, Step::Refused(_)) {
                return;
            }
        }
    }

    fn take_first(&mut self, target: &OwnedTree, finished: &mut dyn FnMut()) -> io::Result<()> {
        let Some(mut first) = self.queue.pop_front() else {
            return Ok(());
        };
        self.waiting -= first.size;
        let result = match std::mem::replace(&mut first.step, Step::Finished) {
            Step::Refused(error) => Err(error),
            _ => target.complete_cache_write(&first.path, &first.file),
        };
        if let Err(error) = result {
            self.refused = true;
            self.failed = Some(first);
            return Err(error);
        }
        // The helpers gave the file back with their answer: this closes it.
        drop(first.file);
        finished();
        Ok(())
    }
}

/// Helpers end before the caller goes on: until then a file they hold cannot be removed.
impl Drop for Completion {
    fn drop(&mut self) {
        self.helpers.abandoned.store(true, Ordering::Relaxed);
    }
}

fn largest(target: &Path) -> u64 {
    if platform().volumes().is_ssd(target) || platform().is_network_path(target) {
        WINDOW_BYTES
    } else {
        SLOW_DISK_ALONE - 1
    }
}
fn stopped() -> io::Error {
    io::Error::other("Archive output helper stopped")
}
fn marked(answer: io::Result<()>) -> Step {
    answer.map_or_else(Step::Refused, |()| Step::Finished)
}

fn observe(target: &OwnedTree, path: &Path, settled: Option<Stage>) -> io::Result<()> {
    for stage in settled.into_iter().chain([Stage::OutputComplete]) {
        checkpoint(stage, path, target.path())?;
    }
    target.check_at(
        path.parent()
            .ok_or_else(|| io::Error::other("Missing archive parent"))?,
    )
}

fn after_settling(
    helpers: &mut Helpers,
    provenance: &Option<Arc<[u8]>>,
    target: &OwnedTree,
    pending: &Pending,
    settled: io::Result<Option<Stage>>,
) -> Step {
    let step = || {
        observe(target, &pending.path, settled?)?;
        let Some(data) = provenance.clone() else {
            return Ok(Step::Finished);
        };
        let parents = target.held_parents(&pending.path)?;
        let path = pending.path.clone();
        let answer = helpers.run(pending.file.clone(), move |file| {
            platform().write_archive_output_provenance(parents.directory(), file, &path, &data)
        })?;
        Ok(Step::Marking(answer))
    };
    step().unwrap_or_else(Step::Refused)
}

type Task = Box<dyn FnOnce() + Send>;
/// The end files are queued on, and the one the threads share.
type Queue = (mpsc::Sender<Task>, Arc<Mutex<mpsc::Receiver<Task>>>);

/// Threads started as files queue up, and stopped with the extraction. The native I/O
/// they wait on is cancelled as the parent's is, on cancellation and at the deadline; a
/// flush under way ends first, as on the parent's thread.
#[derive(Default)]
struct Helpers {
    tasks: Option<Queue>,
    threads: Vec<JoinHandle<()>>,
    abandoned: Arc<AtomicBool>,
    /// The system refused a thread: those already started go on, no other is asked for.
    refused: bool,
}

impl Helpers {
    /// Starts one more thread while files wait. `false` when there is none.
    fn staffed(&mut self, pending: usize) -> bool {
        if !self.refused && self.threads.len() < pending.min(HELPERS) {
            self.refused = self.start().is_err();
        }
        !self.threads.is_empty()
    }
    fn run<T: Send + 'static>(
        &self,
        file: Arc<File>,
        work: impl FnOnce(&File) -> io::Result<T> + Send + 'static,
    ) -> io::Result<Answer<T>> {
        let (answer, receiver) = mpsc::sync_channel(1);
        let abandoned = self.abandoned.clone();
        let task = Box::new(move || {
            let result = if abandoned.load(Ordering::Relaxed) {
                Err(stopped())
            } else {
                // A panic is this file's failure, never a silence nor one helper less.
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| work(&file)))
                    .unwrap_or_else(|_| Err(stopped()))
            };
            // Given back first: the parent closes the file when it takes the answer.
            drop(file);
            let _ = answer.send(result);
        });
        let (tasks, _) = self.tasks.as_ref().ok_or_else(stopped)?;
        tasks.send(task).map_err(|_| stopped())?;
        Ok(receiver)
    }
    fn start(&mut self) -> io::Result<()> {
        let (_, tasks) = self.tasks.get_or_insert_with(|| {
            let (sender, receiver) = mpsc::channel();
            (sender, Arc::new(Mutex::new(receiver)))
        });
        let tasks = tasks.clone();
        let watch = platform().share_broker_io();
        let (ready, started) = mpsc::sync_channel(1);
        let thread = std::thread::Builder::new()
            .name("archive-output".into())
            .spawn(move || {
                let _watched = match watch.enter() {
                    Ok(guard) => guard,
                    Err(error) => {
                        let _ = ready.send(Err(error));
                        return;
                    }
                };
                let _ = ready.send(Ok(()));
                loop {
                    let task = tasks
                        .lock()
                        .map_err(|_| ())
                        .and_then(|tasks| tasks.recv().map_err(|_| ()));
                    let Ok(task) = task else { break };
                    task();
                }
            })?;
        started.recv().unwrap_or_else(|_| Err(stopped()))?;
        self.threads.push(thread);
        Ok(())
    }
}
impl Drop for Helpers {
    fn drop(&mut self) {
        self.tasks = None;
        for thread in self.threads.drain(..) {
            let _ = thread.join();
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
#[path = "output_completion/tests/order.rs"]
mod tests;
