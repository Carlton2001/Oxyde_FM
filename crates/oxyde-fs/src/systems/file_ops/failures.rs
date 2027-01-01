//! What a transfer does when one of its items fails. The user decides whether it is tried
//! again or left out, as in Explorer and Nautilus, unless every item would fail: a volume
//! gone or a destination that refuses writes stop the transfer at once, and a full disk waits
//! for some room (`space`).
use super::agreement::{lost, Agreement};
use super::questions::{FailedItem, FailedStep, FailureAnswer, Prompt, Questions};
use super::{left_out, space, FileOperation};
use crate::models::error::{
    MemberNameFailure, SourceSelectionFailure, COPY_DIFFERS_FROM_SOURCE, DEVICE_CONVERSION,
    FILE_IDENTITY_UNAVAILABLE, LINKS_NOT_HELD, MEMBER_DAMAGED, MOVED_SOURCE_CHANGED,
};
use crate::platform::{platform, Administrator, AdministratorError, ProtectedChange};
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// The code of a file that its volume cannot hold, whatever its free space.
const TOO_LARGE: i32 = if cfg!(target_os = "windows") { 223 } else { 27 };

/// The code Linux file systems share for an invalid argument and a name they refuse, then
/// the one that only says the latter.
#[cfg(not(target_os = "windows"))]
const REFUSED_NAME: (i32, i32) = (22, 84);

/// An error with the text that reports it.
pub(super) struct Refusal {
    pub(super) error: io::Error,
    pub(super) message: String,
}

impl Refusal {
    pub(super) fn new(error: io::Error, message: String) -> Self {
        Self { error, message }
    }
}

/// An item of a transfer that failed.
pub(super) struct Failure<'a> {
    pub(super) step: FailedStep,
    pub(super) source: &'a Path,
    pub(super) destination: &'a Path,
    /// Only its source was concerned yet.
    pub(super) reading: bool,
    /// Its planned size, zero when it was not counted yet.
    pub(super) size: u64,
    /// Others can go on without it.
    pub(super) others: bool,
    pub(super) refusal: Refusal,
    /// The change the user's rights may have refused. None once an administrator tried it.
    pub(super) change: Option<ProtectedChange<'a>>,
}

/// What becomes of the item that failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Next {
    Again,
    LeftOut,
}

/// What the user is asked about, besides each item that fails.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Asked {
    /// The rights that are missing, which an administrator may have, and the room.
    All,
    /// The room: an administrator has no part in what an archive gives or loses.
    Room,
    /// Nothing: it goes to a private folder, on its way to an archive.
    Items,
}

#[derive(Clone)]
pub(super) struct Failures {
    operation: Arc<Mutex<FileOperation>>,
    questions: Arc<Questions>,
    agreement: Arc<Agreement>,
    cancel: Arc<AtomicBool>,
    target: PathBuf,
    /// Where the names of what is left out start.
    root: PathBuf,
    /// The size no file may exceed there, answered as a full disk.
    largest: Option<u64>,
    asked: Asked,
}

impl Failures {
    pub(super) fn new(
        operation: &Arc<Mutex<FileOperation>>,
        target: &Path,
        folder: Option<&std::fs::File>,
        asked: Asked,
    ) -> Self {
        // The interface polls the operation: nothing is asked of the volume meanwhile.
        let largest = folder.and_then(|folder| platform().largest_file(folder));
        let locked = operation.lock().unwrap();
        Self {
            operation: operation.clone(),
            questions: locked.questions.clone(),
            agreement: locked.agreement.clone(),
            cancel: locked.cancel_flag.clone(),
            target: target.to_path_buf(),
            root: target.to_path_buf(),
            largest,
            asked,
        }
    }

    pub(super) fn named_from(self, root: &Path) -> Self {
        let root = root.to_path_buf();
        Self { root, ..self }
    }

    /// The folder in which `destination` is, from where the names of what is left out start.
    pub(super) fn folder_of<'a>(&self, destination: &'a Path) -> &'a Path {
        left_out::folder_in(&self.root, destination)
    }

    /// Whether `error` is a full disk, and not a file of `size` bytes that its volume cannot
    /// hold.
    pub(super) fn lacks_room(&self, error: &io::Error, size: u64) -> bool {
        space::full(error) && !self.too_large(error, size)
    }

    fn too_large(&self, error: &io::Error, size: u64) -> bool {
        error.kind() == ErrorKind::StorageFull && self.largest.is_some_and(|largest| size > largest)
    }

    /// `bytes` of an item left out no longer count as done.
    pub(super) fn undone(&self, bytes: u64) {
        let mut operation = self.operation.lock().unwrap();
        operation.processed_bytes = operation.processed_bytes.saturating_sub(bytes);
        operation.speed_sample_bytes = operation.speed_sample_bytes.min(operation.processed_bytes);
    }

    /// Whether a failure is asked about. Without, it stops the transfer.
    pub(super) fn asks(&self) -> bool {
        self.questions.attended()
    }

    /// Whether the user could be asked for an administrator.
    pub(super) fn may_administer(&self) -> bool {
        self.asked == Asked::All && self.questions.attended()
    }

    pub(super) fn agreement(&self) -> &Agreement {
        &self.agreement
    }

    /// Whether the user could be asked to make `change` as administrator.
    pub(super) fn closed(&self, change: ProtectedChange<'_>) -> bool {
        self.may_administer() && self.agreement.needed(change)
    }

    /// The administrator to make `change` with, where the user agreed to one.
    pub(super) fn administrator(
        &self,
        change: ProtectedChange<'_>,
    ) -> Option<Arc<dyn Administrator>> {
        (self.asked == Asked::All).then(|| self.agreement.side_for(change))?
    }

    /// Whether a volume that fills up is asked about.
    fn waits_for_room(&self) -> bool {
        self.asked != Asked::Items && self.questions.attended()
    }

    /// Whether `error` would wait for the user.
    pub(super) fn will_wait(&self, error: &io::Error) -> bool {
        self.questions.will_wait() || self.waits_for_room() && space::full(error)
    }

    /// The user's decision about an item that failed, recorded when it is left out. An error
    /// when the transfer stops there: nobody answers, or the others would fail too.
    pub(super) fn decide(
        &self,
        failure: Failure,
        stopped: &dyn Fn() -> bool,
    ) -> Result<Next, String> {
        let Failure {
            step,
            source,
            destination,
            reading,
            size,
            others,
            refusal: Refusal {
                mut error,
                mut message,
            },
            change,
        } = failure;
        let known = self.questions.room_made();
        let stopped = || self.cancel.load(Ordering::Relaxed) || stopped();
        if stopped() {
            return Err(message);
        }
        let precise = if self.too_large(&error, size) {
            Some(TOO_LARGE)
        } else {
            refused_name(&error, destination, reading)
        };
        let out_of_room = precise.is_none() && !reading && space::full(&error);
        if out_of_room {
            let folder = destination.parent().unwrap_or(&self.target);
            if !self.waits_for_room() {
                return Err(space::filled(&self.operation, folder).to_string());
            }
            space::refill(&self.operation, folder, (source, size), known, &stopped)?;
            return Ok(Next::Again);
        }
        let refused = error.kind() == ErrorKind::PermissionDenied || lost(&error);
        let administered = change.filter(|change| refused && self.closed(*change));
        if !self.asks() && administered.is_none() {
            return Err(message);
        }
        if administered.is_some() && self.agreement.granted() {
            return Ok(Next::Again);
        }
        // Tried again, it would fail as surely.
        let text = error.to_string();
        let hopeless = SourceSelectionFailure::special_path(&text).is_some()
            || MemberNameFailure::from_message(&text).is_some()
            || [LINKS_NOT_HELD, MEMBER_DAMAGED]
                .iter()
                .any(|cause| text.contains(cause));
        let changed = step == FailedStep::Removal && changed_since(&error);
        if changed {
            error = io::Error::other(MOVED_SOURCE_CHANGED);
            message = format!("Copied destination, but cannot remove {source:?}: {error}");
        } else if let Some(code) = precise {
            error = io::Error::from_raw_os_error(code);
            message = format!("Cannot copy {source:?} to {destination:?}: {error}");
        } else if (hopeless && !others)
            || self.concerns_all(&error, source, reading || administered.is_some())
        {
            return Err(message);
        }
        log::warn!("Waiting for an answer: {message}");
        let since = std::time::Instant::now();
        let (paused, shown, place) = {
            let operation = self.operation.lock().unwrap();
            let shown = [source, destination].map(|path| operation.shown(path));
            let [source, destination] = shown;
            (operation.paused_total, source, destination)
        };
        let item = FailedItem {
            question: 0,
            step,
            source: shown,
            destination: place,
            cause: cause(&error, &message),
            others: others && self.asks(),
            retry: !hopeless && !changed && administered.is_none(),
            anyway: false,
            administrator: administered.is_some(),
            skips_trash: false,
            names: Vec::new(),
            count: 0,
        };
        let ask = |owner| {
            let folder = administered.and_then(|change| change.folder());
            let agreed = self
                .agreement
                .ask(folder.unwrap_or(&self.target), owner, &self.cancel);
            agreed.map_err(|error| match error {
                // The question is asked again as it was.
                AdministratorError::Declined => cause(&error_denied(), ""),
                error => error.to_string(),
            })
        };
        let granted = || self.agreement.granted();
        let prompt = administered.is_some().then_some(Prompt {
            granted: &granted,
            ask: &ask,
        });
        let answer = self.questions.ask(item, prompt, &stopped);
        let mut operation = self.operation.lock().unwrap();
        operation.waited(since, paused);
        match answer {
            None => Err(message),
            Some(
                FailureAnswer::Retry | FailureAnswer::Anyway | FailureAnswer::Administrator { .. },
            ) => Ok(Next::Again),
            Some(FailureAnswer::Skip | FailureAnswer::SkipAll) => {
                let folder = self.folder_of(destination);
                operation.leave_out(source, folder, size, message);
                operation.left_out.skipped = true;
                if hopeless {
                    operation.left_out.settled.push(source.to_path_buf());
                }
                Ok(Next::LeftOut)
            }
        }
    }

    /// Whether the operation holds several items. A folder that could not move whole is planned
    /// alone.
    pub(super) fn several(&self) -> bool {
        let operation = self.operation.lock().unwrap();
        operation.total_files > 1 || operation.sources.len() > 1
    }

    /// Whether the other items would fail as this one did.
    fn concerns_all(&self, error: &io::Error, source: &Path, reading: bool) -> bool {
        let text = error.to_string();
        if text.contains(FILE_IDENTITY_UNAVAILABLE)
            || ends_transfer(error.kind(), code(error, &text))
        {
            return true;
        }
        // A device is asked by its own protocol, before.
        let answers = |folder: &Path| {
            super::portable::is_portable(folder) || platform().volume_answers(folder)
        };
        if !answers(&self.target)
            || !self
                .selection_folder(source)
                .is_none_or(|folder| answers(&folder))
        {
            return true;
        }
        !reading
            && error.kind() == ErrorKind::PermissionDenied
            && !super::portable::is_portable(&self.target)
            && platform().folder_denies_writes(&self.target)
    }

    /// The folder the selected item holding `source` was selected in.
    fn selection_folder(&self, source: &Path) -> Option<PathBuf> {
        let operation = self.operation.lock().unwrap();
        source
            .ancestors()
            .find(|path| operation.item_progress.contains_key(*path))
            .unwrap_or(source)
            .parent()
            .map(Path::to_path_buf)
    }
}

/// The code of a name its destination refuses, such as `a:b` on FAT, when the system only
/// speaks of an invalid argument.
#[cfg(not(target_os = "windows"))]
fn refused_name(error: &io::Error, destination: &Path, reading: bool) -> Option<i32> {
    let name = destination.file_name()?.to_string_lossy();
    let unusual = name.ends_with(['.', ' '])
        || name
            .chars()
            .any(|c| !c.is_ascii() || c.is_ascii_control() || r#"\:*?"<>|"#.contains(c));
    let (shared, precise) = REFUSED_NAME;
    let refused = !reading && unusual && code(error, &error.to_string()) == Some(shared);
    refused.then_some(precise)
}

/// Windows has a code for it.
#[cfg(target_os = "windows")]
fn refused_name(_: &io::Error, _: &Path, _: bool) -> Option<i32> {
    None
}

fn error_denied() -> io::Error {
    ErrorKind::PermissionDenied.into()
}

/// Whether a source already copied is no longer what was copied: its removal would be
/// refused each time.
fn changed_since(error: &io::Error) -> bool {
    let text = error.to_string();
    text.contains(MOVED_SOURCE_CHANGED) || SourceSelectionFailure::from_message(&text) == Some(true)
}

/// Whether an error met while removing an item says that no other can go either.
pub(super) fn concerns_volume(error: &io::Error) -> bool {
    ends_transfer(error.kind(), code(error, &error.to_string()))
}

/// Kinds and codes that never concern one item: the disk, the volume, the network or the
/// whole process.
fn ends_transfer(kind: ErrorKind, code: Option<i32>) -> bool {
    // Too many open files, then a drive not ready, a share or a device gone.
    #[cfg(target_os = "windows")]
    const CODES: &[i32] = &[4, 21, 53, 55, 59, 64, 67, 433, 1006, 1112, 1167, 1231, 1232];
    // Too many open files, then a device, a medium or a host gone.
    #[cfg(not(target_os = "windows"))]
    const CODES: &[i32] = &[23, 24, 6, 19, 108, 112, 123];
    matches!(
        kind,
        ErrorKind::Interrupted
            | ErrorKind::StorageFull
            | ErrorKind::QuotaExceeded
            | ErrorKind::ReadOnlyFilesystem
            | ErrorKind::OutOfMemory
            | ErrorKind::NotConnected
            | ErrorKind::ConnectionReset
            | ErrorKind::ConnectionAborted
            | ErrorKind::BrokenPipe
            | ErrorKind::HostUnreachable
            | ErrorKind::NetworkUnreachable
            | ErrorKind::NetworkDown
    ) || code.is_some_and(|code| CODES.contains(&code))
}

/// The system code, also when the error was wrapped in a longer text.
fn code(error: &io::Error, text: &str) -> Option<i32> {
    error.raw_os_error().or_else(|| {
        let (_, code) = text.rsplit_once("(os error ")?;
        code.split_once(')')?.0.parse().ok()
    })
}

/// What the interface words under the name of the item. Its paths are shown apart.
fn cause(error: &io::Error, message: &str) -> String {
    let text = error.to_string();
    if error.kind() == ErrorKind::PermissionDenied && code(error, &text).is_none() {
        "error_access_denied".into()
    } else if [COPY_DIFFERS_FROM_SOURCE, DEVICE_CONVERSION]
        .iter()
        .any(|named| message.contains(named))
    {
        message.into()
    } else {
        text
    }
}

#[cfg(test)]
#[path = "tests/failures.rs"]
mod tests;
