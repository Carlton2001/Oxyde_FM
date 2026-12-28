//! The question asked about an item that fails while the others can still go: the operation
//! waits for the user, who tries it again or goes on without it. One question at a time.
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard};
use std::time::Duration;

/// How soon a waiting operation notices that it was stopped.
const WATCH: Duration = Duration::from_millis(50);

/// What failed for an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailedStep {
    Copy,
    Move,
    /// It was copied, and its source stays.
    Removal,
}

/// An item that failed, for the user to decide.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FailedItem {
    /// Tells this question from the others of its operation.
    pub question: u64,
    pub step: FailedStep,
    pub source: PathBuf,
    /// Where it goes, under the name it takes there.
    pub destination: PathBuf,
    /// Why, as operations word their errors.
    pub cause: String,
    /// Other items can go on without it.
    pub others: bool,
    /// Trying again may succeed.
    pub retry: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureAnswer {
    Retry,
    Skip,
    /// This item and the next ones that fail.
    SkipAll,
}

/// Where an operation asks and the interface answers.
#[derive(Debug, Default)]
pub(super) struct Questions {
    desk: Mutex<Desk>,
    changed: Condvar,
}

#[derive(Debug, Default)]
struct Desk {
    /// Somebody answers. Without, a failure stops the operation.
    attended: bool,
    asked: u64,
    shown: Option<FailedItem>,
    answer: Option<FailureAnswer>,
    skips_all: bool,
}

impl Questions {
    fn desk(&self) -> MutexGuard<'_, Desk> {
        self.desk.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn wait<'a>(&self, desk: MutexGuard<'a, Desk>) -> MutexGuard<'a, Desk> {
        self.changed
            .wait_timeout(desk, WATCH)
            .unwrap_or_else(|e| e.into_inner())
            .0
    }

    pub(super) fn attend(&self, attended: bool) {
        self.desk().attended = attended;
    }

    pub(super) fn attended(&self) -> bool {
        self.desk().attended
    }

    /// Whether the next failure waits for an answer.
    pub(super) fn will_wait(&self) -> bool {
        let desk = self.desk();
        desk.attended && !desk.skips_all
    }

    /// The question waiting for its answer.
    pub(super) fn shown(&self) -> Option<FailedItem> {
        let desk = self.desk();
        desk.shown.clone().filter(|_| desk.answer.is_none())
    }

    pub(super) fn waiting(&self) -> bool {
        let desk = self.desk();
        desk.shown.is_some() && desk.answer.is_none()
    }

    /// Waits for the answer about `item`, once the questions before it have theirs. None
    /// without anybody to answer, or when the operation `stopped` meanwhile.
    pub(super) fn ask(
        &self,
        item: FailedItem,
        stopped: &dyn Fn() -> bool,
    ) -> Option<FailureAnswer> {
        let mut desk = self.desk();
        if !desk.attended {
            return None;
        }
        while desk.shown.is_some() && !stopped() {
            desk = self.wait(desk);
        }
        if stopped() {
            return None;
        }
        if desk.skips_all {
            return Some(FailureAnswer::Skip);
        }
        desk.asked += 1;
        let question = desk.asked;
        desk.shown = Some(FailedItem { question, ..item });
        while desk.answer.is_none() && !stopped() {
            desk = self.wait(desk);
        }
        let answer = desk.answer.take();
        desk.skips_all |= answer == Some(FailureAnswer::SkipAll);
        desk.shown = None;
        self.changed.notify_all();
        answer
    }

    /// False when `question` no longer waits.
    pub(super) fn answer(&self, question: u64, answer: FailureAnswer) -> bool {
        let mut desk = self.desk();
        let waits = desk
            .shown
            .as_ref()
            .is_some_and(|item| item.question == question)
            && desk.answer.is_none();
        if waits {
            desk.answer = Some(answer);
            self.changed.notify_all();
        }
        waits
    }
}

#[cfg(test)]
#[path = "tests/questions.rs"]
mod tests;
