//! Properties of what an archive holds, from its index: nothing is decoded, except the
//! target of a link that the index lacks.
#[cfg(not(test))]
use crate::models::file_entry::ArchiveMember;
use crate::models::{CommandError, FileEntry, FileProperties};
use std::collections::hash_map::{Entry, HashMap};
use std::io;
use std::path::{Path, PathBuf};

/// The target shown for `entry`; None when it is no symbolic link.
fn link_target(archive: &Path, internal: &str, entry: &FileEntry, decode: bool) -> Option<String> {
    let member = entry
        .archive_member
        .as_deref()
        .filter(|_| entry.is_symlink)?;
    let target = match member {
        #[cfg(not(test))]
        ArchiveMember::SymbolicLink(None) if decode => {
            crate::systems::archive_follow::link_target(archive, internal)
        }
        _ => member.target().map(str::to_owned),
    };
    #[cfg(test)]
    let _ = (archive, internal, decode);
    // Shown as a link even when its target cannot be told.
    Some(target.unwrap_or_default())
}

/// What an archive holds, found by path without going through all of it each time.
struct Members {
    entries: Vec<FileEntry>,
    /// The places of the entries by path, component by component: what a folder holds comes
    /// right after it.
    by_path: Vec<usize>,
}

impl Members {
    fn read(archive: &Path, checkpoint: &dyn Fn() -> io::Result<()>) -> Result<Self, CommandError> {
        let entries = super::archive::index_and_keep(archive, None, checkpoint)?;
        let mut by_path: Vec<usize> = (0..entries.len()).collect();
        by_path.sort_by(|a, b| Path::new(&entries[*a].path).cmp(Path::new(&entries[*b].path)));
        Ok(Self { entries, by_path })
    }

    /// The entries at or below `wanted`.
    fn below<'a>(&'a self, wanted: &'a Path) -> impl Iterator<Item = &'a FileEntry> {
        let path = |place: &usize| Path::new(&self.entries[*place].path);
        let first = self.by_path.partition_point(|place| path(place) < wanted);
        let below = self.by_path[first..].iter();
        below
            .take_while(move |place| path(place).starts_with(wanted))
            .map(|place| &self.entries[*place])
    }
}

/// The properties of several items: the index of each archive is read once, and the Recycle
/// Bin listed once.
pub struct PropertiesReader<'a> {
    archives: HashMap<PathBuf, Members>,
    trash: oxyde_fs::commands::io::TrashItems,
    checkpoint: &'a dyn Fn() -> io::Result<()>,
}

impl<'a> PropertiesReader<'a> {
    /// `checkpoint` stops the read of an index.
    pub fn new(checkpoint: &'a dyn Fn() -> io::Result<()>) -> Self {
        Self {
            archives: HashMap::new(),
            trash: Default::default(),
            checkpoint,
        }
    }

    /// The properties of an item, one inside an archive included. The target of a link that
    /// only the content of an archive tells is left empty: reading it decodes the link.
    pub fn read(&mut self, path: &str) -> Result<FileProperties, CommandError> {
        let decoded = crate::utils::path_text::decode(path);
        let Some((archive, internal)) = crate::systems::archive_workspace::virtual_source(&decoded)
        else {
            return oxyde_fs::commands::io::get_file_properties_with(
                path.to_owned(),
                &mut self.trash,
            );
        };
        let members = match self.archives.entry(archive.clone()) {
            Entry::Occupied(known) => known.into_mut(),
            Entry::Vacant(new) => {
                let members = Members::read(new.key(), self.checkpoint)?;
                new.insert(members)
            }
        };
        let wanted = wanted(&archive, &internal)?;
        properties_in(members.below(&wanted), &archive, &internal, path, false)
    }
}

pub(super) fn member_properties(
    archive: &Path,
    internal: &str,
    path: &str,
) -> Result<FileProperties, CommandError> {
    let entries = super::archive::index_and_keep(archive, None, &|| Ok(()))?;
    let wanted = wanted(archive, internal)?;
    // Sorting them all costs more than going through them once.
    let below = entries
        .iter()
        .filter(|entry| Path::new(&entry.path).starts_with(&wanted));
    properties_in(below, archive, internal, path, true)
}

/// The path that the index gives the item `internal`.
fn wanted(archive: &Path, internal: &str) -> Result<PathBuf, CommandError> {
    let internal = crate::utils::archive_security::relative_archive_path(internal)?;
    Ok(archive.join(internal))
}

/// `entries`: those at or below the item. `decode`: a target that the index lacks is read.
fn properties_in<'a>(
    entries: impl Iterator<Item = &'a FileEntry>,
    archive: &Path,
    internal: &str,
    path: &str,
    decode: bool,
) -> Result<FileProperties, CommandError> {
    let wanted = wanted(archive, internal)?;
    let (mut found, mut below) = (None, false);
    let (mut size, mut files, mut folders) = (0u64, 0u64, 0u64);
    // A folder may only appear in the names of what it holds.
    let mut implied = std::collections::HashSet::new();
    for entry in entries {
        let member = Path::new(&entry.path);
        if member == wanted {
            found = Some(entry);
        } else {
            below = true;
            size = size.saturating_add(entry.size);
            let folder = entry.is_dir && !entry.is_symlink;
            files += u64::from(!folder);
            let inside = member
                .ancestors()
                .skip(usize::from(!folder))
                .take_while(|parent| *parent != wanted);
            for parent in inside {
                // Those above it are already counted.
                if !implied.insert(parent) {
                    break;
                }
                folders += 1;
            }
        }
    }
    if found.is_none() && !below {
        return Err(CommandError::PathNotFound(path.to_owned()));
    }
    let link = found.is_some_and(|entry| entry.is_symlink);
    let is_dir = below || found.is_some_and(|entry| entry.is_dir);
    let folder = is_dir && !link;
    Ok(FileProperties {
        name: wanted
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        path: path.to_owned(),
        parent: wanted
            .parent()
            .unwrap_or(archive)
            .to_string_lossy()
            .into_owned(),
        is_dir,
        size: if folder {
            size
        } else {
            found.map_or(0, |entry| entry.size)
        },
        is_calculated: folder,
        created: 0,
        modified: found.map_or(0, |entry| entry.modified),
        accessed: 0,
        original_path: None,
        deleted_time: None,
        folders_count: folder.then_some(folders),
        files_count: folder.then_some(files),
        shortcut: None,
        link_target: found.and_then(|entry| link_target(archive, internal, entry, decode)),
        is_broken_link: found.is_some_and(|entry| entry.is_broken_link),
        permissions: None,
        mime_type: None,
    })
}

#[cfg(test)]
#[path = "member_properties/tests/members.rs"]
mod tests;
