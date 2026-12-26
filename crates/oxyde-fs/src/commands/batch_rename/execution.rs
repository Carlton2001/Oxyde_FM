//! Publication of a previewed batch: the exact names shown, never over another file,
//! undone in reverse order at the first failure.
use super::{directory_order, Captured, Conflict, Field, Progress, Refusal, Taken};
use crate::models::transaction::{HistoryFileIdentity as Proof, HistoryMoveIdentity};
use crate::models::{HistoryManager, Transaction, TransactionDetails, TransactionType};
use crate::platform::{platform, FileNameRules};
use crate::systems::path_parents::HeldParents;
use std::{
    collections::{BTreeMap, HashSet},
    ffi::{OsStr, OsString},
    fs, io,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, PoisonError},
    time::SystemTime,
};

/// An entry as it was when added: its names and fields describe this one only.
#[derive(Debug, Clone)]
pub struct Source {
    pub path: PathBuf,
    pub directory: bool,
    /// A regular file, whose content may be read: neither a folder nor a link.
    pub regular: bool,
    /// Those known without reading the content.
    pub fields: BTreeMap<Field, String>,
    stamp: Option<(u64, SystemTime)>,
    proof: HistoryMoveIdentity,
    parent: Proof,
}

#[derive(Debug, Clone)]
pub struct Change {
    stamp: Option<(u64, SystemTime)>,
    from: PathBuf,
    to: PathBuf,
    proof: HistoryMoveIdentity,
    parent: Proof,
}

/// The entry is no longer the one previewed.
fn stale() -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, "identity changed")
}

/// The guards of the folder being worked in, kept from one entry to the next: taking those
/// of every ancestor again for each file was most of a batch's time. Only a folder whose
/// names are frozen meanwhile keeps them (local, without a link; never on Linux), and its
/// path is resolved again for each entry.
#[derive(Default)]
struct Folder(Option<Guards>);

struct Guards {
    folder: PathBuf,
    parents: HeldParents,
    fixed: bool,
}

impl Guards {
    fn serve(&mut self, folder: &Path) -> bool {
        self.fixed = self.folder == folder && (self.fixed || self.parents.names_are_fixed());
        self.fixed && self.parents.reached_by(folder)
    }
}

impl Folder {
    fn of(&mut self, path: &Path) -> io::Result<&HeldParents> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        // Released before the next ones are taken: this entry may be the folder itself.
        let kept = self
            .0
            .take()
            .and_then(|mut guards| guards.serve(folder).then_some(guards));
        let guards = match kept {
            Some(guards) => guards,
            None => Guards {
                folder: folder.to_owned(),
                parents: HeldParents::new(path)?,
                fixed: false,
            },
        };
        Ok(&self.0.insert(guards).parents)
    }
}

impl Change {
    pub fn paths(&self) -> (&Path, &Path) {
        (&self.from, &self.to)
    }

    fn apply(&self, folder: &mut Folder, forward: bool) -> io::Result<()> {
        let (from, to) = if forward {
            (&self.from, &self.to)
        } else {
            (&self.to, &self.from)
        };
        let parents = folder.of(from)?;
        let directory = parents.directory();
        let source = parents.resolved_path(from)?;
        let file = platform().open_rename_item(directory, &source)?;
        if !self.parent.matches(directory)?
            || self.proof.snapshot() != Some(Proof::from_file(&file)?)
        {
            return Err(stale());
        }
        let destination = parents.resolved_path(to)?;
        platform().rename_batch_item(&file, &source, directory, &destination)?;
        let file = platform()
            .reopened_item(directory, &destination)
            .unwrap_or(file);
        // NTFS tunneling can change creation time when a recently freed name is reused.
        if let Err(error) = self.proof.refresh_from_file(&file) {
            log::warn!("Batch proof: {error}");
        }
        Ok(())
    }

    /// Fails unless the entry is still the one previewed, unchanged since.
    fn verify(&self, folder: &mut Folder) -> io::Result<()> {
        let parents = folder.of(&self.from)?;
        let source = parents.resolved_path(&self.from)?;
        let file = platform().open_rename_item(parents.directory(), &source)?;
        if let Some((length, modified)) = self.stamp {
            let current = file.metadata()?;
            if current.len() != length || current.modified()? != modified {
                return Err(stale());
            }
        }
        if self.proof.snapshot() != Some(Proof::from_file(&file)?)
            || !self.parent.matches(parents.directory())?
        {
            return Err(stale());
        }
        Ok(())
    }
}

fn date(time: SystemTime) -> String {
    chrono::DateTime::<chrono::Local>::from(time)
        .format("%Y-%m-%d %H:%M:%S")
        .to_string()
}

impl Source {
    pub fn capture(path: PathBuf) -> io::Result<Self> {
        if !path.is_absolute()
            || path.to_str().is_none()
            || path.file_name().is_none()
            || crate::systems::file_ops::archives::archive_operations().virtual_source(&path)
        {
            return Err(io::ErrorKind::InvalidInput.into());
        }
        let parents = HeldParents::new(&path)?;
        let parent = Proof::from_file(parents.directory())?;
        let file =
            platform().track_source_item(parents.directory(), &parents.resolved_path(&path)?)?;
        let proof = HistoryMoveIdentity::from_file(&file)?;
        // Without a lasting identity, a replaced file could be renamed in its place.
        if proof.snapshot().is_none_or(|proof| proof.follows_path()) || parent.follows_path() {
            return Err(io::ErrorKind::Unsupported.into());
        }
        let meta = file.metadata()?;
        let mut fields = BTreeMap::new();
        if let Some(name) = path.parent().and_then(Path::file_name) {
            fields.insert(Field::Parent, name.to_string_lossy().into_owned());
        }
        if let Ok(time) = meta.modified() {
            fields.insert(Field::Modified, date(time));
        }
        if let Ok(time) = meta.created() {
            fields.insert(Field::Created, date(time));
        }
        if meta.is_file() {
            fields.insert(Field::Size, meta.len().to_string());
        }
        // A folder's own date follows its content, which this very batch may rename.
        let modified = meta.modified().ok().filter(|_| meta.is_file());
        Ok(Self {
            stamp: modified.map(|time| (meta.len(), time)),
            path,
            directory: meta.is_dir(),
            regular: meta.is_file(),
            fields,
            proof,
            parent,
        })
    }
}

impl Captured for Source {
    fn path(&self) -> &Path {
        &self.path
    }

    fn directory(&self) -> bool {
        self.directory
    }

    fn regular(&self) -> bool {
        self.regular
    }

    fn fields(&self) -> &BTreeMap<Field, String> {
        &self.fields
    }
}

/// The exact proposed changes in their order, descendants before their parents. Refusals
/// give the row at fault; the indices of a conflict are rows too.
pub(super) fn prepare(
    rows: &[(usize, &Source, &str)],
) -> Result<Vec<Change>, Vec<(usize, Refusal)>> {
    let mut groups = BTreeMap::<&Path, Vec<(usize, &Source, &str)>>::new();
    for row in rows
        .iter()
        .filter(|(_, source, name)| *name != source.name())
    {
        groups.entry(row.1.folder()).or_default().push(*row);
    }
    let mut changes = Vec::new();
    let mut refusals = Vec::new();
    for (folder, group) in groups.into_iter().rev() {
        let pairs: Vec<_> = group
            .iter()
            .map(|(_, source, name)| (source.name(), *name))
            .collect();
        if !exclusive(&group[0].1.path) {
            refusals.extend(group.iter().map(|(row, ..)| (*row, Refusal::Unprotected)));
            continue;
        }
        let order = listing(&group[0].1.path, folder).map(|(rules, entries)| {
            let names = entries.iter().map(|name| name.as_os_str());
            directory_order(|name| rules.key(name), names, &pairs)
        });
        let conflicts = match order {
            Ok(Ok(order)) => {
                changes.extend(order.into_iter().map(|place| {
                    let (_, source, name) = group[place];
                    Change {
                        stamp: source.stamp,
                        from: source.path.clone(),
                        to: folder.join(name),
                        proof: source.proof.clone(),
                        parent: source.parent,
                    }
                }));
                continue;
            }
            Ok(Err(conflicts)) => conflicts,
            Err(error) => {
                let refusal = Refusal::Folder(error.to_string());
                refusals.extend(group.iter().map(|(row, ..)| (*row, refusal.clone())));
                continue;
            }
        };
        let row = |place: usize| group[place].0;
        for conflict in conflicts {
            use Conflict::*;
            let (at, conflict) = match conflict {
                MissingSource(place) => (row(place), MissingSource(row(place))),
                AmbiguousSource(place) => (row(place), AmbiguousSource(row(place))),
                Occupied(place) => (row(place), Occupied(row(place))),
                CaseOnly(place) => (row(place), CaseOnly(row(place))),
                Cycle(place) => (row(place), Cycle(row(place))),
                DuplicateTarget(first, second) => {
                    let (first, second) = (row(first), row(second));
                    refusals.push((first, Refusal::Conflict(DuplicateTarget(second, first))));
                    (second, DuplicateTarget(first, second))
                }
            };
            refusals.push((at, Refusal::Conflict(conflict)));
        }
    }
    if refusals.is_empty() {
        Ok(changes)
    } else {
        Err(refusals)
    }
}

/// Known in advance on some file systems; others fail at the first rename, which the
/// failure explains the same way. A folder that cannot be held is reported by its listing.
fn exclusive(item: &Path) -> bool {
    let parents = HeldParents::new(item).ok();
    parents.is_none_or(|parents| platform().exclusive_rename(parents.directory()))
}

fn listing(item: &Path, folder: &Path) -> io::Result<(FileNameRules, Vec<OsString>)> {
    let parents = HeldParents::new(item)?;
    let rules = platform().file_name_rules(parents.directory())?;
    let entries = fs::read_dir(folder)?
        .map(|entry| entry.map(|entry| entry.file_name()))
        .collect::<io::Result<Vec<_>>>()?;
    Ok((rules, entries))
}

/// The names `item`'s folder holds, and how its file system compares them.
pub(super) fn taken(item: &Path, folder: &Path) -> Option<Taken<impl Fn(&OsStr) -> OsString>> {
    let (rules, names) = listing(item, folder).ok()?;
    let key = move |name: &OsStr| rules.key(name);
    Some(Taken { key, names })
}

/// How a batch ended before its last change.
#[derive(Debug)]
pub struct Failure {
    pub error: io::Error,
    /// The entry that failed, under its name before the batch.
    pub path: PathBuf,
    /// Entries put back under their first name.
    pub restored: usize,
    /// Entries still under their new name, which could not be put back.
    pub left: Vec<(PathBuf, PathBuf)>,
}

impl Failure {
    /// The user asked to stop.
    pub fn cancelled(&self) -> bool {
        self.error.kind() == io::ErrorKind::Interrupted
    }

    /// An entry was modified or replaced since the preview.
    pub fn stale(&self) -> bool {
        self.error.kind() == io::ErrorKind::InvalidData
    }

    /// The file system cannot rename without risking to replace a file.
    pub fn unprotected(&self) -> bool {
        crate::models::error::ExclusiveRenameUnavailable::from_message(&self.error.to_string())
    }
}

fn run(
    changes: &[Change],
    forward: bool,
    progress: &Progress,
) -> Result<(), (Failure, Vec<Change>)> {
    let mut completed: Vec<&Change> = Vec::new();
    let mut folder = Folder::default();
    for place in 0..changes.len() {
        let change = &changes[if forward {
            place
        } else {
            changes.len() - 1 - place
        }];
        let result = if progress.cancelled() {
            Err(io::ErrorKind::Interrupted.into())
        } else {
            change.apply(&mut folder, forward)
        };
        let Err(error) = result else {
            completed.push(change);
            progress.advance();
            continue;
        };
        // Restoring starts from fresh guards, whatever made this entry fail.
        folder = Folder::default();
        let done = completed.len();
        let mut left = Vec::new();
        for previous in completed.into_iter().rev() {
            if let Err(error) = previous.apply(&mut folder, !forward) {
                log::warn!("Batch rename restore: {error}");
                left.push(previous.clone());
            }
        }
        // Undo replays from the end: keep the order the changes are made in.
        if forward {
            left.reverse();
        }
        let failure = Failure {
            error,
            path: change.from.clone(),
            restored: done - left.len(),
            left: left
                .iter()
                .map(|change| (change.from.clone(), change.to.clone()))
                .collect(),
        };
        return Err((failure, left));
    }
    Ok(())
}

/// Undo and Redo: the same names and the same checks, without reading any field again.
pub(crate) fn replay(changes: &[Change], forward: bool) -> io::Result<()> {
    run(changes, forward, &Progress::default()).map_err(|(failure, _)| {
        let mut text = format!("{}: {}", failure.path.display(), failure.error);
        for (from, to) in &failure.left {
            text.push_str(&format!("\n{} ≠ {}", from.display(), to.display()));
        }
        io::Error::new(failure.error.kind(), text)
    })
}

/// Batches being published, whatever became of the window that started them.
static RUNNING: Mutex<Vec<Arc<Progress>>> = Mutex::new(Vec::new());

fn running() -> std::sync::MutexGuard<'static, Vec<Arc<Progress>>> {
    RUNNING.lock().unwrap_or_else(PoisonError::into_inner)
}

pub fn running_batches() -> usize {
    running().len()
}

/// Each batch puts its files back, then ends.
pub fn cancel_running_batches() {
    for progress in running().iter() {
        progress.cancel();
    }
}

/// Counted until dropped, so that closing Oxyde waits for the batch.
pub struct Registered(Arc<Progress>);

impl Registered {
    pub fn new(progress: &Arc<Progress>) -> Self {
        running().push(progress.clone());
        Self(progress.clone())
    }
}

impl Drop for Registered {
    fn drop(&mut self) {
        running().retain(|progress| !Arc::ptr_eq(progress, &self.0));
    }
}

pub fn execute(
    changes: Vec<Change>,
    history: &HistoryManager,
    progress: &Progress,
) -> Result<(), Failure> {
    progress.start(changes.len());
    // Reject stale previews before touching even the first item.
    let mut seen = HashSet::new();
    let mut folder = Folder::default();
    for change in &changes {
        let result = if progress.cancelled() {
            Err(io::ErrorKind::Interrupted.into())
        } else if !seen.insert(&change.from) {
            Err(stale())
        } else {
            change.verify(&mut folder)
        };
        result.map_err(|error| Failure {
            error,
            path: change.from.clone(),
            restored: 0,
            left: Vec::new(),
        })?;
    }
    drop(folder);
    let (result, journal) = match run(&changes, true, progress) {
        Ok(()) => (Ok(()), changes),
        Err((failure, left)) => (Err(failure), left),
    };
    if !journal.is_empty() {
        let details = TransactionDetails {
            paths: journal
                .iter()
                .map(|change| change.to.to_string_lossy().into_owned())
                .collect(),
            ..Default::default()
        };
        let mut transaction = Transaction::new(TransactionType::Rename, details);
        transaction.batch_rename = Some(journal.into());
        history.push(transaction);
    }
    result
}

#[cfg(test)]
#[path = "tests/execution.rs"]
mod tests;

#[cfg(all(test, windows))]
#[path = "tests/shared_guards.rs"]
mod shared_guards;
