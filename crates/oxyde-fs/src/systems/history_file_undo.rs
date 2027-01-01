//! Reversible Copy/Move Undo effects, retained until every filesystem phase succeeds.
use super::history_move::Proof;
use super::path_parents::HeldParents;
use crate::models::content::FileStamp;
use crate::models::transaction::{HistoryDirectoryIdentity, HistoryFileIdentity, HistoryLink};
use crate::models::{CommandError, TransactionDetails};
use crate::platform::platform;
use crate::utils::path_security::literal;
use crate::utils::path_text::{decode, encode};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{self, ErrorKind};
use std::path::{Path, PathBuf};

mod outputs;
use outputs::{still_doubled, verified_file, verified_outputs};

trait UndoIo {
    /// Returns the proof the file has at `to`, where `identity` follows it.
    fn move_file(
        &self,
        from: &Path,
        to: &Path,
        proof: &Proof,
        parents: (&HeldParents, &HeldParents),
        identity: &mut Option<HistoryFileIdentity>,
        journal_identity: Option<&crate::models::transaction::HistoryMoveIdentity>,
    ) -> io::Result<Proof>;
    fn before_create_dir(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }
    fn before_remove_dir(&self, _path: &Path) -> io::Result<()> {
        Ok(())
    }
}
struct NativeIo;
impl UndoIo for NativeIo {
    fn move_file(
        &self,
        from: &Path,
        to: &Path,
        proof: &Proof,
        parents: (&HeldParents, &HeldParents),
        identity: &mut Option<HistoryFileIdentity>,
        journal_identity: Option<&crate::models::transaction::HistoryMoveIdentity>,
    ) -> io::Result<Proof> {
        if let Some(identity) = journal_identity {
            let expected = match proof {
                Proof::Unread => None,
                Proof::Hash(expected) => Some(expected.as_str()),
                Proof::Stamp(_) => {
                    return Err(super::history_move::move_identity_failure(from, false))
                }
            };
            super::history_move::move_file_with_journal_identity(
                from, to, expected, identity, parents.0, parents.1,
            )
            .map(|hash| {
                if hash.is_empty() {
                    Proof::Unread
                } else {
                    Proof::Hash(hash)
                }
            })
        } else if let Some(identity) = identity {
            super::history_move::move_file_with_identity(
                from, to, proof, identity, parents.0, parents.1,
            )
        } else {
            Err(super::history_move::move_identity_failure(from, false))
        }
    }
}

struct FileMove {
    identity: Option<HistoryFileIdentity>,
    journal_identity: Option<crate::models::transaction::HistoryMoveIdentity>,
    from: PathBuf,
    to: PathBuf,
    proof: Proof,
}
struct Plan {
    directory_identities: HashMap<PathBuf, HistoryDirectoryIdentity>,
    identities: HashMap<PathBuf, HistoryFileIdentity>,
    files: Vec<FileMove>,
    discard: Vec<(PathBuf, Proof)>,
    links: Vec<HistoryLink>,
    moved_links: Vec<HistoryLink>,
    left_links: Vec<HistoryLink>,
    source_dirs: Vec<PathBuf>,
    remove_dirs: Vec<PathBuf>,
    source_attributes: super::history_directory_attributes::RecordedDirectories,
}
/// Accept only the created link itself, still pointing where it was copied to point.
pub(super) fn verified_link(link: &HistoryLink, current: &fs::File) -> io::Result<()> {
    let identity = link.identity.snapshot().ok_or_else(|| {
        io::Error::other(crate::models::error::HistoryIdentityFailure {
            issue: crate::models::error::HistoryIdentityIssue::Unverified,
            path: link.path.to_string_lossy().into_owned(),
        })
    })?;
    let metadata = current.metadata()?;
    match platform().source_link_target(current, &metadata) {
        Some(Ok(target)) if target == link.target && identity.matches(current)? => Ok(()),
        Some(Err(error)) => Err(error),
        _ => Err(super::file_copy::identity_changed(&link.path)),
    }
}
/// Refuses to undo the last item that holds what was moved, its source replaced or changed.
pub(super) fn last_copy(copy: &Path) -> io::Error {
    io::Error::other(crate::models::error::HistoryCopyFailure {
        issue: crate::models::error::HistoryCopyIssue::OnlyCopy,
        path: copy.to_string_lossy().into_owned(),
    })
}
/// A link that a move left beside its source goes only if the source still is that link.
pub(super) fn link_doubled(link: &HistoryLink) -> io::Result<()> {
    let parents = HeldParents::new(&link.source)?;
    let source = parents.resolved_path(&link.source)?;
    let source = platform().track_source_item(parents.directory(), &source)?;
    match platform().source_link_target(&source, &source.metadata()?) {
        Some(Err(error)) => Err(error),
        Some(Ok(target)) if target == link.target => Ok(()),
        _ => Err(last_copy(&link.path)),
    }
}
impl Plan {
    fn copy(details: &TransactionDetails) -> io::Result<Self> {
        let (Some(created), Some(created_dirs), Some(hashes)) = (
            &details.created_files,
            &details.created_dirs,
            &details.copied_file_hashes,
        ) else {
            return Err(io::Error::other(
                "This copy predates the effect journal and cannot be undone safely",
            ));
        };
        if details
            .overwritten_files
            .as_ref()
            .is_some_and(|files| !files.is_empty())
        {
            return Err(io::Error::other(
                "This copy overwrote existing files and cannot be undone",
            ));
        }
        let directory_identities: HashMap<_, _> = details
            .copied_directory_identities
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|(path, identity)| (decode(path), identity.clone()))
            .collect();
        for path in created_dirs.iter().map(|path| decode(path)) {
            if directory_identities
                .get(&path)
                .and_then(HistoryDirectoryIdentity::snapshot)
                .is_none()
            {
                return Err(io::Error::other(
                    crate::models::error::HistoryIdentityFailure {
                        issue: crate::models::error::HistoryIdentityIssue::Unverified,
                        path: path.to_string_lossy().into_owned(),
                    },
                ));
            }
        }
        let hashes: HashMap<_, _> = hashes
            .iter()
            .map(|(path, hash)| (decode(path), hash))
            .collect();
        let identities: HashMap<_, _> = details
            .copied_file_identities
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|(path, identity)| (decode(path), *identity))
            .collect();
        for path in created.iter().map(|path| decode(path)) {
            let identity = identities.get(&path).ok_or_else(|| {
                io::Error::other(crate::models::error::HistoryIdentityFailure {
                    issue: crate::models::error::HistoryIdentityIssue::Unverified,
                    path: path.to_string_lossy().into_owned(),
                })
            })?;
            let parents = HeldParents::new(&path)?;
            let file = crate::platform::platform()
                .open_archive_source(&parents.resolved_path(&path)?, false)?;
            if !identity.matches(&file)? {
                return Err(super::file_copy::identity_changed(&path));
            }
        }
        let links = details.created_links.clone().unwrap_or_default();
        for link in &links {
            let parents = HeldParents::new(&link.path)?;
            let current = platform().track_source_item(parents.directory(), &link.path)?;
            verified_link(link, &current)?;
        }
        Ok(Self {
            directory_identities,
            identities,
            files: vec![],
            source_dirs: vec![],
            discard: verified_outputs(created, &hashes, details, &HashSet::new())?,
            links,
            moved_links: vec![],
            left_links: vec![],
            remove_dirs: sorted_directories(created_dirs),
            source_attributes: Default::default(),
        })
    }
    fn new(details: &TransactionDetails) -> io::Result<Self> {
        let (Some(moved), Some(created), Some(created_dirs), Some(moved_dirs), Some(hashes)) = (
            &details.moved_files,
            &details.created_files,
            &details.created_dirs,
            &details.moved_dirs,
            &details.copied_file_hashes,
        ) else {
            return Err(io::Error::other(
                "This move predates the effect journal and cannot be undone safely",
            ));
        };
        for backup in details
            .trash_metadata_backups
            .as_deref()
            .unwrap_or_default()
        {
            verified_file(&decode(backup), None)?;
        }
        let hashes: HashMap<_, _> = hashes
            .iter()
            .map(|(path, hash)| (decode(path), hash))
            .collect();
        let mut files = Vec::new();
        let move_identities: HashMap<_, _> = details
            .moved_file_identities
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|(path, identity)| (decode(path), identity.clone()))
            .collect();
        let mut moved_targets = HashSet::new();
        // A copy whose source could not be removed, and is gone since, holds the only content
        // left: it goes back like a moved file.
        let returned = only_copies(details, moved, created)?;
        for (original, destination) in moved.iter().chain(&returned).rev() {
            let original = decode(original);
            let destination = decode(destination);
            match fs::symlink_metadata(literal(&original)) {
                Ok(_) => {
                    return Err(io::Error::new(
                        ErrorKind::AlreadyExists,
                        format!(
                            "Cannot undo move; original path exists: {}",
                            original.display()
                        ),
                    ));
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            // A native rename records identity, but no copied-content hash, and neither does
            // a copy that shared its source's blocks. Moving that same object back must not
            // scan its contents.
            let proof = if let Some(expected) = hashes.get(&destination) {
                Proof::Hash(verified_file(&destination, Some(expected))?)
            } else {
                Proof::Unread
            };
            // Recovery sidecars obey the same proof as user files.
            let identity = move_identities
                .get(&destination)
                .ok_or_else(|| super::history_move::move_identity_failure(&destination, false))?;
            let parents = HeldParents::new(&destination)?;
            let file = parents.open_file(&destination)?;
            if !identity
                .snapshot()
                .ok_or_else(|| super::history_move::move_identity_failure(&destination, false))?
                .matches(&file)?
            {
                return Err(super::history_move::move_identity_failure(
                    &destination,
                    true,
                ));
            }
            moved_targets.insert(destination.clone());
            files.push(FileMove {
                identity: None,
                journal_identity: Some(identity.clone()),
                from: destination,
                to: original,
                proof,
            });
        }
        let mut moved_links = details.moved_links.clone().unwrap_or_default();
        let mut links = Vec::new();
        for link in details.created_links.iter().flatten() {
            if missing(&link.source)? {
                moved_links.push(link.clone());
                continue;
            }
            let parents = HeldParents::new(&link.path)?;
            let current = platform().track_source_item(parents.directory(), &link.path)?;
            verified_link(link, &current)?;
            link_doubled(link)?;
            links.push(link.clone());
        }
        for link in moved_links.iter().rev() {
            match fs::symlink_metadata(literal(&link.source)) {
                Ok(_) => {
                    return Err(io::Error::new(
                        ErrorKind::AlreadyExists,
                        format!(
                            "Cannot undo move; original path exists: {}",
                            link.source.display()
                        ),
                    ));
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            let parents = HeldParents::new(&link.path)?;
            verified_link(
                link,
                &platform().track_source_item(parents.directory(), &link.path)?,
            )?;
        }
        let discard = verified_outputs(created, &hashes, details, &moved_targets)?;
        still_doubled(&discard, &hashes, details)?;
        let identities: HashMap<_, _> = details
            .copied_file_identities
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|(path, identity)| (decode(path), *identity))
            .collect();
        // A published copy whose source could not be removed is still user data.
        // Verify every such output before the first completed file is moved back.
        for (path, _) in &discard {
            let identity = identities
                .get(path)
                .ok_or_else(|| super::history_move::move_identity_failure(path, false))?;
            let parents = HeldParents::new(path)?;
            let file = parents.open_file(path)?;
            if !identity.matches(&file)? {
                return Err(super::history_move::move_identity_failure(path, true));
            }
        }
        let mut source_dirs: Vec<_> = moved_dirs
            .iter()
            .map(|(source, _)| decode(source))
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        source_dirs.sort_by_key(|path| path.components().count());
        let remove_dirs = sorted_directories(created_dirs);
        let mut directory_identities: HashMap<_, _> = details
            .copied_directory_identities
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|(path, identity)| (decode(path), identity.clone()))
            .collect();
        for path in &remove_dirs {
            if directory_identities
                .get(path)
                .and_then(HistoryDirectoryIdentity::snapshot)
                .is_none()
            {
                return Err(super::history_move::move_identity_failure(path, false));
            }
        }
        let restored: HashMap<_, _> = details
            .moved_directory_identities
            .as_deref()
            .unwrap_or_default()
            .iter()
            .map(|(path, identity)| (decode(path), identity.clone()))
            .collect();
        for path in &source_dirs {
            let proof = restored
                .get(path)
                .ok_or_else(|| super::history_move::move_identity_failure(path, false))?;
            // The initial source was removed. A later Redo may keep our restored
            // directory if independent children arrive; accept only that same object.
            match fs::symlink_metadata(literal(path)) {
                Ok(_) => {
                    let snapshot = proof
                        .snapshot()
                        .ok_or_else(|| super::history_move::move_identity_failure(path, true))?;
                    let parents = HeldParents::new(path)?;
                    let directory =
                        platform().track_operation_directory(parents.directory(), path)?;
                    if !snapshot.matches(&directory)? {
                        return Err(super::history_move::move_identity_failure(path, true));
                    }
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {}
                Err(error) => return Err(error),
            }
            directory_identities.insert(path.clone(), proof.clone());
        }
        Ok(Self {
            directory_identities,
            identities,
            files,
            discard,
            links,
            moved_links,
            left_links: details.left_links.clone(),
            source_dirs,
            remove_dirs,
            source_attributes: super::history_directory_attributes::RecordedDirectories::sources(
                details,
            ),
        })
    }
}
pub(crate) fn missing(path: &Path) -> io::Result<bool> {
    match fs::symlink_metadata(literal(path)) {
        Ok(_) => Ok(false),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(true),
        Err(error) => Err(error),
    }
}
/// The sources, now missing, and the copies a move left beside them.
pub(super) fn only_copies(
    details: &TransactionDetails,
    moved: &[(String, String)],
    created: &[String],
) -> io::Result<Vec<(String, String)>> {
    let gone: HashSet<&str> = moved.iter().map(|(_, copy)| copy.as_str()).collect();
    let created: HashSet<&str> = created.iter().map(String::as_str).collect();
    let mut only = Vec::new();
    for (source, copy) in details.copied_files.iter().flatten() {
        let beside = created.contains(copy.as_str()) && !gone.contains(copy.as_str());
        if beside && missing(&decode(source))? {
            only.push((source.clone(), copy.clone()));
        }
    }
    Ok(only)
}
pub(super) fn sorted_directories(paths: &[String]) -> Vec<PathBuf> {
    let mut paths: Vec<_> = paths
        .iter()
        .map(|path| decode(path))
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    paths.sort_by_key(|path| std::cmp::Reverse(path.components().count()));
    paths
}

enum Effect {
    Move(FileMove),
    RemovedLink(HistoryLink),
    /// The link moved back from `path` to `source`.
    RestoredLink(HistoryLink),
    CreatedDir(PathBuf),
    RemovedDir {
        path: PathBuf,
        permissions: fs::Permissions,
        hidden: bool,
    },
}
#[derive(Default)]
struct Journal {
    directory_identities: HashMap<PathBuf, HistoryDirectoryIdentity>,
    effects: Vec<Effect>,
    staging: Vec<(PathBuf, fs::File)>,
    /// The staging folder of each parent and the outputs it holds.
    staged_in: HashMap<PathBuf, (PathBuf, usize)>,
    directories: super::history_directories::Directories,
    discarded: Vec<(PathBuf, Proof, Option<HistoryFileIdentity>)>,
    finished: bool,
    recovery_locations: Vec<PathBuf>,
}
impl Journal {
    fn ensure_dir(&mut self, ops: &impl UndoIo, path: &Path) -> io::Result<()> {
        let mut missing = Vec::new();
        let mut current = path;
        loop {
            match self.directories.directory(current) {
                Ok(_) => {
                    if let Some(expected) = self.directory_identities.get(current) {
                        self.directories
                            .verify_history_identity(current, expected)?;
                    }
                    break;
                }
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    missing.push(current.to_path_buf());
                    current = current.parent().ok_or_else(|| {
                        io::Error::new(ErrorKind::NotFound, "Filesystem root is unavailable")
                    })?;
                }
                Err(error) => return Err(error),
            }
        }
        for path in missing.into_iter().rev() {
            ops.before_create_dir(&path)?;
            self.directories.create(&path, false)?;
            self.effects.push(Effect::CreatedDir(path.clone()));
            if let Some(expected) = self.directory_identities.get(&path) {
                expected.refresh_from_file(self.directories.directory(&path)?)?;
            }
        }
        Ok(())
    }
    /// Returns the proof and the identity the file has at its destination.
    fn transfer(
        &mut self,
        ops: &impl UndoIo,
        mut effect: FileMove,
    ) -> io::Result<(Proof, Option<HistoryFileIdentity>)> {
        let source = self.directories.file_parents(&effect.from)?;
        let destination = self.directories.file_parents(&effect.to)?;
        effect.proof = ops.move_file(
            &effect.from,
            &effect.to,
            &effect.proof,
            (&source, &destination),
            &mut effect.identity,
            effect.journal_identity.as_ref(),
        )?;
        let moved = (effect.proof.clone(), effect.identity);
        self.effects.push(Effect::Move(effect));
        Ok(moved)
    }
    fn stage(
        &mut self,
        ops: &impl UndoIo,
        path: PathBuf,
        proof: Proof,
        parent: PathBuf,
        identity: Option<HistoryFileIdentity>,
    ) -> io::Result<()> {
        // The outputs of one folder share its staging folder: one each held two
        // descriptors per output, 100 000 for the undo of a 50 000-file copy (M58).
        let saved = match self.staged_in.get_mut(&parent) {
            Some((directory, count)) => {
                *count += 1;
                directory.join(format!("output-{count}"))
            }
            None => {
                // Once it can contain user data, this directory must not be recursively
                // deleted by RAII: a failed rollback retains it for recovery.
                let directory = parent.join(format!(".oxyde-undo-{}", uuid::Uuid::new_v4()));
                let pin = self.directories.stage(&directory)?;
                self.staging.push((directory.clone(), pin));
                let saved = directory.join("output");
                self.staged_in.insert(parent, (directory, 0));
                saved
            }
        };
        let (proof, identity) = self.transfer(
            ops,
            FileMove {
                identity,
                journal_identity: None,
                from: path,
                to: saved.clone(),
                proof,
            },
        )?;
        // A path identity named the output before staging, not its staged name: the
        // content hash alone then confirms the file before its removal.
        let identity = identity.filter(|identity| !identity.follows_path());
        self.discarded.push((saved, proof, identity));
        Ok(())
    }
    fn restore_link(&mut self, ops: &impl UndoIo, link: HistoryLink) -> io::Result<()> {
        if let Some(parent) = link.source.parent() {
            self.ensure_dir(ops, parent)?;
        }
        let from = self.directories.file_parents(&link.path)?;
        let to = self.directories.file_parents(&link.source)?;
        let restored = super::link_moves::move_link(
            from.directory(),
            &link.path,
            to.directory(),
            &link.source,
            &link.target,
            false,
            &mut |current| verified_link(&link, current),
        )?;
        link.identity.refresh_from_file(&restored)?;
        self.effects.push(Effect::RestoredLink(link));
        Ok(())
    }
    fn remove_link(&mut self, link: HistoryLink) -> io::Result<()> {
        let parents = self.directories.file_parents(&link.path)?;
        platform().remove_link(parents.directory(), &link.path, &mut |current| {
            verified_link(&link, current)
        })?;
        self.effects.push(Effect::RemovedLink(link));
        Ok(())
    }
    fn remove_dir(&mut self, ops: &impl UndoIo, path: &Path) -> io::Result<()> {
        let Some(metadata) = self.directories.metadata(path)? else {
            return Ok(());
        };
        ops.before_remove_dir(path)?;
        if let Some(expected) = self.directory_identities.get(path) {
            self.directories.verify_history_identity(path, expected)?;
        }
        if matches!(
            self.directories.remove(path)?,
            super::history_directories::Removal::Deleted
        ) {
            self.effects.push(Effect::RemovedDir {
                path: path.to_path_buf(),
                permissions: metadata.permissions(),
                hidden: platform().file_attributes(&metadata, "").0,
            });
        }
        Ok(())
    }
    fn clean_empty_staging(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        for (path, pin) in self.staging.drain(..) {
            if let Err(error) = self.directories.clean_stage(&path, pin) {
                if error.kind() != ErrorKind::NotFound {
                    self.recovery_locations.push(
                        self.directories
                            .resolved(&path)
                            .unwrap_or_else(|_| path.clone()),
                    );
                    errors.push(format!("staging retained at {}: {error}", path.display()));
                }
            }
        }
        errors
    }
    fn rollback(&mut self) -> Vec<String> {
        let mut errors = Vec::new();
        let mut blocked_parents: Vec<PathBuf> = Vec::new();
        while let Some(effect) = self.effects.pop() {
            let (path, result) = match effect {
                Effect::Move(mut effect) => {
                    let result = (|| {
                        if blocked_parents
                            .iter()
                            .any(|parent| effect.from.starts_with(parent))
                        {
                            return Err(io::Error::other(
                                "Undo parent could not be restored; file retained for recovery",
                            ));
                        }
                        let source = self.directories.file_parents(&effect.to)?;
                        let destination = self.directories.file_parents(&effect.from)?;
                        NativeIo
                            .move_file(
                                &effect.to,
                                &effect.from,
                                &effect.proof,
                                (&source, &destination),
                                &mut effect.identity,
                                effect.journal_identity.as_ref(),
                            )
                            .map(|_| ())
                    })();
                    (effect.to, result)
                }
                Effect::RemovedLink(link) => {
                    let result = self
                        .directories
                        .file_parents(&link.path)
                        .and_then(|parents| {
                            let created = platform().create_link(
                                parents.directory(),
                                &link.path,
                                &link.target,
                                false,
                            )?;
                            link.identity.refresh_from_file(&created)
                        });
                    (link.path, result)
                }
                Effect::RestoredLink(link) => {
                    let result = (|| {
                        let from = self.directories.file_parents(&link.source)?;
                        let to = self.directories.file_parents(&link.path)?;
                        let moved = super::link_moves::move_link(
                            from.directory(),
                            &link.source,
                            to.directory(),
                            &link.path,
                            &link.target,
                            false,
                            &mut |current| verified_link(&link, current),
                        )?;
                        link.identity.refresh_from_file(&moved)
                    })();
                    (link.source, result)
                }
                Effect::CreatedDir(path) => {
                    let result = self.directories.remove(&path).and_then(|removed| {
                        if matches!(removed, super::history_directories::Removal::NotEmpty) {
                            Err(io::Error::other(
                                "Created journal directory could not be removed",
                            ))
                        } else {
                            Ok(())
                        }
                    });
                    (path, result)
                }
                Effect::RemovedDir {
                    path,
                    permissions,
                    hidden,
                } => {
                    let result = (|| {
                        if blocked_parents
                            .iter()
                            .any(|parent| path.starts_with(parent))
                        {
                            return Err(io::Error::other(
                                "Undo ancestor could not be restored; replacement preserved",
                            ));
                        }
                        let directory = self.directories.create(&path, hidden)?;
                        if let Some(expected) = self.directory_identities.get(&path) {
                            expected.refresh_from_file(directory)?;
                        }
                        platform().restore_journal_directory(directory, &path, permissions, hidden)
                    })();
                    if result.is_err() {
                        blocked_parents.push(path.clone());
                    }
                    (path, result)
                }
            };
            if let Err(error) = result {
                self.recovery_locations.push(
                    self.directories
                        .resolved(&path)
                        .unwrap_or_else(|_| path.clone()),
                );
                errors.push(format!("{}: {error}", path.display()));
            }
        }
        errors.extend(self.clean_empty_staging());
        self.finished = true;
        errors
    }
    /// Ends a completed undo and returns the staged outputs it could not remove.
    fn commit(&mut self) -> Vec<PathBuf> {
        self.finished = true;
        self.effects.clear();
        let mut retained = Vec::new();
        for (path, expected, identity) in self.discarded.drain(..) {
            let result = self.directories.file_parents(&path).and_then(|parents| {
                super::file_copy::remove_verified_output_checked(
                    &path, &expected, &parents, identity,
                )
            });
            if let Err(error) = result {
                log::warn!(
                    "Undo completed; staged output retained at {}: {error}",
                    path.display()
                );
                retained.push(self.directories.resolved(&path).unwrap_or(path));
            }
        }
        for error in self.clean_empty_staging() {
            log::warn!("Undo completed; {error}");
        }
        retained
    }
}
impl Drop for Journal {
    fn drop(&mut self) {
        if !self.finished {
            for error in self.rollback() {
                log::error!("Undo file effects unwind rollback: {error}");
            }
        }
    }
}
/// Undoes a move; returns the staged outputs left behind after it completed.
pub(crate) fn undo(details: &mut TransactionDetails) -> Result<Vec<PathBuf>, CommandError> {
    // Refused where an administrator is needed, who is then asked for. First: it takes room.
    for left in &details.undo_left {
        left.discard_as_user()?;
    }
    details.undo_left.clear();
    super::history_room::check(details, true)?;
    let returned = returned_unread(details)?;
    let retained = undo_with(&NativeIo, details).map_err(|error| {
        match CommandError::from(error) {
            // Partial Move outputs use Copy's fixed-identity staging primitive,
            // while their user-facing explanation still concerns the move.
            CommandError::HistoryIdentity(failure) => {
                CommandError::HistoryMove(crate::models::error::HistoryMoveFailure {
                    issue: match failure.issue {
                        crate::models::error::HistoryIdentityIssue::Changed => {
                            crate::models::error::HistoryMoveIssue::Changed
                        }
                        crate::models::error::HistoryIdentityIssue::Unverified => {
                            crate::models::error::HistoryMoveIssue::Unverified
                        }
                    },
                    detail: failure.path,
                })
            }
            other => other,
        }
    })?;
    follow_returned(details, &returned);
    Ok(retained)
}
/// The copies put back that no hash proves: Redo copies them again.
fn returned_unread(details: &TransactionDetails) -> io::Result<HashSet<String>> {
    let (Some(moved), Some(created)) = (&details.moved_files, &details.created_files) else {
        return Ok(HashSet::new());
    };
    if details.shared_copies.iter().flatten().next().is_none() {
        return Ok(HashSet::new());
    }
    let only = only_copies(details, moved, created)?;
    Ok(only.into_iter().map(|(_, copy)| copy).collect())
}
/// A copy put back is now the source that Redo expects, in the state Undo left it.
fn follow_returned(details: &mut TransactionDetails, returned: &HashSet<String>) {
    if returned.is_empty() {
        return;
    }
    let moved = details.moved_file_identities.iter().flatten();
    let identities: HashMap<&str, _> = moved
        .filter(|(copy, _)| returned.contains(copy))
        .map(|(copy, identity)| (copy.as_str(), identity))
        .collect();
    for copy in details.shared_copies.iter_mut().flatten() {
        let Some(identity) = identities.get(&*encode(&copy.path)) else {
            continue;
        };
        let stamp = HeldParents::new(&copy.source)
            .and_then(|parents| parents.open_file(&copy.source))
            .and_then(|file| match identity.snapshot() {
                Some(identity) if identity.matches(&file)? => FileStamp::of(&file),
                _ => Ok(None),
            });
        match stamp {
            Ok(Some(stamp)) => copy.content.source = stamp,
            // Redo refuses it, as any source it cannot recognize.
            unknown => log::warn!("Undone file not recognized for Redo: {unknown:?}"),
        }
    }
}
/// Undoes a copy; returns the staged outputs left behind after it completed.
pub(crate) fn undo_copy(details: &TransactionDetails) -> Result<Vec<PathBuf>, CommandError> {
    apply_plan(&NativeIo, Plan::copy(details)?).map_err(CommandError::from)
}
fn undo_with(ops: &impl UndoIo, details: &TransactionDetails) -> io::Result<Vec<PathBuf>> {
    let started = std::time::Instant::now();
    // Counts alone: the paths of a large move would fill the session log.
    log::info!(
        "Move undo journal: moved={}; created={}; source_dirs={}",
        details.moved_files.as_ref().map_or(0, Vec::len),
        details.created_files.as_ref().map_or(0, Vec::len),
        details.moved_dirs.as_ref().map_or(0, Vec::len)
    );
    let result = Plan::new(details).and_then(|plan| {
        let renamed = super::history_renamed_dirs::apply(details, false)?;
        apply_plan(ops, plan).map_err(|error| renamed.revert(error))
    });
    match &result {
        Ok(_) => log::info!("Move undo completed in {:?}", started.elapsed()),
        Err(error) => log::warn!("Move undo failed in {:?}: {error}", started.elapsed()),
    }
    result
}
fn apply_plan(ops: &impl UndoIo, plan: Plan) -> io::Result<Vec<PathBuf>> {
    let mut paths = plan.source_dirs.clone();
    paths.extend(
        plan.files
            .iter()
            .filter_map(|effect| effect.to.parent().map(Path::to_path_buf)),
    );
    paths.extend(
        plan.files
            .iter()
            .filter_map(|effect| effect.from.parent().map(Path::to_path_buf)),
    );
    let removed: HashSet<&Path> = plan.remove_dirs.iter().map(PathBuf::as_path).collect();
    let staged_in = plan
        .discard
        .iter()
        .map(|(path, _)| staging_parent(path, &removed).map(Path::to_path_buf))
        .collect::<io::Result<Vec<_>>>()?;
    paths.extend(staged_in.iter().cloned());
    paths.extend(
        plan.links
            .iter()
            .chain(&plan.moved_links)
            .filter_map(|link| link.path.parent().map(Path::to_path_buf)),
    );
    paths.extend(
        plan.moved_links
            .iter()
            .filter_map(|link| link.source.parent().map(Path::to_path_buf)),
    );
    let mut directories =
        super::history_directories::Directories::prepare(&paths, &plan.remove_dirs)?;
    for path in &plan.source_dirs {
        match directories.directory(path) {
            Ok(_) => {
                let expected = &plan.directory_identities[path];
                if expected.snapshot().is_none() {
                    return Err(super::history_move::move_identity_failure(path, true));
                }
                directories.verify_history_identity(path, expected)?;
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
    }
    for path in &plan.remove_dirs {
        if let Some(expected) = plan.directory_identities.get(path) {
            directories.verify_history_identity(path, expected)?;
        }
    }
    let mut journal = Journal::default();
    journal.directories = directories;
    journal.directory_identities = plan.directory_identities;
    let result = (|| {
        for effect in plan.files {
            if let Some(parent) = effect.to.parent() {
                journal.ensure_dir(ops, parent)?;
            }
            journal.transfer(ops, effect)?;
        }
        for link in plan.moved_links.into_iter().rev() {
            journal.restore_link(ops, link)?;
        }
        for directory in plan.source_dirs {
            journal.ensure_dir(ops, &directory)?;
        }
        for ((path, proof), parent) in plan.discard.into_iter().zip(staged_in) {
            let identity = plan.identities.get(&path).copied();
            journal.stage(ops, path, proof, parent, identity)?;
        }
        for link in plan.links {
            journal.remove_link(link)?;
        }
        for directory in plan.remove_dirs {
            journal.remove_dir(ops, &directory)?;
        }
        // Nothing fails any more, and the folders are given their attributes last.
        super::history_links::put_back(&plan.left_links, &mut |link| {
            journal.directories.file_parents(link)
        });
        let recreated: Vec<_> = journal
            .effects
            .iter()
            .filter_map(|effect| match effect {
                Effect::CreatedDir(path) => Some(path.clone()),
                _ => None,
            })
            .collect();
        plan.source_attributes
            .apply(&mut journal.directories, &recreated);
        Ok::<_, io::Error>(())
    })();
    if let Err(error) = result {
        let errors = journal.rollback();
        return if errors.is_empty() {
            Err(error)
        } else {
            journal.recovery_locations.sort();
            journal.recovery_locations.dedup();
            let locations = journal
                .recovery_locations
                .iter()
                .map(|path| path.to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join("\n");
            let technical_detail = format!("{error}; rollback incomplete: {}", errors.join("; "));
            log::error!("Undo recovery incomplete: {technical_detail}");
            Err(io::Error::new(
                error.kind(),
                crate::models::error::HistoryUndoRecoveryFailure {
                    locations,
                    technical_detail,
                },
            ))
        };
    }
    Ok(journal.commit())
}

/// The nearest folder above `path` that is neither one of the `removed` ones nor below one.
fn staging_parent<'a>(path: &'a Path, removed: &HashSet<&Path>) -> io::Result<&'a Path> {
    let parent = path
        .parent()
        .ok_or_else(|| io::Error::other("Output has no parent"))?;
    let topmost = parent
        .ancestors()
        .filter(|folder| removed.contains(folder))
        .last();
    match topmost {
        None => Ok(parent),
        Some(folder) => folder
            .parent()
            .ok_or_else(|| io::Error::other("Cannot stage output outside removed directories")),
    }
}

#[cfg(test)]
#[path = "history_file_undo/tests/staging_parents.rs"]
mod staging_parents_tests;
#[cfg(test)]
#[path = "history_file_undo/tests/tests.rs"]
mod tests;
