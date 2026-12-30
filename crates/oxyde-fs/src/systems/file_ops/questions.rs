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
    /// The extraction of an archive.
    Extraction,
    /// Its way into a new archive.
    Compression,
    /// It was copied, and its source stays.
    Removal,
    /// Its deletion for good, once the others are gone.
    Deletion,
    /// Its way to the Recycle Bin, once the others are gone.
    Recycling,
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
    /// The volume is only expected to lack room: the user may know better.
    pub anyway: bool,
    /// The user's rights refuse it, and an administrator could do it: the system would ask.
    pub administrator: bool,
    /// Asked to go to the trash, it goes for good instead.
    pub skips_trash: bool,
    /// The items a deletion asks about at once: the names of the first ones, below the folder
    /// they were selected in.
    pub names: Vec<String>,
    /// How many there are in all, zero when only `source` is concerned.
    pub count: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FailureAnswer {
    Retry,
    Skip,
    /// This item and the next ones that fail.
    SkipAll,
    /// Without comparing with the free space any more.
    Anyway,
    /// As administrator, for the whole operation: the system asks over the native window
    /// `owner`.
    Administrator {
        owner: Option<u64>,
    },
}

/// The agreement of an administrator a question may ask for.
pub(super) struct Prompt<'a> {
    /// Another thread got it meanwhile.
    pub(super) granted: &'a dyn Fn() -> bool,
    /// Has the system ask, and waits; an error to show when it is not given.
    pub(super) ask: &'a dyn Fn(Option<u64>) -> Result<(), String>,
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
    /// The answers given about a volume out of room.
    room_made: u64,
    /// The free space no longer decides.
    insists: bool,
    shown: Option<FailedItem>,
    answer: Option<FailureAnswer>,
    skips_all: bool,
    /// The system is asking in its turn: no other question meanwhile.
    prompting: bool,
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
        mut item: FailedItem,
        prompt: Option<Prompt<'_>>,
        stopped: &dyn Fn() -> bool,
    ) -> Option<FailureAnswer> {
        let mut desk = self.turn(stopped)?;
        loop {
            if desk.skips_all {
                return Some(FailureAnswer::Skip);
            }
            if prompt.as_ref().is_some_and(|prompt| (prompt.granted)()) {
                return Some(FailureAnswer::Retry);
            }
            let answer;
            (desk, answer) = self.put(desk, item.clone(), stopped);
            desk.skips_all |= answer == Some(FailureAnswer::SkipAll);
            let (Some(FailureAnswer::Administrator { owner }), Some(prompt)) = (answer, &prompt)
            else {
                return answer;
            };
            desk.prompting = true;
            // The interface reads the desk: it is not held while the system asks.
            drop(desk);
            let agreed = (prompt.ask)(owner);
            desk = self.desk();
            desk.prompting = false;
            self.changed.notify_all();
            match agreed {
                Ok(()) => return Some(FailureAnswer::Retry),
                Err(_) if stopped() => return None,
                Err(cause) => item.cause = cause,
            }
        }
    }

    /// The answers given so far about a volume out of room.
    pub(super) fn room_made(&self) -> u64 {
        self.desk().room_made
    }

    /// Whether the user wants the operation to go on whatever the free space told.
    pub(super) fn insists(&self) -> bool {
        self.desk().insists
    }

    /// Waits until the user has made the room `item` needs, which skipping the others does
    /// not settle. An answer given since the operation had `known` ones is worth for it too:
    /// all the workers of a full volume fail together.
    pub(super) fn ask_for_room(
        &self,
        item: FailedItem,
        known: u64,
        stopped: &dyn Fn() -> bool,
    ) -> Option<()> {
        let desk = self.turn(stopped)?;
        if desk.room_made == known {
            let (mut desk, answer) = self.put(desk, item, stopped);
            desk.insists |= answer? == FailureAnswer::Anyway;
            desk.room_made += 1;
        }
        Some(())
    }

    /// Waits until no other question is shown. None without anybody to answer, or when the
    /// operation `stopped`.
    fn turn(&self, stopped: &dyn Fn() -> bool) -> Option<MutexGuard<'_, Desk>> {
        let mut desk = self.desk();
        if !desk.attended {
            return None;
        }
        while (desk.shown.is_some() || desk.prompting) && !stopped() {
            desk = self.wait(desk);
        }
        (!stopped()).then_some(desk)
    }

    fn put<'a>(
        &self,
        mut desk: MutexGuard<'a, Desk>,
        item: FailedItem,
        stopped: &dyn Fn() -> bool,
    ) -> (MutexGuard<'a, Desk>, Option<FailureAnswer>) {
        desk.asked += 1;
        let question = desk.asked;
        desk.shown = Some(FailedItem { question, ..item });
        while desk.answer.is_none() && !stopped() {
            desk = self.wait(desk);
        }
        let answer = desk.answer.take();
        desk.shown = None;
        self.changed.notify_all();
        (desk, answer)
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
