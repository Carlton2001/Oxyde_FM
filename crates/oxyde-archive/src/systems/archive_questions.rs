//! What an archive operation asks while its worker waits, which it does as during a pause: the
//! frame that failed is kept by its handler, and the question is asked on a thread of its own.
use super::file_ops::{Asking, FailedMember, FailedStep, FileOperation};
use crate::utils::archive_io_protocol::{held, Control};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

/// What failed. `FailedMember` says what each part is.
pub(crate) struct Failed {
    pub step: FailedStep,
    pub source: PathBuf,
    pub destination: PathBuf,
    pub reading: bool,
    pub size: u64,
    pub done: u64,
    pub others: bool,
}

#[derive(Default)]
pub(crate) struct Questions {
    /// None when a failure stops the operation.
    asking: Option<Asking>,
    /// Raised while the user decides.
    waiting: Arc<AtomicBool>,
    /// The operation stopped: nobody needs the answer.
    abandoned: Arc<AtomicBool>,
    asked: Option<JoinHandle<io::Result<bool>>>,
}

impl Questions {
    /// Those of `op` about what goes to `folder`, held by `directory`. What is left out is named
    /// from `root`.
    pub fn new(
        op: &Arc<Mutex<FileOperation>>,
        folder: &Path,
        directory: Option<&std::fs::File>,
        root: &Path,
    ) -> Self {
        let mut questions = Self::default();
        let asking = Asking::new(op, folder, directory);
        questions.asking = asking.map(|asking| asking.named_from(root));
        questions
    }

    pub fn attended(&self) -> bool {
        self.asking.is_some()
    }

    /// Up while the user decides: time does not count, and the worker waits.
    pub fn waiting(&self) -> Arc<AtomicBool> {
        self.waiting.clone()
    }

    /// The `control` of the operation, paused too while the user decides.
    pub fn held(waiting: &AtomicBool, control: Control) -> Control {
        Control {
            paused: control.paused || waiting.load(Ordering::Acquire),
            ..control
        }
    }

    /// Asks whether `failed` is tried again, or left out. `held` is the error when the user has
    /// to decide: `answer` then tells, once the handler is called again. Any other one stops the
    /// operation.
    pub fn ask(&mut self, failed: Failed, error: io::Error) -> io::Result<bool> {
        let Some(asking) = self.asking.clone() else {
            return Err(error);
        };
        let waits = asking.waits(&error);
        let abandoned = self.abandoned.clone();
        let ask = move || {
            let stopped = || abandoned.load(Ordering::Acquire);
            let failed = FailedMember {
                step: failed.step,
                source: &failed.source,
                destination: &failed.destination,
                reading: failed.reading,
                size: failed.size,
                done: failed.done,
                others: failed.others,
            };
            asking.again(failed, error, &stopped)
        };
        if !waits {
            return ask();
        }
        let waiting = self.waiting.clone();
        self.waiting.store(true, Ordering::Release);
        let thread = std::thread::Builder::new()
            .name("archive-question".into())
            .spawn(move || {
                let answer = ask();
                waiting.store(false, Ordering::Release);
                answer
            });
        match thread {
            Ok(thread) => self.asked = Some(thread),
            Err(error) => {
                self.waiting.store(false, Ordering::Release);
                return Err(error);
            }
        }
        Err(held())
    }

    /// The answer to the last question.
    pub fn answer(&mut self) -> io::Result<bool> {
        let missing = || io::Error::other("Missing archive answer");
        let asked = self.asked.take().ok_or_else(missing)?;
        asked.join().map_err(|_| missing())?
    }
}

impl Drop for Questions {
    fn drop(&mut self) {
        self.abandoned.store(true, Ordering::Release);
        if let Some(asked) = self.asked.take() {
            let _ = asked.join();
        }
    }
}
