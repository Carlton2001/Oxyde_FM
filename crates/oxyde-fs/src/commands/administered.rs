//! New folder, New file and Rename where the user's rights do not reach, and the Undo of what
//! was done there, by the `Administrator` the system granted. Everything but the effect itself
//! keeps the user's rights: the choice of the names, the proof of the item, the check of what
//! was done, and the history. Blocking.
use crate::models::error::{
    CaseOnlyRenameIgnored, HistoryIdentityIssue, HistoryRenameFailure, NewFolderHistoryFailure,
    NewFolderHistoryIssue,
};
use crate::models::history::HistoryOperation;
use crate::models::transaction::{HistoryFileIdentity, TransactionType};
use crate::models::{CommandError, HistoryManager, Transaction, TransactionDetails};
use crate::platform::{platform, Administrator, AdministratorError, ProtectedChange};
use crate::systems::administered_undo::{Reach, Undo};
#[cfg(target_os = "windows")]
use crate::systems::history_delete;
use crate::systems::item_rename::same_case_only_entry;
use crate::systems::link_history;
use crate::systems::pasted_file;
use crate::systems::path_parents::HeldParents;
use crate::utils::path_text;
use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A folder as an administrator is asked about it: the links on its way may lead elsewhere
/// once the user has answered.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    folder: PathBuf,
    resolved: PathBuf,
}

impl Place {
    pub fn new(folder: &Path) -> io::Result<Self> {
        Ok(Self {
            folder: folder.to_path_buf(),
            resolved: platform().canonical_path(folder)?,
        })
    }

    pub fn is_that_of(&self, other: &Self) -> bool {
        self.resolved == other.resolved
    }

    /// Holds the folder its path led to. NotFound if it leads to another one now.
    pub fn held(&self) -> io::Result<HeldParents> {
        let parents = HeldParents::new(&self.folder.join("item"))?;
        if parents.resolved_directory() == self.resolved {
            Ok(parents)
        } else {
            // ERROR_FILE_NOT_FOUND and ENOENT.
            Err(io::Error::from_raw_os_error(2))
        }
    }
}

/// Creates a folder in `folder` under the first of `names` that is free.
pub fn create_folder(
    side: &dyn Administrator,
    folder: &Path,
    names: &mut dyn Iterator<Item = String>,
) -> Result<(PathBuf, Option<HistoryFileIdentity>), AdministratorError> {
    let (path, file) = create(folder, names, &|path| side.create_folder(path))?;
    Ok((path, identity_of(&file)))
}

/// Creates a file as `create_folder`, empty or with what the user's file `contents` holds.
pub fn create_file(
    side: &dyn Administrator,
    folder: &Path,
    contents: Option<&Path>,
    names: &mut dyn Iterator<Item = String>,
) -> Result<PathBuf, AdministratorError> {
    create(folder, names, &|path| side.create_file(path, contents)).map(|(path, _)| path)
}

fn create(
    folder: &Path,
    names: &mut dyn Iterator<Item = String>,
    make: &dyn Fn(&Path) -> Result<PathBuf, AdministratorError>,
) -> Result<(PathBuf, File), AdministratorError> {
    let mut held = None;
    for name in names {
        let path = folder.join(&name);
        if path.file_name() != Some(name.as_ref()) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        let parents = match &held {
            Some(parents) => parents,
            None => held.insert(HeldParents::new(&path)?),
        };
        let resolved = parents.resolved_path(&path)?;
        if found(parents, &resolved)?.is_some() {
            continue;
        }
        match make(&resolved) {
            Err(AdministratorError::Failed(error))
                if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
            Ok(made) => {
                let file = made_item(parents, &made)?;
                let name = made.file_name().unwrap_or(name.as_ref());
                return Ok((folder.join(name), file));
            }
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists).into())
}

/// Whether an administrator can make `change`. Not in an archive: its file is written anew.
fn in_reach(change: ProtectedChange<'_>) -> bool {
    change
        .folder()
        .is_some_and(|folder| crate::utils::archive::resolve_virtual_path(folder).is_none())
        && platform().administrator_reach(change)
}

/// Whether an administrator can give `source` the name of `destination`, which the user's
/// rights refused; nothing is asked for a name already taken.
pub fn renamable(source: &Path, destination: &Path) -> Result<bool, CommandError> {
    if !in_reach(ProtectedChange::Rename { item: source }) {
        return Ok(false);
    }
    checked_rename(source, destination, None)?;
    Ok(true)
}

/// Renames `source`, the item `expected` when the history knows it, to the free name of
/// `destination` in the same folder, exactly. Returns its proof under the new name.
pub fn rename(
    side: &dyn Administrator,
    source: &Path,
    destination: &Path,
    expected: Option<HistoryFileIdentity>,
) -> Result<Option<HistoryFileIdentity>, AdministratorError> {
    let (parents, from, to, case_only) = checked_rename(source, destination, expected)?;
    let held = item(&parents, &from)?;
    let proof = identity_of(&held);
    let made = side
        .rename(&from, &to, case_only)
        .map_err(|error| match error {
            // Linux sees both spellings as the same name there and changes nothing.
            AdministratorError::Failed(error)
                if case_only && error.kind() == io::ErrorKind::AlreadyExists =>
            {
                io::Error::new(io::ErrorKind::AlreadyExists, CaseOnlyRenameIgnored).into()
            }
            error => error,
        })?;
    drop(held);
    let file = made_item(&parents, &made)?;
    if !same_name(&parents, &made, &to)? {
        // The name was taken between the check and the change: Windows numbered it.
        side.rename(&made, &from, false)?;
        return Err(taken().into());
    }
    let now = identity_of(&file);
    if now != proof {
        log::warn!(
            "{} is not the item renamed as administrator: no Undo for it",
            destination.display()
        );
        return Ok(None);
    }
    Ok(now)
}

/// An item of the Recycle Bin whose own folder is closed to the user, not to an administrator.
#[derive(Clone)]
pub struct ClosedItem(trash::TrashItem);

impl ClosedItem {
    /// None where `error`, met with the user's rights, is not one an administrator overcomes.
    #[cfg(target_os = "windows")]
    pub(crate) fn of(item: &trash::TrashItem, error: &str, reach: Reach) -> Option<Self> {
        use crate::models::error::{TrashRestoreFailure, TrashRestoreIssue};
        let folder = item.original_parent.as_path();
        // ERROR_ACCESS_DENIED.
        let refused = TrashRestoreFailure::from_message(error)
            == Some(TrashRestoreIssue::Unavailable)
            && error.contains("(os error 5)");
        (refused
            && (reach(ProtectedChange::AddFile { folder })
                || reach(ProtectedChange::AddFolder { folder }))
            && crate::systems::history_file_undo::missing(&item.original_path()).ok()?)
        .then(|| Self(item.clone()))
    }

    #[cfg(target_os = "windows")]
    pub(crate) fn here(item: &trash::TrashItem, error: &str) -> Option<Self> {
        platform()
            .administrator_recycles()
            .then(|| Self::of(item, error, &in_reach))?
    }

    pub fn original_path(&self) -> PathBuf {
        self.0.original_path()
    }

    /// Puts it back under its own name, over nothing.
    #[cfg(target_os = "windows")]
    pub fn put_back(&self, side: &dyn Administrator) -> Result<(), AdministratorError> {
        platform()
            .restore_trash_item_with(&self.0, side)
            .map_err(history_delete::administrator_error)
    }

    /// The Trash of Linux is only the user's, and so is what it takes back.
    #[cfg(not(target_os = "windows"))]
    pub fn put_back(&self, _side: &dyn Administrator) -> Result<(), AdministratorError> {
        Err(io::Error::from(io::ErrorKind::Unsupported).into())
    }
}

/// What the history would undo or redo with an administrator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AdministeredEntry {
    pub id: String,
    pub kind: TransactionType,
    /// The item to change, or the folder to create again.
    pub item: PathBuf,
    /// Where a Redo creates.
    pub places: Vec<Place>,
}

impl AdministeredEntry {
    /// Whether what is to be created would go where it was to when this was asked.
    pub fn check_places(&self) -> io::Result<()> {
        self.places.iter().try_for_each(|it| it.held().map(drop))
    }
}

/// The folders a Redo creates in. An Undo has none: the proofs of its items tell a changed
/// path, except for the folder that the Undo of a move puts them back in, only resolved
/// after the answer.
fn places(transaction: &Transaction, replay: Replay) -> Vec<Place> {
    if replay == Replay::Undo {
        return Vec::new();
    }
    let mut seen = HashSet::new();
    let paths = transaction.details.paths.iter();
    paths
        .filter_map(|path| Some(path_text::decode(path).parent()?.to_path_buf()))
        .filter(|folder| seen.insert(folder.clone()))
        .filter_map(|folder| Place::new(&folder).ok())
        .collect()
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Replay {
    Undo,
    Redo,
}

impl Replay {
    fn begin(self, history: &HistoryManager) -> Result<Option<HistoryOperation<'_>>, CommandError> {
        match self {
            Self::Undo => history.begin_undo(),
            Self::Redo => history.begin_redo(),
        }
        .map_err(|error| CommandError::Other(error.into()))
    }
}

/// The step an entry asks for, in whichever direction.
enum Step {
    RemoveFolder(PathBuf),
    CreateFolder(PathBuf),
    Rename { from: PathBuf, to: PathBuf },
}

impl Step {
    /// None for the entries an administrator does not replay.
    fn of(kind: TransactionType, details: &TransactionDetails, replay: Replay) -> Option<Self> {
        match kind {
            TransactionType::NewFolder => {
                let [path] = details.paths.as_slice() else {
                    return None;
                };
                let path = path_text::decode(path);
                Some(match replay {
                    Replay::Undo => Self::RemoveFolder(path),
                    Replay::Redo => Self::CreateFolder(path),
                })
            }
            TransactionType::Rename => {
                let old = path_text::decode(details.old_path.as_ref()?);
                let new = path_text::decode(details.new_path.as_ref()?);
                let (from, to) = match replay {
                    Replay::Undo => (new, old),
                    Replay::Redo => (old, new),
                };
                Some(Self::Rename { from, to })
            }
            _ => None,
        }
    }

    fn item(&self) -> &Path {
        match self {
            Self::RemoveFolder(path) | Self::CreateFolder(path) => path,
            Self::Rename { from, .. } => from,
        }
    }

    fn change(&self) -> Option<ProtectedChange<'_>> {
        Some(match self {
            Self::RemoveFolder(item) => ProtectedChange::Remove { item },
            Self::CreateFolder(path) => ProtectedChange::AddFolder {
                folder: path.parent()?,
            },
            Self::Rename { from, .. } => ProtectedChange::Rename { item: from },
        })
    }
}

/// Whether an administrator can replay the next entry, which the user's rights refused; with
/// its proofs checked, so that nothing is asked for a change that would then be refused.
pub fn replayable(
    history: &HistoryManager,
    replay: Replay,
) -> Result<Option<AdministeredEntry>, CommandError> {
    let Some(operation) = replay.begin(history)? else {
        return Ok(None);
    };
    let transaction = operation.transaction();
    if transaction.batch_rename.is_some() {
        return Ok(None);
    }
    let entry = |item| AdministeredEntry {
        id: transaction.id.clone(),
        kind: transaction.op_type,
        item,
        places: places(transaction, replay),
    };
    if let Some(undo) = files(transaction, replay)? {
        return Ok(undo.closed(&in_reach).map(entry));
    }
    #[cfg(target_os = "windows")]
    if let Some(details) = recycled(transaction, replay) {
        let item = history_delete::closed(details, &in_reach)?;
        return Ok(item.map(entry));
    }
    if transaction.op_type == TransactionType::NewLink {
        let links = &transaction.details.new_links;
        let item = link_history::administered(links, replay == Replay::Undo, &in_reach);
        return Ok(item.map(entry));
    }
    if transaction.op_type == TransactionType::PastedImage {
        let undoing = replay == Replay::Undo;
        let item = pasted_file::administered(&transaction.details, undoing, &in_reach);
        return Ok(item.map(entry));
    }
    let Some(step) = Step::of(transaction.op_type, &transaction.details, replay) else {
        return Ok(None);
    };
    if !step.change().is_some_and(in_reach) {
        return Ok(None);
    }
    match &step {
        Step::RemoveFolder(path) => {
            checked_removal(path, transaction.details.new_folder_identity)?;
        }
        Step::CreateFolder(path) => {
            let parents = HeldParents::new(path)?;
            if found(&parents, &parents.resolved_path(path)?)?.is_some() {
                return Err(folder_failure(NewFolderHistoryIssue::Conflict, path).into());
            }
        }
        Step::Rename { from, to } => {
            checked_rename(from, to, Some(rename_proof(&transaction.details, from)?))?;
        }
    }
    Ok(Some(entry(step.item().to_path_buf())))
}

/// The Undo of a copy or a move. Their Redo keeps the user's rights: it would be another
/// transfer, to ask for as such.
fn files(transaction: &Transaction, replay: Replay) -> io::Result<Option<Undo>> {
    let transfer = matches!(
        transaction.op_type,
        TransactionType::Copy | TransactionType::Move
    );
    if !transfer || replay == Replay::Redo || transaction.undo_block().is_some() {
        return Ok(None);
    }
    Undo::plan(transaction.op_type, &transaction.details).map(Some)
}

/// The Undo of a deletion, where an administrator reaches the user's Recycle Bin.
#[cfg(target_os = "windows")]
fn recycled(transaction: &Transaction, replay: Replay) -> Option<&TransactionDetails> {
    let deleted = transaction.op_type == TransactionType::Delete
        && replay == Replay::Undo
        && transaction.undo_block().is_none();
    (deleted && platform().administrator_recycles()).then_some(&transaction.details)
}

/// Whether an Undo stopped midway changed something.
fn advanced(from: &TransactionDetails, to: &TransactionDetails) -> bool {
    let left = |details: &TransactionDetails| -> Vec<_> {
        details.undo_left.iter().map(Arc::as_ptr).collect()
    };
    undone(from) != undone(to) || left(from) != left(to)
}

fn undone(details: &TransactionDetails) -> [usize; 5] {
    fn count<T>(list: &Option<Vec<T>>) -> usize {
        list.as_ref().map_or(0, Vec::len)
    }
    [
        count(&details.moved_files),
        count(&details.created_files),
        count(&details.moved_links),
        count(&details.created_links),
        count(&details.renamed_dirs),
    ]
}

/// What a replay could not do, beside what the user asked for.
#[derive(Debug, Default)]
pub struct Replayed {
    /// Back without all the rights their folder gives.
    pub rights_left: Vec<PathBuf>,
    /// The links Windows keeps for old programs that could not be made again.
    pub links_left: Vec<PathBuf>,
}

/// Replays the entry `id`, if it is still the next one.
pub fn replay(
    history: &HistoryManager,
    id: &str,
    replay: Replay,
    side: &dyn Administrator,
) -> Result<Replayed, AdministratorError> {
    replay_in(history, id, replay, side, &in_reach)
}

pub(crate) fn replay_in(
    history: &HistoryManager,
    id: &str,
    replay: Replay,
    side: &dyn Administrator,
    reach: Reach,
) -> Result<Replayed, AdministratorError> {
    let operation = replay
        .begin(history)
        .map_err(|error| io::Error::other(error.to_string()))?
        .filter(|operation| operation.transaction().id == id)
        .ok_or_else(|| io::Error::other("Another action came first in the history"))?;
    let transaction = operation.transaction();
    let mut details = transaction.details.clone();
    if let Some(undo) = files(transaction, replay)? {
        return match undo.run(&mut details, side, reach) {
            Ok(()) => {
                operation.complete_for_good();
                Ok(Replayed {
                    links_left: details.links_left(),
                    ..Default::default()
                })
            }
            Err(error) => {
                if advanced(&transaction.details, &details) {
                    operation.leave(details);
                }
                Err(error)
            }
        };
    }
    #[cfg(target_os = "windows")]
    if let Some(details) = recycled(transaction, replay) {
        // Each item tells the history once it is back: stopped midway, the rest waits there.
        let undone = history_delete::undo_administered(details, side, reach)?;
        operation.complete_for_good();
        return Ok(Replayed {
            rights_left: undone.rights,
            ..Default::default()
        });
    }
    if transaction.op_type == TransactionType::NewLink {
        let side = Some((side, reach));
        match replay {
            Replay::Undo => match link_history::undo(&details.new_links, side) {
                Ok(true) => {}
                Ok(false) => {
                    operation.complete_for_good();
                    return Ok(Replayed::default());
                }
                Err((left, error)) => {
                    if left.len() < details.new_links.len() {
                        details.new_links = left;
                        operation.leave(details);
                    }
                    return Err(error);
                }
            },
            Replay::Redo => link_history::redo(&mut details, side)?,
        }
        operation.complete_with_details(details);
        return Ok(Replayed::default());
    }
    if transaction.op_type == TransactionType::PastedImage {
        let side = Some((side, reach));
        match replay {
            Replay::Undo => {
                if !pasted_file::undo(&mut details, side)? {
                    operation.complete_for_good();
                    return Ok(Replayed::default());
                }
            }
            Replay::Redo => pasted_file::redo(&mut details, side)?,
        }
        operation.complete_with_details(details);
        return Ok(Replayed::default());
    }
    match Step::of(transaction.op_type, &details, replay) {
        Some(Step::RemoveFolder(path)) => {
            checked_removal(&path, details.new_folder_identity)?
                .remove(side)
                .map_err(|error| match error {
                    AdministratorError::Failed(error)
                        if error.kind() == io::ErrorKind::DirectoryNotEmpty =>
                    {
                        folder_failure(NewFolderHistoryIssue::NotEmpty, &path).into()
                    }
                    error => error,
                })?;
        }
        Some(Step::CreateFolder(path)) => {
            let name = path
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or_else(|| io::Error::from(io::ErrorKind::InvalidInput))?;
            let folder = path.parent().unwrap_or(Path::new(""));
            let conflict = || folder_failure(NewFolderHistoryIssue::Conflict, &path);
            let mut names = std::iter::once(name.to_owned());
            let (made, identity) =
                create_folder(side, folder, &mut names).map_err(|error| match error {
                    AdministratorError::Failed(error)
                        if error.kind() == io::ErrorKind::AlreadyExists =>
                    {
                        conflict().into()
                    }
                    error => error,
                })?;
            if !same_name(&HeldParents::new(&path)?, &made, &path)? {
                // Taken meanwhile, and numbered by Windows: a Redo gives back that very name.
                checked_removal(&made, identity)?.remove(side)?;
                return Err(conflict().into());
            }
            details.new_folder_identity = identity;
        }
        Some(Step::Rename { from, to }) => {
            let proof = rename_proof(&details, &from)?;
            let renamed = rename(side, &from, &to, Some(proof))?;
            if let Some(identity) = &details.renamed_item_identity {
                identity.refresh(renamed);
            }
        }
        None => return Err(io::Error::from(io::ErrorKind::Unsupported).into()),
    }
    operation.complete_with_details(details);
    Ok(Replayed::default())
}

/// The bound folder, both names in it, and whether they are one entry spelled otherwise.
fn checked_rename(
    source: &Path,
    destination: &Path,
    expected: Option<HistoryFileIdentity>,
) -> io::Result<(HeldParents, PathBuf, PathBuf, bool)> {
    if source.parent() != destination.parent() || source == destination {
        return Err(io::Error::from(io::ErrorKind::InvalidInput));
    }
    let parents = HeldParents::new(source)?;
    let from = parents.resolved_path(source)?;
    let to = parents.resolved_path(destination)?;
    let file = item(&parents, &from)?;
    if let Some(expected) = expected {
        if !expected.matches(&file)? {
            return Err(rename_failure(HistoryIdentityIssue::Changed, source));
        }
    }
    let case_only = match found(&parents, &to)? {
        None => false,
        Some(target) if same_case_only_entry(&file, &target, &parents, &parents, &from, &to)? => {
            true
        }
        Some(_) => return Err(taken()),
    };
    Ok((parents, from, to, case_only))
}

/// A folder to remove, that nothing takes the place of before it is.
struct Removal {
    _parents: HeldParents,
    _folder: File,
    resolved: PathBuf,
}

impl Removal {
    fn remove(self, side: &dyn Administrator) -> Result<(), AdministratorError> {
        side.remove_empty_folder(&self.resolved)
    }
}

/// The folder an entry created, still itself and still empty.
fn checked_removal(path: &Path, expected: Option<HistoryFileIdentity>) -> io::Result<Removal> {
    let expected =
        expected.ok_or_else(|| folder_failure(NewFolderHistoryIssue::Unverified, path))?;
    let missing = |error: io::Error| match error.kind() {
        io::ErrorKind::NotFound => folder_failure(NewFolderHistoryIssue::Missing, path),
        _ => error,
    };
    let parents = HeldParents::new(path).map_err(missing)?;
    let resolved = parents.resolved_path(path)?;
    let file = item(&parents, &resolved).map_err(missing)?;
    let metadata = file.metadata()?;
    if !metadata.is_dir()
        || platform().file_attributes(&metadata, "").2
        || !expected.matches(&file)?
    {
        return Err(folder_failure(NewFolderHistoryIssue::Changed, path));
    }
    // A folder that cannot be listed is left to its removal, which spares what it holds.
    if std::fs::read_dir(&resolved).is_ok_and(|mut entries| entries.next().is_some()) {
        return Err(folder_failure(NewFolderHistoryIssue::NotEmpty, path));
    }
    Ok(Removal {
        _parents: parents,
        _folder: file,
        resolved,
    })
}

fn rename_proof(details: &TransactionDetails, from: &Path) -> io::Result<HistoryFileIdentity> {
    details
        .renamed_item_identity
        .as_ref()
        .and_then(|proof| proof.snapshot())
        .ok_or_else(|| rename_failure(HistoryIdentityIssue::Unverified, from))
}

/// The entry itself, opened for its attributes alone: a link is not followed.
fn item(parents: &HeldParents, resolved: &Path) -> io::Result<File> {
    platform().track_source_item(parents.directory(), resolved)
}

fn found(parents: &HeldParents, resolved: &Path) -> io::Result<Option<File>> {
    match item(parents, resolved) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// What the administrator says it made is looked for with the user's rights.
fn made_item(parents: &HeldParents, made: &Path) -> io::Result<File> {
    item(parents, &parents.resolved_path(made)?).map_err(|error| {
        io::Error::other(format!(
            "{} was not found once changed as administrator: {error}",
            made.display()
        ))
    })
}

/// The system may tell a name in another spelling than the one it wrote.
fn same_name(parents: &HeldParents, made: &Path, wanted: &Path) -> io::Result<bool> {
    let (Some(made), Some(wanted)) = (made.file_name(), wanted.file_name()) else {
        return Ok(false);
    };
    if made == wanted {
        return Ok(true);
    }
    let rules = platform().file_name_rules(parents.directory())?;
    Ok(rules.key(made) == rules.key(wanted))
}

/// Without a proof the change stands, and the history leaves it alone.
fn identity_of(file: &File) -> Option<HistoryFileIdentity> {
    HistoryFileIdentity::from_file(file)
        .map_err(|error| log::warn!("No identity for an administered item: {error}"))
        .ok()
}

fn taken() -> io::Error {
    io::Error::new(io::ErrorKind::AlreadyExists, "Rename target already exists")
}

fn folder_failure(issue: NewFolderHistoryIssue, path: &Path) -> io::Error {
    io::Error::other(NewFolderHistoryFailure {
        issue,
        path: path.to_string_lossy().into_owned(),
    })
}

fn rename_failure(issue: HistoryIdentityIssue, path: &Path) -> io::Error {
    io::Error::other(HistoryRenameFailure {
        issue,
        path: path.to_string_lossy().into_owned(),
    })
}

#[cfg(test)]
#[path = "administered/tests/replay.rs"]
mod tests;
