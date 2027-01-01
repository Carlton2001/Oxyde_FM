//! What the user's rights refuse to delete and an administrator can, held back until the rest is
//! gone. The user is asked once for all of it, told whether it goes to the Recycle Bin or for
//! good. Only what was found before the question goes for good: each item is known again by its
//! identity, no link is followed, and no other volume is entered.
use super::super::agreement::{lost, Agreement};
use super::super::questions::{FailedItem, FailedStep, FailureAnswer, Prompt, Questions};
use super::super::{FileOpType, FileOperation, FileOperationManager};
use crate::models::error::{MountNotEntered, SourceSelectionFailure};
use crate::platform::{
    leads_to_system_folder, platform, Administrator, AdministratorError, BatchControl,
    BatchOutcome, FileIdentity, ProtectedChange, ProtectedRemoval,
};
use crate::systems::administered_undo::went;
use crate::systems::path_parents::{self, HeldParents};
#[cfg(target_os = "windows")]
use crate::{
    models::error::NOT_IN_USERS_BIN, platform::ShellDeleteOutcome,
    systems::history_delete::PreparedDelete,
};
use std::collections::{BTreeSet, HashSet, VecDeque};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

/// Files given at once to the administrator, each open meanwhile.
const BATCH: usize = 64;
/// Items the question names.
const NAMED: usize = 3;

/// An item the user has to agree for.
struct Held {
    /// Position of the selected item it belongs to.
    selected: usize,
    root: PathBuf,
    path: PathBuf,
}

/// An item that stays, and why.
pub(super) struct Left {
    pub(super) selected: usize,
    pub(super) root: PathBuf,
    pub(super) path: PathBuf,
    pub(super) error: io::Error,
}

/// What became of the items held.
pub(super) enum Settled<T> {
    /// The operation was stopped.
    Stopped,
    /// The user keeps them all.
    Declined(Vec<T>),
    Done(Vec<T>),
}

enum Answer {
    Agreed,
    Declined,
    Stopped,
}

/// One item to remove, found before the question. A folder comes after what it holds.
struct Step {
    selected: usize,
    root: PathBuf,
    path: PathBuf,
    identity: FileIdentity,
    folder: bool,
    /// It only goes because it held an item the user agreed for.
    holder: bool,
}

/// What became of a step.
enum Verdict {
    Gone,
    Stays(io::Error),
    /// Not reached.
    Again,
}

/// The items to remove, and what is known to stay.
#[derive(Default)]
struct Work {
    steps: VecDeque<Step>,
    left: Vec<Left>,
    /// The folders that hold an item that stays.
    kept: HashSet<PathBuf>,
    /// The selected items the user is asked about, in order, and those counted before them.
    concerned: Vec<usize>,
    counted: usize,
}

impl Work {
    fn leave(&mut self, selected: usize, root: &Path, path: PathBuf, error: io::Error) {
        for folder in within(root, &path).skip(1) {
            self.kept.insert(folder.to_path_buf());
        }
        self.left.push(Left {
            selected,
            root: root.to_path_buf(),
            path,
            error,
        });
    }
}

/// `path` and the folders above it, up to the selected `root`.
fn within<'a>(root: &'a Path, path: &'a Path) -> impl Iterator<Item = &'a Path> {
    path.ancestors().take_while(move |it| it.starts_with(root))
}

pub(super) struct Protected {
    operation: Arc<Mutex<FileOperation>>,
    questions: Arc<Questions>,
    agreement: Arc<Agreement>,
    cancel: Arc<AtomicBool>,
    pause: Arc<AtomicBool>,
    held: Mutex<Vec<Held>>,
    /// Folders already known to be closed to the user.
    closed: Mutex<HashSet<PathBuf>>,
    /// Folders of the user, held for what is in them.
    #[cfg(target_os = "windows")]
    holders: Mutex<HashSet<PathBuf>>,
}

fn locked<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|error| error.into_inner())
}

impl Protected {
    pub(super) fn new(operation: &Arc<Mutex<FileOperation>>) -> Self {
        let locked = operation.lock().unwrap();
        Self {
            operation: operation.clone(),
            questions: locked.questions.clone(),
            agreement: locked.agreement.clone(),
            cancel: locked.cancel_flag.clone(),
            pause: locked.pause_flag.clone(),
            held: Mutex::default(),
            closed: Mutex::default(),
            #[cfg(target_os = "windows")]
            holders: Mutex::default(),
        }
    }

    /// Whether the user can be asked to delete `path` as administrator.
    pub(super) fn needs(&self, path: &Path) -> bool {
        self.questions.attended()
            && self
                .agreement
                .needed(ProtectedChange::Remove { item: path })
    }

    /// Holds back `path`, the item `root` selected at `selected` or something inside it, if the
    /// user can be asked about it. False when it only fails.
    pub(super) fn hold(&self, selected: usize, root: &Path, path: &Path) -> bool {
        if !self.questions.attended() {
            return false;
        }
        let inside = path.parent().filter(|_| path != root);
        // A folder refuses its items alike: the system is asked once for them.
        let known = inside.is_some_and(|folder| locked(&self.closed).contains(folder));
        // What the system needs is never taken apart from inside.
        let looked = if known { 1 } else { usize::MAX };
        if within(root, path).take(looked).any(leads_to_system_folder) {
            return false;
        }
        if !known {
            if !self.needs(path) {
                return false;
            }
            if let Some(folder) = inside {
                locked(&self.closed).insert(folder.to_path_buf());
            }
        }
        locked(&self.held).push(Held {
            selected,
            root: root.to_path_buf(),
            path: path.to_path_buf(),
        });
        true
    }

    /// Holds back a selected item, already known to need an administrator.
    #[cfg(target_os = "windows")]
    pub(super) fn keep(&self, selected: usize, path: &Path) {
        locked(&self.held).push(Held {
            selected,
            root: path.to_path_buf(),
            path: path.to_path_buf(),
        });
    }

    /// Whether something of the item selected at `selected` waits.
    pub(super) fn holds(&self, selected: usize) -> bool {
        locked(&self.held)
            .iter()
            .any(|held| held.selected == selected)
    }

    /// The positions of the selected items that wait.
    pub(super) fn selected(&self) -> BTreeSet<usize> {
        locked(&self.held)
            .iter()
            .map(|held| held.selected)
            .collect()
    }

    /// Waits out a pause. False once the operation is stopped.
    /// False once stopped, by the user or by what the operation checks before its effects.
    fn proceeds(&self) -> bool {
        self.control().proceeds(&mut || {})
            && FileOperationManager::allowed(&self.operation).is_ok()
    }

    fn control(&self) -> Arc<BatchControl> {
        Arc::new(BatchControl {
            cancel: self.cancel.clone(),
            pause: self.pause.clone(),
            ..Default::default()
        })
    }

    fn shows(&self, path: &Path) {
        self.operation.lock().unwrap().current_file = Some(path.to_string_lossy().into_owned());
    }

    /// Asks about `count` items, the first of which are `named` below what was selected.
    fn ask(
        &self,
        step: FailedStep,
        named: &[(PathBuf, PathBuf)],
        count: usize,
        cause: &str,
    ) -> Answer {
        let Some((_, first)) = named.first() else {
            return Answer::Declined;
        };
        let name = |(root, path): &(PathBuf, PathBuf)| {
            let folder = root.parent().unwrap_or(Path::new(""));
            let below = path.strip_prefix(folder).unwrap_or(path);
            below.to_string_lossy().into_owned()
        };
        let item = FailedItem {
            question: 0,
            step,
            source: first.clone(),
            destination: PathBuf::new(),
            cause: cause.into(),
            others: false,
            retry: false,
            anyway: false,
            administrator: true,
            skips_trash: step == FailedStep::Deletion
                && self.operation.lock().unwrap().op_type == FileOpType::Trash,
            names: named.iter().take(NAMED).map(name).collect(),
            count,
        };
        log::info!(target: super::super::FILE_OPS_LOG_TARGET,
            "Waiting for an administrator to delete {count} items, step={step:?}");
        let since = std::time::Instant::now();
        let paused = self.operation.lock().unwrap().paused_total;
        let folder = first.parent().unwrap_or(first);
        let prompt = Prompt {
            granted: &|| self.agreement.granted(),
            ask: &|owner| {
                let agreed = self.agreement.ask(folder, owner, &self.cancel);
                agreed.map_err(|error| match error {
                    // The question is asked again as it was.
                    AdministratorError::Declined => DENIED.into(),
                    error => error.to_string(),
                })
            },
        };
        let stopped = || self.cancel.load(Ordering::Relaxed);
        let answer = self.questions.ask(item, Some(prompt), &stopped);
        self.operation.lock().unwrap().waited(since, paused);
        match answer {
            None => Answer::Stopped,
            Some(FailureAnswer::Skip | FailureAnswer::SkipAll) => Answer::Declined,
            // The user may have answered long after.
            Some(_) if FileOperationManager::allowed(&self.operation).is_err() => Answer::Stopped,
            Some(_) => Answer::Agreed,
        }
    }

    /// Asks, then removes for good what was held, and the folders this empties.
    pub(super) fn remove(&self) -> Settled<Left> {
        let concerned = self.selected().into_iter().collect();
        let held = std::mem::take(&mut *locked(&self.held));
        if held.is_empty() {
            return Settled::Done(Vec::new());
        }
        let mut work = Work {
            concerned,
            counted: self.operation.lock().unwrap().processed_files,
            ..Default::default()
        };
        let Some(mut asked) = self.plan(&held, &mut work) else {
            return Settled::Stopped;
        };
        let mut cause = DENIED.to_owned();
        let mut begun = false;
        while !work.steps.is_empty() {
            let named: Vec<_> = asked
                .iter()
                .take(NAMED)
                .map(|&index| (held[index].root.clone(), held[index].path.clone()))
                .collect();
            match self.ask(FailedStep::Deletion, &named, asked.len(), &cause) {
                Answer::Stopped => return Settled::Stopped,
                Answer::Declined if !begun => {
                    let denied = |held: Held| Left {
                        selected: held.selected,
                        root: held.root,
                        path: held.path,
                        error: ErrorKind::PermissionDenied.into(),
                    };
                    return Settled::Declined(held.into_iter().map(denied).collect());
                }
                Answer::Declined => {
                    for step in std::mem::take(&mut work.steps) {
                        if !work.kept.contains(&step.path) {
                            let denied = ErrorKind::PermissionDenied.into();
                            work.leave(step.selected, &step.root, step.path, denied);
                        }
                    }
                    break;
                }
                Answer::Agreed => begun = true,
            }
            match self.carry_out(&mut work) {
                None => return Settled::Stopped,
                Some(Ok(())) => {}
                // What is left is asked about again.
                Some(Err(detail)) => {
                    cause = detail;
                    let there: HashSet<_> = work
                        .steps
                        .iter()
                        .flat_map(|it| it.path.ancestors())
                        .collect();
                    asked.retain(|&index| there.contains(held[index].path.as_path()));
                }
            }
        }
        Settled::Done(work.left)
    }

    /// Finds with the user's rights all that would go, and returns the positions of the items
    /// that can be asked about. None once stopped.
    fn plan(&self, held: &[Held], work: &mut Work) -> Option<Vec<usize>> {
        let whole: HashSet<&Path> = held.iter().map(|it| it.path.as_path()).collect();
        let mut asked = Vec::new();
        let mut order: Vec<usize> = (0..held.len()).collect();
        order.sort_by(|a, b| {
            let key = |index: &usize| (held[*index].selected, &held[*index].path);
            key(a).cmp(&key(b))
        });
        let mut holders: Vec<Step> = Vec::new();
        let mut known = HashSet::new();
        let mut position = 0;
        while position < order.len() {
            let index = order[position];
            let item = &held[index];
            // It goes with a folder held whole.
            let covered = item.path.ancestors().skip(1).any(|it| whole.contains(it));
            if !covered {
                let before = work.steps.len();
                self.walk(item, work)?;
                if work.steps.len() > before {
                    asked.push(index);
                }
                for folder in within(&item.root, &item.path).skip(1) {
                    if known.insert(folder.to_path_buf()) {
                        holders.extend(holder(item, folder));
                    }
                }
            }
            position += 1;
            let next = order.get(position).map(|&index| held[index].selected);
            if next != Some(item.selected) {
                holders.sort_by_key(|step| std::cmp::Reverse(step.path.components().count()));
                work.steps.extend(holders.drain(..));
            }
        }
        if asked.is_empty() {
            work.steps.clear();
        }
        Some(asked)
    }

    /// Adds `item` to the steps, with all it holds. None once stopped.
    fn walk(&self, item: &Held, work: &mut Work) -> Option<()> {
        struct Folder {
            directory: File,
            path: PathBuf,
            resolved: PathBuf,
            identity: FileIdentity,
            folders: Vec<OsString>,
        }
        let step = |path: PathBuf, identity, folder| Step {
            selected: item.selected,
            root: item.root.clone(),
            path,
            identity,
            folder,
            holder: false,
        };
        // Lists a folder: the files and the links of its own are steps at once.
        let enter = |parent: &File, resolved: PathBuf, path: PathBuf, work: &mut Work| {
            let opened = platform()
                .open_source_directory(parent, &resolved)
                .and_then(|directory| {
                    let identity = platform().file_identity(&directory)?;
                    let mut names = Vec::new();
                    platform().enumerate_source_directory(&directory, &mut |name| {
                        names.push(name);
                        Ok(())
                    })?;
                    Ok((directory, identity, names))
                });
            let (directory, identity, names) = match opened {
                Ok(opened) => opened,
                Err(error) if error.kind() == ErrorKind::NotFound => return Some(None),
                Err(error) => {
                    work.leave(item.selected, &item.root, path, error);
                    return Some(None);
                }
            };
            self.shows(&path);
            let mut folders = Vec::new();
            for name in names {
                if !self.proceeds() {
                    return None;
                }
                let inside = path.join(&name);
                match look(&directory, &resolved.join(&name), &inside) {
                    Ok((_, true)) => folders.push(name),
                    Ok((identity, false)) => work.steps.push_back(step(inside, identity, false)),
                    Err(error) if error.kind() == ErrorKind::NotFound => {}
                    Err(error) => work.leave(item.selected, &item.root, inside, error),
                }
            }
            Some(Some(Folder {
                directory,
                path,
                resolved,
                identity,
                folders,
            }))
        };
        let path = item.path.clone();
        let found = HeldParents::new(&path).and_then(|parents| {
            let resolved = parents.resolved_path(&path)?;
            let (identity, folder) = look(parents.directory(), &resolved, &path)?;
            Ok((parents, resolved, identity, folder))
        });
        let (parents, resolved) = match found {
            Ok((parents, resolved, _, true)) => (parents, resolved),
            Ok((_, _, identity, false)) => {
                work.steps.push_back(step(path, identity, false));
                return Some(());
            }
            Err(error) if error.kind() == ErrorKind::NotFound => return Some(()),
            Err(error) => {
                work.leave(item.selected, &item.root, path, error);
                return Some(());
            }
        };
        let mut open: Vec<Folder> = Vec::new();
        open.extend(enter(parents.directory(), resolved, path, work)?);
        while let Some(folder) = open.last_mut() {
            if let Some(name) = folder.folders.pop() {
                let (resolved, path) = (folder.resolved.join(&name), folder.path.join(&name));
                let inside = enter(&folder.directory, resolved, path, work)?;
                open.extend(inside);
            } else if let Some(done) = open.pop() {
                work.steps.push_back(step(done.path, done.identity, true));
            }
        }
        Some(())
    }

    /// Removes the steps in order. An error when the administrator is gone, those not known to
    /// be done still there; None once stopped.
    fn carry_out(&self, work: &mut Work) -> Option<Result<(), String>> {
        let mut begun = None;
        while let Some(first) = work.steps.pop_front() {
            if !self.proceeds() {
                return None;
            }
            if begun != Some(first.selected) {
                begun = Some(first.selected);
                self.operation.lock().unwrap().item_started(&first.root);
            }
            self.shows(&first.path);
            let mut batch = vec![first];
            if batch[0].folder {
                // What stays in it is reported for itself.
                if work.kept.contains(&batch[0].path) {
                    continue;
                }
            } else {
                while batch.len() < BATCH {
                    match next_if(&mut work.steps, |next| {
                        !next.folder && next.path.parent() == batch[0].path.parent()
                    }) {
                        Some(next) => batch.push(next),
                        None => break,
                    }
                }
            }
            let verdicts = if batch[0].folder {
                vec![self.remove_folder(&batch[0])]
            } else {
                self.remove_files(&batch)
            };
            let mut gone = None;
            let mut again = Vec::new();
            for (step, verdict) in batch.into_iter().zip(verdicts) {
                match verdict {
                    Verdict::Gone => {}
                    Verdict::Again => again.push(step),
                    Verdict::Stays(error) if lost(&error) => {
                        gone.get_or_insert(error.to_string());
                        again.push(step);
                    }
                    // What it holds was refused earlier, or the selected item is reported.
                    Verdict::Stays(error)
                        if step.holder && error.kind() == ErrorKind::DirectoryNotEmpty => {}
                    Verdict::Stays(error) => {
                        work.leave(step.selected, &step.root, step.path, error);
                    }
                }
            }
            for step in again.into_iter().rev() {
                work.steps.push_front(step);
            }
            self.counts(work);
            if let Some(detail) = gone {
                return Some(Err(detail));
            }
        }
        Some(Ok(()))
    }

    /// Tells how many selected items are settled: the steps follow the order of the selection.
    fn counts(&self, work: &Work) {
        let next = (work.steps.front()).map_or(usize::MAX, |step| step.selected);
        let settled = work.concerned.partition_point(|index| *index < next);
        self.operation.lock().unwrap().processed_files = work.counted + settled;
    }

    /// The administrator to remove `path` with, if the user's rights do not reach it.
    fn side(&self, path: &Path) -> Option<Arc<dyn Administrator>> {
        self.agreement
            .side_for(ProtectedChange::Remove { item: path })
    }

    /// Removes files and links of one folder.
    fn remove_files(&self, steps: &[Step]) -> Vec<Verdict> {
        let parents = match HeldParents::new(&steps[0].path) {
            Ok(parents) => parents,
            Err(error) => {
                let stays = |_| Verdict::Stays(again(&error));
                return steps.iter().map(stays).collect();
            }
        };
        let mut verdicts: Vec<Option<Verdict>> = Vec::with_capacity(steps.len());
        let mut side = None;
        let mut removals = Vec::new();
        for step in steps {
            verdicts.push(match found(&parents, step) {
                Ok(None) => Some(Verdict::Gone),
                Err(error) => Some(Verdict::Stays(error)),
                Ok(Some((path, file))) => match self.side(&step.path) {
                    Some(agreed) => {
                        side = Some(agreed);
                        removals.push(ProtectedRemoval {
                            path,
                            file: Arc::new(file),
                            checked: None,
                        });
                        None
                    }
                    None => Some(verdict(remove_as_user(&parents, &path, file, step))),
                },
            });
        }
        let Some(side) = side else {
            return verdicts.into_iter().flatten().collect();
        };
        let control = self.control();
        let mut outcomes = side.remove_files(removals, &control).into_iter();
        let mut first = true;
        let settle = |(step, known): (&Step, Option<Verdict>)| {
            if let Some(known) = known {
                return known;
            }
            let outcome = outcomes.next();
            let first = std::mem::take(&mut first);
            match outcome {
                // Reached again without the one that was refused.
                Some(BatchOutcome::NotReached) if !first || control.cancelled() => Verdict::Again,
                outcome => self.outcome(outcome, &step.path),
            }
        };
        steps.iter().zip(verdicts).map(settle).collect()
    }

    /// What the administrator says of `path`, looked for with the user's rights.
    fn outcome(&self, outcome: Option<BatchOutcome>, path: &Path) -> Verdict {
        match self.agreement.outcome(outcome) {
            Ok(_) => match went(path) {
                Ok(true) => Verdict::Gone,
                Ok(false) => Verdict::Stays(io::Error::other("It is still there")),
                Err(error) => Verdict::Stays(error),
            },
            Err(error) if error.kind() == ErrorKind::NotFound => Verdict::Gone,
            Err(error) if error.kind() == ErrorKind::InvalidData => Verdict::Stays(replaced(path)),
            Err(error) => Verdict::Stays(error),
        }
    }

    /// Removes a folder if it holds nothing any more.
    fn remove_folder(&self, step: &Step) -> Verdict {
        let found =
            HeldParents::new(&step.path).and_then(|parents| Ok((found(&parents, step)?, parents)));
        let (path, parents) = match found {
            Ok((None, _)) => return Verdict::Gone,
            // Held, it could not go.
            Ok((Some((path, _)), parents)) => (path, parents),
            Err(error) => return Verdict::Stays(error),
        };
        match self.side(&step.path) {
            Some(side) => {
                let removed = side.remove_empty_folder(&path);
                let removed = match removed {
                    Ok(()) => BatchOutcome::Done(path),
                    Err(error) => BatchOutcome::Failed(error),
                };
                self.outcome(Some(removed), &step.path)
            }
            None => verdict(platform().remove_empty_operation_directory(
                parents.directory(),
                &path,
                step.identity,
            )),
        }
    }
}

/// What the interface words for a missing right.
const DENIED: &str = "error_access_denied";

/// The identity of an item and whether it is a folder, unless it has to stay: another volume
/// shown there, or a folder that is not what it seems.
fn look(parent: &File, resolved: &Path, path: &Path) -> io::Result<(FileIdentity, bool)> {
    let file = platform().track_source_item(parent, resolved)?;
    if platform().is_mounted(parent, &file)? {
        return Err(io::Error::other(MountNotEntered {
            path: path.to_string_lossy().into_owned(),
        }));
    }
    let metadata = file.metadata()?;
    let folder = metadata.is_dir();
    if folder && platform().file_attributes(&metadata, "").2 {
        return Err(io::Error::other(SourceSelectionFailure {
            special: false,
            changed: false,
            path: path.to_string_lossy().into_owned(),
        }));
    }
    Ok((platform().file_identity(&file)?, folder))
}

/// A folder above an item held, up to the selected one.
fn holder(item: &Held, folder: &Path) -> Option<Step> {
    let parents = HeldParents::new(folder).ok()?;
    let resolved = parents.resolved_path(folder).ok()?;
    let (identity, true) = look(parents.directory(), &resolved, folder).ok()? else {
        return None;
    };
    Some(Step {
        selected: item.selected,
        root: item.root.clone(),
        path: folder.to_path_buf(),
        identity,
        folder: true,
        holder: true,
    })
}

/// The very item of `step`, or None if it is gone already.
fn found(parents: &HeldParents, step: &Step) -> io::Result<Option<(PathBuf, File)>> {
    let path = parents.resolved_path(&step.path)?;
    let file = match platform().track_source_item(parents.directory(), &path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        file => file?,
    };
    if platform().file_identity(&file)? != step.identity {
        return Err(replaced(&step.path));
    }
    Ok(Some((path, file)))
}

/// Another item has its name since it was listed.
fn replaced(path: &Path) -> io::Error {
    io::Error::other(SourceSelectionFailure {
        special: false,
        changed: true,
        path: path.to_string_lossy().into_owned(),
    })
}

fn remove_as_user(parents: &HeldParents, path: &Path, file: File, step: &Step) -> io::Result<()> {
    let metadata = file.metadata()?;
    // Held, it could not go.
    drop(file);
    let verified = |file: &File| {
        if platform().file_identity(file)? == step.identity {
            Ok(())
        } else {
            Err(replaced(&step.path))
        }
    };
    if metadata.is_file() {
        let file = parents.open_mutation(path)?;
        verified(&file)?;
        platform().remove_open_file(&file, path)
    } else if metadata.is_symlink() {
        platform().remove_link(parents.directory(), path, &mut |link| verified(link))
    } else {
        path_parents::remove(&step.path, 1, &|| Ok(()), &|_, error| Err(error))
    }
}

fn verdict(removed: io::Result<()>) -> Verdict {
    match removed {
        Err(error) if error.kind() != ErrorKind::NotFound => Verdict::Stays(error),
        _ => Verdict::Gone,
    }
}

/// The same error for several items.
fn again(error: &io::Error) -> io::Error {
    match error.raw_os_error() {
        Some(code) => io::Error::from_raw_os_error(code),
        None => io::Error::new(error.kind(), error.to_string()),
    }
}

/// Whether nothing is found at `path` any more.
pub(super) fn gone(path: &Path) -> bool {
    match went(path) {
        Ok(gone) => gone,
        Err(error) => error.kind() == ErrorKind::NotFound,
    }
}

/// A selected folder that kept something nobody could name.
pub(super) fn not_empty() -> io::Error {
    io::Error::from_raw_os_error(if cfg!(target_os = "windows") { 145 } else { 39 })
}

#[cfg(target_os = "windows")]
impl Protected {
    /// Whether an administrator can send items to the user's own Recycle Bin.
    pub(super) fn recycles(&self) -> bool {
        self.agreement.recycles()
    }

    /// Whether the user can be asked to recycle as administrator the folder `path`, which
    /// Windows refused to them for something it holds.
    pub(super) fn needs_whole(&self, path: &Path) -> bool {
        let whole = ProtectedChange::RemoveHolder { item: path };
        if !self.questions.attended() || !self.agreement.needed(whole) {
            return false;
        }
        let found = self.holds_protected(path);
        if found {
            locked(&self.holders).insert(path.to_path_buf());
        }
        found
    }

    /// Whether an administrator could remove something in `folder` that the user may not.
    fn holds_protected(&self, folder: &Path) -> bool {
        let mut folders = vec![folder.to_path_buf()];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
                if !self.proceeds() {
                    return false;
                }
                let path = entry.path();
                if self.needs(&path) {
                    return true;
                }
                // No link is followed.
                let real =
                    |it: std::fs::Metadata| it.is_dir() && !platform().file_attributes(&it, "").2;
                if entry.metadata().is_ok_and(real) {
                    folders.push(path);
                }
            }
        }
        false
    }

    fn side_to_recycle(&self, path: &Path) -> Option<Arc<dyn Administrator>> {
        if locked(&self.holders).contains(path) {
            let whole = ProtectedChange::RemoveHolder { item: path };
            return self.agreement.side_for(whole);
        }
        self.side(path)
    }

    /// Asks, then sends `items` to the Recycle Bin, each telling `completed` what Undo restores
    /// and `settled` whether it left its place. Returns what failed.
    pub(super) fn recycle(
        &self,
        items: Vec<PreparedDelete>,
        completed: &mut dyn FnMut(crate::models::transaction::HistoryDeletedItem),
        settled: &mut dyn FnMut(&Path, bool),
    ) -> Settled<(PathBuf, String)> {
        let mut items = VecDeque::from(items);
        let mut failures = Vec::new();
        let mut cause = DENIED.to_owned();
        let mut begun = false;
        while !items.is_empty() {
            let named: Vec<_> = items
                .iter()
                .take(NAMED)
                .map(|item| (item.path().to_path_buf(), item.path().to_path_buf()))
                .collect();
            let answer = self.ask(FailedStep::Recycling, &named, items.len(), &cause);
            cause = DENIED.to_owned();
            match answer {
                Answer::Stopped => return Settled::Stopped,
                Answer::Declined => {
                    let denied = |item: PreparedDelete| {
                        let error = ErrorKind::PermissionDenied.into();
                        let text = super::undeleted::failure(item.path(), &error, false);
                        (item.path().to_path_buf(), text)
                    };
                    if !begun {
                        return Settled::Declined(items.into_iter().map(denied).collect());
                    }
                    for item in &items {
                        settled(item.path(), false);
                    }
                    failures.extend(items.into_iter().map(denied));
                    return Settled::Done(failures);
                }
                Answer::Agreed => begun = true,
            }
            while let Some(first) = items.pop_front() {
                if !self.proceeds() {
                    return Settled::Stopped;
                }
                self.shows(first.path());
                let folder = first.is_folder();
                let mut batch = vec![first];
                while !folder && batch.len() < BATCH {
                    match next_if(&mut items, |next| !next.is_folder()) {
                        Some(next) => batch.push(next),
                        None => break,
                    }
                }
                {
                    let mut operation = self.operation.lock().unwrap();
                    for item in &batch {
                        operation.item_started(item.path());
                    }
                }
                let mut again = Vec::new();
                let mut gone = None;
                let outcomes = self.recycle_batch(&batch);
                for (item, outcome) in batch.into_iter().zip(outcomes) {
                    let outcome = match outcome {
                        Recycled::Settled(outcome) => outcome,
                        Recycled::Again => {
                            again.push(item);
                            continue;
                        }
                        Recycled::Lost(detail) => {
                            gone.get_or_insert(detail);
                            again.push(item);
                            continue;
                        }
                    };
                    let left = outcome.completed;
                    if let Err(error) = item.record_outcome(outcome, completed) {
                        failures.push((item.path().to_path_buf(), error.to_string()));
                    }
                    settled(item.path(), left);
                }
                for item in again.into_iter().rev() {
                    items.push_front(item);
                }
                // Lost once its last item was gone, it has to be asked for again all the same.
                if gone.is_none() && !items.is_empty() && !self.agreement.granted() {
                    gone = Some(AdministratorError::Lost("no answer".into()).to_string());
                }
                if let Some(detail) = gone {
                    cause = detail;
                    break;
                }
            }
        }
        Settled::Done(failures)
    }

    fn recycle_batch(&self, items: &[PreparedDelete]) -> Vec<Recycled> {
        let refused = |error: String| {
            Recycled::Settled(ShellDeleteOutcome {
                error: Some(error),
                ..Default::default()
            })
        };
        let mut known = Vec::with_capacity(items.len());
        let mut side = None;
        let mut removals = Vec::new();
        for item in items {
            known.push(match (item.removal(), self.side_to_recycle(item.path())) {
                (Ok(removal), Some(agreed)) => {
                    side = Some(agreed);
                    removals.push(removal);
                    None
                }
                (Err(error), _) => Some(refused(error.to_string())),
                (_, None) => Some(refused("Its folder changed meanwhile".into())),
            });
        }
        let Some(side) = side else {
            return known.into_iter().flatten().collect();
        };
        let control = self.control();
        let mut outcomes = side.recycle(removals, &control).into_iter();
        let mut first = true;
        let settle = |(item, known): (&PreparedDelete, Option<Recycled>)| {
            if let Some(known) = known {
                return known;
            }
            let outcome = outcomes.next();
            let first = std::mem::take(&mut first);
            if matches!(outcome, Some(BatchOutcome::NotReached)) && (!first || control.cancelled())
            {
                return Recycled::Again;
            }
            let there = match self.agreement.outcome(outcome) {
                Ok(place) => item.is_at(&place),
                Err(error) if lost(&error) && !gone(item.path()) => {
                    return Recycled::Lost(error.to_string());
                }
                Err(error) if lost(&error) => false,
                Err(error) => return refused(error.to_string()),
            };
            // Its place may not have been told, or be in the bin of another account.
            let found = there || self.agreement.binned(item);
            let error = || format!("{NOT_IN_USERS_BIN}: {}", item.path().display());
            Recycled::Settled(ShellDeleteOutcome {
                completed: true,
                // Undo would not find it either.
                destroyed: !found,
                error: (!found).then(error),
                ..Default::default()
            })
        };
        items.iter().zip(known).map(settle).collect()
    }
}

#[cfg(target_os = "windows")]
enum Recycled {
    Settled(ShellDeleteOutcome),
    /// Not reached.
    Again,
    /// The administrator is gone, and the item still there.
    Lost(String),
}

fn next_if<T>(items: &mut VecDeque<T>, wanted: impl FnOnce(&T) -> bool) -> Option<T> {
    if items.front().is_some_and(wanted) {
        items.pop_front()
    } else {
        None
    }
}

#[cfg(test)]
#[path = "tests/administered.rs"]
mod tests;
