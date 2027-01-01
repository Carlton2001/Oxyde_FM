//! Compression plans hold directory selection and verify sources on encoder handles.
use super::{
    archive_members::{storable, Kept},
    path_parents::HeldParents,
    source_selection::{SelectedEntry, SourceWalk},
};
use crate::utils::archive_io_protocol::Special;
#[cfg(test)]
use std::fs::Metadata;
use std::{
    collections::HashSet,
    fs::File,
    io,
    path::{Path, PathBuf},
};
/// Decides about a source that cannot be read, named as in the archive: whether to try again, or
/// to go on without it.
pub(super) type Unread<'a> = &'a mut dyn FnMut(&Path, &str, io::Error) -> io::Result<bool>;

pub(super) struct Entry {
    pub source: SelectedEntry,
    pub name: String,
    /// What the archive stores instead of the content of `source`: a link and its target.
    pub link: Option<(Special, Vec<u8>)>,
    /// What an archive already says of it.
    #[cfg_attr(test, allow(dead_code))]
    pub kept: Option<Kept>,
}
impl Entry {
    pub fn size(&self) -> u64 {
        match &self.link {
            Some((_, target)) => target.len() as u64,
            None => self.source.size(),
        }
    }
    pub fn open(
        &self,
        retained: Option<&std::collections::HashMap<PathBuf, &File>>,
    ) -> io::Result<(HeldParents, File)> {
        if let Some(file) = retained.and_then(|files| files.get(&self.source.resolved_path())) {
            return self.source.open_retained_archive(file);
        }
        self.source.open_archive()
    }
}

#[cfg(any(target_os = "windows", not(test)))]
pub(super) fn remap(
    entries: &mut [Entry],
    source: &Path,
    destination: &Path,
    limits: crate::utils::archive_limits::ArchiveLimits,
) -> io::Result<()> {
    let budget = crate::utils::archive_limits::ArchiveBudget::new(limits);
    let mut names = std::collections::HashSet::new();
    let mut bytes = 0usize;
    for entry in entries {
        let path = Path::new(&entry.name);
        if let Ok(relative) = path.strip_prefix(source) {
            entry.name = if relative.as_os_str().is_empty() {
                destination.to_path_buf()
            } else {
                destination.join(relative)
            }
            .to_string_lossy()
            .replace('\\', "/");
        }
        crate::utils::archive_security::relative_archive_path(&entry.name)?;
        budget.entry(&entry.name, entry.size())?;
        bytes = bytes
            .checked_add(entry.name.len())
            .ok_or_else(|| io::Error::other("Archive names exceeded"))?;
        if entry.name.len() > crate::utils::archive_io_protocol::MAX_NAME
            || bytes > 64 * 1024 * 1024
            || !names.insert(name_key(&entry.name))
        {
            return Err(io::Error::other(
                "Archive rename creates invalid or duplicate names",
            ));
        }
    }
    Ok(())
}
/// Gives the entries read from a view what it holds of its archive: the links, instead of the
/// files that stand for them, and what was said of each member.
#[cfg(not(test))]
pub(super) fn describe(
    entries: &mut [Entry],
    view: super::archive_workspace::View<'_>,
    retained: &std::collections::HashMap<PathBuf, &File>,
) -> io::Result<()> {
    use super::file_ops::archives::ArchiveViewLinks;
    let records = view.records.lock().unwrap();
    for entry in entries {
        if entry.link.is_some() {
            return Err(io::Error::other("A view of an archive holds a link"));
        }
        entry.kept = records.get(Path::new(&entry.name)).cloned();
        if !entry.source.is_dir() && entry.source.size() == view.held.size() {
            let (_parents, file) = entry.open(Some(retained))?;
            let link = view.held.find(&file)?;
            entry.link = link.map(|link| (link.kind, link.data.clone()));
        }
    }
    Ok(())
}

/// Makes of each link what an archive of this format holds, and in a TAR one file of those
/// that were one under several names.
#[cfg(not(test))]
pub(super) fn settle(entries: &mut [Entry], tar: bool) -> io::Result<()> {
    use crate::utils::archive_links::hard_target;
    let mut firsts = std::collections::HashMap::new();
    for entry in entries.iter_mut() {
        match &entry.link {
            Some((Special::WindowsLink, data)) if tar => {
                let text = super::archive_members::windows_text(data)
                    .ok_or_else(|| crate::models::error::ArchiveLinkRefusal::named(&entry.name))?;
                entry.link = Some((Special::SymbolicLink, text.into_bytes()));
            }
            Some((Special::HardLink, _)) if !tar => {
                return Err(crate::models::error::ArchiveLinkRefusal::named(&entry.name));
            }
            _ => {}
        }
        let Some(group) = entry
            .kept
            .as_ref()
            .and_then(|kept| kept.group)
            .filter(|_| tar)
        else {
            continue;
        };
        match firsts.entry(group) {
            std::collections::hash_map::Entry::Vacant(first) => {
                first.insert(entry.name.clone());
            }
            std::collections::hash_map::Entry::Occupied(first) => {
                let name = first.get();
                // A name that no link can give is written again as a file.
                let fits = crate::utils::archive_links::target_text(name.as_bytes()).is_some()
                    && hard_target(name).as_ref() == Some(name);
                if fits {
                    entry.link = Some((Special::HardLink, name.clone().into_bytes()));
                }
            }
        }
    }
    bounded_targets(entries)
}

/// Refuses more targets than Oxyde reads back from one archive, before any is written.
#[cfg(not(test))]
fn bounded_targets(entries: &[Entry]) -> io::Result<()> {
    use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
    use crate::utils::archive_links::MAX_TARGETS;
    let targets = entries.iter().filter(|entry| entry.link.is_some());
    if targets.map(Entry::size).sum::<u64>() > MAX_TARGETS as u64 {
        return Err(io::Error::other(ArchiveLimitFailure {
            kind: ArchiveLimitKind::LinkTargets,
            limit: MAX_TARGETS as u64,
        }));
    }
    Ok(())
}
#[cfg(test)]
pub(super) fn plan(
    sources: &[PathBuf],
    checkpoint: &mut dyn FnMut() -> io::Result<()>,
) -> io::Result<Vec<Entry>> {
    plan_controlled(
        sources,
        checkpoint,
        None,
        Default::default(),
        (&Default::default(), None),
    )
}
pub(super) fn plan_controlled(
    sources: &[PathBuf],
    checkpoint: &mut dyn FnMut() -> io::Result<()>,
    budget: Option<&crate::utils::archive_limits::ArchiveBudget>,
    room: std::sync::Arc<super::kept_handles::HandleRoom>,
    (left, mut unread): (&HashSet<PathBuf>, Option<Unread<'_>>),
) -> io::Result<Vec<Entry>> {
    use crate::models::error::ArchiveLimitFailure;
    // Without `unread`, or when the archive itself has to stop, the error is the answer.
    let mut decide = |path: &Path, name: &str, error: io::Error| match &mut unread {
        Some(unread) if ArchiveLimitFailure::from_message(&error.to_string()).is_none() => {
            unread(path, name, error)
        }
        _ => Err(error),
    };
    if let Some(budget) = budget {
        budget.check_entry_count(sources.len())?;
    }
    let mut check = || {
        if let Some(budget) = budget {
            budget.checkpoint_mut(checkpoint)
        } else {
            checkpoint()
        }
    };
    let mut roots = Vec::with_capacity(sources.len());
    let mut parents = super::source_selection::SelectionParents::counted_in(room);
    for path in sources {
        check()?;
        while !left.contains(path) {
            match SelectedEntry::select_in(path, &mut parents) {
                Ok(root) => {
                    roots.push(root);
                    break;
                }
                Err(error) => {
                    let name = path.file_name().unwrap_or_default().to_string_lossy();
                    if !decide(path, &name, error)? {
                        break;
                    }
                }
            }
        }
    }
    let mut entries = Vec::new();
    let mut names = std::collections::HashSet::new();
    let mut name_bytes = 0usize;
    for root in roots {
        let source = root.path().to_path_buf();
        // A drive root (E:\) has no name of its own: its letter names it in the archive.
        let base = source
            .file_name()
            .map(std::ffi::OsStr::to_os_string)
            .or_else(|| drive_letter(&source))
            .ok_or_else(|| io::Error::other("Invalid compression source name"))?;
        let base = base.as_os_str();
        let named = |path: &Path| {
            let relative = path.strip_prefix(&source).map_err(io::Error::other)?;
            // Empty relative paths must not add a separator to single-file names.
            let name = if relative.as_os_str().is_empty() {
                PathBuf::from(base)
            } else {
                Path::new(base).join(relative)
            };
            Ok::<_, io::Error>(name.to_string_lossy().replace('\\', "/"))
        };
        let mut walk = SourceWalk::new(root).naming_unread();
        loop {
            if let Some(budget) = budget {
                walk.bound_pending(
                    budget.limits().max_entries.saturating_sub(entries.len()),
                    budget.limits().max_entries,
                );
            }
            let read = walk.next(&mut check);
            let source_entry = match read {
                Ok(Some(entry)) => entry,
                Ok(None) => break,
                Err(error) => {
                    let Some((path, listed)) = walk.unread() else {
                        return Err(error);
                    };
                    let error = if error.kind() == io::ErrorKind::PermissionDenied {
                        let message = format!("Cannot read {path:?}: {error}");
                        io::Error::new(error.kind(), message)
                    } else {
                        error
                    };
                    if !left.contains(path) && decide(path, &named(path)?, error)? {
                        walk.again();
                    } else if listed {
                        // Empty in the archive, a folder would pass for one that is.
                        entries.pop();
                    }
                    continue;
                }
            };
            if left.contains(source_entry.path()) {
                walk.skip_current_dir();
                continue;
            }
            if source_entry.goes_quietly(sources) {
                continue;
            }
            let path = source_entry.path();
            if let Some(refused) = crate::utils::archive_security::refused_name(path) {
                // Another try would read the same name: only leaving it goes on.
                while decide(path, &named(path)?, io::Error::other(refused.clone()))? {}
                walk.skip_current_dir();
                continue;
            }
            let target = source_entry.link_target();
            let link = target
                .map(|target| storable(source_entry.path(), target))
                .transpose()?
                .map(|target| (Special::SymbolicLink, target));
            let name = named(source_entry.path())?;
            if let Some(budget) = budget {
                let size = link.as_ref().map(|(_, target)| target.len() as u64);
                budget.entry(&name, size.unwrap_or(source_entry.size()))?;
                if name.len() > crate::utils::archive_io_protocol::MAX_NAME {
                    return Err(crate::utils::archive_io_protocol::invalid());
                }
                name_bytes = name_bytes
                    .checked_add(name.len())
                    .filter(|n| *n <= crate::utils::archive_io_state::MAX_MANIFEST_NAMES)
                    .ok_or_else(crate::utils::archive_io_protocol::invalid)?;
                if !names.insert(name_key(
                    &crate::utils::archive_security::relative_archive_path(&name)?
                        .to_string_lossy(),
                )) {
                    return Err(io::Error::other("Ambiguous archive source names"));
                }
            }
            entries.push(Entry {
                source: source_entry,
                name,
                link,
                kept: None,
            });
        }
    }
    Ok(entries)
}
/// Match the dependency's from_path timestamps without resolving a pathname again.
#[cfg(test)]
pub(super) fn seven_entry(name: String, metadata: &Metadata) -> sevenz_rust2::ArchiveEntry {
    let mut entry = if metadata.is_dir() {
        sevenz_rust2::ArchiveEntry::new_directory(&name)
    } else {
        sevenz_rust2::ArchiveEntry::new_file(&name)
    };
    if let Ok(time) = metadata.modified() {
        if let Ok(date) = time.try_into() {
            entry.last_modified_date = date;
            entry.has_last_modified_date = u64::from(entry.last_modified_date) > 0;
        }
    }
    if let Ok(time) = metadata.created() {
        if let Ok(date) = time.try_into() {
            entry.creation_date = date;
            entry.has_creation_date = u64::from(entry.creation_date) > 0;
        }
    }
    if let Ok(time) = metadata.accessed() {
        if let Ok(date) = time.try_into() {
            entry.access_date = date;
            entry.has_access_date = u64::from(entry.access_date) > 0;
        }
    }
    entry
}

#[cfg(test)]
#[path = "compression_sources/tests/names.rs"]
mod name_tests;

#[cfg(all(test, target_os = "windows"))]
mod tests {
    use super::*;
    #[test]
    fn compression_rejects_retained_reader_from_another_object_with_identical_bytes() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source");
        let foreign = root.path().join("foreign");
        std::fs::write(&source, b"same bytes").unwrap();
        std::fs::write(&foreign, b"same bytes").unwrap();
        let entries = plan(std::slice::from_ref(&source), &mut || Ok(())).unwrap();
        let foreign_file = File::open(&foreign).unwrap();
        let retained =
            std::collections::HashMap::from([(entries[0].source.resolved_path(), &foreign_file)]);
        let error = entries[0].open(Some(&retained)).err().unwrap();
        assert_eq!(
            crate::models::error::SourceSelectionFailure::from_message(&error.to_string()),
            Some(true)
        );
        assert_eq!(std::fs::read(source).unwrap(), b"same bytes");
        assert_eq!(std::fs::read(foreign).unwrap(), b"same bytes");
    }
    #[test]
    fn bounded_plan_limits_pending_children_before_accumulation_and_validates_names() {
        use crate::models::error::{ArchiveLimitFailure, ArchiveLimitKind};
        use crate::utils::archive_limits::{ArchiveBudget, ArchiveLimits};
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("tree");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("a"), b"1234").unwrap();
        std::fs::write(folder.join("b"), b"1234").unwrap();
        let value = ArchiveLimits {
            max_entries: 2,
            max_bytes: 8,
            max_depth: 2,
            ..ArchiveLimits::EXTRACTION
        };
        let error = plan_controlled(
            std::slice::from_ref(&folder),
            &mut || Ok(()),
            Some(&ArchiveBudget::new(value)),
            Default::default(),
            (&Default::default(), None),
        )
        .err()
        .unwrap();
        assert_eq!(
            ArchiveLimitFailure::from_message(&error.to_string()),
            Some(ArchiveLimitFailure {
                kind: ArchiveLimitKind::Entries,
                limit: 2
            })
        );
        let value = ArchiveLimits {
            max_entries: 3,
            ..value
        };
        assert_eq!(
            plan_controlled(
                std::slice::from_ref(&folder),
                &mut || Ok(()),
                Some(&ArchiveBudget::new(value)),
                Default::default(),
                (&Default::default(), None),
            )
            .unwrap()
            .len(),
            3
        );
        let error = plan_controlled(
            &[folder],
            &mut || Ok(()),
            Some(&ArchiveBudget::new(ArchiveLimits {
                max_depth: 1,
                ..value
            })),
            Default::default(),
            (&Default::default(), None),
        )
        .err()
        .unwrap();
        assert_eq!(
            ArchiveLimitFailure::from_message(&error.to_string())
                .unwrap()
                .kind,
            ArchiveLimitKind::Depth
        );
        let left = temp.path().join("left");
        let right = temp.path().join("right");
        std::fs::create_dir(&left).unwrap();
        std::fs::create_dir(&right).unwrap();
        for parent in [&left, &right] {
            std::fs::write(parent.join("same"), b"safe").unwrap();
        }
        assert!(plan_controlled(
            &[left.join("same"), right.join("same")],
            &mut || Ok(()),
            Some(&ArchiveBudget::new(value)),
            Default::default(),
            (&Default::default(), None),
        )
        .is_err());
    }
    #[cfg(target_os = "windows")]
    #[test]
    fn logical_archive_rename_keeps_open_sources_and_revalidates_names() {
        let temp = tempfile::tempdir().unwrap();
        let folder = temp.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("file"), b"safe").unwrap();
        let mut entries = plan(std::slice::from_ref(&folder), &mut || Ok(())).unwrap();
        let original = entries[1].source.resolved_path();
        remap(
            &mut entries,
            Path::new("folder"),
            Path::new("école"),
            crate::utils::archive_limits::ArchiveLimits::WORKSPACE,
        )
        .unwrap();
        assert_eq!(entries[0].name, "école");
        assert_eq!(entries[1].name, "école/file");
        assert_eq!(entries[1].source.resolved_path(), original);
        let (_parents, file) = entries[1].open(None).unwrap();
        assert_eq!(file.metadata().unwrap().len(), 4);
        assert!(remap(
            &mut entries,
            Path::new("école"),
            Path::new("../escape"),
            crate::utils::archive_limits::ArchiveLimits::WORKSPACE
        )
        .is_err());
        let mut entries = plan(&[folder], &mut || Ok(())).unwrap();
        assert!(remap(
            &mut entries,
            Path::new("folder"),
            Path::new("a/b"),
            crate::utils::archive_limits::ArchiveLimits {
                max_depth: 2,
                ..crate::utils::archive_limits::ArchiveLimits::WORKSPACE
            }
        )
        .is_err());
    }
}

/// Two archive names that would land on one file: whatever the case on Windows, where
/// extraction folds it (as M36 does when reading), exactly elsewhere.
fn name_key(name: &str) -> String {
    if cfg!(target_os = "windows") {
        name.to_lowercase()
    } else {
        name.to_owned()
    }
}

/// "E" for the root of drive E:.
fn drive_letter(path: &Path) -> Option<std::ffi::OsString> {
    match path.components().next()? {
        std::path::Component::Prefix(prefix) => match prefix.kind() {
            std::path::Prefix::Disk(letter) | std::path::Prefix::VerbatimDisk(letter) => {
                Some(char::from(letter).to_string().into())
            }
            _ => None,
        },
        _ => None,
    }
}
