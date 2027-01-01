//! Delete history verifies the object; Shell deletion itself still uses a path.
use super::kept_handles::{HandleRoom, KeptFile};
use super::path_parents::{HeldParents, SharedParents};
pub(crate) use crate::models::error::history_delete_failure as failure;
#[cfg(test)]
use crate::models::error::HistoryDeleteFailure;
use crate::models::error::{TrashRestoreFailure, TrashRestoreIssue};
use crate::{
    models::{
        transaction::{HistoryDeletedItem, HistoryFileIdentity},
        CommandError, TransactionDetails,
    },
    platform::{platform, Administrator, AdministratorError, ProtectedChange},
    utils::path_text::{decode, display, encode},
};
#[cfg(test)]
use std::fs::File;
use std::{
    collections::{HashMap, HashSet},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};
/// The guards the items of one operation share, a folder at a time. To drop before the first
/// one goes: a folder may be an item too.
#[derive(Default)]
pub(super) struct Folders(HashMap<PathBuf, SharedParents>);
impl Folders {
    fn of(&mut self, path: &Path) -> io::Result<Arc<HeldParents>> {
        let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
        let folder = self.0.entry(folder.to_owned());
        folder
            .or_insert_with(SharedParents::counted)
            .of(path)
            .cloned()
    }
}
struct SelectedSource {
    _parents: Arc<HeldParents>,
    file: KeptFile,
}
#[cfg(test)]
#[path = "history_delete/tests/candidates.rs"]
mod candidate_tests;
#[cfg(test)]
#[path = "history_delete/tests/closed.rs"]
mod closed_tests;
#[cfg(test)]
#[path = "history_delete/tests/partial_effects.rs"]
mod partial_effect_tests;
#[cfg(test)]
#[path = "history_delete/tests/redo_batches.rs"]
mod redo_batch_tests;
#[cfg(test)]
#[path = "history_delete/tests/shared_folders.rs"]
mod shared_folder_tests;
impl SelectedSource {
    fn new(path: &Path) -> Result<Self, CommandError> {
        Self::new_in(path, &mut Folders::default())
    }
    /// One per item of a selection that may be large: its handle is counted.
    fn new_in(path: &Path, folders: &mut Folders) -> Result<Self, CommandError> {
        let parents = folders.of(path)?;
        let count = HandleRoom::counted().keep_unbounded();
        let file =
            platform().track_source_item(parents.directory(), &parents.resolved_path(path)?)?;
        Ok(Self {
            _parents: parents,
            file: KeptFile::new(file, count),
        })
    }
    fn expected(entry: &HistoryDeletedItem, folders: &mut Folders) -> Result<Self, CommandError> {
        let proof = entry.identity.ok_or_else(|| failure(&entry.path, false))?;
        let selected =
            Self::new_in(&decode(&entry.path), folders).map_err(|_| failure(&entry.path, true))?;
        if !proof
            .matches(&selected.file)
            .map_err(|_| failure(&entry.path, false))?
        {
            return Err(failure(&entry.path, true));
        }
        Ok(selected)
    }
    /// Whether it is an ordinary folder, or an ordinary file.
    fn ordinary(&self) -> io::Result<(bool, bool)> {
        let metadata = self.file.metadata()?;
        let link = platform().file_attributes(&metadata, "").2;
        Ok((metadata.is_dir() && !link, metadata.is_file() && !link))
    }
}
fn source_failure(path: &Path, changed: bool) -> CommandError {
    CommandError::TrashError(
        crate::models::error::SourceSelectionFailure {
            special: false,
            changed,
            path: path.to_string_lossy().into_owned(),
        }
        .to_string(),
    )
}
fn dispatch_failure(path: &Path, completed: bool, detail: String) -> CommandError {
    if crate::models::error::SourceSelectionFailure::from_message(&detail).is_some() {
        return CommandError::TrashError(detail);
    }
    CommandError::TrashError(
        crate::models::error::ShellDeleteFailure {
            completed,
            path: path.to_string_lossy().into_owned(),
            detail,
        }
        .to_string(),
    )
}
pub(super) struct PreparedDelete {
    path: std::path::PathBuf,
    source: SelectedSource,
    identity: Option<HistoryFileIdentity>,
    resolved: String,
    ordinary_directory: bool,
    ordinary_file: bool,
}
impl PreparedDelete {
    #[cfg(test)]
    pub(super) fn new(path: &Path) -> Result<Self, CommandError> {
        Self::new_in(path, &mut Folders::default())
    }
    pub(super) fn new_in(path: &Path, folders: &mut Folders) -> Result<Self, CommandError> {
        let source = SelectedSource::new_in(path, folders)?;
        let identity = HistoryFileIdentity::from_file(&source.file)
            .map_err(|error| {
                log::warn!(
                    "Delete history proof unavailable for {}: {error}",
                    path.display()
                );
            })
            .ok();
        let resolved = source
            ._parents
            .resolved_path(path)?
            .to_string_lossy()
            .replace('/', "\\");
        let (ordinary_directory, ordinary_file) = source.ordinary()?;
        Ok(Self {
            path: path.to_path_buf(),
            source,
            identity,
            resolved,
            ordinary_directory,
            ordinary_file,
        })
    }
    pub(super) fn path(&self) -> &Path {
        &self.path
    }
    pub(super) fn is_folder(&self) -> bool {
        self.ordinary_directory
    }
    /// This very item, for an administrator to recycle.
    pub(super) fn removal(&self) -> std::io::Result<crate::platform::ProtectedRemoval> {
        Ok(crate::platform::ProtectedRemoval {
            path: self.source._parents.resolved_path(&self.path)?,
            file: std::sync::Arc::new(self.source.file.try_clone()?),
            checked: None,
        })
    }
    /// Whether it is now at `place`, as far as its volume tells.
    pub(super) fn is_at(&self, place: &Path) -> bool {
        let found = SelectedSource::new(place);
        found.is_ok_and(|found| {
            self.identity
                .is_none_or(|known| known.matches(&found.file).unwrap_or(false))
        })
    }
    pub(super) fn batch_file(&self) -> Option<(std::path::PathBuf, HistoryFileIdentity)> {
        self.ordinary_file.then_some(())?;
        Some((self.path.clone(), self.identity?))
    }
    pub(super) fn recycle_controlled(
        &self,
        control: crate::platform::ShellDeleteControl,
        completed: &mut dyn FnMut(HistoryDeletedItem),
    ) -> Result<(), CommandError> {
        self.recycle_reporting(
            &mut |path, proof| {
                platform().shell_delete_tracked_controlled(path, proof, control.clone())
            },
            completed,
        )
    }
    pub(super) fn record_outcome(
        &self,
        outcome: crate::platform::ShellDeleteOutcome,
        completed: &mut dyn FnMut(HistoryDeletedItem),
    ) -> Result<(), CommandError> {
        // A destroyed item has nothing to restore: Undo must not promise it back.
        if outcome.completed {
            if !outcome.destroyed {
                let entry = HistoryDeletedItem::new(encode(&self.path), self.identity);
                entry.remember_partial(outcome.effects);
                completed(entry);
            }
        } else {
            for effect in outcome.effects {
                completed(effect);
            }
        }
        if let Some(error) = outcome.error {
            return Err(dispatch_failure(&self.path, outcome.completed, error));
        }
        if !outcome.completed {
            return Err(dispatch_failure(
                &self.path,
                false,
                "Missing completion receipt".into(),
            ));
        }
        Ok(())
    }
    #[cfg(test)]
    fn recycle_with(
        &self,
        delete: &mut dyn FnMut(&Path) -> Result<(), CommandError>,
    ) -> Result<HistoryDeletedItem, CommandError> {
        let mut entry = None;
        self.recycle_reporting(
            &mut |path, _| {
                crate::platform::ShellDeleteOutcome::from_result(
                    delete(path).map_err(|e| e.to_string()),
                )
            },
            &mut |deleted| entry = Some(deleted),
        )?;
        entry.ok_or_else(|| source_failure(&self.path, false))
    }
    fn recycle_reporting(
        &self,
        delete: &mut dyn FnMut(
            &Path,
            Option<HistoryFileIdentity>,
        ) -> crate::platform::ShellDeleteOutcome,
        completed: &mut dyn FnMut(HistoryDeletedItem),
    ) -> Result<(), CommandError> {
        if let Some(identity) = self.identity {
            let current =
                SelectedSource::new(&self.path).map_err(|_| source_failure(&self.path, true))?;
            if !identity
                .matches(&current.file)
                .map_err(|_| source_failure(&self.path, false))?
            {
                return Err(source_failure(&self.path, true));
            }
        }
        // Keep the captured object alive through dispatch, even if its name moves.
        // Shared DELETE access permits the Shell operation; its lookup is not atomic.
        let _source = &self.source;
        let outcome = delete(&self.path, self.identity);
        self.record_outcome(outcome, completed)
    }
}
/// Drop descendant guards before recycling a parent directory; otherwise their
/// retained ancestor handles would block the parent's legitimate Shell move.
pub(super) fn collapse_roots(selected: Vec<PreparedDelete>) -> Vec<PreparedDelete> {
    // One lookup per ancestor, rather than comparing every pair of roots.
    let keep = {
        let directories = selected
            .iter()
            .filter(|item| item.ordinary_directory)
            .map(|item| item.resolved.as_str())
            .collect::<std::collections::HashSet<_>>();
        let mut seen = std::collections::HashSet::new();
        selected
            .iter()
            .map(|item| {
                if !seen.insert(item.resolved.as_str()) {
                    return false;
                }
                let mut ancestor = item.resolved.as_str();
                while let Some((parent, _)) = ancestor.rsplit_once('\\') {
                    if directories.contains(parent) {
                        return false;
                    }
                    ancestor = parent;
                }
                true
            })
            .collect::<Vec<_>>()
    };
    selected
        .into_iter()
        .zip(keep)
        .filter_map(|(item, keep)| keep.then_some(item))
        .collect()
}
#[cfg(test)]
fn recycle_with(
    path: &Path,
    delete: &mut dyn FnMut(&Path) -> Result<(), CommandError>,
) -> Result<HistoryDeletedItem, CommandError> {
    PreparedDelete::new(path)?.recycle_with(delete)
}
fn entries(details: &TransactionDetails) -> Result<&[HistoryDeletedItem], CommandError> {
    let Some(entries) = details.deleted_items.as_deref() else {
        return Err(failure("", false));
    };
    if entries.is_empty() || entries.len() != details.paths.len() {
        return Err(failure("", false));
    }
    let mut seen = std::collections::HashSet::new();
    for (path, entry) in details.paths.iter().zip(entries) {
        if path != &entry.path || !seen.insert(path.to_lowercase().replace('/', "\\")) {
            return Err(failure(path, false));
        }
    }
    // An item recorded without identity stays in the Recycle Bin; it only refuses
    // the whole journal when nothing else can be restored.
    if entries.iter().all(|entry| entry.identity.is_none()) {
        return Err(failure(&entries[0].path, false));
    }
    Ok(entries)
}
/// What an Undo leaves to tell.
#[derive(Debug, Default)]
pub(crate) struct Undone {
    /// Without a recorded identity: nothing proves the item found in the Recycle Bin is the
    /// one deleted, so it stays there.
    pub(crate) left: Vec<std::path::PathBuf>,
    /// Back without all the rights of their folder.
    pub(crate) rights: Vec<std::path::PathBuf>,
}
impl Undone {
    fn of(entries: &[HistoryDeletedItem], left: Vec<std::path::PathBuf>) -> Self {
        let rights = entries.iter().flat_map(HistoryDeletedItem::rights_left);
        Self {
            left,
            rights: rights.map(|path| decode(&path)).collect(),
        }
    }
}
/// The items of the Recycle Bin that `journal` may name, under their restore names. Telling one
/// reads its record: only those deleted from the same folders are, unless that is not enough.
fn candidates(
    items: &[trash::TrashItem],
    journal: &[HistoryDeletedItem],
    restore_name: &dyn Fn(&trash::TrashItem) -> trash::TrashItem,
) -> Vec<trash::TrashItem> {
    use crate::commands::ops::normalize_restore_path;
    let folders: HashSet<_> = journal
        .iter()
        .filter_map(|entry| Some(normalize_restore_path(decode(&entry.path).parent()?)))
        .collect();
    let (near, others): (Vec<_>, Vec<_>) = items
        .iter()
        .partition(|item| folders.contains(&normalize_restore_path(&item.original_parent)));
    let mut named: Vec<_> = near.into_iter().map(restore_name).collect();
    let found: HashSet<_> = named
        .iter()
        .map(|item| normalize_restore_path(&item.original_path()))
        .collect();
    let missing = |entry: &HistoryDeletedItem| {
        !entry.is_restored() && !found.contains(&normalize_restore_path(&decode(&entry.path)))
    };
    if journal.iter().any(missing) {
        named.extend(others.into_iter().map(restore_name));
    }
    named
}
/// Restores the items whose identity was recorded.
pub(crate) fn undo(details: &TransactionDetails) -> Result<Undone, CommandError> {
    let entries = entries(details)?;
    let items = platform()
        .list_trash_items()
        .map_err(CommandError::TrashError)?;
    let restore_name = &crate::commands::ops::item_with_correct_restore_name;
    let left = undo_with(entries, &mut |journal| {
        platform().restore_trash_history(candidates(&items, journal, restore_name), journal)
    })?;
    Ok(Undone::of(entries, left))
}
/// The first item an administrator has to put back, `reach` telling where the user may not. An
/// error where a name is taken: nothing is asked for what would then be refused.
pub(crate) fn closed(
    details: &TransactionDetails,
    reach: &dyn Fn(ProtectedChange<'_>) -> bool,
) -> Result<Option<std::path::PathBuf>, CommandError> {
    let waits = |entry: &&HistoryDeletedItem| !entry.is_restored() && entry.identity.is_some();
    let mut first = None;
    let mut folders = Folders::default();
    for entry in entries(details)?.iter().filter(waits) {
        let path = decode(&entry.path);
        // Put back by an administrator whose answer never came.
        let home = SelectedSource::new_in(&path, &mut folders).is_ok_and(|found| {
            let known = |identity: HistoryFileIdentity| identity.matches(&found.file);
            entry.identity.is_some_and(|it| known(it).unwrap_or(false))
        });
        if home {
            continue;
        }
        if !super::history_file_undo::missing(&path)? {
            return Err(CommandError::TrashError(
                TrashRestoreFailure {
                    issue: TrashRestoreIssue::Conflict,
                    path: display(&entry.path),
                    detail: "the name is taken".into(),
                }
                .to_string(),
            ));
        }
        let closed = path.parent().is_some_and(|folder| {
            reach(ProtectedChange::AddFile { folder })
                || reach(ProtectedChange::AddFolder { folder })
        });
        if closed && first.is_none() {
            first = Some(path);
        }
    }
    Ok(first)
}
/// The administrator's own failure behind `text`, or any other.
pub(crate) fn administrator_error(text: String) -> AdministratorError {
    AdministratorError::from_message(&text).unwrap_or_else(|| std::io::Error::other(text).into())
}
/// As `undo`, `side` putting back what the user may not.
pub(crate) fn undo_administered(
    details: &TransactionDetails,
    side: &dyn Administrator,
    reach: &dyn Fn(ProtectedChange<'_>) -> bool,
) -> Result<Undone, AdministratorError> {
    let failed = administrator_error;
    let entries = entries(details).map_err(|error| failed(error.to_string()))?;
    let items = platform().list_trash_items().map_err(failed)?;
    let restore_name = &crate::commands::ops::item_with_correct_restore_name;
    let left = undo_with(entries, &mut |journal| {
        let items = candidates(&items, journal, restore_name);
        platform().restore_trash_history_with(items, journal, side, reach)
    });
    let left = left.map_err(|error| failed(error.to_string()))?;
    for path in &left {
        log::warn!("{} stays in the Recycle Bin: no identity", path.display());
    }
    Ok(Undone::of(entries, left))
}
fn undo_with(
    entries: &[HistoryDeletedItem],
    restore: &mut dyn FnMut(&[HistoryDeletedItem]) -> Result<(), String>,
) -> Result<Vec<std::path::PathBuf>, CommandError> {
    let (proven, unproven): (Vec<_>, Vec<_>) = entries
        .iter()
        .cloned()
        .partition(|entry| entry.identity.is_some());
    restore_entries(&proven, restore)?;
    Ok(unproven
        .into_iter()
        .map(|entry| decode(&entry.path))
        .collect())
}
fn restore_entries(
    entries: &[HistoryDeletedItem],
    restore: &mut dyn FnMut(&[HistoryDeletedItem]) -> Result<(), String>,
) -> Result<(), CommandError> {
    let mut pending = entries.to_vec();
    while !pending.is_empty() {
        // Each layer retains the existing batch preflight. Separately recycled
        // descendants need the successful parent restore before their paths exist.
        restore(&pending).map_err(CommandError::TrashError)?;
        pending = pending
            .iter()
            .flat_map(HistoryDeletedItem::partial)
            .collect();
    }
    Ok(())
}
/// Files one Shell operation recycles, as in the first deletion.
const BATCH: usize = 256;

pub(crate) fn redo(details: &TransactionDetails) -> Result<(), CommandError> {
    redo_batches(entries(details)?, BATCH, &mut |entries| {
        if let [(path, proof)] = entries {
            return vec![platform().shell_delete_tracked(path, Some(*proof))];
        }
        let control = crate::platform::ShellDeleteControl {
            cancel: Default::default(),
            pause: Default::default(),
            turbo: Default::default(),
            allowed: None,
        };
        platform().shell_delete_files_tracked(entries, control)
    })
}
#[cfg(test)]
fn redo_with(
    entries: &[HistoryDeletedItem],
    delete: &mut dyn FnMut(&Path) -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    redo_reporting(entries, &mut |path, _| {
        crate::platform::ShellDeleteOutcome::from_result(delete(path).map_err(|e| e.to_string()))
    })
}
#[cfg(test)]
fn redo_reporting(
    entries: &[HistoryDeletedItem],
    delete: &mut dyn FnMut(
        &Path,
        Option<HistoryFileIdentity>,
    ) -> crate::platform::ShellDeleteOutcome,
) -> Result<(), CommandError> {
    redo_batches(entries, 1, &mut |entries| {
        let delete = entries
            .iter()
            .map(|(path, proof)| delete(path, Some(*proof)));
        delete.collect()
    })
}
type DeleteBatch<'a> =
    dyn FnMut(&[(PathBuf, HistoryFileIdentity)]) -> Vec<crate::platform::ShellDeleteOutcome> + 'a;

/// `delete` takes one item of any kind, or up to `batch` ordinary files.
fn redo_batches(
    entries: &[HistoryDeletedItem],
    batch: usize,
    delete: &mut DeleteBatch<'_>,
) -> Result<(), CommandError> {
    // Preflight the whole remaining batch and keep metadata/parents retained.
    let mut folders = Folders::default();
    let mut selected = Vec::new();
    for entry in entries.iter().filter(|entry| entry.is_restored()) {
        let source = SelectedSource::expected(entry, &mut folders)?;
        let (_, file) = source.ordinary()?;
        selected.push((entry, source, file));
    }
    drop(folders);
    let mut selected = selected.into_iter().peekable();
    while let Some(first) = selected.next() {
        let files = first.2;
        let mut group = vec![first];
        while files && group.len() < batch {
            let Some(next) = selected.next_if(|(_, _, file)| *file) else {
                break;
            };
            group.push(next);
        }
        // The path-based Shell call has a residual race after this check.
        let mut folders = Folders::default();
        let mut current = Vec::with_capacity(group.len());
        let mut sent = Vec::with_capacity(group.len());
        for (entry, ..) in &group {
            current.push(SelectedSource::expected(entry, &mut folders)?);
            let proof = entry.identity.ok_or_else(|| failure(&entry.path, false))?;
            sent.push((decode(&entry.path), proof));
        }
        drop(folders);
        for (entry, ..) in &group {
            entry.discard_restored_partial();
        }
        let mut outcomes = delete(&sent).into_iter();
        let mut stopped = Ok(());
        // Every receipt is recorded before the first failure stops the others.
        for (entry, ..) in &group {
            stopped = stopped.and(record_redone(entry, outcomes.next()));
        }
        stopped?;
        drop((current, group));
    }
    Ok(())
}
fn record_redone(
    entry: &HistoryDeletedItem,
    outcome: Option<crate::platform::ShellDeleteOutcome>,
) -> Result<(), CommandError> {
    let path = &decode(&entry.path);
    let missing = || dispatch_failure(path, false, "Missing completion receipt".into());
    let outcome = outcome.ok_or_else(missing)?;
    entry.remember_partial(outcome.effects);
    // Preserve the native item receipt even if the operation later failed.
    if outcome.completed {
        entry.set_restored(false);
    }
    match outcome.error {
        Some(error) => Err(dispatch_failure(path, outcome.completed, error)),
        None if !outcome.completed => Err(missing()),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    fn selected(path: &Path) -> HistoryDeletedItem {
        let source = SelectedSource::new(path).unwrap();
        let entry = HistoryDeletedItem::new(
            path.to_string_lossy().into_owned(),
            Some(HistoryFileIdentity::from_file(&source.file).unwrap()),
        );
        entry.set_restored(true);
        entry
    }
    fn details(items: Vec<HistoryDeletedItem>) -> TransactionDetails {
        TransactionDetails {
            paths: items.iter().map(|entry| entry.path.clone()).collect(),
            deleted_items: Some(items),
            target_dir: None,
            old_path: None,
            new_path: None,
            created_files: None,
            created_dirs: None,
            overwritten_files: None,
            moved_files: None,
            moved_file_identities: None,
            trash_metadata_backups: None,
            created_links: None,
            moved_links: None,
            directory_attributes: None,
            renamed_dirs: None,
            renamed_item_identity: None,
            moved_directory_identities: None,
            moved_dirs: None,
            copied_files: None,
            copied_file_hashes: None,
            shared_copies: None,
            copied_file_identities: None,
            copied_directory_identities: None,
            new_folder_identity: None,
            new_links: Vec::new(),
            pasted_file: None,
            left_links: Vec::new(),
            undo_left: Vec::new(),
        }
    }
    #[test]
    fn delete_records_the_object_before_dispatch_and_shares_phases_without_file_locks() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("selected");
        let payload = root.path().join("payload");
        fs::write(&source, b"selected contents").unwrap();
        let entry = recycle_with(&source, &mut |path| {
            fs::rename(path, &payload)?;
            Ok(())
        })
        .unwrap();
        assert_eq!(entry.path, source.to_string_lossy());
        assert!(!entry.is_restored());
        assert!(entry
            .identity
            .unwrap()
            .matches(&File::open(&payload).unwrap())
            .unwrap());
        let clone = entry.clone();
        clone.set_restored(true);
        assert!(entry.is_restored());
        fs::rename(&payload, &source).unwrap(); // Journal values hold no handles.
        assert!(entry
            .identity
            .unwrap()
            .matches(&File::open(&source).unwrap())
            .unwrap());
    }
    #[test]
    fn delete_history_failures_keep_the_selected_undo_or_redo_reservation() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("selected");
        let saved = root.path().join("saved");
        std::fs::write(&source, b"selected contents").unwrap();
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        let history = crate::models::HistoryManager::new();
        let mut no_proof = details(vec![selected(&source)]);
        no_proof.deleted_items = None;
        let transaction =
            crate::models::Transaction::new(crate::models::TransactionType::Delete, no_proof);
        let id = transaction.id.clone();
        history.push(transaction);
        assert!(runtime
            .block_on(crate::commands::ops::undo_last_action(&history))
            .is_err());
        assert_eq!(history.get_state().undo_stack[0].id, id);
        assert!(history.get_state().redo_stack.is_empty());
        history.clear();
        let transaction = crate::models::Transaction::new(
            crate::models::TransactionType::Delete,
            details(vec![selected(&source)]),
        );
        let id = transaction.id.clone();
        history.push(transaction);
        history.begin_undo().unwrap().unwrap().complete(); // Simulate the already restored phase.
        std::fs::rename(&source, &saved).unwrap();
        std::fs::write(&source, b"independent contents").unwrap();
        assert!(runtime
            .block_on(crate::commands::ops::redo_last_action(&history))
            .is_err());
        assert_eq!(history.get_state().redo_stack[0].id, id);
        assert!(history.get_state().undo_stack.is_empty());
        assert_eq!(std::fs::read(source).unwrap(), b"independent contents");
        assert_eq!(std::fs::read(saved).unwrap(), b"selected contents");
    }
    #[test]
    fn delete_preparation_preserves_an_object_replaced_before_dispatch() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("selected");
        let saved = root.path().join("saved");
        std::fs::write(&source, b"matching contents").unwrap();
        let prepared = PreparedDelete::new(&source).unwrap();
        std::fs::rename(&source, &saved).unwrap();
        std::fs::write(&source, b"matching contents").unwrap();
        let mut called = false;
        let error = prepared
            .recycle_with(&mut |_| {
                called = true;
                Ok(())
            })
            .unwrap_err();
        assert!(!called);
        assert_eq!(
            crate::models::error::SourceSelectionFailure::from_message(&error.to_string()),
            Some(true)
        );
        assert_eq!(std::fs::read(source).unwrap(), b"matching contents");
        assert_eq!(std::fs::read(saved).unwrap(), b"matching contents");
    }
    #[test]
    fn delete_roots_collapse_duplicates_and_descendants_before_parent_dispatch() {
        let root = tempfile::tempdir().unwrap();
        let directory = root.path().join("selected");
        std::fs::create_dir(&directory).unwrap();
        let child = directory.join("child");
        std::fs::write(&child, b"selected contents").unwrap();
        let selected = [child.clone(), directory.clone(), directory.clone()]
            .iter()
            .map(|path| PreparedDelete::new(path).unwrap())
            .collect();
        let selected = collapse_roots(selected);
        assert_eq!(selected.len(), 1);
        assert_eq!(selected[0].path(), directory);
        let saved = root.path().join("saved");
        let entry = selected[0]
            .recycle_with(&mut |path| {
                std::fs::rename(path, &saved)?;
                Ok(())
            })
            .unwrap();
        assert_eq!(entry.path, directory.to_string_lossy());
        assert_eq!(
            std::fs::read(saved.join("child")).unwrap(),
            b"selected contents"
        );
    }
    #[test]
    fn delete_redo_preflights_every_object_and_preserves_same_content_replacements() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        let saved = root.path().join("saved");
        fs::write(&first, b"matching contents").unwrap();
        fs::write(&second, b"matching contents").unwrap();
        let journal = [selected(&first), selected(&second)];
        fs::rename(&second, &saved).unwrap();
        fs::write(&second, b"matching contents").unwrap();
        let mut called = false;
        let error = redo_with(&journal, &mut |_| {
            called = true;
            Ok(())
        })
        .unwrap_err();
        assert!(!called);
        assert_eq!(
            HistoryDeleteFailure::from_message(&error.to_string()),
            Some(true)
        );
        for path in [&first, &second, &saved] {
            assert_eq!(fs::read(path).unwrap(), b"matching contents");
        }
        assert!(journal.iter().all(HistoryDeletedItem::is_restored));
    }
    #[test]
    fn delete_redo_remembers_partial_effects_and_retries_only_the_remaining_objects() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        fs::write(&first, b"first contents").unwrap();
        fs::write(&second, b"second contents").unwrap();
        let journal = [selected(&first), selected(&second)];
        let clone = journal.clone();
        let error = redo_with(&journal, &mut |path| {
            if path == second {
                return Err(CommandError::TrashError("injected stop".into()));
            }
            fs::rename(path, path.with_extension("payload"))?;
            Ok(())
        })
        .unwrap_err();
        assert!(error.to_string().contains("injected stop"));
        assert!(!clone[0].is_restored());
        assert!(clone[1].is_restored());
        fs::write(&first, b"independent later contents").unwrap();
        let mut calls = 0;
        redo_with(&clone, &mut |path| {
            calls += 1;
            assert_eq!(path, second);
            fs::rename(path, path.with_extension("payload"))?;
            Ok(())
        })
        .unwrap();
        assert_eq!(calls, 1);
        assert_eq!(fs::read(first).unwrap(), b"independent later contents");
        assert!(clone.iter().all(|entry| !entry.is_restored()));
        redo_with(&clone, &mut |_| {
            panic!("completed effects must not be replayed")
        })
        .unwrap();
    }
    #[test]
    fn delete_history_refuses_missing_proofs_or_inconsistent_journals_before_native_calls() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("selected");
        fs::write(&source, b"selected contents").unwrap();
        let entry = selected(&source);
        for mode in 0..4 {
            let mut details = details(vec![entry.clone()]);
            match mode {
                0 => details.deleted_items = None,
                1 => details.deleted_items.as_mut().unwrap()[0].identity = None,
                2 => details.paths.push("unrecorded".into()),
                _ => details.paths[0] = "different path".into(),
            }
            for error in [undo(&details).unwrap_err(), redo(&details).unwrap_err()] {
                assert_eq!(
                    HistoryDeleteFailure::from_message(&error.to_string()),
                    Some(false)
                );
            }
            assert_eq!(fs::read(&source).unwrap(), b"selected contents");
        }
    }

    #[test]
    fn delete_undo_leaves_unproven_items_in_the_bin_and_redo_skips_them() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("selected");
        fs::write(&source, b"selected contents").unwrap();
        let proven = selected(&source);
        proven.set_restored(false);
        let unproven = HistoryDeletedItem::new(
            root.path().join("unproven").to_string_lossy().into_owned(),
            None,
        );
        let details = details(vec![proven.clone(), unproven.clone()]);
        let mut restored = Vec::new();
        let left = undo_with(entries(&details).unwrap(), &mut |journal| {
            for entry in journal {
                restored.push(entry.path.clone());
                entry.set_restored(true);
            }
            Ok(())
        })
        .unwrap();
        assert_eq!(restored, vec![proven.path.clone()]);
        assert_eq!(left, vec![std::path::PathBuf::from(&unproven.path)]);
        let mut deleted = Vec::new();
        redo_with(entries(&details).unwrap(), &mut |path| {
            deleted.push(path.to_path_buf());
            Ok(())
        })
        .unwrap();
        assert_eq!(deleted, vec![source.clone()]);
        assert!(!proven.is_restored() && !unproven.is_restored());
    }

    #[test]
    fn initial_delete_journals_a_completed_item_even_when_the_same_dispatch_reports_an_error() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("selected");
        let saved = root.path().join("payload");
        fs::write(&path, "selected").unwrap();
        let prepared = PreparedDelete::new(&path).unwrap();
        let mut journal = Vec::new();
        let result = prepared.recycle_reporting(
            &mut |source, proof| {
                assert!(proof.is_some());
                fs::rename(source, &saved).unwrap();
                crate::platform::ShellDeleteOutcome {
                    destroyed: false,
                    completed: true,
                    error: Some("late injected failure".into()),
                    effects: Vec::new(),
                }
            },
            &mut |item| journal.push(item),
        );
        assert!(result
            .unwrap_err()
            .to_string()
            .contains("late injected failure"));
        assert_eq!(journal.len(), 1);
        assert_eq!(journal[0].path, path.to_string_lossy());
        assert!(journal[0]
            .identity
            .unwrap()
            .matches(&File::open(&saved).unwrap())
            .unwrap());
        assert_eq!(fs::read(saved).unwrap(), b"selected");
    }

    #[test]
    fn redo_keeps_same_dispatch_completion_and_preserves_a_new_source_on_retry() {
        let root = tempfile::tempdir().unwrap();
        let first = root.path().join("first");
        let second = root.path().join("second");
        fs::write(&first, "first").unwrap();
        fs::write(&second, "second").unwrap();
        let entries = [selected(&first), selected(&second)];
        let clones = entries.clone();
        let result = redo_reporting(&entries, &mut |path, _| {
            assert_eq!(path, first);
            fs::rename(path, path.with_extension("saved")).unwrap();
            crate::platform::ShellDeleteOutcome {
                destroyed: false,
                completed: true,
                error: Some("late injected failure".into()),
                effects: Vec::new(),
            }
        });
        assert!(result.is_err());
        assert!(!clones[0].is_restored());
        assert!(clones[1].is_restored());
        fs::write(&first, "independent").unwrap();
        redo_reporting(&clones, &mut |path, _| {
            assert_eq!(path, second);
            fs::rename(path, path.with_extension("saved")).unwrap();
            crate::platform::ShellDeleteOutcome::from_result(Ok(()))
        })
        .unwrap();
        assert_eq!(fs::read(first).unwrap(), b"independent");
        assert!(clones.iter().all(|entry| !entry.is_restored()));
    }

    #[test]
    fn missing_completion_never_enters_history_or_changes_the_redo_phase() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("selected");
        fs::write(&path, "keep").unwrap();
        let prepared = PreparedDelete::new(&path).unwrap();
        let mut completed = false;
        assert!(prepared
            .recycle_reporting(
                &mut |_, _| crate::platform::ShellDeleteOutcome {
                    destroyed: false,
                    completed: false,
                    error: None,
                    effects: Vec::new(),
                },
                &mut |_| completed = true
            )
            .is_err());
        assert!(!completed);
        let entries = [selected(&path)];
        assert!(
            redo_reporting(&entries, &mut |_, _| crate::platform::ShellDeleteOutcome {
                destroyed: false,
                completed: false,
                error: None,
                effects: Vec::new(),
            })
            .is_err()
        );
        assert!(entries[0].is_restored());
        assert_eq!(fs::read(path).unwrap(), b"keep");
    }
}
