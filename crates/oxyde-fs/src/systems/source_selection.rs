//! Capture sources before traversal and bind every child to its opened parent.
use super::kept_handles::{HandleRoom, KeptFile};
use super::link_moves::NotMoved;
use super::path_parents::HeldParents;
use crate::{
    models::{
        error::SourceSelectionFailure,
        transaction::{HistoryFileIdentity, HistoryLink, HistoryLinkIdentity},
    },
    platform::{platform, LinkTarget},
};
use std::{
    fs::{File, Metadata},
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

struct BoundDirectory {
    file: Arc<KeptFile>,
    room: Arc<HandleRoom>,
    resolved: PathBuf,
    root: Arc<HeldParents>,
    ancestor: Option<Arc<BoundDirectory>>,
}
impl Drop for BoundDirectory {
    fn drop(&mut self) {
        // Avoid recursive Arc destruction on very deep source trees.
        let mut ancestor = self.ancestor.take();
        while let Some(parent) = ancestor {
            match Arc::try_unwrap(parent) {
                Ok(mut parent) => ancestor = parent.ancestor.take(),
                Err(_) => break,
            }
        }
    }
}
impl BoundDirectory {
    fn parents(&self) -> io::Result<HeldParents> {
        let mut ancestors = Vec::new();
        let mut ancestor = self.ancestor.as_deref();
        while let Some(parent) = ancestor {
            ancestors.push(parent.file.clone());
            ancestor = parent.ancestor.as_deref();
        }
        self.root
            .with_bound_directory(self.file.clone(), ancestors, self.resolved.clone())
    }
}

#[derive(Clone)]
pub(super) struct SelectedFile {
    path: PathBuf,
    parent: Arc<BoundDirectory>,
    identity: HistoryFileIdentity,
    pub size: u64,
}
impl SelectedFile {
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn parents(&self) -> io::Result<HeldParents> {
        self.parent.parents()
    }
    pub fn volume(&self) -> u64 {
        self.identity.volume()
    }
    pub fn resolved_path(&self) -> PathBuf {
        self.parent.resolved.join(self.path.file_name().unwrap())
    }
    /// The file its name leads to now, in the same held folder: programs save by replacing.
    /// This one when no ordinary file has that name.
    pub fn again(&self) -> Self {
        SelectedEntry::child(self.path.clone(), Arc::clone(&self.parent))
            .and_then(SelectedEntry::into_file)
            .unwrap_or_else(|_| self.clone())
    }
    pub fn verify(&self, file: &File) -> io::Result<()> {
        let metadata = file.metadata()?;
        if !platform().is_ordinary_file(file, &metadata) {
            return Err(SourceSelectionFailure::changed(&self.path));
        }
        match self.identity.matches(file) {
            Ok(true) => Ok(()),
            Ok(false) => Err(SourceSelectionFailure::changed(&self.path)),
            Err(_) => Err(SourceSelectionFailure::unverified(&self.path)),
        }
    }
    pub fn open_copy(&self) -> io::Result<(HeldParents, File)> {
        let parents = self.parents()?;
        let file = platform()
            .open_copy_source(parents.directory(), &self.resolved_path())
            .map_err(|error| self.open_error(error))?;
        self.verify(&file)?;
        Ok((parents, file))
    }
    pub fn open_error(&self, error: io::Error) -> io::Error {
        /// Windows, without the driver that gives the content of the file.
        const CANT_ACCESS_FILE: i32 = 1920;
        if error.kind() == io::ErrorKind::NotFound {
            SourceSelectionFailure::changed(&self.path)
        } else if error.raw_os_error() == Some(CANT_ACCESS_FILE) {
            SourceSelectionFailure::special(&self.path)
        } else {
            // Native no-follow opening can reject a newly installed directory or
            // link before returning a handle. Classify only a verified replacement;
            // otherwise preserve the actual access/sharing/network error.
            if let Ok(current) = platform().track_source_item(&self.parent.file, &self.path) {
                if let Err(changed) = self.verify(&current) {
                    return changed;
                }
            }
            error
        }
    }
}

/// A link transferred as a link, in its held folder.
#[derive(Clone)]
pub(super) struct SelectedLink {
    parent: Arc<BoundDirectory>,
    link: FoundLink,
}

/// A link as it was found, without its folder: its own identity and what it leads to, captured
/// without following it. Its clones and its record in the history follow it once made again.
#[derive(Clone, Debug)]
pub(super) struct FoundLink {
    path: PathBuf,
    identity: HistoryLinkIdentity,
    target: LinkTarget,
}
impl SelectedLink {
    pub fn path(&self) -> &Path {
        &self.link.path
    }
    pub fn resolved_path(&self) -> PathBuf {
        self.parent.resolved.join(self.path().file_name().unwrap())
    }
    pub fn target(&self) -> &LinkTarget {
        &self.link.target
    }
    /// Whether it never asks nor fails: a link Windows keeps for old programs (`My Music` in
    /// Documents), unless the user chose it itself. As in Explorer, a copy leaves it out, and a
    /// move takes it along if it can.
    pub fn goes_quietly(&self, sources: &[PathBuf]) -> bool {
        self.link.target.is_compatibility() && !sources.contains(&self.link.path)
    }
    /// The link alone, its folder no longer held.
    pub fn found(self) -> FoundLink {
        self.link
    }
    /// The link its name leads to now, as for a file.
    pub fn again(&self) -> Self {
        SelectedEntry::child(self.link.path.clone(), Arc::clone(&self.parent))
            .ok()
            .and_then(|entry| entry.link)
            .unwrap_or_else(|| self.clone())
    }
    /// Remove this same link, once its copy is in place.
    pub fn remove(&self) -> io::Result<()> {
        self.link.remove_from(&self.parent.file)
    }
    /// Whether nothing has its name any more in its held folder.
    pub fn gone(&self) -> bool {
        super::copied_source::gone(&self.parent.file, self.path())
    }
    /// Confirm through the held parent that the same link still has the same target.
    pub fn verify(&self) -> io::Result<()> {
        self.proof().map(drop)
    }
    /// The link itself, confirmed as `verify` does.
    pub fn proof(&self) -> io::Result<File> {
        let current = platform()
            .track_source_item(&self.parent.file, self.path())
            .map_err(|error| match error.kind() {
                io::ErrorKind::NotFound => SourceSelectionFailure::changed(self.path()),
                _ => error,
            })?;
        self.link.matches(&current)?;
        Ok(current)
    }
    /// Move this same link into the held destination parent and return it.
    pub fn move_to(
        &self,
        parent: &File,
        destination: &Path,
        replace: bool,
    ) -> Result<File, NotMoved> {
        super::link_moves::try_move_link(
            &self.parent.file,
            self.path(),
            parent,
            destination,
            self.target(),
            replace,
            &mut |current| self.link.matches(current),
        )
        .map_err(|refused| match refused.error.kind() {
            io::ErrorKind::NotFound if !super::link_moves::source_kept(&refused.error) => {
                SourceSelectionFailure::changed(self.path()).into()
            }
            _ => refused,
        })
    }
}

impl FoundLink {
    pub fn path(&self) -> &Path {
        &self.path
    }
    /// Remove this same link from its held folder.
    pub fn remove_from(&self, folder: &File) -> io::Result<()> {
        platform().remove_link(folder, &self.path, &mut |current| self.matches(current))
    }
    /// Make it again in its held folder.
    pub fn put_back(&self, folder: &File) -> io::Result<()> {
        self.identity.refresh(None);
        let created = platform().create_link(folder, &self.path, &self.target, false)?;
        self.identity.refresh_from_file(&created)
    }
    /// It left with its folder.
    pub fn left(&self) {
        self.identity.refresh(None);
    }
    /// As the history keeps one that is where it was, or is to be again.
    pub fn record(&self) -> HistoryLink {
        HistoryLink {
            source: self.path.clone(),
            path: self.path.clone(),
            target: self.target.clone(),
            identity: self.identity.clone(),
        }
    }
    pub fn recorded(link: &HistoryLink) -> Self {
        Self {
            path: link.path.clone(),
            identity: link.identity.clone(),
            target: link.target.clone(),
        }
    }
    fn matches(&self, current: &File) -> io::Result<()> {
        let metadata = current.metadata()?;
        let target = platform().source_link_target(current, &metadata);
        let Some(identity) = self.identity.snapshot() else {
            return Err(SourceSelectionFailure::unverified(&self.path));
        };
        match (identity.matches(current), target) {
            (Ok(true), Some(Ok(target))) if target == self.target => Ok(()),
            (Ok(_), Some(Ok(_)) | None) => Err(SourceSelectionFailure::changed(&self.path)),
            _ => Err(SourceSelectionFailure::unverified(&self.path)),
        }
    }
}

/// The folders holding selected sources, held once for all the sources they hold:
/// tens of thousands of files chosen in one folder share its handles instead of
/// each holding the whole chain of its folders.
#[derive(Default)]
pub struct SelectionParents {
    held: std::collections::HashMap<PathBuf, Arc<BoundDirectory>>,
    room: Arc<HandleRoom>,
}

impl SelectionParents {
    /// The folders selected beneath are counted where their operation counts its handles.
    pub fn counted_in(room: Arc<HandleRoom>) -> Self {
        Self {
            room,
            ..Self::default()
        }
    }
    fn parent_of(&mut self, path: &Path) -> io::Result<Arc<BoundDirectory>> {
        let absolute = std::path::absolute(path)?;
        let key = absolute
            .parent()
            .ok_or_else(|| io::Error::other("Path has no parent"))?
            .to_path_buf();
        if let Some(parent) = self.held.get(&key) {
            return Ok(Arc::clone(parent));
        }
        let root = Arc::new(HeldParents::counted_in(path, &self.room)?);
        let parent = Arc::new(BoundDirectory {
            file: root.shared_directory(),
            room: self.room.clone(),
            resolved: root.resolved_directory().to_path_buf(),
            root,
            ancestor: None,
        });
        self.held.insert(key, Arc::clone(&parent));
        Ok(parent)
    }
}

#[derive(Clone)]
pub struct SelectedEntry {
    path: PathBuf,
    parent: Arc<BoundDirectory>,
    directory: Option<Arc<BoundDirectory>>,
    file: Option<SelectedFile>,
    link: Option<SelectedLink>,
}
impl SelectedEntry {
    #[cfg(test)]
    pub(super) fn select(path: &Path) -> io::Result<Self> {
        Self::select_in(path, &mut SelectionParents::default())
    }
    /// Selects `path` bound to its folder as `parents` holds it, held there first.
    pub fn select_in(path: &Path, parents: &mut SelectionParents) -> io::Result<Self> {
        let parent = parents.parent_of(path)?;
        Self::child(path.to_path_buf(), parent)
    }
    fn child(path: PathBuf, parent: Arc<BoundDirectory>) -> io::Result<Self> {
        let captured = platform().track_source_item(&parent.file, &path)?;
        let metadata: Metadata = captured.metadata()?;
        if let Some(target) = platform().source_link_target(&captured, &metadata) {
            let link = SelectedLink {
                parent: Arc::clone(&parent),
                link: FoundLink {
                    path: path.clone(),
                    identity: HistoryLinkIdentity::from_file(&captured)
                        .map_err(|_| SourceSelectionFailure::unverified(&path))?,
                    target: target?,
                },
            };
            return Ok(Self {
                path,
                parent,
                directory: None,
                file: None,
                link: Some(link),
            });
        }
        let ordinary = match metadata.is_dir() {
            true => !platform().file_attributes(&metadata, "").2,
            false => platform().is_ordinary_file(&captured, &metadata),
        };
        if !ordinary {
            return Err(SourceSelectionFailure::special(&path));
        }
        let identity = HistoryFileIdentity::from_file(&captured)
            .map_err(|_| SourceSelectionFailure::unverified(&path))?;
        let (directory, file) = if metadata.is_dir() {
            let handle = parent.room.keep()?;
            let reader = platform().open_source_directory(&parent.file, &path)?;
            if !identity.matches(&reader)? {
                return Err(SourceSelectionFailure::changed(&path));
            }
            (
                Some(Arc::new(BoundDirectory {
                    file: Arc::new(KeptFile::new(reader, handle)),
                    room: Arc::clone(&parent.room),
                    resolved: parent.resolved.join(path.file_name().unwrap()),
                    root: Arc::clone(&parent.root),
                    ancestor: Some(Arc::clone(&parent)),
                })),
                None,
            )
        } else {
            (
                None,
                Some(SelectedFile {
                    path: path.clone(),
                    parent: Arc::clone(&parent),
                    identity,
                    size: metadata.len(),
                }),
            )
        };
        Ok(Self {
            path,
            parent,
            directory,
            file,
            link: None,
        })
    }
    pub fn path(&self) -> &Path {
        &self.path
    }
    pub fn resolved_path(&self) -> PathBuf {
        self.parent.resolved.join(self.path.file_name().unwrap())
    }
    pub fn is_dir(&self) -> bool {
        self.directory.is_some()
    }
    /// Whether it is a link that leaves without a word, as `SelectedLink::goes_quietly`.
    pub fn goes_quietly(&self, sources: &[PathBuf]) -> bool {
        self.link().is_some_and(|link| link.goes_quietly(sources))
    }
    pub fn is_link(&self) -> bool {
        self.link().is_some()
    }
    /// What it leads to, when it is a link.
    pub fn link_target(&self) -> Option<&LinkTarget> {
        self.link().map(SelectedLink::target)
    }
    pub(super) fn link(&self) -> Option<&SelectedLink> {
        self.link.as_ref()
    }
    /// Whether one rename can move this held directory into `destination`.
    pub(super) fn renames_into(&self, destination: &File) -> io::Result<bool> {
        match &self.directory {
            Some(directory) => platform().same_mount(&directory.file, destination),
            None => Ok(false),
        }
    }
    /// Identity of the held directory, for a rename that must move that same folder.
    pub(super) fn directory_identity(&self) -> io::Result<HistoryFileIdentity> {
        let directory = self
            .directory
            .as_ref()
            .ok_or_else(|| io::Error::other("Selected source is not a directory"))?;
        HistoryFileIdentity::from_file(&directory.file)
    }
    /// Attributes of the held directory, read before its listing changes its access date.
    /// Unreadable extended attributes are reported and left out.
    pub(super) fn directory_attributes(&self) -> io::Result<crate::platform::DirectoryAttributes> {
        let directory = &self
            .directory
            .as_ref()
            .ok_or_else(|| io::Error::other("Selected source is not a directory"))?
            .file;
        let extended = platform()
            .extended_attributes(directory)
            .unwrap_or_else(|error| {
                log::warn!(
                    "Extended attributes of {} not read: {error}",
                    self.path.display()
                );
                Default::default()
            });
        Ok(crate::platform::DirectoryAttributes {
            metadata: directory.metadata()?,
            mode: None,
            extended,
        })
    }
    pub(super) fn into_file(self) -> io::Result<SelectedFile> {
        self.file
            .ok_or_else(|| io::Error::other("Selected source is not a file"))
    }
    pub fn size(&self) -> u64 {
        self.file.as_ref().map_or(0, |file| file.size)
    }
    /// Keep the same object and its namespace held through encoder consumption.
    pub fn open_archive(&self) -> io::Result<(HeldParents, File)> {
        if let Some(file) = &self.file {
            return file.open_copy();
        }
        if let Some(link) = &self.link {
            return Ok((self.parent.parents()?, link.proof()?));
        }
        let directory = self
            .directory
            .as_ref()
            .ok_or_else(|| SourceSelectionFailure::unverified(&self.path))?;
        let metadata = directory.file.metadata()?;
        if !metadata.is_dir() || platform().file_attributes(&metadata, "").2 {
            return Err(SourceSelectionFailure::changed(&self.path));
        }
        Ok((self.parent.parents()?, directory.file.try_clone()?))
    }
    pub fn open_retained_archive(&self, input: &File) -> io::Result<(HeldParents, File)> {
        use std::io::{Seek, SeekFrom};
        let selected = self
            .file
            .as_ref()
            .ok_or_else(|| SourceSelectionFailure::changed(&self.path))?;
        selected.verify(input)?;
        let mut file = input.try_clone()?;
        file.seek(SeekFrom::Start(0))?;
        Ok((selected.parents()?, file))
    }
    pub(super) fn capture_directory(
        &self,
        destination: &Path,
        sources: &mut super::source_directories::SourceDirectories,
    ) -> io::Result<()> {
        let directory = self
            .directory
            .as_ref()
            .ok_or_else(|| io::Error::other("Selected source is not a directory"))?;
        sources.capture_bound(
            &self.path,
            destination,
            self.parent.parents()?,
            &directory.file,
        )
    }
}

pub struct SourceWalk {
    stack: Vec<Step>,
    pending: Option<SelectedEntry>,
    capacity: Option<(usize, usize)>,
    /// Whether an item that cannot be read stops the walk only until the caller decides.
    names_unread: bool,
    unread: Option<Unread>,
}

enum Step {
    Entry(SelectedEntry),
    Unread(Unread, io::Error),
}

/// What a walk could not read.
enum Unread {
    /// The content of this folder, already returned.
    Listing(Box<SelectedEntry>),
    Child(PathBuf, Arc<BoundDirectory>),
}

impl SourceWalk {
    pub fn new(root: SelectedEntry) -> Self {
        Self {
            stack: vec![Step::Entry(root)],
            pending: None,
            capacity: None,
            names_unread: false,
            unread: None,
        }
    }
    /// Goes on past an item that cannot be read: `next` fails for that item alone, which
    /// `unread` names, and the walk continues without it or `again` with it.
    pub fn naming_unread(mut self) -> Self {
        self.names_unread = true;
        self
    }
    /// The item the last failure of `next` concerns, and whether it is a folder already
    /// returned, whose content cannot be listed.
    pub fn unread(&self) -> Option<(&Path, bool)> {
        self.unread.as_ref().map(|unread| match unread {
            Unread::Listing(folder) => (folder.path(), true),
            Unread::Child(path, _) => (path.as_path(), false),
        })
    }
    /// Reads again the item `unread` names.
    pub fn again(&mut self) {
        match self.unread.take() {
            Some(Unread::Listing(folder)) => self.pending = Some(*folder),
            Some(Unread::Child(path, parent)) => {
                match SelectedEntry::child(path.clone(), Arc::clone(&parent)) {
                    Ok(entry) => self.stack.push(Step::Entry(entry)),
                    // Removed meanwhile, as `listed` accepts.
                    Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                    Err(error) => self
                        .stack
                        .push(Step::Unread(Unread::Child(path, parent), error)),
                }
            }
            None => {}
        }
    }
    pub fn skip_current_dir(&mut self) {
        self.pending = None;
    }
    pub fn bound_pending(&mut self, remaining: usize, limit: usize) {
        self.capacity = Some((remaining, limit));
    }
    pub fn next(
        &mut self,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Option<SelectedEntry>> {
        self.unread = None;
        checkpoint()?;
        if let Some(entry) = self.pending.take() {
            match self.listed(&entry, checkpoint) {
                Ok(children) => self.stack.extend(children.into_iter().rev()),
                Err(error) => {
                    self.unread = self.names_unread.then(|| Unread::Listing(Box::new(entry)));
                    return Err(error);
                }
            }
        }
        match self.stack.pop() {
            None => Ok(None),
            Some(Step::Unread(unread, error)) => {
                self.unread = Some(unread);
                Err(error)
            }
            Some(Step::Entry(entry)) => {
                if entry.is_dir() {
                    self.pending = Some(entry.clone());
                }
                Ok(Some(entry))
            }
        }
    }
    /// The items of a folder, in the order of its listing.
    fn listed(
        &self,
        entry: &SelectedEntry,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
    ) -> io::Result<Vec<Step>> {
        let directory = entry
            .directory
            .as_ref()
            .ok_or_else(|| io::Error::other("Selected source is not a directory"))?;
        let metadata = directory.file.metadata()?;
        if !metadata.is_dir() || platform().file_attributes(&metadata, "").2 {
            return Err(SourceSelectionFailure::changed(&entry.path));
        }
        let mut children = Vec::new();
        platform().enumerate_source_directory(&directory.file, &mut |name| {
            checkpoint()?;
            if let Some((remaining, limit)) = self.capacity {
                if self.stack.len().saturating_add(children.len()) >= remaining {
                    return Err(io::Error::new(
                        io::ErrorKind::InvalidData,
                        crate::models::error::ArchiveLimitFailure {
                            kind: crate::models::error::ArchiveLimitKind::Entries,
                            limit: limit as u64,
                        },
                    ));
                }
            }
            let path = entry.path.join(name);
            match SelectedEntry::child(path.clone(), Arc::clone(directory)) {
                Ok(child) => children.push(Step::Entry(child)),
                // Removed between the listing and its capture (a browser cache, a build
                // folder): it is no longer part of the source, and the rest still is.
                Err(error) if error.kind() == io::ErrorKind::NotFound => {}
                Err(error) if self.names_unread => {
                    let unread = Unread::Child(path, Arc::clone(directory));
                    children.push(Step::Unread(unread, error));
                }
                Err(error) => return Err(error),
            }
            Ok(())
        })?;
        Ok(children)
    }
}

#[cfg(test)]
#[path = "source_selection/tests/vanished.rs"]
mod vanished_tests;

#[cfg(test)]
#[path = "source_selection/tests/shared_parents.rs"]
mod shared_parents_tests;

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use crate::platform::windows_reparse_tests::{junction, Retarget};
    use std::fs;

    #[test]
    fn planned_source_replacement_is_refused_by_copy_and_move_before_publication() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("source");
        let original = root.path().join("original");
        let destination = root.path().join("destination");
        fs::write(&path, b"same bytes").unwrap();
        fs::write(&destination, b"destination witness").unwrap();
        let selected = SelectedEntry::select(&path).unwrap().into_file().unwrap();
        fs::rename(&path, &original).unwrap();
        fs::write(&path, b"same bytes").unwrap();
        let error = selected.open_copy().err().unwrap();
        assert_eq!(
            SourceSelectionFailure::from_message(&error.to_string()),
            Some(true)
        );
        let error = super::super::path_parents::move_selected_file_with_parents(
            &selected,
            &destination,
            true,
            HeldParents::new(&destination).unwrap(),
            &mut || Ok(()),
        )
        .unwrap_err();
        assert_eq!(
            SourceSelectionFailure::from_message(&error.to_string()),
            Some(true)
        );
        assert_eq!(fs::read(&path).unwrap(), b"same bytes");
        assert_eq!(fs::read(&original).unwrap(), b"same bytes");
        assert_eq!(fs::read(&destination).unwrap(), b"destination witness");
        fs::remove_file(&path).unwrap();
        fs::rename(&original, &path).unwrap();
        let (_, file) = selected.open_copy().unwrap();
        selected.verify(&file).unwrap();
    }

    #[test]
    fn planned_source_replaced_by_directory_or_junction_has_explained_failure() {
        for link in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let path = root.path().join("source");
            let original = root.path().join("original");
            let outside = root.path().join("outside");
            fs::write(&path, b"original").unwrap();
            fs::create_dir(&outside).unwrap();
            fs::write(outside.join("witness"), b"outside witness").unwrap();
            let selected = SelectedEntry::select(&path).unwrap().into_file().unwrap();
            fs::rename(&path, &original).unwrap();
            if link {
                junction(&path, &outside);
            } else {
                fs::create_dir(&path).unwrap();
            }
            let error = selected.open_copy().err().unwrap();
            assert_eq!(
                SourceSelectionFailure::from_message(&error.to_string()),
                Some(true)
            );
            let destination = root.path().join("destination");
            let error = super::super::path_parents::move_selected_file_with_parents(
                &selected,
                &destination,
                false,
                HeldParents::new(&destination).unwrap(),
                &mut || Ok(()),
            )
            .unwrap_err();
            assert_eq!(
                SourceSelectionFailure::from_message(&error.to_string()),
                Some(true)
            );
            assert!(!destination.exists());
            assert_eq!(fs::read(&original).unwrap(), b"original");
            assert_eq!(
                fs::read(outside.join("witness")).unwrap(),
                b"outside witness"
            );
            drop(selected);
            fs::remove_dir(path).unwrap();
        }
    }

    #[test]
    fn planned_copy_and_move_use_bound_parent_after_junction_retargeting() {
        for is_move in [false, true] {
            let root = tempfile::tempdir().unwrap();
            let source_dir = root.path().join("chosen");
            let outside = root.path().join("outside");
            fs::create_dir(&source_dir).unwrap();
            fs::create_dir(&outside).unwrap();
            fs::write(source_dir.join("source"), b"chosen content").unwrap();
            fs::write(outside.join("source"), b"outside witness").unwrap();
            let link = root.path().join("link");
            let template = root.path().join("template");
            junction(&link, &source_dir);
            junction(&template, &outside);
            let retarget = Retarget::new(&link, &template);
            let selected = SelectedEntry::select(&link.join("source"))
                .unwrap()
                .into_file()
                .unwrap();
            retarget.apply();
            let destination = root.path().join("destination");
            if is_move {
                super::super::path_parents::move_selected_file_with_parents(
                    &selected,
                    &destination,
                    false,
                    HeldParents::new(&destination).unwrap(),
                    &mut || Ok(()),
                )
                .unwrap();
                assert!(!source_dir.join("source").exists());
            } else {
                let (_parents, file) = selected.open_copy().unwrap();
                super::super::file_copy::copy_with_parents(
                    &selected.resolved_path(),
                    &destination,
                    false,
                    Some(&file),
                    HeldParents::new(&destination).unwrap(),
                    &mut |_| Ok(()),
                )
                .unwrap();
                assert_eq!(
                    fs::read(source_dir.join("source")).unwrap(),
                    b"chosen content"
                );
            }
            assert_eq!(fs::read(destination).unwrap(), b"chosen content");
            assert_eq!(
                fs::read(outside.join("source")).unwrap(),
                b"outside witness"
            );
            drop(selected);
            drop(retarget);
            fs::remove_dir(link).unwrap();
            fs::remove_dir(template).unwrap();
        }
    }

    #[test]
    fn planned_source_walk_never_traverses_reparse_added_to_selected_empty_directory() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("chosen");
        let outside = root.path().join("outside");
        let template = root.path().join("template");
        fs::create_dir(&chosen).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("witness"), b"outside witness").unwrap();
        junction(&template, &outside);
        let retarget = Retarget::new(&chosen, &template);
        let mut walk = SourceWalk::new(SelectedEntry::select(&chosen).unwrap());
        assert!(walk.next(&mut || Ok(())).unwrap().unwrap().is_dir());
        retarget.apply();
        assert!(walk.next(&mut || Ok(())).is_err());
        assert_eq!(
            fs::read(outside.join("witness")).unwrap(),
            b"outside witness"
        );
        retarget.clear();
        drop(walk);
        drop(retarget);
        fs::remove_dir(template).unwrap();
    }

    #[test]
    fn planned_source_directory_names_remain_fixed_until_plan_release() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("chosen");
        fs::create_dir_all(chosen.join("nested")).unwrap();
        fs::write(chosen.join("nested/data"), b"chosen").unwrap();
        let mut walk = SourceWalk::new(SelectedEntry::select(&chosen).unwrap());
        let mut file = None;
        while let Some(entry) = walk.next(&mut || Ok(())).unwrap() {
            if !entry.is_dir() {
                file = Some(entry.into_file().unwrap());
            }
        }
        assert!(fs::rename(&chosen, root.path().join("replacement")).is_err());
        assert!(fs::rename(chosen.join("nested"), chosen.join("other")).is_err());
        drop(walk);
        assert!(fs::rename(&chosen, root.path().join("replacement")).is_err());
        drop(file);
        fs::rename(&chosen, root.path().join("released")).unwrap();
    }

    #[test]
    fn native_source_walk_enumerates_wide_deep_unicode_tree_and_restarts() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("chosen");
        fs::create_dir(&chosen).unwrap();
        for index in 0..300 {
            fs::write(chosen.join(format!("{index}-écriture-空")), b"data").unwrap();
        }
        let mut deepest = chosen.clone();
        for _ in 0..80 {
            deepest.push("d");
            fs::create_dir(&deepest).unwrap();
        }
        fs::write(deepest.join("last"), b"deep").unwrap();
        let selected = SelectedEntry::select(&chosen).unwrap();
        for _ in 0..2 {
            let mut walk = SourceWalk::new(selected.clone());
            let (mut directories, mut files) = (0, 0);
            while let Some(entry) = walk.next(&mut || Ok(())).unwrap() {
                if entry.is_dir() {
                    directories += 1;
                } else {
                    files += 1;
                }
            }
            assert_eq!((directories, files), (81, 301));
        }
    }

    #[test]
    fn planned_source_skip_does_not_enumerate_unselected_descendants() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("chosen");
        let outside = root.path().join("outside");
        fs::create_dir_all(chosen.join("skipped")).unwrap();
        fs::create_dir(&outside).unwrap();
        fs::write(outside.join("witness"), b"outside witness").unwrap();
        junction(&chosen.join("skipped/link"), &outside);
        fs::write(chosen.join("kept"), b"selected").unwrap();
        let mut walk = SourceWalk::new(SelectedEntry::select(&chosen).unwrap());
        let mut files = 0;
        while let Some(entry) = walk.next(&mut || Ok(())).unwrap() {
            if entry.path().ends_with("skipped") {
                walk.skip_current_dir();
            } else if !entry.is_dir() {
                files += 1;
            }
        }
        assert_eq!(files, 1);
        drop(walk);
        fs::remove_dir(chosen.join("skipped/link")).unwrap();
        assert_eq!(
            fs::read(outside.join("witness")).unwrap(),
            b"outside witness"
        );
    }

    #[test]
    fn native_source_enumeration_cancellation_releases_parent_pins() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("chosen");
        fs::create_dir(&chosen).unwrap();
        for index in 0..30 {
            fs::write(chosen.join(index.to_string()), b"data").unwrap();
        }
        let mut walk = SourceWalk::new(SelectedEntry::select(&chosen).unwrap());
        walk.next(&mut || Ok(())).unwrap();
        let mut calls = 0;
        let error = walk
            .next(&mut || {
                calls += 1;
                if calls > 10 {
                    Err(io::ErrorKind::Interrupted.into())
                } else {
                    Ok(())
                }
            })
            .err()
            .unwrap();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        drop(walk);
        fs::rename(&chosen, root.path().join("released")).unwrap();
    }

    #[test]
    fn planned_copied_move_source_is_verified_on_its_deletion_handle() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("source");
        let destination = root.path().join("destination");
        fs::write(&path, b"selected").unwrap();
        fs::write(root.path().join("source:stream"), b"alternate").unwrap();
        let selected = SelectedEntry::select(&path).unwrap().into_file().unwrap();
        let source = super::super::copied_source::CopiedSource::open_selected(&selected).unwrap();
        let output = super::super::file_copy::copy_with_parents(
            &selected.resolved_path(),
            &destination,
            false,
            Some(source.file()),
            HeldParents::new(&destination).unwrap(),
            &mut |_| Ok(()),
        )
        .unwrap();
        source.finish(output, &mut || Ok(())).unwrap();
        assert!(!path.exists());
        assert_eq!(fs::read(destination).unwrap(), b"selected");
        assert_eq!(
            fs::read(root.path().join("destination:stream")).unwrap(),
            b"alternate"
        );
    }
}
