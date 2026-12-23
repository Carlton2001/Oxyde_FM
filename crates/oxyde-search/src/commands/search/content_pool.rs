//! Threads that read the content of files while one search walks its folders.
use super::disk_turns::CANCELLATION_CHECK;
use std::{
    any::Any,
    io,
    panic::{catch_unwind, resume_unwind, AssertUnwindSafe},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{channel, Receiver, RecvTimeoutError, Sender},
        Mutex, PoisonError,
    },
    thread,
};

type Matched = io::Result<bool>;
type Answer = (usize, Result<Matched, Box<dyn Any + Send>>);

pub(super) struct ContentPool {
    jobs: Sender<(usize, PathBuf)>,
    answers: Receiver<Answer>,
}

/// Tells the threads to stop however the search ends, a panic included.
struct Finish<'a>(&'a AtomicBool);

impl Drop for Finish<'_> {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

/// Runs `search` with `count` threads answering `matches`, which must return soon once
/// `finished` is set. No thread outlives the call.
pub(super) fn with_content_pool<T>(
    count: usize,
    finished: &AtomicBool,
    matches: &(dyn Fn(&Path) -> Matched + Sync),
    search: impl FnOnce(&ContentPool) -> T,
) -> T {
    let (jobs, queue) = channel::<(usize, PathBuf)>();
    let (sender, answers) = channel();
    let queue = Mutex::new(queue);
    thread::scope(|scope| {
        for _ in 0..count {
            let (queue, sender) = (&queue, sender.clone());
            scope.spawn(move || loop {
                let job = queue.lock().unwrap_or_else(PoisonError::into_inner).recv();
                let Ok((index, path)) = job else {
                    return;
                };
                if finished.load(Ordering::Relaxed) {
                    return;
                }
                let answer = catch_unwind(AssertUnwindSafe(|| matches(&path)));
                if sender.send((index, answer)).is_err() {
                    return;
                }
            });
        }
        // Dropped in reverse order: the threads are told to stop, then their queue closes.
        let pool = ContentPool { jobs, answers };
        let _finish = Finish(finished);
        search(&pool)
    })
}

impl ContentPool {
    pub(super) fn submit(&self, index: usize, path: &Path) {
        // The threads only leave their queue once the search has ended.
        let _ = self.jobs.send((index, path.to_path_buf()));
    }

    /// The next answer, or `None` when it does not come soon.
    pub(super) fn answer(&self, wait: bool) -> Option<(usize, Matched)> {
        let answer = if wait {
            match self.answers.recv_timeout(CANCELLATION_CHECK) {
                Ok(answer) => Some(answer),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => unreachable!("content threads ended"),
            }
        } else {
            self.answers.try_recv().ok()
        };
        let (index, matched) = answer?;
        // A panic ends the whole search, as it does without threads.
        Some((index, matched.unwrap_or_else(|panic| resume_unwind(panic))))
    }
}

#[cfg(test)]
#[path = "tests/content_pool.rs"]
mod tests;
