//! Capture source directories before moving contents; never rediscover cleanup by name.
use super::given_names::follow;
use super::kept_handles::{HandleRoom, KeptFile};
use super::path_parents::HeldParents;
use super::source_selection::FoundLink;
use crate::models::error::SourceSelectionFailure;
use crate::platform::{platform, FileIdentity};
use std::{
    collections::{HashMap, HashSet},
    fs::File,
    io,
    path::{Path, PathBuf},
    sync::Arc,
};

type BeforeRemove<'a> = dyn FnMut(&Path, &mut dyn FnMut() -> io::Result<()>) -> io::Result<()> + 'a;
type Itself<'a> = dyn Fn() -> io::Result<(HeldParents, PathBuf)> + 'a;
type Refused<'a> = dyn FnMut(&Path, &Path, io::Error, &Itself<'_>) -> io::Result<Settled> + 'a;

type Removed<'a> = dyn FnMut(&Path, &Path, FileIdentity, &[FoundLink]) -> io::Result<()> + 'a;

/// What became of a folder that could not be removed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Settled {
    Again,
    Left,
    /// By an administrator.
    Removed,
}

struct Entry {
    path: PathBuf,
    destination: PathBuf,
    parent: Arc<KeptFile>,
    // Retain the object until removal so its ID cannot be reused after deletion.
    directory: Arc<KeptFile>,
    identity: FileIdentity,
}

/// Removes a folder that holds nothing, or only `links`, which then leave with it. Returns
/// those that did.
pub(super) fn remove_folder(
    parent: &File,
    path: &Path,
    identity: FileIdentity,
    links: &[FoundLink],
) -> io::Result<Vec<FoundLink>> {
    let remove = || platform().remove_empty_operation_directory(parent, path, identity);
    let error = match remove() {
        Err(error) if error.kind() == io::ErrorKind::DirectoryNotEmpty && !links.is_empty() => {
            error
        }
        result => return result.map(|()| Vec::new()),
    };
    let folder = platform().open_source_directory(parent, path)?;
    if platform().file_identity(&folder)? != identity {
        return Err(error);
    }
    let mut others = false;
    platform().enumerate_source_directory(&folder, &mut |name| {
        others |= !links
            .iter()
            .any(|link| link.path().file_name() == Some(&name));
        Ok(())
    })?;
    if others {
        return Err(error);
    }
    let mut gone = Vec::new();
    for link in links {
        match link.remove_from(&folder) {
            Ok(()) => gone.push(link.clone()),
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(refused) => {
                put_back(&gone, &folder);
                // Another item has its name since.
                return Err(match is_selection_failure(&refused) {
                    true => error,
                    false => refused,
                });
            }
        }
    }
    // It would keep the folder from being removed.
    drop(folder);
    match remove() {
        Ok(()) => {
            gone.iter().for_each(FoundLink::left);
            Ok(gone)
        }
        Err(error) => {
            match platform().open_source_directory(parent, path) {
                Ok(folder) => put_back(&gone, &folder),
                Err(error) => log::warn!("Links of {path:?} not put back: {error}"),
            }
            Err(error)
        }
    }
}

fn is_selection_failure(error: &io::Error) -> bool {
    error
        .get_ref()
        .is_some_and(|inner| inner.is::<SourceSelectionFailure>())
}

/// The folder stays after all, or is there again, and so are its links.
pub(super) fn put_back(links: &[FoundLink], folder: &File) {
    for link in links {
        if let Err(error) = link.put_back(folder) {
            log::warn!("Link {:?} not put back: {error}", link.path());
        }
    }
}

#[derive(Default)]
pub(super) struct SourceDirectories {
    entries: Vec<Entry>,
    directories: HashMap<PathBuf, Arc<KeptFile>>,
    roots: Vec<HeldParents>,
    room: Arc<HandleRoom>,
    /// Those that go nowhere, by folder.
    links: HashMap<PathBuf, Vec<FoundLink>>,
}

impl SourceDirectories {
    /// Folders counted where their operation counts its handles.
    pub fn counted_in(room: Arc<HandleRoom>) -> Self {
        Self {
            room,
            ..Self::default()
        }
    }
    #[cfg(all(test, target_os = "windows"))]
    pub fn capture(&mut self, path: &Path, destination: &Path) -> io::Result<()> {
        if self.directories.contains_key(path) {
            return Ok(());
        }
        let parent_path = path
            .parent()
            .ok_or_else(|| io::Error::other("Source directory has no parent"))?;
        let parent = if let Some(parent) = self.directories.get(parent_path) {
            Arc::clone(parent)
        } else {
            let parents = HeldParents::new(path)?;
            let parent = parents.shared_directory();
            self.roots.push(parents);
            parent
        };
        let handle = self.room.keep()?;
        let directory = Arc::new(KeptFile::new(
            platform().track_operation_directory(&parent, path)?,
            handle,
        ));
        let identity = platform().file_identity(&directory)?;
        self.entries.push(Entry {
            path: path.to_path_buf(),
            destination: destination.to_path_buf(),
            parent,
            directory: Arc::clone(&directory),
            identity,
        });
        self.directories.insert(path.to_path_buf(), directory);
        Ok(())
    }

    pub fn capture_bound(
        &mut self,
        path: &Path,
        destination: &Path,
        parents: HeldParents,
        selected: &File,
    ) -> io::Result<()> {
        if self.directories.contains_key(path) {
            return Ok(());
        }
        let parent = if let Some(parent) = path.parent().and_then(|path| self.directories.get(path))
        {
            Arc::clone(parent)
        } else {
            let parent = parents.shared_directory();
            self.roots.push(parents);
            parent
        };
        // Reopen only the selected child for tracking, permitting later deletion.
        let handle = self.room.keep()?;
        let directory = Arc::new(KeptFile::new(
            platform().track_operation_directory(&parent, path)?,
            handle,
        ));
        let identity = platform().file_identity(&directory)?;
        if identity != platform().file_identity(selected)? {
            return Err(crate::models::error::SourceSelectionFailure::changed(path));
        }
        self.entries.push(Entry {
            path: path.into(),
            destination: destination.into(),
            parent,
            directory: Arc::clone(&directory),
            identity,
        });
        self.directories.insert(path.into(), directory);
        Ok(())
    }

    /// `links` go nowhere: each leaves with its folder, once nothing else is in it.
    pub fn leave_with(&mut self, links: Vec<FoundLink>) {
        for link in links {
            if let Some(folder) = link.path().parent() {
                let folder = folder.to_path_buf();
                self.links.entry(folder).or_default().push(link);
            }
        }
    }

    /// The folder that was to go to `planned` goes to `renamed`, with those it holds.
    pub fn renamed(&mut self, planned: &Path, renamed: &Path) {
        for entry in &mut self.entries {
            follow(&mut entry.destination, planned, renamed);
        }
    }

    /// Leaves `folder` and those it holds in place: they are not moved after all.
    pub fn forget(&mut self, folder: &Path) {
        self.entries.retain(|entry| !entry.path.starts_with(folder));
        self.directories.retain(|path, _| !path.starts_with(folder));
    }

    pub fn remove_empty(
        self,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        removed: &mut dyn FnMut(&Path, &Path),
    ) -> io::Result<()> {
        self.remove_empty_but(
            &HashSet::new(),
            checkpoint,
            &mut |_, _, error, _| Err(error),
            &mut |source, destination, _| removed(source, destination),
        )
    }

    /// As `remove_empty`, leaving the folders `kept`, which still hold something. `refused` is
    /// told of one that cannot go, with its place in the destination, and can check that its
    /// name still leads to it: NotFound when it is gone, else its resolved path, held.
    /// `removed` is told of the links that left with a folder.
    pub fn remove_empty_but(
        mut self,
        kept: &HashSet<PathBuf>,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        refused: &mut Refused<'_>,
        removed: &mut dyn FnMut(&Path, &Path, &[FoundLink]),
    ) -> io::Result<()> {
        self.remove_entries(
            &|folder| !kept.contains(folder),
            checkpoint,
            &mut |_, _| Ok(()),
            refused,
            &mut |source, destination, _, links| {
                removed(source, destination, links);
                Ok(())
            },
        )
    }

    #[cfg(all(test, target_os = "windows"))]
    pub fn remove_matching(
        &mut self,
        matches: &dyn Fn(&Path) -> bool,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        before_remove: &mut BeforeRemove<'_>,
        removed: &mut dyn FnMut(&Path, &Path),
    ) -> io::Result<()> {
        self.remove_matching_observed(
            matches,
            checkpoint,
            before_remove,
            &mut |source, destination, _| {
                removed(source, destination);
                Ok(())
            },
        )
    }
    pub fn remove_matching_observed(
        &mut self,
        matches: &dyn Fn(&Path) -> bool,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        before_remove: &mut BeforeRemove<'_>,
        removed: &mut dyn FnMut(&Path, &Path, FileIdentity) -> io::Result<()>,
    ) -> io::Result<()> {
        self.remove_entries(
            matches,
            checkpoint,
            before_remove,
            &mut |_, _, error, _| Err(error),
            &mut |source, destination, identity, _| removed(source, destination, identity),
        )
    }
    fn remove_entries(
        &mut self,
        matches: &dyn Fn(&Path) -> bool,
        checkpoint: &mut dyn FnMut() -> io::Result<()>,
        before_remove: &mut BeforeRemove<'_>,
        refused: &mut Refused<'_>,
        removed: &mut Removed<'_>,
    ) -> io::Result<()> {
        self.entries
            .sort_by_key(|entry| std::cmp::Reverse(entry.path.components().count()));
        // Shared directory references must disappear bottom-up, including those
        // held by the lookup table, before the containing directory can be deleted.
        self.directories.clear();
        self.roots.clear();
        let entries = std::mem::take(&mut self.entries);
        let mut left: Vec<PathBuf> = Vec::new();
        for entry in entries {
            // Without a right on its parent, a folder that holds one left would be refused too.
            if left.iter().any(|folder| folder.starts_with(&entry.path)) {
                continue;
            }
            if !matches(&entry.path) {
                self.entries.push(entry);
                continue;
            }
            checkpoint()?;
            before_remove(&entry.destination, checkpoint).map_err(|error| {
                io::Error::new(
                    error.kind(),
                    format!(
                        "Cannot validate copied directory {:?} before source cleanup: {error}",
                        entry.destination
                    ),
                )
            })?;
            let links = self.links.remove(&entry.path).unwrap_or_default();
            // Dropped before the removal is confirmed: a server only removes what nobody holds.
            let mut directory = Some(entry.directory);
            let mut gone = Vec::new();
            loop {
                let outcome = remove_folder(&entry.parent, &entry.path, entry.identity, &links)
                    .and_then(|links| {
                        gone.extend(links);
                        directory = None;
                        platform().confirm_removal(&entry.parent, &entry.path, entry.identity)
                    });
                match outcome {
                    Ok(()) => removed(&entry.path, &entry.destination, entry.identity, &gone)?,
                    Err(error)
                        if matches!(
                            error.kind(),
                            io::ErrorKind::DirectoryNotEmpty | io::ErrorKind::NotFound
                        ) => {}
                    Err(error) => {
                        let error = io::Error::new(
                            error.kind(),
                            format!(
                                "Moved contents, but cannot remove source directory {:?}: {error}",
                                entry.path
                            ),
                        );
                        let itself = || {
                            let changed = || io::Error::other("Source directory changed");
                            let same = |parent: &File, path: &Path| {
                                let found = platform().track_source_item(parent, path)?;
                                let same = platform().file_identity(&found)? == entry.identity;
                                same.then_some(()).ok_or_else(changed)
                            };
                            same(&entry.parent, &entry.path)?;
                            // What its path goes through may lead elsewhere since.
                            let resolved = || {
                                let parents = HeldParents::new(&entry.path)?;
                                let path = parents.resolved_path(&entry.path)?;
                                same(parents.directory(), &path)?;
                                Ok((parents, path))
                            };
                            resolved().map_err(|error: io::Error| match error.kind() {
                                io::ErrorKind::NotFound => changed(),
                                _ => error,
                            })
                        };
                        match refused(&entry.path, &entry.destination, error, &itself)? {
                            Settled::Again => continue,
                            Settled::Left => left.push(entry.path.clone()),
                            Settled::Removed => {
                                removed(&entry.path, &entry.destination, entry.identity, &gone)?;
                            }
                        }
                    }
                }
                break;
            }
            // Drop the selected handle (and its retained parent) before the next entry.
        }
        Ok(())
    }
}

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    use crate::platform::windows_reparse_tests::{junction, Retarget};

    #[test]
    fn source_directory_cleanup_separates_groups_and_drops_descendant_handles() {
        let root = tempfile::tempdir().unwrap();
        let staged = root.path().join("staged");
        let real = root.path().join("real");
        std::fs::create_dir_all(staged.join("nested/empty")).unwrap();
        std::fs::create_dir_all(real.join("nested/empty")).unwrap();
        let mut directories = SourceDirectories::default();
        for source in [&staged, &real] {
            for suffix in ["", "nested", "nested/empty"] {
                let path = source.join(suffix);
                directories
                    .capture(&path, &root.path().join("destination").join(suffix))
                    .unwrap();
            }
        }
        let mut removed = Vec::new();
        directories
            .remove_matching(
                &|path| path.starts_with(&staged),
                &mut || Ok(()),
                &mut |_, _| Ok(()),
                &mut |source, _| removed.push(source.to_path_buf()),
            )
            .unwrap();
        assert!(!staged.exists());
        assert!(real.join("nested/empty").is_dir());
        assert_eq!(removed.len(), 3);
        directories
            .remove_matching(
                &|path| path.starts_with(&real),
                &mut || Ok(()),
                &mut |_, _| Ok(()),
                &mut |source, _| removed.push(source.to_path_buf()),
            )
            .unwrap();
        assert!(!real.exists());
        assert_eq!(removed.len(), 6);
    }

    #[test]
    fn source_directory_cleanup_preserves_a_replacement_identity() {
        let root = tempfile::tempdir().unwrap();
        let selected = root.path().join("selected");
        let original = root.path().join("original");
        std::fs::create_dir(&selected).unwrap();
        let mut directories = SourceDirectories::default();
        directories
            .capture(&selected, &root.path().join("destination"))
            .unwrap();
        let mut journal = Vec::new();
        let error = directories
            .remove_empty(
                &mut || {
                    std::fs::rename(&selected, &original)?;
                    std::fs::create_dir(&selected)
                },
                &mut |source, _| journal.push(source.to_path_buf()),
            )
            .unwrap_err();
        assert!(
            error.to_string().contains("replacement was preserved"),
            "{error}"
        );
        assert!(selected.is_dir());
        assert!(original.is_dir());
        assert!(journal.is_empty());
    }

    #[test]
    fn source_directory_cleanup_stays_in_the_initial_junction_parent() {
        let root = tempfile::tempdir().unwrap();
        let chosen = root.path().join("chosen");
        let outside = root.path().join("outside");
        let link = root.path().join("link");
        let template = root.path().join("template");
        std::fs::create_dir_all(chosen.join("empty")).unwrap();
        std::fs::create_dir_all(outside.join("empty")).unwrap();
        std::fs::write(outside.join("witness"), b"outside witness").unwrap();
        junction(&link, &chosen);
        junction(&template, &outside);
        let retarget = Retarget::new(&link, &template);
        let mut directories = SourceDirectories::default();
        directories
            .capture(&link.join("empty"), &root.path().join("destination"))
            .unwrap();
        let mut journal = Vec::new();
        directories
            .remove_empty(
                &mut || {
                    retarget.apply();
                    Ok(())
                },
                &mut |source, _| journal.push(source.to_path_buf()),
            )
            .unwrap();
        assert!(!chosen.join("empty").exists());
        assert!(outside.join("empty").is_dir());
        assert_eq!(
            std::fs::read(outside.join("witness")).unwrap(),
            b"outside witness"
        );
        assert_eq!(journal, vec![link.join("empty")]);
        drop(retarget);
        std::fs::remove_dir(&link).unwrap();
        std::fs::remove_dir(&template).unwrap();
    }

    #[test]
    fn source_directory_cleanup_rejects_a_new_reparse_object() {
        let root = tempfile::tempdir().unwrap();
        let selected = root.path().join("selected");
        let outside = root.path().join("outside");
        let template = root.path().join("template");
        std::fs::create_dir(&selected).unwrap();
        std::fs::create_dir(&outside).unwrap();
        junction(&template, &outside);
        let retarget = Retarget::new(&selected, &template);
        let mut directories = SourceDirectories::default();
        directories
            .capture(&selected, &root.path().join("destination"))
            .unwrap();
        let mut journal = Vec::new();
        let result = directories.remove_empty(
            &mut || {
                retarget.apply();
                Ok(())
            },
            &mut |source, _| journal.push(source.to_path_buf()),
        );
        retarget.clear();
        drop(retarget);
        std::fs::remove_dir(&template).unwrap();
        assert!(result.is_err());
        assert!(selected.is_dir());
        assert!(outside.is_dir());
        assert!(journal.is_empty());
    }

    #[test]
    fn source_directory_cleanup_preserves_new_children() {
        let root = tempfile::tempdir().unwrap();
        let selected = root.path().join("selected");
        std::fs::create_dir(&selected).unwrap();
        let mut directories = SourceDirectories::default();
        directories
            .capture(&selected, &root.path().join("destination"))
            .unwrap();
        let mut journal = Vec::new();
        directories
            .remove_empty(
                &mut || std::fs::write(selected.join("new"), b"arrived"),
                &mut |source, _| journal.push(source.to_path_buf()),
            )
            .unwrap();
        assert_eq!(std::fs::read(selected.join("new")).unwrap(), b"arrived");
        assert!(journal.is_empty());
    }

    #[test]
    fn source_directory_cleanup_takes_the_links_left_only_with_their_folder() {
        use crate::systems::source_selection::SelectedEntry;
        let root = tempfile::tempdir().unwrap();
        for arrives in [false, true] {
            let selected = root.path().join("selected");
            std::fs::create_dir(&selected).unwrap();
            let links = ["first", "second"].map(|name| selected.join(name));
            for link in &links {
                junction(link, root.path());
            }
            let mut directories = SourceDirectories::default();
            directories
                .capture(&selected, &root.path().join("destination"))
                .unwrap();
            let found = |link: &PathBuf| {
                let entry = SelectedEntry::select(link).unwrap();
                entry.link().unwrap().clone().found()
            };
            directories.leave_with(links.iter().map(found).collect());
            let mut journal = Vec::new();
            directories
                .remove_empty(
                    &mut || match arrives {
                        true => std::fs::write(selected.join("new"), b"arrived"),
                        false => Ok(()),
                    },
                    &mut |source, _| journal.push(source.to_path_buf()),
                )
                .unwrap();
            assert_eq!(selected.is_dir(), arrives);
            assert_eq!(journal.is_empty(), arrives);
            let kept = |link: &PathBuf| link.symlink_metadata().is_ok();
            assert!(links.iter().all(|link| kept(link) == arrives));
        }
    }

    #[test]
    fn only_the_links_that_left_with_their_folder_are_returned() {
        use crate::systems::source_selection::SelectedEntry;
        let root = tempfile::tempdir().unwrap();
        let folder = root.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        let links = ["first", "second"].map(|name| folder.join(name));
        let found = links.each_ref().map(|link| {
            junction(link, root.path());
            let entry = SelectedEntry::select(link).unwrap();
            entry.link().unwrap().clone().found()
        });
        std::fs::remove_dir(&links[0]).unwrap();
        let parents = HeldParents::new(&folder).unwrap();
        let parent = parents.directory();
        let identity = {
            let held = platform()
                .track_operation_directory(parent, &folder)
                .unwrap();
            platform().file_identity(&held).unwrap()
        };
        let gone = remove_folder(parent, &folder, identity, &found).unwrap();
        assert_eq!(gone.len(), 1);
        assert_eq!(gone[0].path(), links[1]);
        assert!(!folder.exists());
    }

    #[test]
    fn source_directory_cleanup_does_not_discover_and_delete_new_empty_directories() {
        let root = tempfile::tempdir().unwrap();
        let selected = root.path().join("selected");
        std::fs::create_dir(&selected).unwrap();
        let mut directories = SourceDirectories::default();
        directories
            .capture(&selected, &root.path().join("destination"))
            .unwrap();
        let mut journal = Vec::new();
        directories
            .remove_empty(
                &mut || std::fs::create_dir(selected.join("new")),
                &mut |source, _| journal.push(source.to_path_buf()),
            )
            .unwrap();
        assert!(selected.join("new").is_dir());
        assert!(journal.is_empty());
    }

    #[test]
    fn source_directory_cleanup_is_bottom_up_and_keeps_skipped_contents() {
        let root = tempfile::tempdir().unwrap();
        let selected = root.path().join("source");
        let empty = selected.join("écriture/空");
        let skipped = selected.join("skipped");
        let target = root.path().join("target");
        std::fs::create_dir_all(&empty).unwrap();
        std::fs::create_dir(&skipped).unwrap();
        std::fs::write(skipped.join("keep"), b"skipped content").unwrap();
        let mut directories = SourceDirectories::default();
        for directory in [&selected, &selected.join("écriture"), &empty, &skipped] {
            directories
                .capture(
                    directory,
                    &target.join(directory.strip_prefix(&selected).unwrap()),
                )
                .unwrap();
        }
        let mut journal = Vec::new();
        directories
            .remove_empty(&mut || Ok(()), &mut |source, destination| {
                journal.push((source.to_path_buf(), destination.to_path_buf()))
            })
            .unwrap();
        assert_eq!(
            journal,
            vec![
                (empty, target.join("écriture/空")),
                (selected.join("écriture"), target.join("écriture"))
            ]
        );
        assert_eq!(
            std::fs::read(skipped.join("keep")).unwrap(),
            b"skipped content"
        );
        assert!(selected.is_dir());
    }

    #[test]
    fn source_directory_cleanup_cancellation_releases_handles() {
        let root = tempfile::tempdir().unwrap();
        let selected = root.path().join("source");
        std::fs::create_dir(&selected).unwrap();
        let mut directories = SourceDirectories::default();
        directories
            .capture(&selected, &root.path().join("destination"))
            .unwrap();
        let mut removed = false;
        let error = directories
            .remove_empty(
                &mut || Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled")),
                &mut |_, _| removed = true,
            )
            .unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::Interrupted);
        assert!(!removed);
        std::fs::rename(&selected, root.path().join("released")).unwrap();
    }
}
