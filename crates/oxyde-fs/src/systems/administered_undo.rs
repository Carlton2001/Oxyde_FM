//! Undo of a copy or a move where the user's rights do not reach: an administrator removes the
//! copies, or puts the sources back. Every proof is checked before the first change, then each
//! item leaves the history entry as it is undone, so that an Undo stopped midway goes on from
//! there. A copy goes only once what it replaces is there and holds the same bytes.
use super::administered_partial::{Begun, Partial};
use super::file_copy::{copy_with_parents, remove_verified_output_checked};
use super::history_directories::{Directories, Removal};
use super::history_directory_attributes::RecordedDirectories;
use super::history_file_undo::{
    last_copy, link_doubled, missing, only_copies, sorted_directories, verified_link,
};
use super::history_move::{hash, move_identity_failure, Proof};
use super::path_parents::HeldParents;
use crate::models::content::{CopiedContent, FileStamp, SharedContent};
use crate::models::error::{HistoryMoveFailure, HistoryMoveIssue};
use crate::models::transaction::{
    HistoryDirectoryIdentity, HistoryFileIdentity, HistoryLink, HistoryMoveIdentity,
    TransactionType,
};
use crate::models::TransactionDetails;
use crate::platform::{
    platform, Administrator, AdministratorError, BatchControl, BatchOutcome, ProtectedChange,
    ProtectedCopy, ProtectedRemoval,
};
use crate::utils::path_text::{decode, encode};
use std::collections::{HashMap, HashSet};
use std::fs::File;
use std::io::{self, ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// Whether the user's rights refuse a change that an administrator could make.
pub(crate) type Reach<'a> = &'a dyn Fn(ProtectedChange<'_>) -> bool;

/// Files undone together: a failure leaves little to look at again.
const FILES: usize = 64;

/// A file the operation wrote, with where it came from.
struct Written {
    path: PathBuf,
    /// Empty when it came out of an archive: nothing there tells.
    source: PathBuf,
    identity: HistoryFileIdentity,
    proof: Content,
}

/// What proves the content of a file, as the operation recorded it.
#[derive(Clone)]
enum Content {
    Hash(String),
    Shared(SharedContent),
    /// Moved without being read: its identity alone.
    Unread,
}

/// A file read, and what tells that nothing wrote it since.
struct Checked {
    hash: String,
    length: u64,
    modified: SystemTime,
    /// The state of the source found to hold the same bytes, for a copy that a move left
    /// beside it.
    source: Option<(HistoryFileIdentity, u64, SystemTime)>,
}

pub(crate) struct Undo {
    is_move: bool,
    /// What an Undo stopped midway left incomplete: removed first.
    left: Vec<PathBuf>,
    /// Moved files, and copies whose source is gone: put back.
    back: Vec<Written>,
    /// Copies beside their source: removed.
    copies: Vec<Written>,
    moved_links: Vec<HistoryLink>,
    created_links: Vec<HistoryLink>,
    /// Those of Windows, put back with their folders.
    left_links: Vec<HistoryLink>,
    source_folders: Vec<(PathBuf, HistoryDirectoryIdentity)>,
    created_folders: Vec<(PathBuf, HistoryDirectoryIdentity)>,
}

impl Undo {
    /// What an Undo has to do, every item found as the operation left it. Contents are only
    /// read by `run`.
    pub(crate) fn plan(kind: TransactionType, details: &TransactionDetails) -> io::Result<Self> {
        let is_move = kind == TransactionType::Move;
        let none = Vec::new();
        let (Some(created), Some(created_dirs), Some(_)) = (
            &details.created_files,
            &details.created_dirs,
            &details.copied_file_hashes,
        ) else {
            return Err(io::Error::other(
                "This transfer predates the effect journal and cannot be undone safely",
            ));
        };
        let moved = details.moved_files.as_ref().unwrap_or(&none);
        let contents = contents(details);
        let content = |path: &str| contents.get(path).cloned().unwrap_or(Content::Unread);
        let sources: HashMap<&str, &str> = details
            .copied_files
            .iter()
            .flatten()
            .map(|(source, copy)| (copy.as_str(), source.as_str()))
            .collect();

        let returned = if is_move {
            only_copies(details, moved, created)?
        } else {
            Vec::new()
        };
        let moves: HashMap<&str, &HistoryMoveIdentity> = named(&details.moved_file_identities);
        let copied: HashMap<&str, &HistoryFileIdentity> = named(&details.copied_file_identities);
        let mut back = Vec::new();
        let mut gone = HashSet::new();
        for (source, copy) in moved.iter().chain(&returned).rev() {
            let path = decode(copy);
            let source_path = &decode(source);
            if !details.undo_left.iter().any(|it| it.still_at(source_path)) {
                vacant(source_path)?;
            }
            let identity = moves
                .get(copy.as_str())
                .and_then(|identity| identity.snapshot())
                .ok_or_else(|| move_identity_failure(&path, false))?;
            still(&path, identity)?;
            gone.insert(copy.as_str());
            back.push(Written {
                path,
                source: decode(source),
                identity,
                proof: content(copy),
            });
        }

        let mut copies = Vec::new();
        for copy in created.iter().filter(|copy| !gone.contains(copy.as_str())) {
            let path = decode(copy);
            let identity = copied
                .get(copy.as_str())
                .ok_or_else(|| move_identity_failure(&path, false))?;
            still(&path, **identity)?;
            let source = match sources.get(copy.as_str()) {
                None if !is_move && sources.is_empty() => "",
                source => source.ok_or_else(|| move_identity_failure(&path, false))?,
            };
            only_copy(&decode(source), &path)?;
            copies.push(Written {
                path,
                source: decode(source),
                identity: **identity,
                proof: content(copy),
            });
        }

        let mut moved_links = details.moved_links.clone().unwrap_or_default();
        let mut created_links = Vec::new();
        for link in details.created_links.iter().flatten() {
            if is_move && missing(&link.source)? {
                moved_links.push(link.clone());
            } else {
                only_copy(&link.source, &link.path)?;
                if is_move {
                    link_doubled(link)?;
                }
                created_links.push(link.clone());
            }
        }
        for link in &moved_links {
            vacant(&link.source)?;
        }
        for link in moved_links.iter().chain(&created_links) {
            verified_link(link, &item(&link.path)?.1)?;
        }

        let proofs: HashMap<&str, &HistoryDirectoryIdentity> =
            named(&details.moved_directory_identities);
        let folders = details.moved_dirs.iter().flatten();
        let folders: Vec<String> = folders.map(|(source, _)| source.clone()).collect();
        let mut source_folders = proved(sorted_directories(&folders), &proofs)?;
        source_folders.reverse();
        let proofs = named(&details.copied_directory_identities);
        let left = details.undo_left.iter().map(|partial| partial.path());
        Ok(Self {
            is_move,
            left: left.map(Path::to_path_buf).collect(),
            back,
            copies,
            moved_links,
            created_links,
            left_links: details.left_links.clone(),
            source_folders,
            created_folders: proved(sorted_directories(created_dirs), &proofs)?,
        })
    }

    /// The first item that only an administrator can undo.
    pub(crate) fn closed(&self, reach: Reach) -> Option<PathBuf> {
        let removed = |item: &Path| reach(ProtectedChange::Remove { item });
        let written = self.back.iter().chain(&self.copies);
        let links = self.moved_links.iter().chain(&self.created_links);
        let mut paths = (self.left.iter())
            .chain(written.map(|file| &file.path))
            .chain(links.map(|link| &link.path))
            .chain(self.created_folders.iter().map(|(path, _)| path));
        if let Some(path) = paths.find(|path| removed(path)) {
            return Some(path.clone());
        }
        let files = self.back.iter().map(|file| &file.source);
        let links = self.moved_links.iter().map(|link| &link.source);
        let folders = self.source_folders.iter().map(|(path, _)| path);
        let mut seen = HashSet::new();
        let mut taking = files.chain(links).chain(folders).filter(|path| {
            // The first folder that is there takes the next one.
            let there = |folder: &&Path| folder.symlink_metadata().is_ok();
            let holder = path.ancestors().skip(1).find(there);
            let folder = holder.unwrap_or(Path::new("")).to_path_buf();
            seen.insert(folder.clone()) && reach(ProtectedChange::AddFile { folder: &folder })
        });
        taking.next().cloned()
    }

    /// Undoes it all, each item leaving `details` once done.
    pub(crate) fn run(
        self,
        details: &mut TransactionDetails,
        side: &dyn Administrator,
        reach: Reach,
    ) -> Result<(), AdministratorError> {
        let mut checked = HashMap::new();
        for file in self.back.iter().chain(&self.copies) {
            checked.insert(file.path.as_path(), read(side, file)?);
        }
        for copy in self.copies.iter().filter(|_| self.is_move) {
            if let Some(checked) = checked.get_mut(copy.path.as_path()) {
                checked.source = Some(doubled(side, copy, &checked.hash)?);
            }
        }
        while let Some(partial) = details.undo_left.last() {
            match partial.discard(side) {
                // Written since: it is what takes the place of the source, told below.
                Err(AdministratorError::Failed(error))
                    if error.kind() == ErrorKind::InvalidData =>
                {
                    log::warn!("{error}")
                }
                removed => removed?,
            }
            details.undo_left.pop();
        }
        // Only now: what was left takes room.
        super::history_room::check(details, true)
            .map_err(|error| io::Error::other(error.to_string()))?;
        // These need nobody.
        let renamed = super::history_renamed_dirs::apply(details, false).map(drop);
        renamed?;
        details.renamed_dirs = None;

        let work = Work { side, reach };
        for (folder, proof) in &self.source_folders {
            work.create_folder(folder, proof)?;
        }
        for files in self.back.chunks(FILES) {
            work.put_back(files, &checked, details)?;
        }
        for link in self.moved_links.iter().rev() {
            work.put_link_back(link, details)?;
        }
        for files in self.copies.chunks(FILES) {
            work.remove_copies(files, &checked, details)?;
        }
        for link in &self.created_links {
            work.remove_link(link)?;
            forget(&mut details.created_links, |other| other.path == link.path);
        }
        for (folder, proof) in &self.created_folders {
            work.remove_folder(folder, proof)?;
        }
        // Only the user removes some, and only in folders of the user.
        super::history_links::put_back(&self.left_links, &mut HeldParents::new);
        work.dress(&self.source_folders, details);
        Ok(())
    }
}

/// `list` by path. The first entry of a path wins, as a search in order.
fn named<T>(list: &Option<Vec<(String, T)>>) -> HashMap<&str, &T> {
    let entries = list.iter().flatten().rev();
    entries
        .map(|(path, value)| (path.as_str(), value))
        .collect()
}

fn contents(details: &TransactionDetails) -> HashMap<String, Content> {
    let shared = details.shared_copies.iter().flatten().map(|copy| {
        let path = encode(&copy.path);
        (path, Content::Shared(copy.content))
    });
    let hashes = details.copied_file_hashes.iter().flatten().rev();
    let hashes = hashes.map(|(path, hash)| (path.clone(), Content::Hash(hash.clone())));
    shared.chain(hashes).collect()
}

/// Each folder with its proof; one that is there is checked.
fn proved(
    folders: Vec<PathBuf>,
    proofs: &HashMap<&str, &HistoryDirectoryIdentity>,
) -> io::Result<Vec<(PathBuf, HistoryDirectoryIdentity)>> {
    let mut proved = Vec::with_capacity(folders.len());
    for path in folders {
        let proof = proofs.get(&*encode(&path));
        let proof = proof.ok_or_else(|| move_identity_failure(&path, false))?;
        if !missing(&path)? {
            let known = proof.snapshot();
            still(
                &path,
                known.ok_or_else(|| move_identity_failure(&path, false))?,
            )?;
        }
        proved.push((path, (*proof).clone()));
    }
    Ok(proved)
}

/// The entry itself, below its folder held.
fn item(path: &Path) -> io::Result<(HeldParents, File)> {
    let parents = HeldParents::new(path)?;
    let found = platform().track_source_item(parents.directory(), &parents.resolved_path(path)?)?;
    Ok((parents, found))
}

fn still(path: &Path, identity: HistoryFileIdentity) -> io::Result<()> {
    let found = item(path).map_err(|error| match error.kind() {
        ErrorKind::NotFound => move_identity_failure(path, true),
        _ => error,
    })?;
    if identity.matches(&found.1)? {
        Ok(())
    } else {
        Err(move_identity_failure(path, true))
    }
}

/// Whether the administrator's removal of `path` took place.
pub(super) fn went(path: &Path) -> io::Result<bool> {
    if missing(path)? {
        return Ok(true);
    }
    let parents = HeldParents::new(path)?;
    let path = parents.resolved_path(path)?;
    Ok(platform().awaits_removal(parents.directory(), &path))
}

/// An item goes back where nothing took its place.
fn vacant(path: &Path) -> io::Result<()> {
    if missing(path)? {
        return Ok(());
    }
    Err(conflict(path))
}

fn conflict(path: &Path) -> io::Error {
    io::Error::other(HistoryMoveFailure {
        issue: HistoryMoveIssue::Conflict,
        detail: path.to_string_lossy().into_owned(),
    })
}

/// A copy is kept when its source is gone: it would be the last one.
fn only_copy(source: &Path, copy: &Path) -> io::Result<()> {
    if source.as_os_str().is_empty() || !missing(source)? {
        return Ok(());
    }
    Err(last_copy(copy))
}

/// The state of the source of `copy`, which must hold the same bytes.
fn doubled(
    side: &dyn Administrator,
    copy: &Written,
    expected: &str,
) -> Result<(HistoryFileIdentity, u64, SystemTime), AdministratorError> {
    let (parents, found) = item(&copy.source).map_err(|error| match error.kind() {
        ErrorKind::NotFound => last_copy(&copy.path),
        _ => error,
    })?;
    let state = state(&found)?;
    let same = platform().is_ordinary_file(&found, &found.metadata()?) && {
        let resolved = parents.resolved_path(&copy.source)?;
        let opened = platform().open_archive_source(&resolved, false);
        hash_of(side, &resolved, opened)?.0 == expected
    };
    if !same || self::state(&found)? != state {
        return Err(last_copy(&copy.path).into());
    }
    Ok(state)
}

fn state(file: &File) -> io::Result<(HistoryFileIdentity, u64, SystemTime)> {
    let metadata = file.metadata()?;
    let identity = HistoryFileIdentity::from_file(file)?;
    Ok((identity, metadata.len(), metadata.modified()?))
}

fn changed(path: &Path) -> io::Error {
    move_identity_failure(path, true)
}

/// The content of the file held or named so, through the administrator where the user may not
/// read it.
fn hash_of(
    side: &dyn Administrator,
    path: &Path,
    opened: io::Result<File>,
) -> Result<(String, Option<File>), AdministratorError> {
    match opened {
        Ok(mut file) => Ok((hash(&mut file)?, Some(file))),
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            let mut hasher = blake3::Hasher::new();
            side.read(path, &mut |block| {
                hasher.update(block);
                Ok(())
            })?;
            Ok((hasher.finalize().to_hex().to_string(), None))
        }
        Err(error) => Err(error.into()),
    }
}

/// Reads `file` against its proof.
fn read(side: &dyn Administrator, file: &Written) -> Result<Checked, AdministratorError> {
    let path = &file.path;
    let (parents, found) = item(path)?;
    let metadata = found.metadata()?;
    if !file.identity.matches(&found)? || !platform().is_ordinary_file(&found, &metadata) {
        return Err(changed(path).into());
    }
    let resolved = parents.resolved_path(path)?;
    let opened = platform().open_archive_source(&resolved, false);
    let (hash, opened) = hash_of(side, &resolved, opened)?;
    let same = match &file.proof {
        Content::Unread => true,
        Content::Hash(expected) => *expected == hash,
        // Made without being read: untouched since, or the bytes of its source still.
        Content::Shared(shared) => {
            let stamp = opened.as_ref().map(FileStamp::of).transpose()?.flatten();
            stamp == Some(shared.copy)
                || !file.source.as_os_str().is_empty()
                    && !missing(&file.source)?
                    && super::history_move::hash_file(&file.source)? == hash
        }
    };
    let now = found.metadata()?;
    if !same || now.modified()? != metadata.modified()? {
        return Err(changed(path).into());
    }
    Ok(Checked {
        hash,
        length: now.len(),
        modified: now.modified()?,
        source: None,
    })
}

fn forget<T>(list: &mut Option<Vec<T>>, done: impl Fn(&T) -> bool) {
    if let Some(list) = list {
        list.retain(|item| !done(item));
    }
}

fn outcome(outcome: Option<BatchOutcome>) -> Result<PathBuf, AdministratorError> {
    match outcome {
        Some(BatchOutcome::Done(path)) => Ok(path),
        Some(BatchOutcome::Failed(error)) => Err(error),
        Some(BatchOutcome::NotReached) | None => {
            Err(io::Error::other("The change was not begun").into())
        }
    }
}

/// A file put back under its first name, the one it was made from still there.
struct Restored<'a> {
    file: &'a Written,
    _parents: HeldParents,
    path: PathBuf,
    made: File,
}

struct Work<'a> {
    side: &'a dyn Administrator,
    reach: Reach<'a>,
}

impl Work<'_> {
    fn create_folder(
        &self,
        folder: &Path,
        proof: &HistoryDirectoryIdentity,
    ) -> Result<(), AdministratorError> {
        if !missing(folder)? {
            return Ok(());
        }
        let holder = folder.parent().unwrap_or(folder);
        if (self.reach)(ProtectedChange::AddFolder { folder: holder }) {
            let parents = HeldParents::new(folder)?;
            let wanted = parents.resolved_path(folder)?;
            let made = self.side.create_folder(&wanted).inspect_err(|_| {
                // Made without its answer: the next Undo knows it.
                if let Ok((_, made)) = item(folder) {
                    if let Err(error) = proof.refresh_from_file(&made) {
                        log::warn!("No identity for {}: {error}", folder.display());
                    }
                }
            })?;
            if made != wanted {
                // Taken meanwhile, and numbered by Windows.
                self.side.remove_empty_folder(&made)?;
                return Err(conflict(folder).into());
            }
            proof.refresh_from_file(&item(folder)?.1)?;
        } else {
            let mut directories = Directories::prepare(&[holder.to_path_buf()], &[])?;
            proof.refresh_from_file(directories.create(folder, false)?)?;
        }
        Ok(())
    }

    /// Copies `files` back, then removes those that are.
    fn put_back(
        &self,
        files: &[Written],
        checked: &HashMap<&Path, Checked>,
        details: &mut TransactionDetails,
    ) -> Result<(), AdministratorError> {
        let closed = |file: &&Written| {
            let folder = file.source.parent().unwrap_or(Path::new(""));
            (self.reach)(ProtectedChange::AddFile { folder })
        };
        let (theirs, mine): (Vec<_>, Vec<_>) = files.iter().partition(closed);
        let mut restored = Vec::new();
        let left = &mut details.undo_left;
        let mut made = self.copy_as_administrator(&theirs, checked, &mut restored, left);
        for file in mine {
            if made.is_err() {
                break;
            }
            made = self
                .copy_as_user(file, &checked[file.path.as_path()])
                .map(|file| restored.push(file));
        }
        // Even so, those that are back leave no copy behind.
        let done: Vec<_> = restored.iter().map(|restored| restored.file).collect();
        let removed = restored
            .iter()
            .try_for_each(|restored| {
                // What the user would find under the first name.
                if platform().leads_to(&restored.path, &restored.made)? {
                    Ok(())
                } else {
                    Err(AdministratorError::from(changed(&restored.file.source)))
                }
            })
            .and_then(|()| Ok(super::staging_journal::settle_spares()?))
            .and_then(|()| self.remove(&done, checked));
        for Restored { file, .. } in &restored {
            let (source, copy) = (text(&file.source), text(&file.path));
            let (source, copy) = (source.as_str(), copy.as_str());
            forget(&mut details.moved_files, |(_, moved)| moved == copy);
            if went(&file.path)? {
                forget(&mut details.created_files, |created| created == copy);
                forget(&mut details.copied_files, |(_, copied)| copied == copy);
                continue;
            }
            // Beside its source, as a copy the next Undo only has to remove.
            let hash = &checked[file.path.as_path()].hash;
            let created = details.created_files.get_or_insert_default();
            if !created.iter().any(|created| created == copy) {
                created.push(copy.into());
            }
            let copied = details.copied_files.get_or_insert_default();
            if !copied.iter().any(|(_, copied)| copied == copy) {
                copied.push((source.into(), copy.into()));
            }
            forget(&mut details.copied_file_hashes, |(path, _)| path == copy);
            forget(&mut details.copied_file_identities, |(path, _)| {
                path == copy
            });
            let hashes = details.copied_file_hashes.get_or_insert_default();
            hashes.push((copy.into(), hash.clone()));
            let identities = details.copied_file_identities.get_or_insert_default();
            identities.push((copy.into(), file.identity));
        }
        made.and(removed)
    }

    fn copy_as_administrator<'a>(
        &self,
        files: &[&'a Written],
        checked: &HashMap<&Path, Checked>,
        restored: &mut Vec<Restored<'a>>,
        left: &mut Vec<Arc<Partial>>,
    ) -> Result<(), AdministratorError> {
        if files.is_empty() {
            return Ok(());
        }
        let mut copies = Vec::with_capacity(files.len());
        let mut places = Vec::with_capacity(files.len());
        let mut folders = HashMap::new();
        for file in files {
            vacant(&file.source)?;
            let parents = HeldParents::new(&file.path)?;
            let source = parents.resolved_path(&file.path)?;
            let held = platform().open_archive_source(&source, false)?;
            if !file.identity.matches(&held)? {
                return Err(changed(&file.path).into());
            }
            let place = HeldParents::new(&file.source)?;
            let path = place.resolved_path(&file.source)?;
            copies.push(ProtectedCopy {
                source,
                file: Arc::new(held),
                private: false,
                mode: None,
                path: path.clone(),
            });
            folders.insert(path.clone(), place.shared_directory());
            places.push((place, path, parents));
        }
        let begun = Begun::default();
        let control = Arc::new(BatchControl {
            begun: Some(begun.told(folders)),
            ..Default::default()
        });
        let started = SystemTime::now();
        let outcomes = self.side.copy_files(copies.clone(), &control);
        let mut outcomes = outcomes.into_iter();
        let mut result = Ok(());
        for (file, (parents, path, _)) in files.iter().zip(places) {
            // Forgotten once looked at, unless it is what a crash meanwhile would leave.
            let _noted = begun.take(&path);
            // Those made after a failure go too: they are not looked at.
            let made = match outcome(outcomes.next()) {
                Ok(made) => made,
                Err(error) => {
                    if matches!(error, AdministratorError::Lost(_)) {
                        let partial = Partial::left_since(&parents, &path, started);
                        left.extend(partial.map(Arc::new));
                    }
                    result = result.and(Err(error));
                    continue;
                }
            };
            let kept = if result.is_err() {
                Err(io::Error::from(ErrorKind::Interrupted).into())
            } else if made != path {
                Err(conflict(&file.source).into())
            } else {
                let hash = &checked[file.path.as_path()].hash;
                self.checked_copy(&parents, &made, hash)
            };
            match kept {
                Ok(made) => restored.push(Restored {
                    file,
                    _parents: parents,
                    path,
                    made,
                }),
                Err(error) => {
                    let folder = parents.directory();
                    match platform().track_source_item(folder, &made) {
                        Err(gone) => log::warn!("{} was not found: {gone}", made.display()),
                        Ok(file) => {
                            let partial = Partial::new(folder, &made, file);
                            if let Err(error) = partial.discard(self.side) {
                                log::warn!("{} was left: {error}", made.display());
                                left.push(Arc::new(partial));
                            }
                        }
                    }
                    result = result.and(Err(error));
                }
            }
        }
        result
    }

    /// The administrator's copy, holding `expected` and on its device.
    fn checked_copy(
        &self,
        parents: &HeldParents,
        made: &Path,
        expected: &str,
    ) -> Result<File, AdministratorError> {
        let folder = parents.directory();
        let opened = platform().open_copied_output(folder, made);
        let (hash, opened) = hash_of(self.side, made, opened)?;
        if hash != expected {
            return Err(io::Error::new(
                ErrorKind::InvalidData,
                crate::models::error::COPY_DIFFERS_FROM_SOURCE,
            )
            .into());
        }
        // Windows only lets who may write a file flush it.
        #[cfg(unix)]
        match &opened {
            Some(file) => file.sync_all()?,
            None => platform().sync_volume(&File::open(parents.resolved_directory())?)?,
        }
        Ok(match opened {
            Some(file) => file,
            None => platform().track_source_item(folder, made)?,
        })
    }

    fn copy_as_user<'a>(
        &self,
        file: &'a Written,
        checked: &Checked,
    ) -> Result<Restored<'a>, AdministratorError> {
        vacant(&file.source)?;
        let from = HeldParents::new(&file.path)?;
        let resolved = from.resolved_path(&file.path)?;
        let parents = HeldParents::new(&file.source)?;
        let path = parents.resolved_path(&file.source)?;
        let held = match platform().open_archive_source(&resolved, false) {
            Err(error) if error.kind() == ErrorKind::PermissionDenied => {
                let made = self.write_what_is_read(&resolved, &path, checked)?;
                return Ok(Restored {
                    file,
                    _parents: parents,
                    path,
                    made,
                });
            }
            held => held?,
        };
        if !file.identity.matches(&held)? {
            return Err(changed(&file.path).into());
        }
        let place = HeldParents::new(&file.source)?;
        let copied =
            copy_with_parents(&resolved, &path, false, Some(&held), place, &mut |_| Ok(()))?;
        if !matches!(&copied.content, CopiedContent::Hash(hash) if *hash == checked.hash) {
            let identity = HistoryFileIdentity::from_file(&copied.file)?;
            let content = copied.content.clone();
            drop(copied);
            super::file_copy::remove_copied_output(&path, &content, Some(identity))?;
            return Err(changed(&file.path).into());
        }
        Ok(Restored {
            file,
            _parents: parents,
            path,
            made: copied.file,
        })
    }

    /// Copies what only the administrator may read into a file of the user alone.
    fn write_what_is_read(
        &self,
        from: &Path,
        to: &Path,
        checked: &Checked,
    ) -> Result<File, AdministratorError> {
        let mut options = File::options();
        options.read(true).write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut made = options.open(to)?;
        let read = self.side.read(from, &mut |block| made.write_all(block));
        let written = read.and_then(|()| {
            made.set_modified(checked.modified)?;
            made.sync_all()?;
            if hash(&mut made)? == checked.hash {
                Ok(())
            } else {
                Err(changed(from).into())
            }
        });
        if let Err(error) = written {
            // Created above, in a folder of the user.
            if let Err(left) = platform().remove_open_file(&made, to) {
                log::warn!("{} was left: {left}", to.display());
            }
            return Err(error);
        }
        Ok(made)
    }

    fn remove_copies(
        &self,
        files: &[Written],
        checked: &HashMap<&Path, Checked>,
        details: &mut TransactionDetails,
    ) -> Result<(), AdministratorError> {
        for file in files {
            only_copy(&file.source, &file.path)?;
            let known = checked[file.path.as_path()].source;
            if known.is_some() && known != Some(state(&item(&file.source)?.1)?) {
                return Err(last_copy(&file.path).into());
            }
        }
        let files: Vec<_> = files.iter().collect();
        let removed = self.remove(&files, checked);
        for file in files {
            if went(&file.path)? {
                let copy = text(&file.path);
                forget(&mut details.created_files, |created| *created == copy);
                forget(&mut details.copied_files, |(_, copied)| *copied == copy);
            }
        }
        removed
    }

    /// Removes `files`, each still as it was checked.
    fn remove(
        &self,
        files: &[&Written],
        checked: &HashMap<&Path, Checked>,
    ) -> Result<(), AdministratorError> {
        let mut removals = Vec::new();
        for file in files {
            let known = &checked[file.path.as_path()];
            let (parents, found) = item(&file.path)?;
            if !file.identity.matches(&found)? {
                return Err(changed(&file.path).into());
            }
            let removal = ProtectedRemoval {
                path: parents.resolved_path(&file.path)?,
                file: Arc::new(found),
                checked: Some((known.length, known.modified)),
            };
            if (self.reach)(ProtectedChange::Remove { item: &file.path }) {
                removals.push(removal);
                continue;
            }
            if !removal.unchanged(&removal.file.metadata()?) {
                return Err(changed(&file.path).into());
            }
            drop(removal);
            let proof = Proof::Hash(known.hash.clone());
            remove_verified_output_checked(&file.path, &proof, &parents, Some(file.identity))?;
        }
        if removals.is_empty() {
            return Ok(());
        }
        let paths: Vec<_> = removals
            .iter()
            .map(|removal| removal.path.clone())
            .collect();
        let outcomes = self.side.remove_files(removals, &Arc::default());
        let mut outcomes = outcomes.into_iter();
        for path in paths {
            outcome(outcomes.next()).map_err(|error| match error {
                AdministratorError::Failed(error) if error.kind() == ErrorKind::InvalidData => {
                    changed(&path).into()
                }
                error => error,
            })?;
            if !went(&path)? {
                return Err(io::Error::other(format!("{} is still there", path.display())).into());
            }
        }
        Ok(())
    }

    fn put_link_back(
        &self,
        link: &HistoryLink,
        details: &mut TransactionDetails,
    ) -> Result<(), AdministratorError> {
        vacant(&link.source)?;
        let folder = link.source.parent().unwrap_or(Path::new(""));
        let parents = HeldParents::new(&link.source)?;
        let path = parents.resolved_path(&link.source)?;
        if (self.reach)(ProtectedChange::AddLink { folder }) {
            self.side.create_link(&path, &link.target)?;
        } else {
            platform().create_link(parents.directory(), &path, &link.target, false)?;
        }
        // Both are there: the first one only has to go.
        forget(&mut details.moved_links, |other| other.path == link.path);
        let created = details.created_links.get_or_insert_default();
        if !created.iter().any(|other| other.path == link.path) {
            created.push(link.clone());
        }
        self.remove_link(link)?;
        forget(&mut details.created_links, |other| other.path == link.path);
        Ok(())
    }

    fn remove_link(&self, link: &HistoryLink) -> Result<(), AdministratorError> {
        let (parents, found) = item(&link.path)?;
        verified_link(link, &found)?;
        let path = parents.resolved_path(&link.path)?;
        if (self.reach)(ProtectedChange::Remove { item: &link.path }) {
            let removal = ProtectedRemoval {
                path,
                file: Arc::new(found),
                checked: None,
            };
            let answers = self.side.remove_files(vec![removal], &Arc::default());
            let answer = outcome(answers.into_iter().next());
            // It may be gone without its answer.
            if answer.is_err() && !went(&link.path)? {
                answer?;
            }
        } else {
            drop(found);
            platform().remove_link(parents.directory(), &path, &mut |current| {
                verified_link(link, current)
            })?;
        }
        Ok(())
    }

    /// Removes a folder the operation created, unless it took something since.
    fn remove_folder(
        &self,
        folder: &Path,
        proof: &HistoryDirectoryIdentity,
    ) -> Result<(), AdministratorError> {
        if missing(folder)? {
            return Ok(());
        }
        let known = proof.snapshot();
        still(folder, known.ok_or_else(|| changed(folder))?)?;
        if (self.reach)(ProtectedChange::Remove { item: folder }) {
            let (parents, _held) = item(folder)?;
            return match self
                .side
                .remove_empty_folder(&parents.resolved_path(folder)?)
            {
                Err(AdministratorError::Failed(error))
                    if error.kind() == ErrorKind::DirectoryNotEmpty =>
                {
                    Ok(())
                }
                removed => removed,
            };
        }
        let mut directories = Directories::prepare(&[], &[folder.to_path_buf()])?;
        directories.verify_history_identity(folder, proof)?;
        if matches!(directories.remove(folder)?, Removal::NotEmpty) {
            log::info!("{} took something since: it stays", folder.display());
        }
        Ok(())
    }

    /// The attributes of the folders put back, once full, deepest first.
    fn dress(&self, folders: &[(PathBuf, HistoryDirectoryIdentity)], details: &TransactionDetails) {
        let recorded = RecordedDirectories::sources(details);
        for (folder, _) in folders.iter().rev() {
            let Some(source) = recorded.get(folder) else {
                continue;
            };
            let holder = folder.parent().unwrap_or(folder);
            let given = if (self.reach)(ProtectedChange::AddFolder { folder: holder }) {
                self.side.restore_folder(folder, source)
            } else {
                Directories::prepare(std::slice::from_ref(folder), &[])
                    .and_then(|mut directories| {
                        let directory = directories.directory(folder)?;
                        platform().restore_directory_attributes(directory, source)
                    })
                    .map_err(AdministratorError::from)
            };
            if let Err(error) = given {
                log::warn!("Attributes not kept for {}: {error}", folder.display());
            }
        }
    }
}

fn text(path: &Path) -> String {
    encode(path)
}
