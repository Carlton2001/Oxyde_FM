//! Conflicts of a transfer from or to an archive: told by the archives' indexes when they
//! can, by a temporary view of each archive otherwise.
//!
//! An index tells only what the view would: names, whether a name is taken, and for a
//! file its size and date. Anything else (a folder to merge, a format whose index has no
//! date, names a file system would confuse, a refused password) is left to the view.
use crate::models::error::UnrepresentablePathFailure;
use crate::models::file_entry::get_file_entry_from_path;
use crate::models::{CommandError, ConflictEntry, FileEntry};
use crate::platform::platform;
use crate::systems::archive_workspace::{virtual_destination, virtual_source, ArchiveWorkspaces};
use crate::systems::output_durability::Durability;
use crate::utils::archive::ArchiveFormat;
use crate::utils::archive_limits::ArchiveLimits;
use crate::utils::archive_security::relative_archive_path;
use crate::utils::path_security::validate_path;
use std::collections::hash_map::{Entry, HashMap};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a check waits for a worker that a search or a listing uses: a view needs neither,
/// so a longer wait would only delay the user.
const PATIENCE: Option<Duration> = Some(Duration::from_millis(300));

/// The conflicts `check`, the engine's comparison, finds in views of the archives.
pub fn from_views(
    sources: Vec<String>,
    target: String,
    check: &mut dyn FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
) -> Result<Vec<ConflictEntry>, CommandError> {
    let mut workspaces = ArchiveWorkspaces::new(Durability::Metadata);
    let target = workspaces
        .resolve(Path::new(&target), true)
        .map_err(CommandError::ArchiveError)?;
    let sources = sources
        .iter()
        .map(|p| {
            workspaces
                .resolve(Path::new(p), false)
                .map(|p| p.to_string_lossy().into_owned())
        })
        .collect::<Result<Vec<_>, _>>()
        .map_err(CommandError::ArchiveError)?;
    let mut response = check(sources, target.to_string_lossy().into_owned())?;
    for conflict in &mut response {
        conflict.source.path = workspaces
            .display(Path::new(&conflict.source.path))
            .to_string_lossy()
            .into_owned();
        conflict.target.path = workspaces
            .display(Path::new(&conflict.target.path))
            .to_string_lossy()
            .into_owned();
    }
    Ok(response)
}

/// Equal for every pair of names some file system takes for one: more names than any of
/// them confuses, as a doubt only costs a view.
fn fold(path: &Path) -> Option<String> {
    Some(path.to_str()?.to_uppercase().to_lowercase())
}

/// A member, or the folder a member's path implies.
struct Member {
    path: PathBuf,
    file: Option<FileEntry>,
}

struct Contents {
    archive: PathBuf,
    /// The format's index gives a file the date its extraction sets.
    dated: bool,
    members: HashMap<String, Member>,
}

impl Contents {
    /// None when the view would refuse the archive, or might.
    fn read(archive: PathBuf) -> Option<Self> {
        let format = ArchiveFormat::from_path(&archive)?;
        // A split RAR refuses a wrong password only while it decodes.
        if crate::utils::archive_volumes::is_rar_volume_set(&archive) {
            return None;
        }
        let entries =
            crate::commands::archive::index_and_keep(&archive, PATIENCE, &|| Ok(())).ok()?;
        if matches!(
            format,
            ArchiveFormat::Zip | ArchiveFormat::SevenZip | ArchiveFormat::Rar
        ) {
            // Names in clear say nothing of the password the transfer will need.
            crate::commands::archive::verify_password(&archive, PATIENCE).ok()?;
        }
        let limits = ArchiveLimits::WORKSPACE;
        let bytes = entries
            .iter()
            .fold(0u64, |bytes, entry| bytes.saturating_add(entry.size));
        if entries.len() > limits.max_entries || bytes > limits.max_bytes {
            return None;
        }
        let mut members = HashMap::with_capacity(entries.len());
        for entry in entries {
            let path = Path::new(&entry.path)
                .strip_prefix(&archive)
                .ok()?
                .to_path_buf();
            for folder in path.ancestors().skip(1) {
                if folder.as_os_str().is_empty() || !folder_at(&mut members, folder)? {
                    break;
                }
            }
            if entry.is_dir {
                folder_at(&mut members, &path)?;
                continue;
            }
            match members.entry(fold(&path)?) {
                Entry::Occupied(_) => return None,
                Entry::Vacant(vacant) => vacant.insert(Member {
                    path,
                    file: Some(entry),
                }),
            };
        }
        Some(Self {
            archive,
            dated: format.is_tar() || matches!(format, ArchiveFormat::Zip | ArchiveFormat::Rar),
            members,
        })
    }

    /// The member some file system would find at `path`, if any.
    fn find(&self, path: &Path) -> Option<Option<&Member>> {
        match self.members.get(&fold(path)?) {
            Some(member) if member.path != path => None,
            member => Some(member),
        }
    }

    /// The entry the dialog shows for a file, named `name` as the target is.
    fn shown(&self, member: &Member, name: &str) -> Option<FileEntry> {
        let file = member.file.as_ref()?;
        if !self.dated || file.modified == 0 {
            return None;
        }
        Some(FileEntry {
            name: name.to_owned(),
            path: crate::utils::path_text::encode(&self.archive.join(&member.path)),
            size: file.size,
            modified: file.modified,
            ..FileEntry::default()
        })
    }
}

/// Adds a folder; false when it was already there, None when a file or another case of
/// its name was.
fn folder_at(members: &mut HashMap<String, Member>, path: &Path) -> Option<bool> {
    match members.entry(fold(path)?) {
        Entry::Occupied(known) => {
            let known = known.get();
            (known.file.is_none() && known.path == path).then_some(false)
        }
        Entry::Vacant(vacant) => {
            vacant.insert(Member {
                path: path.to_path_buf(),
                file: None,
            });
            Some(true)
        }
    }
}

/// Each archive is read once, however many of its members are transferred.
#[derive(Default)]
struct Archives(HashMap<PathBuf, Contents>);

impl Archives {
    /// The contents' key: two paths of one archive share it, as they share a view.
    fn read(&mut self, archive: PathBuf) -> Option<PathBuf> {
        let key = std::fs::canonicalize(&archive).ok()?;
        if !self.0.contains_key(&key) {
            self.0.insert(key.clone(), Contents::read(archive)?);
        }
        Some(key)
    }
}

enum Target {
    Archive(PathBuf, PathBuf),
    Folder(PathBuf),
}

/// The conflicts of a transfer from or to an archive, or None when only a view tells.
pub fn from_indexes(sources: &[String], target: &str) -> Option<Vec<ConflictEntry>> {
    UnrepresentablePathFailure::check(
        sources
            .iter()
            .map(String::as_str)
            .chain(std::iter::once(target)),
    )
    .ok()?;
    let mut archives = Archives::default();
    let target = match virtual_destination(Path::new(target)) {
        Some((archive, internal)) => Target::Archive(
            archives.read(archive)?,
            relative_archive_path(&internal).ok()?,
        ),
        None => Target::Folder(validate_path(target).ok()?),
    };
    let mut conflicts = Vec::new();
    for source in sources {
        let member = match virtual_source(Path::new(source)) {
            Some((archive, internal)) => {
                let key = archives.read(archive)?;
                let path = relative_archive_path(&internal).ok()?;
                // An absent member is the view's error to report.
                archives.0[&key].find(&path)??;
                Some((key, path))
            }
            None => None,
        };
        let real = match (&member, &target) {
            (Some(_), _) => None,
            // Two real paths are the engine's to compare.
            (None, Target::Folder(_)) => return None,
            (None, Target::Archive(..)) => {
                let path = validate_path(source).ok()?;
                // An item of the trash is transferred under its original name.
                if !platform()
                    .trash_transfer_entries(std::slice::from_ref(&path))
                    .ok()?
                    .is_empty()
                {
                    return None;
                }
                Some(path)
            }
        };
        let named = member.as_ref().map(|(_, path)| path).or(real.as_ref())?;
        let file_name = named.file_name()?.to_owned();
        let name = file_name.to_string_lossy();
        let occupant = match &target {
            Target::Folder(folder) => {
                let path = folder.join(&file_name);
                if path.symlink_metadata().is_err() {
                    continue;
                }
                get_file_entry_from_path(&path).ok()?
            }
            Target::Archive(key, folder) => {
                let path = folder.join(&file_name);
                if member
                    .as_ref()
                    .is_some_and(|(source, member)| source == key && *member == path)
                {
                    continue;
                }
                let contents = &archives.0[key];
                match contents.find(&path)? {
                    Some(member) => contents.shown(member, &name)?,
                    None => continue,
                }
            }
        };
        let source = match (member, real) {
            (Some((key, path)), _) => {
                let contents = &archives.0[&key];
                contents.shown(contents.find(&path)??, &name)?
            }
            (None, Some(path)) => {
                let mut entry = get_file_entry_from_path(&path).ok()?;
                // A folder is merged: its totals and children are the engine's to compare.
                if entry.is_dir {
                    return None;
                }
                entry.name = name.to_string();
                entry
            }
            (None, None) => return None,
        };
        conflicts.push(ConflictEntry {
            name: name.into_owned(),
            source,
            target: occupant,
        });
    }
    Some(conflicts)
}
