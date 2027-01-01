//! Cleanup follows only identities captured at creation; never enumerate to claim ownership.
use super::{
    destination_tree::DestinationTree,
    kept_handles::{HandleRoom, KeptFile, KeptHandle},
    path_parents::HeldParents,
};
use crate::platform::{platform, FileIdentity, LinkTarget};
#[cfg(target_os = "windows")]
use std::sync::Mutex;
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc,
    },
};

// The largest archive accepted fits alone, even if it holds nothing but folders.
const _: () = {
    use crate::utils::archive_limits::ArchiveLimits;
    assert!(super::kept_handles::CEILING == 2 * ArchiveLimits::EXTRACTION.max_entries);
    assert!(ArchiveLimits::WORKSPACE.max_entries == ArchiveLimits::EXTRACTION.max_entries);
};

struct Owned {
    path: PathBuf,
    /// The folder's own `tracking`, shared by all it holds.
    parent: Arc<KeptFile>,
    tracking: Arc<KeptFile>,
    identity: FileIdentity,
}

impl Owned {
    /// Removes the file created at `path`, unless another one is there: `replaced` tells it.
    fn remove_file(&self, replaced: &str) -> io::Result<()> {
        let file = platform().open_copied_file(&self.parent, &self.path)?;
        if platform().file_identity(&file)? != self.identity {
            return Err(io::Error::other(replaced.to_owned()));
        }
        platform().remove_copied_file(&file, &self.path)
    }
}

/// Files removed at once: a removal mostly waits for the system, and antivirus, on Windows.
const REMOVALS: usize = if cfg!(windows) { 4 } else { 1 };

/// Removes `files`, by several threads when they are many. Those that stay are given back, to be
/// tried again alone: two names of one file may have hindered each other.
fn remove_together(mut files: Vec<Owned>) -> Vec<Owned> {
    if REMOVALS == 1 || files.len() < 64 {
        return files;
    }
    let next = AtomicUsize::new(0);
    let gone: Vec<_> = files.iter().map(|_| AtomicBool::new(false)).collect();
    let remove = || loop {
        let at = next.fetch_add(1, Ordering::Relaxed);
        let Some(entry) = files.get(at) else {
            return;
        };
        let removed = entry.remove_file("Archive output replaced; preserving it");
        gone[at].store(removed.is_ok(), Ordering::Relaxed);
    };
    std::thread::scope(|scope| {
        // Without its threads, this one removes them all.
        let others: Vec<_> = (1..REMOVALS)
            .map_while(|_| std::thread::Builder::new().spawn_scoped(scope, remove).ok())
            .collect();
        remove();
        for other in others {
            let _ = other.join();
        }
    });
    let mut gone = gone.into_iter();
    files.retain(|_| !gone.next().is_some_and(AtomicBool::into_inner));
    files
}

pub(crate) struct OwnedTree {
    requested: PathBuf,
    tree: Option<DestinationTree>,
    root: Owned,
    directories: HashMap<PathBuf, Owned>,
    files: HashMap<PathBuf, Owned>,
    /// Created last and removed first: nothing is ever written through one.
    links: HashMap<PathBuf, Owned>,
    name_bytes: usize,
    /// Counts one handle for a file; two for a folder, one once released.
    room: Arc<HandleRoom>,
    cleanup: bool,
    remove_root: bool,
    #[cfg(target_os = "windows")]
    recovery: Option<Arc<Mutex<super::archive_open_cache::recovery::Journal>>>,
}

impl std::fmt::Debug for OwnedTree {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OwnedTree")
            .field("path", &self.path())
            .field("files", &self.files.len())
            .field("directories", &self.directories.len())
            .field("links", &self.links.len())
            .finish()
    }
}

impl OwnedTree {
    pub fn new(path: &Path, remove_root: bool) -> io::Result<Self> {
        Self::new_expected(path, remove_root, None)
    }
    fn new_expected(
        path: &Path,
        remove_root: bool,
        expected: Option<FileIdentity>,
    ) -> io::Result<Self> {
        let requested = std::path::absolute(path)?;
        let parents = HeldParents::new(path)?;
        let path = parents.resolved_path(path)?;
        let tracking = platform().track_operation_directory(parents.directory(), &path)?;
        let identity = platform().file_identity(&tracking)?;
        if expected.is_some_and(|expected| expected != identity) {
            return Err(io::Error::other(
                "Created archive root replaced; preserving it",
            ));
        }
        let room = Arc::new(HandleRoom::counted());
        let tree = DestinationTree::counted_in(&path, room.clone())?;
        if tree.retained_identity(&path)? != identity {
            return Err(io::Error::other("Archive destination changed"));
        }
        let path = tree.path().to_path_buf();
        Ok(Self {
            requested,
            tree: Some(tree),
            root: Owned {
                path,
                parent: parents.shared_directory(),
                tracking: Arc::new(tracking.into()),
                identity,
            },
            directories: HashMap::new(),
            files: HashMap::new(),
            links: HashMap::new(),
            name_bytes: 0,
            room,
            cleanup: true,
            remove_root,
            #[cfg(target_os = "windows")]
            recovery: None,
        })
    }
    pub fn created(path: &Path, file: &File) -> io::Result<Self> {
        Self::new_expected(path, true, Some(platform().file_identity(file)?))
    }
    pub fn temporary(parent: &Path) -> io::Result<Self> {
        Self::temporary_prefix(parent, ".oxyde-work-")
    }
    pub fn temporary_prefix(parent: &Path, prefix: &str) -> io::Result<Self> {
        let parents = HeldParents::new(&parent.join(".oxyde-work-root"))?;
        let path = parents
            .resolved_directory()
            .join(format!("{prefix}{}", uuid::Uuid::new_v4()));
        let file = platform().create_journal_directory(parents.directory(), &path, false)?;
        match Self::created(&path, &file) {
            Ok(tree) => Ok(tree),
            Err(error) => {
                if platform()
                    .remove_empty_operation_directory(
                        parents.directory(),
                        &path,
                        platform().file_identity(&file)?,
                    )
                    .is_err()
                {
                    super::archive_recovery::retained(
                        &platform()
                            .retained_file_path(&file, &path)
                            .unwrap_or(path.clone()),
                    );
                }
                Err(error)
            }
        }
    }
    pub fn path(&self) -> &Path {
        &self.root.path
    }
    fn resolved(&self, path: &Path) -> io::Result<PathBuf> {
        let relative = path
            .strip_prefix(self.path())
            .or_else(|_| path.strip_prefix(&self.requested))
            .map_err(|_| io::Error::other("Archive output is outside its root"))?;
        if relative
            .components()
            .any(|part| !matches!(part, std::path::Component::Normal(_)))
        {
            return Err(io::Error::other("Archive output is not a relative child"));
        }
        Ok(self.path().join(relative))
    }
    /// Sets aside the handles of `count` files or folders, to refuse them all beforehand.
    #[cfg(all(target_os = "windows", not(test)))]
    pub fn set_aside(&self, count: usize) -> io::Result<()> {
        self.room.set_aside(count)
    }
    /// Counts the handles of the entries to come in `room`, and first in what it set aside.
    #[cfg(all(target_os = "windows", not(test)))]
    pub fn draw_from(&mut self, room: HandleRoom) {
        self.room = Arc::new(room);
    }
    #[cfg(not(test))]
    pub fn folders(&self) -> usize {
        self.directories.len()
    }
    fn parent(&self, path: &Path) -> io::Result<&Arc<KeptFile>> {
        let parent = path
            .parent()
            .ok_or_else(|| io::Error::other("Missing archive parent"))?;
        if parent == self.path() {
            Ok(&self.root.tracking)
        } else {
            self.directories
                .get(parent)
                .map(|entry| &entry.tracking)
                .ok_or_else(|| io::Error::other("Archive parent is not owned"))
        }
    }
    fn capture_directory(&mut self, path: &Path) -> io::Result<()> {
        let handle = self.room.keep()?;
        let parent = Arc::clone(self.parent(path)?);
        let tracking = KeptFile::new(platform().track_operation_directory(&parent, path)?, handle);
        let identity = platform().file_identity(&tracking)?;
        if self.tree.as_ref().unwrap().retained_identity(path)? != identity {
            return Err(io::Error::other("Created archive directory changed"));
        }
        let old = self.directories.insert(
            path.into(),
            Owned {
                path: path.into(),
                parent,
                tracking: Arc::new(tracking),
                identity,
            },
        );
        self.name_bytes = self
            .name_bytes
            .saturating_sub(old.map_or(0, |entry| entry.path.as_os_str().len()))
            .saturating_add(path.as_os_str().len());
        self.check_journal_path(path)?;
        self.check_journal_budget()?;
        #[cfg(target_os = "windows")]
        if let Some(journal) = &self.recovery {
            journal
                .lock()
                .map_err(|_| io::Error::other("Cache proof poisoned"))?
                .created(path, &self.directories[path].tracking, true)?;
        }
        Ok(())
    }
    pub fn ensure_directory(&mut self, path: &Path) -> io::Result<()> {
        let path = self.resolved(path)?;
        let tree = self.tree.as_ref().unwrap();
        // Both handles of every new folder first: one created without its proof of
        // creation would escape the cleanup.
        let new = path
            .ancestors()
            .take_while(|folder| *folder != self.path() && !tree.retains(folder))
            .count();
        self.room.set_aside(2 * new)?;
        let mut created = Vec::new();
        let result = tree.ensure_directory(&path, &mut || Ok(()), &mut |path| {
            created.push(path.to_path_buf())
        });
        // Record creations even if a later component fails.
        let mut capture_error = None;
        for path in created {
            if let Err(error) = self.capture_directory(&path) {
                capture_error.get_or_insert(error);
            }
        }
        drop(result?);
        if let Some(error) = capture_error {
            return Err(error);
        }
        Ok(())
    }
    pub fn create_file(&mut self, path: &Path) -> io::Result<File> {
        let path = self.resolved(path)?;
        let path = path.as_path();
        self.ensure_directory(
            path.parent()
                .ok_or_else(|| io::Error::other("Missing archive parent"))?,
        )?;
        let parents =
            self.tree
                .as_ref()
                .unwrap()
                .file_parents(path, &mut || Ok(()), &mut |_| {})?;
        let handle = self.room.keep()?;
        let file = platform().create_operation_output(parents.directory(), path)?;
        let result = self.adopt_file(path, &file, handle);
        if let Err(error) = result {
            let _ = platform().remove_copied_file(&file, path);
            return Err(error);
        }
        Ok(file)
    }
    #[cfg(all(target_os = "windows", not(test)))]
    pub fn adopt_created_file(&mut self, path: &Path, file: &File) -> io::Result<()> {
        let path = self.resolved(path)?;
        let handle = self.room.keep()?;
        self.adopt_file(&path, file, handle)
    }
    /// The file `path` was renamed and has its name again: exFAT and FAT may identify it
    /// otherwise since.
    #[cfg(all(target_os = "windows", not(test)))]
    pub fn named_again(&mut self, path: &Path) -> io::Result<()> {
        let path = self.resolved(path)?;
        if let Some(entry) = self.files.get_mut(&path) {
            entry.identity = platform().file_identity(&entry.tracking)?;
        }
        Ok(())
    }
    fn adopt_file(&mut self, path: &Path, file: &File, handle: KeptHandle) -> io::Result<()> {
        let path = path.to_path_buf();
        let parent = Arc::clone(self.parent(&path)?);
        let tracking = KeptFile::new(platform().track_source_item(&parent, &path)?, handle);
        let identity = platform().file_identity(&tracking)?;
        if platform().file_identity(file)? != identity {
            return Err(io::Error::other("Created archive output changed"));
        }
        let old = self.files.insert(
            path.clone(),
            Owned {
                path: path.clone(),
                parent,
                tracking: Arc::new(tracking),
                identity,
            },
        );
        self.name_bytes = self
            .name_bytes
            .saturating_sub(old.map_or(0, |entry| entry.path.as_os_str().len()))
            .saturating_add(path.as_os_str().len());
        self.check_journal_path(&path)?;
        self.check_journal_budget()?;
        #[cfg(target_os = "windows")]
        if let Some(journal) = &self.recovery {
            journal
                .lock()
                .map_err(|_| io::Error::other("Cache proof poisoned"))?
                .created(&path, file, false)?;
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    pub fn adopt_created_directory(&mut self, path: &Path, file: &File) -> io::Result<()> {
        let path = self.resolved(path)?;
        let handle = self.room.keep()?;
        let parent = Arc::clone(self.parent(&path)?);
        let tracking = KeptFile::new(
            platform().track_operation_directory(&parent, &path)?,
            handle,
        );
        let identity = platform().file_identity(&tracking)?;
        if platform().file_identity(file)? != identity {
            return Err(io::Error::other("Created archive directory changed"));
        }
        let old = self.directories.insert(
            path.clone(),
            Owned {
                path: path.clone(),
                parent,
                tracking: Arc::new(tracking),
                identity,
            },
        );
        self.name_bytes = self
            .name_bytes
            .saturating_sub(old.map_or(0, |entry| entry.path.as_os_str().len()))
            .saturating_add(path.as_os_str().len());
        self.check_journal_path(&path)?;
        self.check_journal_budget()
    }
    fn check_journal_budget(&self) -> io::Result<()> {
        use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
        let limits = crate::utils::archive_limits::ArchiveLimits::WORKSPACE;
        if self.files.len() + self.directories.len() + self.links.len() > limits.max_entries {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                ArchiveLimitFailure {
                    kind: ArchiveLimitKind::Entries,
                    limit: limits.max_entries as u64,
                },
            ));
        }
        if self.name_bytes > 64 * 1024 * 1024 {
            return Err(io::Error::other("Archive workspace journal names exceeded"));
        }
        Ok(())
    }
    fn check_journal_path(&self, path: &Path) -> io::Result<()> {
        let relative = path.strip_prefix(self.path()).map_err(io::Error::other)?;
        if relative.components().count()
            > crate::utils::archive_limits::ArchiveLimits::WORKSPACE.max_depth
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                crate::models::error::ArchiveLimitFailure {
                    kind: crate::models::error::ArchiveLimitKind::Depth,
                    limit: crate::utils::archive_limits::ArchiveLimits::WORKSPACE.max_depth as u64,
                },
            ));
        }
        if relative.to_string_lossy().len() > crate::utils::archive_io_protocol::MAX_NAME {
            return Err(io::Error::other("Archive workspace name exceeded"));
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    pub fn identities(&self) -> HashMap<PathBuf, FileIdentity> {
        self.files
            .values()
            .chain(self.directories.values())
            .map(|entry| (entry.path.clone(), entry.identity))
            .collect()
    }
    #[cfg(target_os = "windows")]
    pub(super) fn recovery_root(&self) -> &File {
        &self.root.tracking
    }
    #[cfg(target_os = "windows")]
    pub(super) fn recovery_records(&self) -> impl Iterator<Item = (&Path, &File, bool)> {
        self.directories
            .values()
            .map(|entry| (entry.path.as_path(), &**entry.tracking, true))
            .chain(
                self.files
                    .values()
                    .map(|entry| (entry.path.as_path(), &**entry.tracking, false)),
            )
    }
    #[cfg(target_os = "windows")]
    pub(super) fn attach_recovery(
        &mut self,
        journal: Arc<Mutex<super::archive_open_cache::recovery::Journal>>,
    ) {
        self.recovery = Some(journal);
    }
    pub(super) fn before_cache_write(
        &self,
        _path: &Path,
        _file: &File,
        _data: &[u8],
    ) -> io::Result<()> {
        #[cfg(target_os = "windows")]
        if let Some(journal) = &self.recovery {
            journal
                .lock()
                .map_err(|_| io::Error::other("Cache proof poisoned"))?
                .before_write(_path, _file, _data)?;
        }
        Ok(())
    }
    pub(super) fn complete_cache_write(&self, _path: &Path, _file: &File) -> io::Result<()> {
        #[cfg(target_os = "windows")]
        if let Some(journal) = &self.recovery {
            journal
                .lock()
                .map_err(|_| io::Error::other("Cache proof poisoned"))?
                .complete(_path, _file)?;
        }
        Ok(())
    }
    /// The open cache: a proof on disk follows each write.
    pub(super) fn has_cache_proof(&self) -> bool {
        #[cfg(target_os = "windows")]
        return self.recovery.is_some();
        #[cfg(not(target_os = "windows"))]
        false
    }
    #[cfg(not(test))]
    pub(super) fn cache_write_observed(&self, _path: &Path) -> io::Result<()> {
        #[cfg(target_os = "windows")]
        if self.recovery.is_some() {
            crate::utils::archive_mutation_test::checkpoint(
                crate::utils::archive_mutation_test::Stage::CacheWritten,
                _path,
                self.path(),
            )?;
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    pub fn verify_owned(&self, path: &Path, file: &File) -> io::Result<()> {
        let expected = if path == self.path() {
            Some(self.root.identity)
        } else {
            self.files
                .get(path)
                .or_else(|| self.directories.get(path))
                .map(|entry| entry.identity)
        };
        if expected != Some(platform().file_identity(file)?) {
            return Err(crate::models::error::SourceSelectionFailure::changed(path));
        }
        Ok(())
    }
    #[cfg(target_os = "windows")]
    pub fn forget_removed(&mut self, path: &Path, identity: FileIdentity) -> io::Result<()> {
        let selected = self
            .files
            .get(path)
            .or_else(|| self.directories.get(path))
            .ok_or_else(|| io::Error::other("Removed archive source was not owned"))?;
        if selected.identity != identity {
            return Err(crate::models::error::SourceSelectionFailure::changed(path));
        }
        self.name_bytes = self.name_bytes.saturating_sub(path.as_os_str().len());
        self.files.remove(path);
        self.directories.remove(path);
        Ok(())
    }
    #[cfg(target_os = "windows")]
    pub fn root_identity(&self) -> FileIdentity {
        self.root.identity
    }
    #[cfg(target_os = "windows")]
    pub fn create_directory(&mut self, path: &Path) -> io::Result<()> {
        let path = self.resolved(path)?;
        self.room.set_aside(1)?;
        let file = platform().create_journal_directory(self.parent(&path)?, &path, false)?;
        self.adopt_created_directory(&path, &file)
    }
    #[cfg(target_os = "windows")]
    pub fn validate_rename(
        &self,
        source: &Path,
        destination: &Path,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        let source = self.resolved(source)?;
        let destination = self.resolved(destination)?;
        let selected = self
            .files
            .get(&source)
            .or_else(|| self.directories.get(&source))
            .ok_or_else(|| io::Error::other("Archive rename source is not owned"))?;
        let parent = self.parent(&source)?;
        let destination_parent = self.parent(&destination)?;
        let file = platform()
            .open_rename_item(parent, &source)
            .map_err(|e| io::Error::new(e.kind(), format!("Archive rename open: {e}")))?;
        if platform().file_identity(&file)? != selected.identity {
            return Err(io::Error::other(
                "Archive rename source replaced; preserving it",
            ));
        }
        checkpoint()?;
        match platform().track_source_item(destination_parent, &destination) {
            Ok(target)
                if platform().file_identity(&target)? == selected.identity
                    && super::item_rename::changes_only_case(&source, &destination)? => {}
            Ok(_) => {
                return Err(io::Error::new(
                    io::ErrorKind::AlreadyExists,
                    "Rename target already exists",
                ))
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        self.check_journal_path(&destination)?;
        Ok(())
    }
    #[cfg_attr(test, allow(dead_code))]
    pub fn remove_selected(
        &mut self,
        path: &Path,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        self.remove_all_selected(&[path], checkpoint)
    }
    /// Removes what `paths` name, with what the folders among them hold. An error leaves some.
    #[cfg_attr(test, allow(dead_code))]
    pub fn remove_all_selected(
        &mut self,
        paths: &[impl AsRef<Path>],
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        let selected = paths.iter().map(|path| self.resolved(path.as_ref()));
        let selected = selected.collect::<io::Result<HashSet<_>>>()?;
        let owned = selected
            .iter()
            .filter(|path| self.files.contains_key(*path));
        let mut files: Vec<_> = owned.cloned().collect();
        // A file has no descendants: removing each of many selected files
        // does not scan the whole tree.
        let single = files.len() == selected.len();
        let mut directories = HashSet::new();
        if !single {
            let within = |path: &Path| path.ancestors().any(|it| selected.contains(it));
            let owned = self.directories.keys().filter(|path| within(path));
            directories.extend(owned.cloned());
            let taken = |path: &Path| directories.contains(path) || selected.contains(path);
            let held = |path: &Path| path.parent().is_some_and(taken);
            let others = self.files.keys().filter(|path| !selected.contains(*path));
            files.extend(others.filter(|path| held(path)).cloned());
        }
        for key in files {
            checkpoint()?;
            let entry = self.files.remove(&key).unwrap();
            let result = entry.remove_file("Archive deletion source replaced; preserving it");
            if let Err(error) = result {
                self.files.insert(key, entry);
                return Err(error);
            }
            self.name_bytes = self.name_bytes.saturating_sub(entry.path.as_os_str().len());
            drop(entry); // Release the last tracker before deleting an empty ancestor.
        }
        if single {
            return Ok(());
        }
        let mut directories: Vec<_> = directories.into_iter().collect();
        directories.sort_by_key(|key| std::cmp::Reverse(key.components().count()));
        for key in directories {
            checkpoint()?;
            let entry = self.directories.remove(&key).unwrap();
            if let Err(error) = platform().remove_empty_operation_directory(
                &entry.parent,
                &entry.path,
                entry.identity,
            ) {
                self.directories.insert(key, entry);
                return Err(error);
            }
            self.name_bytes = self.name_bytes.saturating_sub(entry.path.as_os_str().len());
            drop(entry);
        }
        Ok(())
    }
    #[cfg(test)]
    pub fn check(&self) -> io::Result<()> {
        self.tree.as_ref().unwrap().check_all(&mut || Ok(()))
    }
    pub fn check_at(&self, directory: &Path) -> io::Result<()> {
        self.tree
            .as_ref()
            .unwrap()
            .check_directory(directory, &mut || Ok(()))
    }
    pub fn check_controlled(
        &self,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<()> {
        self.tree.as_ref().unwrap().check_all(checkpoint)
    }
    /// The folder of an output, checked and held for as long as the value lives.
    pub fn held_parents(&self, path: &Path) -> io::Result<HeldParents> {
        self.tree
            .as_ref()
            .unwrap()
            .file_parents(path, &mut || Ok(()), &mut |_| {})
    }
    pub fn mark(&self, path: &Path, file: &File, data: &[u8]) -> io::Result<()> {
        let parents = self.held_parents(path)?;
        platform().write_archive_output_provenance(parents.directory(), file, path, data)
    }
    /// Release rename guards for workspace editing; identity trackers remain alive.
    pub fn release(&mut self) {
        self.tree.take();
    }
    /// The tree stays for a private owner, which removes it itself; nothing is published.
    #[cfg(not(target_os = "windows"))]
    pub fn hand_over(&mut self) {
        self.cleanup = false;
        self.release();
    }
    pub fn keep(&mut self) {
        super::archive_recovery::published(self.path());
        self.cleanup = false;
        self.release();
    }
}

/// What an extraction adds once its files are written.
#[cfg_attr(test, allow(dead_code))]
impl OwnedTree {
    /// Gives a file of the tree one more name. Fails with `Unsupported` where files have one.
    pub fn link_file(&mut self, source: &Path, path: &Path) -> io::Result<()> {
        let (source, path) = (self.resolved(source)?, self.resolved(path)?);
        self.ensure_directory(
            path.parent()
                .ok_or_else(|| io::Error::other("Missing archive parent"))?,
        )?;
        let from = self
            .files
            .get(&source)
            .ok_or_else(|| io::Error::other("Archive link source is not owned"))?;
        let parents = self.held_parents(&path)?;
        let handle = self.room.keep()?;
        platform().create_hard_link(
            &from.tracking,
            &from.parent,
            &source,
            parents.directory(),
            &path,
        )?;
        let file = platform().open_copied_file(parents.directory(), &path)?;
        self.adopt_file(&path, &file, handle).inspect_err(|_| {
            let _ = platform().remove_copied_file(&file, &path);
        })
    }
    /// Creates a symbolic link, never in place of another item, and reads it back.
    pub fn create_link(&mut self, path: &Path, target: &LinkTarget) -> io::Result<()> {
        let path = self.resolved(path)?;
        self.ensure_directory(
            path.parent()
                .ok_or_else(|| io::Error::other("Missing archive parent"))?,
        )?;
        let parents = self.held_parents(&path)?;
        let handle = self.room.keep()?;
        let parent = Arc::clone(self.parent(&path)?);
        let link = platform().create_link(parents.directory(), &path, target, false)?;
        let identity = platform().file_identity(&link)?;
        let written = platform().source_link_target(&link, &link.metadata()?);
        self.links.insert(
            path.clone(),
            Owned {
                path: path.clone(),
                parent,
                tracking: Arc::new(KeptFile::new(link, handle)),
                identity,
            },
        );
        if written.transpose()?.as_ref() != Some(target) {
            return Err(io::Error::other("Created archive link changed"));
        }
        self.name_bytes = self.name_bytes.saturating_add(path.as_os_str().len());
        self.check_journal_path(&path)?;
        self.check_journal_budget()
    }
    /// The content of a file of the tree, to copy it.
    pub fn open_file(&self, path: &Path) -> io::Result<File> {
        let path = self.resolved(path)?;
        platform().open_copied_file(self.parent(&path)?, &path)
    }
    /// The permissions of a file or a folder of the tree.
    pub fn set_mode(&self, path: &Path, mode: u32) -> io::Result<()> {
        let path = self.resolved(path)?;
        let entry = self
            .files
            .get(&path)
            .or_else(|| self.directories.get(&path))
            .ok_or_else(|| io::Error::other("Archive item is not owned"))?;
        platform().set_created_mode(&entry.tracking, mode)
    }
}

impl Drop for OwnedTree {
    fn drop(&mut self) {
        self.release();
        if !self.cleanup {
            return;
        }
        // A cancelled operation drops its tree while its broker scope is still
        // stopping; that scope must not abort the removals.
        let _cleanup_io = platform().suspend_broker_io_cancellation();
        let mut preserved = false;
        for (_, entry) in self.links.drain() {
            let result = platform().remove_link(&entry.parent, &entry.path, &mut |link| {
                if platform().file_identity(link)? != entry.identity {
                    return Err(io::Error::other("Archive link replaced; preserving it"));
                }
                Ok(())
            });
            if let Err(error) = result {
                if error.kind() != io::ErrorKind::NotFound {
                    preserved = true;
                    log::warn!(
                        "Archive cleanup preserved {}: {error}",
                        entry.path.display()
                    );
                }
            }
        }
        let files = self.files.drain().map(|(_, entry)| entry).collect();
        for entry in remove_together(files) {
            if let Err(error) = entry.remove_file("Archive output replaced; preserving it") {
                if error.kind() != io::ErrorKind::NotFound {
                    preserved = true;
                    log::warn!(
                        "Archive cleanup preserved {}: {error}",
                        entry.path.display()
                    );
                }
            }
        }
        let mut directories: Vec<_> = self.directories.drain().map(|(_, entry)| entry).collect();
        directories.sort_by_key(|entry| std::cmp::Reverse(entry.path.components().count()));
        for entry in directories {
            if let Err(error) = platform().remove_empty_operation_directory(
                &entry.parent,
                &entry.path,
                entry.identity,
            ) {
                if error.kind() != io::ErrorKind::NotFound {
                    preserved = true;
                    log::warn!(
                        "Archive cleanup preserved {}: {error}",
                        entry.path.display()
                    );
                }
            }
        }
        if self.remove_root {
            if let Err(error) = platform().remove_empty_operation_directory(
                &self.root.parent,
                self.path(),
                self.root.identity,
            ) {
                if error.kind() == io::ErrorKind::NotFound {
                    preserved |= platform()
                        .retained_file_path(&self.root.tracking, self.path())
                        .is_ok_and(|path| path != self.path());
                }
                if error.kind() != io::ErrorKind::NotFound {
                    preserved = true;
                    log::warn!(
                        "Archive recovery retained at {}: {error}",
                        self.path().display()
                    );
                }
            } else {
                preserved = false;
            }
        }
        if preserved {
            let path = platform()
                .retained_file_path(&self.root.tracking, self.path())
                .unwrap_or_else(|_| self.path().to_path_buf());
            super::archive_recovery::retained(&path);
        }
    }
}

#[cfg(test)]
#[path = "archive_owned_tree/tests/shared_handles.rs"]
mod shared_handle_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;
    #[test]
    fn recovery_reports_the_current_name_of_a_retained_root() {
        let temp = tempfile::tempdir().unwrap();
        let moved = temp.path().join("moved");
        let result = super::super::archive_recovery::scope::<(), String>(|| {
            let mut tree = OwnedTree::temporary(temp.path()).unwrap();
            let original = tree.path().to_path_buf();
            tree.release();
            std::fs::rename(original, &moved).unwrap();
            drop(tree);
            Ok(())
        })
        .unwrap_err();
        let report = crate::models::error::ArchiveRecoveryFailure::from_message(&result).unwrap();
        assert!(report.completed);
        assert_eq!(
            Path::new(&report.locations[0]),
            std::fs::canonicalize(&moved).unwrap()
        );
        assert!(moved.is_dir());
    }
    #[test]
    fn business_mutations_keep_creation_proofs_and_preserve_unknown_children() {
        let temp = tempfile::tempdir().unwrap();
        let mut tree = OwnedTree::temporary(temp.path()).unwrap();
        let root = tree.path().to_path_buf();
        assert_eq!(
            tree.root_identity(),
            platform().file_identity(&tree.root.tracking).unwrap()
        );
        drop(tree.create_file(&root.join("folder/owned")).unwrap());
        drop(tree.create_file(&root.join("single")).unwrap());
        tree.release();
        tree.create_directory(&root.join("added")).unwrap();
        let selected = platform()
            .track_operation_directory(&tree.root.tracking, &root.join("added"))
            .unwrap();
        tree.verify_owned(&root.join("added"), &selected).unwrap();
        let identity = platform().file_identity(&selected).unwrap();
        drop(selected);
        platform()
            .remove_empty_operation_directory(&tree.root.tracking, &root.join("added"), identity)
            .unwrap();
        tree.forget_removed(&root.join("added"), identity).unwrap();
        tree.create_directory(&root.join("added")).unwrap();
        tree.validate_rename(&root.join("folder"), &root.join("renamed"), &mut || Ok(()))
            .unwrap();
        assert!(tree.identities().contains_key(&root.join("folder/owned")));
        std::fs::write(root.join("folder/foreign"), b"keep").unwrap();
        assert!(tree
            .remove_selected(&root.join("folder"), &mut || Ok(()))
            .is_err());
        assert_eq!(std::fs::read(root.join("folder/foreign")).unwrap(), b"keep");
        assert!(!root.join("folder/owned").exists());
        tree.remove_selected(&root.join("added"), &mut || Ok(()))
            .unwrap();
        tree.remove_selected(&root.join("single"), &mut || Ok(()))
            .unwrap();
        assert!(!root.join("single").exists());
        let names: usize = tree
            .files
            .keys()
            .chain(tree.directories.keys())
            .map(|path| path.as_os_str().len())
            .sum();
        assert_eq!(tree.name_bytes, names);
        drop(tree);
        assert!(!root.join("added").exists());
        assert_eq!(std::fs::read(root.join("folder/foreign")).unwrap(), b"keep");
    }
    #[test]
    fn selected_folders_and_files_leave_together_with_what_they_hold() {
        let temp = tempfile::tempdir().unwrap();
        let mut tree = OwnedTree::temporary(temp.path()).unwrap();
        let root = tree.path().to_path_buf();
        for name in ["a/b/1", "a/2", "ab/3", "c/d/4", "c/5", "6", "7"] {
            drop(tree.create_file(&root.join(name)).unwrap());
        }
        tree.release();
        // One inside another, a file, and one that is no longer there.
        let paths = ["a", "a/b", "c/d", "6", "gone"].map(|name| root.join(name));
        tree.remove_all_selected(&paths, &mut || Ok(())).unwrap();
        let left = |kept: &HashMap<PathBuf, Owned>| {
            let names = kept.keys().map(|path| path.strip_prefix(&root).unwrap());
            let mut names: Vec<_> = names.map(Path::to_path_buf).collect();
            names.sort();
            names
        };
        assert_eq!(
            left(&tree.files),
            ["7", "ab/3", "c/5"].map(|name| PathBuf::from(name))
        );
        assert_eq!(
            left(&tree.directories),
            ["ab", "c"].map(|name| PathBuf::from(name))
        );
        for (name, there) in [("a", false), ("ab/3", true), ("c/d", false), ("6", false)] {
            assert_eq!(root.join(name).exists(), there, "{name}");
        }
        assert!(root.join("7").exists() && root.join("c/5").exists());
    }
    #[test]
    fn many_outputs_leave_together_except_a_replaced_one() {
        let temp = tempfile::tempdir().unwrap();
        let mut tree = OwnedTree::temporary(temp.path()).unwrap();
        let root = tree.path().to_path_buf();
        for index in 0..300 {
            drop(
                tree.create_file(&root.join(format!("{}/{index}", index % 7)))
                    .unwrap(),
            );
        }
        // Two names of one file, side by side.
        for index in 0..100 {
            let path = root.join(format!("{}/{index}", index % 7));
            tree.link_file(&path, &path.with_extension("link")).unwrap();
        }
        tree.release();
        let replaced = root.join("3/101");
        std::fs::remove_file(&replaced).unwrap();
        std::fs::write(&replaced, b"foreign").unwrap();
        drop(tree);
        assert_eq!(std::fs::read(&replaced).unwrap(), b"foreign");
        let left = walkdir::WalkDir::new(&root).into_iter().flatten().count();
        assert_eq!(
            left, 3,
            "the root, one folder and the file of another program"
        );
    }
    #[test]
    fn cleanup_preserves_foreign_children_and_removes_only_owned_outputs() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("extracted");
        std::fs::create_dir(&root).unwrap();
        let mut tree = OwnedTree::new(&root, true).unwrap();
        let path = root.join("new/owned");
        let mut output = tree.create_file(&path).unwrap();
        output.write_all(b"owned").unwrap();
        let marked = tree.path().join("new/owned");
        tree.mark(&marked, &output, b"[ZoneTransfer]\r\nZoneId=3\r\n")
            .unwrap();
        drop(output);
        tree.check().unwrap();
        tree.check_at(tree.path()).unwrap();
        tree.check_controlled(&mut || Ok(())).unwrap();
        std::fs::write(root.join("new/foreign"), b"keep").unwrap();
        drop(tree);
        assert!(!path.exists());
        assert_eq!(std::fs::read(root.join("new/foreign")).unwrap(), b"keep");
    }
    #[test]
    fn cleanup_preserves_replacement_with_reused_name() {
        let temp = tempfile::tempdir().unwrap();
        let mut tree = OwnedTree::new(temp.path(), false).unwrap();
        let path = temp.path().join("owned");
        drop(tree.create_file(&path).unwrap());
        tree.release();
        std::fs::remove_file(&path).unwrap();
        std::fs::write(&path, b"foreign").unwrap();
        drop(tree);
        assert_eq!(std::fs::read(path).unwrap(), b"foreign");
    }
    #[test]
    fn successful_outputs_are_kept_and_failed_empty_roots_are_removed() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("failed");
        std::fs::create_dir(&root).unwrap();
        let mut tree = OwnedTree::new(&root, true).unwrap();
        tree.ensure_directory(&root.join("a/b")).unwrap();
        drop(tree);
        assert!(!root.exists());
        let mut tree = OwnedTree::new(temp.path(), false).unwrap();
        let path = temp.path().join("kept");
        drop(tree.create_file(&path).unwrap());
        tree.keep();
        drop(tree);
        assert!(path.exists());
        let tree = OwnedTree::temporary(temp.path()).unwrap();
        let empty = tree.path().to_path_buf();
        drop(tree);
        assert!(!empty.exists());
    }
}
