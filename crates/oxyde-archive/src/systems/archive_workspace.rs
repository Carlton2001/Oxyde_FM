//! Temporary filesystem views used to edit archives without touching the original.
#[cfg(all(target_os = "windows", not(test)))]
#[path = "archive_workspace/native_commit.rs"]
mod native_commit;
#[path = "archive_workspace/published.rs"]
mod published;
#[cfg(test)]
use crate::commands::archive::extract_open_archive_with_budget;
#[cfg(test)]
use crate::commands::archive::{
    extract_iso_file_for_open, extract_seven_file_for_open, extract_tar_file_for_open,
    extract_zip_file_for_open,
};
use crate::models::CommandError;
#[cfg(not(test))]
use crate::systems::archive_links::LinkPolicy;
use crate::systems::archive_links::{Left, LeftMembers, ViewUse};
use crate::systems::archive_members::{HeldLinks, Kept, Records};
use crate::systems::file_ops::{FileOpType, FileOperation, FileOperationManager};
use crate::systems::kept_handles::HandleRoom;
use crate::systems::output_durability::Durability;
use crate::utils::archive::{resolve_virtual_path, ArchiveFormat};
use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
use published::{Published, Written};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex, MutexGuard, Weak};

type MutationMutex = Arc<Mutex<()>>;

/// What the rebuild of an archive takes over from the transfer that asks for it.
#[derive(Default)]
pub(crate) struct Rebuild<'a> {
    /// The copies of a move, by path, read through the handles it holds.
    pub outputs: HashMap<PathBuf, &'a std::fs::File>,
    /// Handles set aside for the rebuild before anything was published.
    pub room: Arc<HandleRoom>,
    /// What left the archives, which has to be there still when they lose it.
    pub moves: Option<&'a super::archive_move_sources::ArchiveMoveSources>,
}
impl Rebuild<'_> {
    /// A rebuild may have waited for hours: checked right before an archive is replaced.
    fn verify(&self) -> std::io::Result<()> {
        self.moves.map_or(Ok(()), |moves| moves.moved_out())
    }
    pub fn counted() -> Self {
        Self {
            room: Arc::new(HandleRoom::counted()),
            ..Self::default()
        }
    }
}
/// Returns each archive as published, in the order of `archives`.
pub(crate) fn commit_group(
    workspaces: &ArchiveWorkspaces,
    archives: &[PathBuf],
    op: &Arc<Mutex<FileOperation>>,
    rebuild: &Rebuild<'_>,
) -> Result<Vec<Published>, String> {
    let published = publish_group(workspaces, archives, op, rebuild);
    // Rolled back or not, each archive is read again.
    for archive in archives {
        super::archive_index::forget(&workspaces.0[archive].archive);
    }
    published
}

fn publish_group(
    workspaces: &ArchiveWorkspaces,
    archives: &[PathBuf],
    op: &Arc<Mutex<FileOperation>>,
    rebuild: &Rebuild<'_>,
) -> Result<Vec<Published>, String> {
    #[cfg(all(target_os = "windows", not(test)))]
    {
        let mut prepared = archives
            .iter()
            .map(|archive| workspaces.0[archive].prepare_native(op, rebuild))
            .collect::<Result<Vec<_>, _>>()?;
        rebuild.verify().map_err(|error| error.to_string())?;
        native_commit::publish_all(&mut prepared, op)
    }
    #[cfg(any(not(target_os = "windows"), test))]
    {
        let mut published: Vec<Published> = Vec::new();
        for archive in archives {
            let mut next = workspaces.0[archive].commit_with(op, rebuild, &mut published)?;
            if archives.len() > 1 {
                next.hold();
            }
            published.push(next);
        }
        Ok(published)
    }
}
#[cfg(any(not(target_os = "windows"), test))]
type WorkspaceDirectory = tempfile::TempDir;
#[cfg(all(target_os = "windows", not(test)))]
struct WorkspaceDirectory {
    path: PathBuf,
    owner: Arc<Mutex<super::archive_owned_tree::OwnedTree>>,
}
#[cfg(all(target_os = "windows", not(test)))]
impl WorkspaceDirectory {
    fn new(owner: super::archive_owned_tree::OwnedTree) -> Self {
        Self {
            path: owner.path().into(),
            owner: Arc::new(Mutex::new(owner)),
        }
    }
    fn path(&self) -> &Path {
        &self.path
    }
}
/// A workspace's owned tree as a copy reaches it, without keeping it alive.
#[cfg(all(target_os = "windows", not(test)))]
#[derive(Debug)]
struct ViewGuard(Weak<Mutex<super::archive_owned_tree::OwnedTree>>);
#[cfg(all(target_os = "windows", not(test)))]
impl crate::systems::file_ops::archives::ArchiveViewGuard for ViewGuard {
    fn set_aside(&self, count: usize) -> std::io::Result<()> {
        self.0
            .upgrade()
            .ok_or_else(|| std::io::Error::other("Archive ownership expired"))?
            .lock()
            .unwrap()
            .set_aside(count)
    }
    fn adopt_created(
        &self,
        path: &Path,
        file: &std::fs::File,
        directory: bool,
    ) -> std::io::Result<()> {
        let owner = self
            .0
            .upgrade()
            .ok_or_else(|| std::io::Error::other("Archive workspace ownership expired"))?;
        let mut tree = owner
            .lock()
            .map_err(|_| std::io::Error::other("Archive workspace ownership unavailable"))?;
        if directory {
            tree.adopt_created_directory(path, file)
        } else {
            tree.adopt_created_file(path, file)
        }
    }
    fn verify(&self, path: &Path, file: &std::fs::File) -> std::io::Result<()> {
        self.0
            .upgrade()
            .ok_or_else(|| std::io::Error::other("Archive ownership expired"))?
            .lock()
            .unwrap()
            .verify_owned(path, file)
    }
    fn remove_replacement(&self, path: &Path) -> std::io::Result<()> {
        self.0
            .upgrade()
            .ok_or_else(|| std::io::Error::other("Archive ownership expired"))?
            .lock()
            .unwrap()
            .remove_selected(path, &mut || Ok(()))
    }
}
static MUTATION_LOCKS: LazyLock<Mutex<HashMap<PathBuf, Weak<Mutex<()>>>>> =
    LazyLock::new(|| Mutex::new(HashMap::new()));

// Stable lock ordering protects transfers between archives without blocking unrelated archives.
pub(crate) fn mutation_locks(
    paths: impl IntoIterator<Item = PathBuf>,
) -> Result<Vec<MutationMutex>, String> {
    let mut paths = paths
        .into_iter()
        .map(std::fs::canonicalize)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|e| e.to_string())?;
    paths.sort();
    paths.dedup();
    let mut registry = MUTATION_LOCKS.lock().map_err(|e| e.to_string())?;
    registry.retain(|_, lock| lock.strong_count() > 0);
    Ok(paths
        .into_iter()
        .map(|path| {
            if let Some(lock) = registry.get(&path).and_then(Weak::upgrade) {
                lock
            } else {
                let lock = Arc::new(Mutex::new(()));
                registry.insert(path, Arc::downgrade(&lock));
                lock
            }
        })
        .collect())
}

pub(crate) fn lock_for_operation<'a>(
    lock: &'a MutationMutex,
    operation: &Arc<Mutex<FileOperation>>,
) -> Result<MutexGuard<'a, ()>, String> {
    loop {
        FileOperationManager::archive_checkpoint(operation)?;
        match lock.try_lock() {
            Ok(guard) => return Ok(guard),
            Err(std::sync::TryLockError::WouldBlock) => {
                std::thread::sleep(std::time::Duration::from_millis(20))
            }
            Err(error) => return Err(error.to_string()),
        }
    }
}

pub(crate) fn virtual_source(path: &Path) -> Option<(PathBuf, String)> {
    resolve_virtual_path(path).filter(|(_, inner)| !inner.is_empty())
}

pub(crate) fn virtual_destination(path: &Path) -> Option<(PathBuf, String)> {
    resolve_virtual_path(path)
}

pub(crate) fn writable(path: &Path) -> bool {
    ArchiveFormat::from_path(path).is_some_and(ArchiveFormat::writable)
}

/// Refuses to change an archive that Oxyde cannot rewrite, or that its user protects: as
/// Explorer and File Roller, it does not write into one marked read-only.
pub(crate) fn check_writable(path: &Path) -> Result<(), String> {
    if !writable(path) {
        return Err("This archive format is read-only".into());
    }
    let metadata = std::fs::metadata(path).map_err(|error| error.to_string())?;
    check_mark(&metadata)
}

fn check_mark(metadata: &std::fs::Metadata) -> Result<(), String> {
    if metadata.permissions().readonly() {
        return Err(crate::models::error::ARCHIVE_READ_ONLY.into());
    }
    Ok(())
}

pub(crate) struct ArchiveWorkspace {
    pub archive: PathBuf,
    /// The file itself, which `archive` may reach through a link outside Windows.
    #[cfg(any(not(target_os = "windows"), test))]
    real_archive: PathBuf,
    directory: WorkspaceDirectory,
    /// Its root as a transfer writes it.
    resolved_root: PathBuf,
    /// Folders decoded: each is held open while the archive is rebuilt.
    folders: usize,
    /// The members of the archive that the view does not hold.
    left: LeftMembers,
    /// Nothing proves what the view holds. Never so for one that its archive is rebuilt from.
    unverified: bool,
    held: Arc<HeldLinks>,
    records: Mutex<Records>,
    length: u64,
    modified: Option<std::time::SystemTime>,
    original_identity: crate::platform::FileIdentity,
    /// None for a view that its archive is never rebuilt from.
    original_hash: Option<blake3::Hash>,
    original_provenance: Option<Vec<u8>>,
    // Keep the original object's identity alive without blocking later edits.
    _original_file: std::fs::File,
    _parents: super::path_parents::HeldParents,
    #[cfg(all(target_os = "windows", not(test)))]
    rename: Mutex<Option<(PathBuf, PathBuf)>>,
}

impl ArchiveWorkspace {
    #[cfg(test)]
    pub fn open(archive: PathBuf) -> Result<Self, String> {
        Self::open_view(archive, Durability::default())
    }
    /// `durability`: what the caller does with the view's files ([`Durability`]).
    pub fn open_view(archive: PathBuf, durability: Durability) -> Result<Self, String> {
        Self::open_controlled(
            archive,
            &|| Ok(()),
            ArchiveLimits::WORKSPACE,
            None,
            durability,
            (ViewUse::Rebuilt, Arc::default()),
            None,
        )
    }
    /// The view its archive is rebuilt from.
    pub fn open_for_operation(
        archive: PathBuf,
        op: &Arc<Mutex<FileOperation>>,
        durability: Durability,
    ) -> Result<Self, String> {
        let links = (ViewUse::Rebuilt, Arc::default());
        Self::open_transferred(archive, op, durability, links, None)
    }
    /// `alone`: the only member wanted, an ordinary file as far as the index tells. Whatever
    /// goes wrong with it alone, the view of the whole archive decides, and tells.
    fn open_transferred(
        archive: PathBuf,
        op: &Arc<Mutex<FileOperation>>,
        durability: Durability,
        links: (ViewUse, Arc<HeldLinks>),
        alone: Option<&str>,
    ) -> Result<Self, String> {
        let alone = std::cell::Cell::new(alone);
        FileOperationManager::with_room(op, || {
            let open = |alone| {
                Self::open_controlled(
                    archive.clone(),
                    &|| FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other),
                    ArchiveLimits::WORKSPACE,
                    Some(op),
                    durability,
                    links.clone(),
                    alone,
                )
            };
            let error = match open(alone.get()) {
                Err(error) if alone.get().is_some() => error,
                opened => return opened,
            };
            if crate::models::error::NotEnoughSpace::from_message(&error).is_some()
                || crate::models::error::ArchiveSourceConflict::from_message(&error)
                || FileOperationManager::archive_checkpoint(op).is_err()
            {
                return Err(error);
            }
            log::debug!("A member could not be decoded alone: its whole archive is");
            alone.set(None);
            // Counted from where it was, as any work done again.
            Err(FileOperation::begin_again().to_string())
        })
    }
    #[cfg(all(test, target_os = "windows"))]
    fn open_with_checkpoint(
        archive: PathBuf,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
        limits: ArchiveLimits,
    ) -> Result<Self, String> {
        Self::open_controlled(
            archive,
            checkpoint,
            limits,
            None,
            Durability::default(),
            Default::default(),
            None,
        )
    }
    fn open_controlled(
        archive: PathBuf,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
        limits: ArchiveLimits,
        op: Option<&Arc<Mutex<FileOperation>>>,
        durability: Durability,
        links: (ViewUse, Arc<HeldLinks>),
        alone: Option<&str>,
    ) -> Result<Self, String> {
        #[cfg(not(test))]
        let _io_cancellation = super::archive_io::watch_io(op, limits.max_duration)
            .map_err(|error| error.to_string())?;
        #[cfg(any(not(target_os = "windows"), test))]
        let directory =
            tempfile::tempdir_in(crate::app_paths::temporary_dir().map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        #[cfg(all(target_os = "windows", not(test)))]
        let directory = WorkspaceDirectory::new(
            super::archive_owned_tree::OwnedTree::temporary(
                &crate::app_paths::temporary_dir().map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?,
        );
        Self::open_in_directory_controlled(
            archive, checkpoint, limits, directory, op, durability, links, alone,
        )
    }

    #[cfg(test)]
    fn open_in_directory(
        archive: PathBuf,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
        limits: ArchiveLimits,
        directory: WorkspaceDirectory,
    ) -> Result<Self, String> {
        Self::open_in_directory_controlled(
            archive,
            checkpoint,
            limits,
            directory,
            None,
            Durability::default(),
            Default::default(),
            None,
        )
    }
    #[allow(clippy::too_many_arguments)]
    fn open_in_directory_controlled(
        archive: PathBuf,
        checkpoint: &dyn Fn() -> std::io::Result<()>,
        limits: ArchiveLimits,
        directory: WorkspaceDirectory,
        _op: Option<&Arc<Mutex<FileOperation>>>,
        _durability: Durability,
        (usage, held): (ViewUse, Arc<HeldLinks>),
        _alone: Option<&str>,
    ) -> Result<Self, String> {
        let archive = crate::utils::path_security::validate_path(&archive.to_string_lossy())
            .map_err(|e| e.to_string())?;
        let display_archive = archive.clone();
        let parents = super::path_parents::HeldParents::new(&archive).map_err(|e| e.to_string())?;
        let archive = parents.resolved_path(&archive).map_err(|e| e.to_string())?;
        let budget = ArchiveBudget::new(limits);
        budget.checkpoint(checkpoint).map_err(|e| e.to_string())?;
        let mut source = crate::platform::platform()
            .open_archive_source(&archive, false)
            .map_err(|e| e.to_string())?;
        // A rebuild takes the place of the file, never that of a link to it.
        #[cfg(any(not(target_os = "windows"), test))]
        let real_archive = {
            let platform = crate::platform::platform();
            let real = platform
                .canonical_path(&archive)
                .map_err(|e| e.to_string())?;
            if !platform
                .leads_to(&real, &source)
                .map_err(|e| e.to_string())?
            {
                return Err(crate::models::error::ArchiveSourceConflict.to_string());
            }
            real
        };
        let metadata = source.metadata().map_err(|e| e.to_string())?;
        let original_identity = crate::platform::platform()
            .file_identity(&source)
            .map_err(|e| e.to_string())?;
        // A rebuild replaces the archive, so its content is proved then. What is only copied out
        // is guarded as an extraction is.
        let rebuilt = matches!(usage, ViewUse::Moved | ViewUse::Rebuilt);
        let original_hash = rebuilt
            .then(|| fingerprint(&mut source, checkpoint, &budget))
            .transpose()
            .map_err(|e| e.to_string())?;
        let unchanged = (!rebuilt)
            .then(|| super::archive_unchanged::Unchanged::since_now(&archive, [&source]))
            .transpose()
            .map_err(|e| e.to_string())?;
        let original_provenance = crate::platform::platform()
            .read_archive_output_provenance(parents.directory(), &source, &archive)
            .map_err(|e| e.to_string())?;
        use std::io::{Seek, SeekFrom};
        source.seek(SeekFrom::Start(0)).map_err(|e| e.to_string())?;
        #[cfg(test)]
        extract_open_archive_with_budget(
            &archive,
            source.try_clone().map_err(|e| e.to_string())?,
            &directory.path().to_string_lossy(),
            checkpoint,
            &budget,
        )
        .map_err(|e| e.to_string())?;
        #[cfg(not(test))]
        let policy = LinkPolicy::Hold(usage, held.clone());
        #[cfg(not(test))]
        let alone = _alone.map(|member| super::archive_io::Selected {
            member,
            name: member,
            checkpoint: &|| Ok(()),
        });
        #[cfg(all(target_os = "windows", not(test)))]
        let decoded = super::archive_io::decode(
            &archive,
            source.try_clone().map_err(|e| e.to_string())?,
            &mut directory.owner.lock().unwrap(),
            alone,
            &budget,
            _op,
            _durability,
            policy,
        )
        .map_err(|e| e.to_string())?;
        #[cfg(test)]
        let (folders, left, records, unverified) = (0, Vec::new(), Records::default(), false);
        #[cfg(all(target_os = "windows", not(test)))]
        let folders = directory.owner.lock().unwrap().folders();
        // The temporary directory goes away by itself; later edits work on plain files.
        #[cfg(all(not(target_os = "windows"), not(test)))]
        let (folders, decoded) = {
            let mut owner = super::archive_owned_tree::OwnedTree::new(directory.path(), false)
                .map_err(|e| e.to_string())?;
            let decoded = super::archive_io::decode(
                &archive,
                source.try_clone().map_err(|e| e.to_string())?,
                &mut owner,
                alone,
                &budget,
                _op,
                _durability,
                policy,
            )
            .map_err(|e| e.to_string())?;
            owner.hand_over();
            (owner.folders(), decoded)
        };
        // The index took it for a file, and nothing was written.
        #[cfg(not(test))]
        if alone.is_some() && (decoded.selected.is_some() || !decoded.left.is_empty()) {
            return Err("A member is no ordinary file".into());
        }
        #[cfg(not(test))]
        let super::archive_io::Decoded {
            left,
            records,
            unverified,
            ..
        } = decoded;
        // Never follow archive-provided links when copying or rebuilding a workspace.
        for entry in walkdir::WalkDir::new(directory.path()).follow_links(false) {
            if entry.map_err(|e| e.to_string())?.file_type().is_symlink() {
                return Err("A view of an archive holds a link".into());
            }
        }
        let original_file = crate::platform::platform()
            .open_archive_source(&archive, true)
            .map_err(|e| e.to_string())?;
        // The decoder used the held source, even if a parent was retargeted.
        if crate::platform::platform()
            .file_identity(&original_file)
            .map_err(|e| e.to_string())?
            != original_identity
        {
            return Err(crate::models::error::ArchiveSourceConflict.to_string());
        }
        // Windows protects source data for the initial read: its share mode
        // refuses writers, except perhaps through a network redirector. Elsewhere
        // validate it again before accepting the temporary view.
        let reread =
            !cfg!(target_os = "windows") || crate::platform::platform().is_network_path(&archive);
        let holds = match &unchanged {
            Some(unchanged) => unchanged.holds().map_err(|e| e.to_string())?,
            None if reread => {
                let now = fingerprint(&mut source, checkpoint, &budget);
                Some(now.map_err(|e| e.to_string())?) == original_hash
            }
            None => true,
        };
        if !holds
            || crate::platform::platform()
                .read_archive_output_provenance(parents.directory(), &source, &archive)
                .map_err(|e| e.to_string())?
                != original_provenance
        {
            return Err(crate::models::error::ArchiveSourceConflict.to_string());
        }
        #[cfg(all(target_os = "windows", not(test)))]
        directory.owner.lock().unwrap().release();
        let resolved_root = std::fs::canonicalize(directory.path()).map_err(|e| e.to_string())?;
        Ok(Self {
            archive: display_archive,
            #[cfg(any(not(target_os = "windows"), test))]
            real_archive,
            directory,
            resolved_root,
            folders,
            left: LeftMembers::new(left),
            unverified,
            held,
            records: Mutex::new(records),
            length: metadata.len(),
            modified: metadata.modified().ok(),
            original_identity,
            original_hash,
            original_provenance,
            _original_file: original_file,
            _parents: parents,
            #[cfg(all(target_os = "windows", not(test)))]
            rename: Mutex::new(None),
        })
    }

    pub fn root(&self) -> &Path {
        self.directory.path()
    }

    /// The handles its rebuild keeps open: its folders and the rebuilt archive.
    pub fn rebuild_handles(&self) -> usize {
        self.folders + 1
    }

    pub fn path(&self, internal: &str) -> Result<PathBuf, String> {
        self.place(internal, false)
    }
    /// The item `internal` in the view, reached through the links to folders of its path; the
    /// one a last link leads to when `through`.
    fn place(&self, internal: &str, through: bool) -> Result<PathBuf, String> {
        crate::utils::archive_security::relative_archive_path(internal)
            .and_then(|path| self.held.follow(self.root(), &path, through))
            .map_err(|error| error.to_string())
    }
    /// The view as its rebuild reads it.
    pub fn view(&self) -> View<'_> {
        View {
            held: &self.held,
            records: &self.records,
        }
    }

    /// `path` from the root of the view, however its folder is written.
    fn inner(&self, path: &Path) -> Option<PathBuf> {
        let from = |root: &Path| path.strip_prefix(root).map(Path::to_path_buf).ok();
        from(self.root()).or_else(|| from(&self.resolved_root))
    }

    /// What a copy into the view reaches of it, while the workspace lives.
    #[cfg(all(target_os = "windows", not(test)))]
    pub fn view_guard(&self) -> Arc<dyn crate::systems::file_ops::archives::ArchiveViewGuard> {
        Arc::new(ViewGuard(Arc::downgrade(&self.directory.owner)))
    }
    #[cfg(all(target_os = "windows", not(test)))]
    pub fn forget_removed(
        &self,
        path: &Path,
        identity: crate::platform::FileIdentity,
    ) -> std::io::Result<()> {
        self.directory
            .owner
            .lock()
            .unwrap()
            .forget_removed(path, identity)
    }
    /// Keeps the error kind: an existing name lets the caller number the next one.
    pub fn create_directory(&self, internal: &str) -> std::io::Result<()> {
        let path = self.path(internal).map_err(std::io::Error::other)?;
        #[cfg(all(target_os = "windows", not(test)))]
        {
            self.directory.owner.lock().unwrap().create_directory(&path)
        }
        #[cfg(any(not(target_os = "windows"), test))]
        {
            std::fs::create_dir(path)
        }
    }
    pub fn rename(
        &self,
        source: &Path,
        destination: &Path,
        checkpoint: &mut dyn FnMut() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        #[cfg(all(target_os = "windows", not(test)))]
        {
            self.directory.owner.lock().unwrap().validate_rename(
                source,
                destination,
                checkpoint,
            )?;
            let mut rename = self.rename.lock().unwrap();
            if rename.is_some() {
                return Err(std::io::Error::other("Workspace rename already prepared"));
            }
            *rename = Some((
                source
                    .strip_prefix(self.root())
                    .map_err(std::io::Error::other)?
                    .into(),
                destination
                    .strip_prefix(self.root())
                    .map_err(std::io::Error::other)?
                    .into(),
            ));
            Ok(())
        }
        #[cfg(any(not(target_os = "windows"), test))]
        {
            super::item_rename::rename_captured_with_checkpoint(
                source,
                destination,
                None,
                checkpoint,
            )?;
            if let (Some(source), Some(destination)) = (self.inner(source), self.inner(destination))
            {
                self.records.lock().unwrap().renamed(&source, &destination);
            }
            Ok(())
        }
    }
    /// Removes `paths`, all of the view. An error leaves some.
    pub fn remove(
        &self,
        paths: &[PathBuf],
        checkpoint: &mut dyn FnMut() -> std::io::Result<()>,
    ) -> std::io::Result<()> {
        #[cfg(all(target_os = "windows", not(test)))]
        {
            self.directory
                .owner
                .lock()
                .unwrap()
                .remove_all_selected(paths, checkpoint)
        }
        #[cfg(any(not(target_os = "windows"), test))]
        {
            for path in paths {
                checkpoint()?;
                if path.is_dir() {
                    std::fs::remove_dir_all(path)?;
                } else if path.exists() {
                    std::fs::remove_file(path)?;
                }
            }
            Ok(())
        }
    }

    pub fn commit(&self, op: &Arc<Mutex<FileOperation>>) -> Result<(), String> {
        let published = self.commit_with(op, &Rebuild::counted(), &mut []);
        super::archive_index::forget(&self.archive);
        published.map(drop)
    }
    /// `before` are those the same operation published, which may hold what this one loses.
    fn commit_with(
        &self,
        op: &Arc<Mutex<FileOperation>>,
        rebuild: &Rebuild<'_>,
        before: &mut [Published],
    ) -> Result<Published, String> {
        #[cfg(all(target_os = "windows", not(test)))]
        {
            debug_assert!(before.is_empty(), "published together");
            self.commit_native(op, rebuild)
        }
        #[cfg(any(not(target_os = "windows"), test))]
        {
            check_writable(&self.archive)?;
            let original_hash = self.original_hash.ok_or(NOT_REBUILT)?;
            let archive = &self.real_archive;
            let parent = archive.parent().ok_or("Invalid archive path")?;
            let output = tempfile::tempdir_in(parent).map_err(|e| e.to_string())?;
            let destination = output
                .path()
                .join(self.archive.file_name().ok_or("Invalid archive name")?);
            let sources = std::fs::read_dir(self.root())
                .map_err(|e| e.to_string())?
                .map(|e| e.map(|e| e.path()))
                .collect::<Result<Vec<_>, _>>()
                .map_err(|e| e.to_string())?;
            let original_destination = op.lock().unwrap().destination.clone();
            let original_quality = op.lock().unwrap().compression_quality.clone();
            let extension = self
                .archive
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("zip")
                .to_ascii_lowercase();
            let quality = op
                .lock()
                .unwrap()
                .archive_qualities
                .get(&extension)
                .cloned()
                .unwrap_or_else(|| original_quality.clone());
            op.lock().unwrap().compression_quality = quality;
            // The rebuild is written beside the original: it keeps the original's password.
            let original_context = std::mem::replace(
                &mut op.lock().unwrap().archive_context,
                crate::utils::archive_password::context(
                    crate::utils::archive_password::for_archive(&self.archive),
                ),
            );
            let result = crate::systems::archive_operations::compress::compress_view(
                op,
                sources,
                destination.clone(),
                &crate::systems::archive_operations::compress::Rebuilt {
                    from: rebuild,
                    view: self.view(),
                    expected: None,
                    rename: None,
                },
            );
            op.lock().unwrap().archive_context = original_context;
            op.lock().unwrap().destination = original_destination;
            op.lock().unwrap().compression_quality = original_quality;
            result?;
            FileOperationManager::archive_checkpoint(op)?;
            let mut original = crate::platform::platform()
                .open_file_for_move(archive)
                .map_err(|e| e.to_string())?;
            let metadata = original.metadata().map_err(|e| e.to_string())?;
            check_mark(&metadata)?;
            if !crate::platform::platform().is_ordinary_file(&original, &metadata)
                || metadata.len() != self.length
                || metadata.modified().ok() != self.modified
                || crate::platform::platform()
                    .file_identity(&original)
                    .map_err(|e| e.to_string())?
                    != self.original_identity
                || fingerprint(
                    &mut original,
                    &|| FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other),
                    &ArchiveBudget::new(ArchiveLimits::WORKSPACE),
                )
                .map_err(|e| e.to_string())?
                    != original_hash
                || crate::platform::platform()
                    .read_file_provenance(archive)
                    .map_err(|e| e.to_string())?
                    != self.original_provenance
            {
                return Err(crate::models::error::ArchiveSourceConflict.to_string());
            }
            if let Some(data) = crate::platform::platform()
                .read_file_provenance(archive)
                .map_err(|e| e.to_string())?
            {
                crate::platform::platform()
                    .write_file_provenance(&destination, &data)
                    .map_err(|e| e.to_string())?;
            }
            FileOperationManager::archive_checkpoint(op)?;
            let backup = parent.join(format!(".oxyde-{}.archive-backup", uuid::Uuid::new_v4()));
            let rebuilt = crate::platform::platform()
                .open_file_for_move(&destination)
                .map_err(|e| e.to_string())?;
            crate::platform::platform()
                .keep_attributes(&original, &rebuilt)
                .map_err(|e| e.to_string())?;
            for published in before {
                published.check().map_err(|error| error.to_string())?;
            }
            rebuild.verify().map_err(|error| error.to_string())?;
            let written = Written::of(&rebuilt).map_err(|e| e.to_string())?;
            crate::platform::platform()
                .rename_open_file_exclusive(&original, archive, &backup)
                .map_err(|e| e.to_string())?;
            if let Err(error) = crate::platform::platform().rename_open_file_exclusive(
                &rebuilt,
                &destination,
                archive,
            ) {
                return match crate::platform::platform()
                    .rename_open_file_exclusive(&original, &backup, archive)
                {
                    Ok(()) => Err(error.to_string()),
                    Err(restore) => Err(format!(
                        "{error}; original kept at {}: {restore}",
                        backup.display()
                    )),
                };
            }
            // Before anything else: what another program writes to it from here on is seen.
            let published = Published::of(archive.clone(), &rebuilt, written);
            // Outside Windows nothing kept other programs from writing to the original since
            // its fingerprint: if one did, its version comes back in place of the rebuild.
            let changed = original
                .metadata()
                .map_err(|e| e.to_string())
                .map(|now| now.len() != self.length || now.modified().ok() != self.modified)?;
            if changed {
                let platform = crate::platform::platform();
                let restored = platform
                    .rename_open_file_exclusive(&rebuilt, archive, &destination)
                    .and_then(|()| {
                        platform.rename_open_file_exclusive(&original, &backup, archive)
                    });
                return Err(match restored {
                    Ok(()) => crate::models::error::ArchiveSourceConflict.to_string(),
                    Err(restore) => format!(
                        "{}; original kept at {}: {restore}",
                        crate::models::error::ArchiveSourceConflict,
                        backup.display()
                    ),
                });
            }
            #[cfg(not(test))]
            crate::utils::archive_mutation_test::checkpoint(
                crate::utils::archive_mutation_test::Stage::BeforeBackupRemoval,
                archive,
                &backup,
            )
            .map_err(|e| e.to_string())?;
            if let Err(error) = crate::platform::platform().remove_open_file(&original, &backup) {
                log::warn!(
                    "Archive updated, original backup retained at {}: {error}",
                    backup.display()
                );
            }
            Ok(published)
        }
    }
}

/// A rebuild asked from a view that was opened to copy or to compare its items.
const NOT_REBUILT: &str = "This view of an archive was not opened to rebuild it";

/// Streaming, cancellable fingerprinting on the same opened file used for
/// verification. Hashing never allocates proportionally to archive size.
fn fingerprint(
    file: &mut std::fs::File,
    checkpoint: &dyn Fn() -> std::io::Result<()>,
    budget: &ArchiveBudget,
) -> std::io::Result<blake3::Hash> {
    use std::io::{Read, Seek, SeekFrom};
    file.seek(SeekFrom::Start(0))?;
    let mut hasher = blake3::Hasher::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        budget.checkpoint(checkpoint)?;
        let count = file.read(&mut buffer)?;
        budget.check_time()?;
        if count == 0 {
            return Ok(hasher.finalize());
        }
        hasher.update(&buffer[..count]);
    }
}

/// What a rebuild reads of a view.
#[derive(Clone, Copy)]
#[cfg_attr(test, allow(dead_code))]
pub(crate) struct View<'a> {
    pub held: &'a HeldLinks,
    pub records: &'a Mutex<Records>,
}

#[derive(Default)]
pub(crate) struct ArchiveWorkspaces(
    pub HashMap<PathBuf, ArchiveWorkspace>,
    Durability,
    ViewUse,
    /// The links of all these views: a file of one may go to another.
    pub Arc<HeldLinks>,
);
impl ArchiveWorkspaces {
    /// `sources`: what the views of the sources are for. That of the destination is rebuilt.
    pub fn new(durability: Durability, sources: ViewUse) -> Self {
        Self(HashMap::new(), durability, sources, Arc::default())
    }
    /// Tells the view of the archive `target` what a transfer brought it: `items`, each a
    /// source and its place in the view. `is_move`: the sources leave theirs.
    pub fn received(&self, target: &Path, items: &[(PathBuf, PathBuf)], is_move: bool) {
        let receiver = &self.0[target];
        // The names of one file, taken together, stay the names of one file.
        let mut groups = HashMap::new();
        let mut arrivals = Vec::new();
        for (source, place) in items {
            let Some(place) = receiver.inner(place) else {
                continue;
            };
            let kept = self.0.iter().find_map(|(archive, view)| {
                let kept = view.records.lock().unwrap();
                let kept = kept.get(&view.inner(source)?)?.clone();
                Some((archive, kept))
            });
            let kept = kept.map(|(archive, mut kept): (_, Kept)| {
                if !(is_move && archive == target) {
                    kept.group = kept.group.map(|group| {
                        *groups
                            .entry((archive, group))
                            .or_insert_with(|| receiver.records.lock().unwrap().new_group())
                    });
                }
                kept
            });
            arrivals.push((place, kept));
        }
        let mut records = receiver.records.lock().unwrap();
        for (place, kept) in arrivals {
            records.received(&place, kept);
        }
    }
    /// Whether `path`, in a view, is a member that the view does not hold.
    pub fn is_left(&self, path: &Path) -> bool {
        self.0.values().any(|it| {
            path.strip_prefix(it.root())
                .is_ok_and(|inner| it.left.holds(inner))
        })
    }
    /// Whether nothing proves what one of the views holds.
    pub fn unverified(&self) -> bool {
        self.0.values().any(|it| it.unverified)
    }
    /// The same, for the view that holds `path`.
    pub fn unverified_at(&self, path: &Path) -> bool {
        let mut views = self.0.values();
        views.any(|it| it.unverified && path.starts_with(it.root()))
    }
    /// The members at or below `path`, in a view, that the view does not hold: their names
    /// from the folder of `path`.
    pub fn left(&self, path: &Path) -> Vec<Left> {
        self.0
            .values()
            .find_map(|it| {
                let inner = path.strip_prefix(it.root()).ok()?;
                Some(it.left.named_from_folder_of(inner))
            })
            .unwrap_or_default()
    }
    pub fn resolve(&mut self, path: &Path, destination: bool) -> Result<PathBuf, String> {
        self.resolve_controlled(path, destination, None, false)
    }
    pub fn resolve_for_operation(
        &mut self,
        path: &Path,
        destination: bool,
        op: &Arc<Mutex<FileOperation>>,
    ) -> Result<PathBuf, String> {
        self.resolve_controlled(path, destination, Some(op), false)
    }
    /// The only item a transfer copies to a folder of the disk: an ordinary file is decoded
    /// without the rest of its archive, which changes nothing but the time it takes.
    pub fn resolve_only_source(
        &mut self,
        path: &Path,
        op: &Arc<Mutex<FileOperation>>,
    ) -> Result<PathBuf, String> {
        self.resolve_controlled(path, false, Some(op), true)
    }
    fn resolve_controlled(
        &mut self,
        path: &Path,
        destination: bool,
        op: Option<&Arc<Mutex<FileOperation>>>,
        only: bool,
    ) -> Result<PathBuf, String> {
        let virtual_path = if destination {
            virtual_destination(path)
        } else {
            virtual_source(path)
        };
        let Some((archive, internal)) = virtual_path else {
            return Ok(path.to_path_buf());
        };
        let key = std::fs::canonicalize(&archive).map_err(|e| e.to_string())?;
        if !self.0.contains_key(&key) {
            let usage = match self.2 {
                ViewUse::Copied if destination => ViewUse::Rebuilt,
                usage => usage,
            };
            let links = (usage, self.3.clone());
            let workspace = if let Some(op) = op {
                let alone =
                    only && usage == ViewUse::Copied && decodes_alone(&archive, &internal, op);
                let alone = alone.then_some(&*internal);
                ArchiveWorkspace::open_transferred(archive.clone(), op, self.1, links, alone)?
            } else {
                ArchiveWorkspace::open_controlled(
                    archive.clone(),
                    &|| Ok(()),
                    ArchiveLimits::WORKSPACE,
                    None,
                    self.1,
                    links,
                    None,
                )?
            };
            self.0.insert(key.clone(), workspace);
        }
        self.0[&key].place(&internal, destination)
    }
    pub fn display(&self, path: &Path) -> PathBuf {
        for workspace in self.0.values() {
            if let Ok(relative) = path.strip_prefix(workspace.root()) {
                return workspace.archive.join(relative);
            }
        }
        path.to_path_buf()
    }
}

/// Refuses once `op` is cancelled, and never waits out a pause: for what holds a slot that
/// others need.
pub(super) fn unless_cancelled(op: &Arc<Mutex<FileOperation>>) -> impl Fn() -> std::io::Result<()> {
    let cancel = op.lock().unwrap().cancel_flag.clone();
    move || match cancel.load(std::sync::atomic::Ordering::Relaxed) {
        true => Err(std::io::ErrorKind::Interrupted.into()),
        false => Ok(()),
    }
}

/// The check is known already, unless the conflicts were never looked for.
#[cfg(not(test))]
const PATIENCE: Option<std::time::Duration> = Some(std::time::Duration::from_millis(300));

/// Whether the member `internal` of `archive` is worth decoding without the others. None of this
/// is trusted: what is decoded is checked as ever.
#[cfg(not(test))]
fn decodes_alone(archive: &Path, internal: &str, op: &Arc<Mutex<FileOperation>>) -> bool {
    let Some(format) = ArchiveFormat::from_path(archive) else {
        return false;
    };
    // Its password is only checked by listing it, which waits for a file being opened.
    if crate::utils::archive_volumes::is_rar_volume_set(archive) {
        return false;
    }
    let Ok(member) = crate::utils::archive_security::relative_archive_path(internal) else {
        return false;
    };
    let secret = crate::utils::archive_password::for_archive(archive);
    let file = super::archive_index::ordinary_file(archive, secret.as_ref(), &member);
    file.is_some_and(|file| file.is_less_alone(format))
        // A member in clear opens without the password that the rest of its archive needs.
        && crate::commands::archive::verify_password(
            archive,
            PATIENCE,
            &unless_cancelled(op),
        )
        .is_ok()
}
#[cfg(test)]
fn decodes_alone(_: &Path, _: &str, _: &Arc<Mutex<FileOperation>>) -> bool {
    false
}

pub(crate) fn mutation_operation(quality: &str) -> Arc<Mutex<FileOperation>> {
    let mut operation = FileOperation::new(FileOpType::Compress, vec![], None, None);
    operation.compression_quality = quality.into();
    Arc::new(Mutex::new(operation))
}

pub fn create_directory(path: &Path, quality: &str) -> Result<(), std::io::Error> {
    super::archive_recovery::scope(|| create_directory_inner(path, quality))
}
fn create_directory_inner(path: &Path, quality: &str) -> Result<(), std::io::Error> {
    let Some((archive, internal)) = virtual_source(path) else {
        return std::fs::create_dir(path);
    };
    let locks = mutation_locks([archive.clone()]).map_err(std::io::Error::other)?;
    let _lock = locks[0]
        .lock()
        .map_err(|e| std::io::Error::other(e.to_string()))?;
    check_writable(&archive).map_err(std::io::Error::other)?;
    let workspace =
        ArchiveWorkspace::open_view(archive, Durability::View).map_err(std::io::Error::other)?;
    workspace.create_directory(&internal)?;
    workspace
        .commit(&mutation_operation(quality))
        .map_err(std::io::Error::other)
}

/// Opens a file from an archive using a cache that survives the shell launch.
/// A new extraction gets its own directory; applications can keep files open.
pub fn external_file(path: &Path) -> Result<PathBuf, crate::models::CommandError> {
    super::archive_recovery::scope(|| external_file_inner(path))
}
fn external_file_inner(path: &Path) -> Result<PathBuf, crate::models::CommandError> {
    let Some((archive, internal)) = virtual_source(path) else {
        return Ok(path.to_path_buf());
    };
    let cache = super::archive_open_cache::CacheEntry::new()?;
    #[cfg(all(target_os = "windows", not(test)))]
    let result = {
        let mut owner = super::archive_owned_tree::OwnedTree::new(cache.payload(), false)?;
        cache.attach_recovery(&mut owner);
        let destination =
            prepare_selection_owned(archive, &internal, &mut owner, ArchiveLimits::OPEN_FILE)
                .map_err(crate::models::CommandError::ArchiveError)?
                .path;
        cache.finish_owned(destination, owner)
    };
    #[cfg(all(not(target_os = "windows"), not(test)))]
    let result = {
        let mut owner = super::archive_owned_tree::OwnedTree::new(cache.payload(), false)?;
        let destination =
            prepare_selection_owned(archive, &internal, &mut owner, ArchiveLimits::OPEN_FILE)
                .map_err(crate::models::CommandError::ArchiveError)?
                .path;
        owner.hand_over();
        cache.finish(destination)
    };
    #[cfg(test)]
    let result = {
        let destination = prepare_selection(archive, &internal, cache.payload())
            .map_err(crate::models::CommandError::ArchiveError)?;
        cache.finish(destination)
    };
    result.map_err(|error| {
        log::warn!("Archive cache admission failed: {error}");
        let issue = if error.kind() == std::io::ErrorKind::WouldBlock {
            crate::models::error::ArchiveCacheIssue::Busy
        } else {
            error
                .get_ref()
                .and_then(|e| e.downcast_ref::<crate::models::error::ArchiveCacheIssue>())
                .copied()
                .unwrap_or(crate::models::error::ArchiveCacheIssue::Unavailable)
        };
        crate::models::CommandError::ArchiveCache(issue)
    })
}

#[cfg(test)]
fn prepare_selection(archive: PathBuf, internal: &str, target: &Path) -> Result<PathBuf, String> {
    prepare_selection_with_limits(archive, internal, target, ArchiveLimits::OPEN_FILE)
}

#[cfg(test)]
fn prepare_selection_with_limits(
    archive: PathBuf,
    internal: &str,
    target: &Path,
    limits: ArchiveLimits,
) -> Result<PathBuf, String> {
    Ok(
        if ArchiveFormat::from_path(&archive) == Some(ArchiveFormat::Zip) {
            extract_zip_file_for_open(&archive, internal, target, limits)
                .map_err(|e| e.to_string())?
        } else if ArchiveFormat::from_path(&archive) == Some(ArchiveFormat::Iso) {
            extract_iso_file_for_open(&archive, internal, target, limits)
                .map_err(|e| e.to_string())?
        } else if ArchiveFormat::from_path(&archive) == Some(ArchiveFormat::SevenZip) {
            extract_seven_file_for_open(&archive, internal, target, limits)
                .map_err(|e| e.to_string())?
        } else if ArchiveFormat::from_path(&archive).is_some_and(ArchiveFormat::is_tar) {
            extract_tar_file_for_open(&archive, internal, target, limits)
                .map_err(|e| e.to_string())?
        } else {
            #[cfg(any(not(target_os = "windows"), test))]
            let directory = tempfile::Builder::new()
                .prefix(".oxyde-work-")
                .tempdir_in(target)
                .map_err(|e| e.to_string())?;
            #[cfg(all(target_os = "windows", not(test)))]
            let directory = super::archive_owned_tree::OwnedTree::temporary(target)
                .map_err(|e| e.to_string())?;
            let workspace =
                ArchiveWorkspace::open_in_directory(archive, &|| Ok(()), limits, directory)?;
            let source = workspace.path(internal)?;
            if !source.is_file() {
                return Err("Archive item is not a file".into());
            }
            let root = crate::utils::archive_security::ExtractionRoot::new(target)
                .map_err(|e| e.to_string())?;
            let name = source
                .file_name()
                .and_then(|name| name.to_str())
                .ok_or("Invalid file name")?;
            let destination = root.destination(name, false).map_err(|e| e.to_string())?;
            let mut input = std::fs::File::open(source).map_err(|e| e.to_string())?;
            let mut output = crate::platform::platform()
                .create_archive_file(&destination.path)
                .map_err(|e| e.to_string())?;
            ArchiveBudget::new(limits)
                .copy(&mut input, &mut output, &|| Ok(()))
                .map_err(|e| e.to_string())?;
            if let Some(data) = crate::platform::platform()
                .read_file_provenance(&workspace.archive)
                .map_err(|e| e.to_string())?
            {
                crate::platform::platform()
                    .write_file_provenance(&destination.path, &data)
                    .map_err(|e| e.to_string())?;
            }
            destination.path.clone()
        },
    )
}

/// Explicit fallback chosen in Oxyde: publish a permanent copy without using
/// the managed cache or overwriting an existing destination.
#[cfg(not(test))]
fn prepare_selection_owned(
    archive: PathBuf,
    internal: &str,
    target: &mut super::archive_owned_tree::OwnedTree,
    limits: ArchiveLimits,
) -> Result<ExportedFile, String> {
    let relative = crate::utils::archive_security::relative_archive_path(internal)
        .map_err(|e| e.to_string())?;
    if relative.as_os_str().is_empty() {
        return Err("Archive item is not a file".into());
    }
    let unverified = super::archive_follow::decode_followed(&archive, internal, target, limits)?;
    Ok(ExportedFile {
        path: target.path().join(relative),
        unverified,
    })
}

/// One file taken out of an archive.
#[derive(Debug)]
pub struct ExportedFile {
    pub path: PathBuf,
    /// The end of the archive, damaged or missing, does not prove its content.
    pub unverified: bool,
}

pub fn export_file(path: &Path, folder: &Path) -> Result<ExportedFile, CommandError> {
    super::archive_recovery::scope(|| export_file_inner(path, folder))
}
fn export_file_inner(path: &Path, folder: &Path) -> Result<ExportedFile, CommandError> {
    let (archive, internal) = virtual_source(path)
        .ok_or_else(|| CommandError::ArchiveError("Archive file not found".into()))?;
    let _folder_guard = super::path_parents::HeldParents::new(&folder.join(".oxyde-extract"))?;
    #[cfg(test)]
    let staging = tempfile::Builder::new()
        .prefix(".oxyde-extract-")
        .tempdir_in(folder)?;
    #[cfg(not(test))]
    let mut staging = super::archive_owned_tree::OwnedTree::temporary(folder)?;
    #[cfg(not(test))]
    let ExportedFile {
        path: selected,
        unverified,
    } = prepare_selection_owned(archive, &internal, &mut staging, ArchiveLimits::OPEN_FILE)
        .map_err(CommandError::ArchiveError)?;
    #[cfg(test)]
    let (selected, unverified) = (
        prepare_selection(archive, &internal, staging.path())
            .map_err(CommandError::ArchiveError)?,
        false,
    );
    // The name shown, which a link does not share with its file.
    let shown = Path::new(&internal);
    let name = shown
        .file_name()
        .ok_or_else(|| CommandError::PathError("File has no name".into()))?;
    let stem = shown.file_stem().unwrap_or(name).to_string_lossy();
    for index in 0..1000 {
        let destination = if index == 0 {
            folder.join(name)
        } else {
            let mut name = format!("{stem} ({index})");
            if let Some(extension) = shown.extension() {
                name.push('.');
                name.push_str(&extension.to_string_lossy());
            }
            folder.join(name)
        };
        match super::file_copy::copy(&selected, &destination, false, &mut |_| Ok(())) {
            Ok(_) => {
                return Ok(ExportedFile {
                    path: destination,
                    unverified,
                })
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error.into()),
        }
    }
    Err(CommandError::PathError(
        "No unused destination name was available".into(),
    ))
}

#[cfg(test)]
#[path = "archive_workspace/tests/directories.rs"]
mod directory_tests;
#[cfg(test)]
#[path = "archive_workspace/tests/kept_attributes.rs"]
mod kept_attribute_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn targeted_seven_selection_bypasses_full_workspace_and_exports_without_overwriting() {
        use sevenz_rust2::{ArchiveEntry, ArchiveWriter, SourceReader};
        let fixture = tempfile::tempdir().unwrap();
        for solid in [false, true] {
            let archive = fixture.path().join(format!("selection-{solid}.7z"));
            let mut writer = ArchiveWriter::create(&archive).unwrap();
            if solid {
                writer
                    .push_archive_entries(
                        vec![
                            ArchiveEntry::new_file("selected.txt"),
                            ArchiveEntry::new_file("other.txt"),
                        ],
                        vec![
                            SourceReader::new(&b"safe"[..]),
                            SourceReader::new(&b"unselected file exceeds four bytes"[..]),
                        ],
                    )
                    .unwrap();
            } else {
                writer
                    .push_archive_entry(ArchiveEntry::new_file("selected.txt"), Some(&b"safe"[..]))
                    .unwrap();
                writer
                    .push_archive_entry(
                        ArchiveEntry::new_file("other.txt"),
                        Some(&b"unselected file exceeds four bytes"[..]),
                    )
                    .unwrap();
            }
            writer.finish().unwrap();
            let limits = ArchiveLimits {
                max_bytes: 4,
                ..ArchiveLimits::OPEN_FILE
            };
            let full = tempfile::tempdir().unwrap();
            assert!(
                ArchiveWorkspace::open_in_directory(archive.clone(), &|| Ok(()), limits, full)
                    .is_err()
            );
            let target = tempfile::tempdir().unwrap();
            let selected = prepare_selection_with_limits(
                archive.clone(),
                "selected.txt",
                target.path(),
                limits,
            )
            .unwrap();
            assert_eq!(std::fs::read(selected).unwrap(), b"safe");
            assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 1);
            let output = tempfile::tempdir().unwrap();
            std::fs::write(output.path().join("selected.txt"), b"foreign").unwrap();
            let exported = export_file(&archive.join("selected.txt"), output.path())
                .unwrap()
                .path;
            assert_eq!(exported.file_name().unwrap(), "selected (1).txt");
            assert_eq!(std::fs::read(exported).unwrap(), b"safe");
            assert_eq!(
                std::fs::read(output.path().join("selected.txt")).unwrap(),
                b"foreign"
            );
        }
    }

    #[test]
    fn targeted_iso_selection_bypasses_full_workspace_and_exports_without_overwriting() {
        let fixture = tempfile::tempdir().unwrap();
        let archive = fixture.path().join("disc.iso");
        crate::commands::archive::test_iso_image(&archive);
        let limits = ArchiveLimits {
            max_bytes: 4,
            ..ArchiveLimits::OPEN_FILE
        };
        let full = tempfile::tempdir().unwrap();
        assert!(
            ArchiveWorkspace::open_in_directory(archive.clone(), &|| Ok(()), limits, full).is_err()
        );
        let target = tempfile::tempdir().unwrap();
        let selected =
            prepare_selection_with_limits(archive.clone(), "ROOT.TXT", target.path(), limits)
                .unwrap();
        assert_eq!(std::fs::read(selected).unwrap(), b"root");
        assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 1);
        let output = tempfile::tempdir().unwrap();
        std::fs::write(output.path().join("ROOT.TXT"), b"foreign").unwrap();
        let exported = export_file(&archive.join("ROOT.TXT"), output.path())
            .unwrap()
            .path;
        assert_eq!(exported.file_name().unwrap(), "ROOT (1).TXT");
        assert_eq!(std::fs::read(exported).unwrap(), b"root");
        assert_eq!(
            std::fs::read(output.path().join("ROOT.TXT")).unwrap(),
            b"foreign"
        );
    }

    #[test]
    fn targeted_tar_selection_bypasses_full_workspace_and_exports_without_overwriting() {
        let fixture = tempfile::tempdir().unwrap();
        let selected = fixture.path().join("selected.txt");
        let other = fixture.path().join("other.txt");
        std::fs::write(&selected, b"safe").unwrap();
        std::fs::write(&other, b"unselected file exceeds four bytes").unwrap();
        let limits = ArchiveLimits {
            max_bytes: 4,
            max_entries: 4,
            ..ArchiveLimits::OPEN_FILE
        };
        let plain_archive = fixture.path().join("source.tar");
        FileOperationManager::perform_compress(
            &mutation_operation("fast"),
            vec![selected.clone(), other.clone()],
            Some(plain_archive.clone()),
        )
        .unwrap();
        let plain_bytes = std::fs::read(&plain_archive).unwrap();
        for extension in [
            "tar", "tar.zst", "tar.gz", "tar.xz", "tar.bz2", "tgz", "txz", "tbz2",
        ] {
            let archive = fixture.path().join(format!("selection.{extension}"));
            let mut reader: Box<dyn std::io::Read + '_> =
                match ArchiveFormat::from_path(&archive).unwrap() {
                    ArchiveFormat::Tar => Box::new(&plain_bytes[..]),
                    ArchiveFormat::TarGz => Box::new(flate2::read::GzEncoder::new(
                        &plain_bytes[..],
                        flate2::Compression::fast(),
                    )),
                    ArchiveFormat::TarXz => Box::new(std::io::Cursor::new({
                        let mut xz = lzma_rust2::XzWriter::new(
                            Vec::new(),
                            lzma_rust2::XzOptions::with_preset(1),
                        )
                        .unwrap();
                        std::io::Write::write_all(&mut xz, &plain_bytes).unwrap();
                        xz.finish().unwrap()
                    })),
                    ArchiveFormat::TarBz2 => Box::new(bzip2::read::BzEncoder::new(
                        &plain_bytes[..],
                        bzip2::Compression::fast(),
                    )),
                    ArchiveFormat::TarZst => Box::new(std::io::Cursor::new(
                        zstd::stream::encode_all(&plain_bytes[..], 1).unwrap(),
                    )),
                    _ => unreachable!(),
                };
            let mut contents = Vec::new();
            reader.read_to_end(&mut contents).unwrap();
            std::fs::write(&archive, contents).unwrap();
            let full = tempfile::tempdir().unwrap();
            assert!(
                ArchiveWorkspace::open_in_directory(archive.clone(), &|| Ok(()), limits, full,)
                    .is_err()
            );
            let target = tempfile::tempdir().unwrap();
            let result = prepare_selection_with_limits(
                archive.clone(),
                "selected.txt",
                target.path(),
                limits,
            )
            .unwrap();
            assert_eq!(std::fs::read(&result).unwrap(), b"safe");
            assert_eq!(std::fs::read_dir(target.path()).unwrap().count(), 1);
            let output = tempfile::tempdir().unwrap();
            std::fs::write(output.path().join("selected.txt"), b"foreign content").unwrap();
            let permanent = export_file(&archive.join("selected.txt"), output.path())
                .unwrap()
                .path;
            assert_eq!(permanent.file_name().unwrap(), "selected (1).txt");
            assert_eq!(std::fs::read(permanent).unwrap(), b"safe");
            assert_eq!(
                std::fs::read(output.path().join("selected.txt")).unwrap(),
                b"foreign content"
            );
            assert_eq!(std::fs::read_dir(output.path()).unwrap().count(), 2);
        }
    }

    fn zip_bytes(contents: &[u8]) -> Vec<u8> {
        use std::io::Write;
        let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        zip.start_file(
            "document.txt",
            zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored),
        )
        .unwrap();
        zip.write_all(contents).unwrap();
        zip.finish().unwrap().into_inner()
    }

    #[test]
    fn fingerprinting_is_cancellable_after_a_partial_read() {
        use std::io::Seek;
        let mut file = tempfile::tempfile().unwrap();
        use std::io::Write;
        file.write_all(&vec![42u8; 128 * 1024]).unwrap();
        let calls = std::cell::Cell::new(0);
        let error = fingerprint(
            &mut file,
            &|| {
                calls.set(calls.get() + 1);
                if calls.get() > 1 {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "cancelled",
                    ))
                } else {
                    Ok(())
                }
            },
            &ArchiveBudget::new(ArchiveLimits::WORKSPACE),
        )
        .unwrap_err();
        assert_eq!(error.kind(), std::io::ErrorKind::Interrupted);
        assert_eq!(file.stream_position().unwrap(), 64 * 1024);
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn initial_archive_read_blocks_writers_and_replacement_until_the_view_is_ready() {
        let base = tempfile::tempdir().unwrap();
        let archive = base.path().join("archive.zip");
        std::fs::write(&archive, zip_bytes(b"before")).unwrap();
        let attempted = std::cell::Cell::new(false);
        let workspace = ArchiveWorkspace::open_with_checkpoint(
            archive.clone(),
            &|| {
                // The first checkpoint precedes opening the source. Test once the
                // source is protected, during the first fingerprint read.
                if !attempted.get() && std::fs::File::options().write(true).open(&archive).is_err()
                {
                    attempted.set(true);
                    assert!(std::fs::rename(&archive, base.path().join("redirected.zip")).is_err());
                }
                Ok(())
            },
            ArchiveLimits::WORKSPACE,
        )
        .unwrap();
        assert!(attempted.get());
        assert_eq!(
            std::fs::read(workspace.root().join("document.txt")).unwrap(),
            b"before"
        );
        std::fs::write(&archive, zip_bytes(b"edited")).unwrap();
    }

    #[test]
    fn only_a_view_opened_to_rebuild_its_archive_proves_it_and_writes_it() {
        let base = tempfile::tempdir().unwrap();
        let archive = base.path().join("archive.zip");
        std::fs::write(&archive, zip_bytes(b"before")).unwrap();
        let before = std::fs::read(&archive).unwrap();
        for usage in [ViewUse::Copied, ViewUse::Compared] {
            let mut views = ArchiveWorkspaces::new(Durability::default(), usage);
            let member = views.resolve(&archive.join("document.txt"), false).unwrap();
            assert_eq!(std::fs::read(&member).unwrap(), b"before");
            let view = views.0.values().next().unwrap();
            assert!(view.original_hash.is_none());
            std::fs::write(&member, b"edited").unwrap();
            let error = view.commit(&mutation_operation("fast")).unwrap_err();
            assert_eq!(error, NOT_REBUILT);
            assert_eq!(std::fs::read(&archive).unwrap(), before);
            assert_eq!(std::fs::read_dir(base.path()).unwrap().count(), 1);
        }
        // The archive a copy goes to, and the one a move leaves, are written.
        let mut target = ArchiveWorkspaces::new(Durability::default(), ViewUse::Copied);
        target.resolve(&archive, true).unwrap();
        let mut moved = ArchiveWorkspaces::new(Durability::default(), ViewUse::Moved);
        moved.resolve(&archive.join("document.txt"), false).unwrap();
        for views in [target, moved] {
            assert!(views.0.values().all(|view| view.original_hash.is_some()));
        }
    }

    #[test]
    fn extraction_decodes_the_held_file_after_its_path_is_replaced() {
        let base = tempfile::tempdir().unwrap();
        let source = base.path().join("document.txt");
        std::fs::write(&source, b"held source").unwrap();
        for extension in ["zip", "7z", "tar", "tar.zst"] {
            let archive = base.path().join(format!("archive.{extension}"));
            FileOperationManager::perform_compress(
                &mutation_operation("fast"),
                vec![source.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            let file = crate::platform::platform()
                .open_archive_source(&archive, true)
                .unwrap();
            std::fs::rename(&archive, base.path().join(format!("moved.{extension}"))).unwrap();
            std::fs::write(&archive, b"replacement is not an archive").unwrap();
            let target = base.path().join(format!("target-{extension}"));
            extract_open_archive_with_budget(
                &archive,
                file,
                &target.to_string_lossy(),
                &|| Ok(()),
                &ArchiveBudget::new(ArchiveLimits::WORKSPACE),
            )
            .unwrap();
            assert_eq!(
                std::fs::read(target.join("document.txt")).unwrap(),
                b"held source"
            );
        }
    }

    #[test]
    fn publication_preserves_content_edits_with_original_length_and_timestamp() {
        let base = tempfile::tempdir().unwrap();
        let archive = base.path().join("archive.zip");
        let original = zip_bytes(b"before");
        let edited = zip_bytes(b"edited");
        assert_eq!(original.len(), edited.len());
        std::fs::write(&archive, &original).unwrap();
        let modified = std::fs::metadata(&archive).unwrap().modified().unwrap();
        let workspace = ArchiveWorkspace::open(archive.clone()).unwrap();
        std::fs::write(workspace.root().join("added.txt"), b"local addition").unwrap();
        std::fs::write(&archive, &edited).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&archive)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let error = workspace.commit(&mutation_operation("fast")).unwrap_err();
        assert!(error.contains("Archive changed"), "{error}");
        assert_eq!(std::fs::read(&archive).unwrap(), edited);
    }

    #[test]
    fn publication_preserves_replacement_with_identical_bytes_and_timestamp() {
        let base = tempfile::tempdir().unwrap();
        let archive = base.path().join("archive.zip");
        let original = zip_bytes(b"before");
        std::fs::write(&archive, &original).unwrap();
        let modified = std::fs::metadata(&archive).unwrap().modified().unwrap();
        let workspace = ArchiveWorkspace::open(archive.clone()).unwrap();
        std::fs::write(workspace.root().join("added.txt"), b"local addition").unwrap();
        let replacement = base.path().join("replacement.zip");
        std::fs::write(&replacement, &original).unwrap();
        std::fs::File::options()
            .write(true)
            .open(&replacement)
            .unwrap()
            .set_modified(modified)
            .unwrap();
        let moved_original = base.path().join("moved-original.zip");
        std::fs::rename(&archive, &moved_original).unwrap();
        std::fs::rename(&replacement, &archive).unwrap();
        let error = workspace.commit(&mutation_operation("fast")).unwrap_err();
        assert!(error.contains("Archive changed"), "{error}");
        assert_eq!(std::fs::read(&archive).unwrap(), original);
        assert_eq!(std::fs::read(&moved_original).unwrap(), original);
    }

    #[test]
    fn explicit_export_preserves_existing_names_and_original_archives() {
        let base = tempfile::tempdir().unwrap();
        let source = base.path().join("document.txt");
        std::fs::write(&source, b"archive contents").unwrap();
        let folder = base.path().join("chosen-folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("document.txt"), b"existing document").unwrap();
        for extension in ["zip", "tar.zst"] {
            let archive = base.path().join(format!("archive.{extension}"));
            FileOperationManager::perform_compress(
                &mutation_operation("fast"),
                vec![source.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            let original = std::fs::read(&archive).unwrap();
            #[cfg(target_os = "windows")]
            crate::platform::platform()
                .write_file_provenance(&archive, b"[ZoneTransfer]\r\nZoneId=3\r\n")
                .unwrap();
            let virtual_path = archive.join("document.txt");
            let exported = export_file(&virtual_path, &folder).unwrap().path;
            assert_eq!(exported.parent(), Some(folder.as_path()));
            assert_ne!(exported, folder.join("document.txt"));
            assert_eq!(std::fs::read(&exported).unwrap(), b"archive contents");
            assert_eq!(
                std::fs::read(folder.join("document.txt")).unwrap(),
                b"existing document"
            );
            assert_eq!(std::fs::read(&archive).unwrap(), original);
            assert!(std::fs::read_dir(&folder).unwrap().all(|entry| entry
                .unwrap()
                .file_type()
                .unwrap()
                .is_file()));
            #[cfg(target_os = "windows")]
            assert_eq!(
                crate::platform::platform()
                    .read_file_provenance(&exported)
                    .unwrap()
                    .unwrap(),
                b"[ZoneTransfer]\r\nZoneId=3\r\n"
            );
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn archive_parent_remains_fixed_until_workspace_publication_finishes() {
        let base = tempfile::tempdir().unwrap();
        let parent = base.path().join("parent");
        std::fs::create_dir(&parent).unwrap();
        let source = base.path().join("file.txt");
        std::fs::write(&source, b"safe").unwrap();
        let archive = parent.join("archive.zip");
        FileOperationManager::perform_compress(
            &mutation_operation("fast"),
            vec![source],
            Some(archive.clone()),
        )
        .unwrap();
        let workspace = ArchiveWorkspace::open(archive.clone()).unwrap();
        assert!(std::fs::rename(&parent, base.path().join("replaced")).is_err());
        std::fs::write(workspace.root().join("added.txt"), b"added").unwrap();
        workspace.commit(&mutation_operation("fast")).unwrap();
        drop(workspace);
        let listing = crate::commands::archive::list_archive_contents(
            archive.to_string_lossy().into_owned(),
            String::new(),
        )
        .unwrap();
        assert!(listing.iter().any(|entry| entry.name == "added.txt"));
        std::fs::rename(parent, base.path().join("released")).unwrap();
    }

    #[test]
    fn mutation_locks_are_shared_only_for_the_same_archive() {
        let directory = tempfile::tempdir().unwrap();
        let first = directory.path().join("first.zip");
        let second = directory.path().join("second.zip");
        std::fs::write(&first, b"first").unwrap();
        std::fs::write(&second, b"second").unwrap();
        let first_locks = mutation_locks([first.clone()]).unwrap();
        let same_locks = mutation_locks([first]).unwrap();
        let independent_locks = mutation_locks([second]).unwrap();
        assert!(Arc::ptr_eq(&first_locks[0], &same_locks[0]));
        assert!(!Arc::ptr_eq(&first_locks[0], &independent_locks[0]));
        let _guard = first_locks[0].lock().unwrap();
        assert!(independent_locks[0].try_lock().is_ok());
        let operation = mutation_operation("normal");
        operation
            .lock()
            .unwrap()
            .cancel_flag
            .store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(lock_for_operation(&same_locks[0], &operation).is_err());
    }

    #[test]
    fn workspace_rejects_escaping_paths_and_preserves_externally_changed_archives() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.txt");
        std::fs::write(&source, b"source").unwrap();
        let archive = directory.path().join("test.tar.zst");
        FileOperationManager::perform_compress(
            &mutation_operation("normal"),
            vec![source],
            Some(archive.clone()),
        )
        .unwrap();
        let workspace = ArchiveWorkspace::open(archive.clone()).unwrap();
        for path in [
            "../escape",
            "/absolute",
            "C:/absolute",
            "folder/../../escape",
        ] {
            // Windows naming rules only apply on Windows.
            if !cfg!(windows) && matches!(path, "C:/absolute") {
                continue;
            }
            assert!(workspace.path(path).is_err());
        }
        std::fs::write(&archive, b"changed externally").unwrap();
        assert!(workspace.commit(&mutation_operation("normal")).is_err());
        assert_eq!(std::fs::read(&archive).unwrap(), b"changed externally");
    }

    #[test]
    fn cancelled_rebuild_keeps_original_archive() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.txt");
        std::fs::write(&source, b"source").unwrap();
        let archive = directory.path().join("test.7z");
        FileOperationManager::perform_compress(
            &mutation_operation("normal"),
            vec![source],
            Some(archive.clone()),
        )
        .unwrap();
        let original = std::fs::read(&archive).unwrap();
        let workspace = ArchiveWorkspace::open(archive.clone()).unwrap();
        std::fs::write(workspace.root().join("added.txt"), b"added").unwrap();
        let operation = mutation_operation("normal");
        operation
            .lock()
            .unwrap()
            .cancel_flag
            .store(true, std::sync::atomic::Ordering::Relaxed);
        assert!(workspace.commit(&operation).is_err());
        assert_eq!(std::fs::read(&archive).unwrap(), original);
    }
}
