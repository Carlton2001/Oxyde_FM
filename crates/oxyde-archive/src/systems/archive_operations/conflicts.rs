//! Conflicts of a transfer from or to an archive: told by the archives' indexes when they
//! can, by a temporary view of each archive otherwise.
//!
//! An index tells only what the view would: names, whether a name is taken, and for a
//! file its size and date. Anything else (a folder to merge, a format whose index has no
//! date, names a file system would confuse, a refused password) is left to the view.
use crate::models::error::{ArchiveHoldsLinks, UnrepresentablePathFailure};
use crate::models::file_entry::{get_file_entry_from_path, ArchiveMember};
use crate::models::{CommandError, ConflictEntry, FileEntry};
use crate::platform::platform;
use crate::systems::archive_index;
use crate::systems::archive_links::ViewUse;
use crate::systems::archive_members::HeldLinks;
use crate::systems::archive_workspace::{virtual_destination, virtual_source, ArchiveWorkspaces};
use crate::systems::file_ops::archives::{ArchiveViewLinks, Leaving};
use crate::systems::file_ops::{FileOperation, FileOperationManager};
use crate::systems::output_durability::Durability;
use crate::utils::archive::ArchiveFormat;
use crate::utils::archive_limits::ArchiveLimits;
use crate::utils::archive_security::relative_archive_path;
use crate::utils::path_security::{literal, validate_item, validate_path};
use std::borrow::Cow;
use std::collections::hash_map::{Entry, HashMap};
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// How long a check waits for a worker that a search or a listing uses: a view needs neither,
/// so a longer wait would only delay the user.
const PATIENCE: Option<Duration> = Some(Duration::from_millis(300));

/// From this size, reading an index that cannot be kept costs clearly less than a view: two
/// short workers, the index and the password, against decoding and writing every member.
/// Measured on Windows with one member: as long at 8 MiB, a third less at 32, half at 96.
const LARGE: u64 = 32 * 1024 * 1024;

/// The conflicts `check`, the engine's comparison, finds in views of the archives.
pub fn from_views(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<String>,
    target: String,
    check: &mut dyn FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
) -> Result<Vec<ConflictEntry>, CommandError> {
    let enters = virtual_destination(Path::new(&target)).is_some();
    let views = if enters {
        ViewUse::Compared
    } else {
        ViewUse::Copied
    };
    let mut workspaces = ArchiveWorkspaces::new(Durability::Metadata, views);
    let mut resolved = || {
        let target = workspaces.resolve_for_operation(Path::new(&target), true, op)?;
        let sources = sources.iter();
        let only = sources.len() == 1 && !enters;
        let sources = sources.map(|path| match only {
            true => workspaces.resolve_only_source(Path::new(path), op),
            false => workspaces.resolve_for_operation(Path::new(path), false, op),
        });
        Ok::<_, String>((target, sources.collect::<Result<Vec<_>, _>>()?))
    };
    let (target, mut sources) = match resolved() {
        // Two members of one name: the transfer is refused before anything, and tells why.
        Err(error) if ArchiveHoldsLinks::from_message(&error).is_some() => return Ok(Vec::new()),
        resolved => resolved.map_err(CommandError::ArchiveError)?,
    };
    // The links are not copied: they meet nothing.
    sources.retain(|path| !workspaces.is_left(path));
    let sources = sources
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    let response = check(sources, target.to_string_lossy().into_owned())?;
    // Each link shows as one, and one that stays in its archive meets nothing.
    let links = &workspaces.3;
    let mut shown = Vec::with_capacity(response.len());
    for mut conflict in response {
        let place = Path::new(&conflict.target.path).strip_prefix(&target);
        let place = place.unwrap_or(Path::new("")).to_path_buf();
        let leaving = (!enters).then_some(place.as_path());
        let stays = show_link(&mut conflict.source, links, &workspaces, leaving)?;
        show_link(&mut conflict.target, links, &workspaces, None)?;
        if !stays {
            shown.push(conflict);
        }
    }
    for conflict in &mut shown {
        conflict.source.path = workspaces
            .display(Path::new(&conflict.source.path))
            .to_string_lossy()
            .into_owned();
        conflict.target.path = workspaces
            .display(Path::new(&conflict.target.path))
            .to_string_lossy()
            .into_owned();
    }
    Ok(shown)
}

/// Makes `entry` show the link it stands for in a view, if any. True when it stays in its archive
/// instead of going to `leaving`, from the folder of the transfer.
fn show_link(
    entry: &mut FileEntry,
    links: &HeldLinks,
    workspaces: &ArchiveWorkspaces,
    leaving: Option<&Path>,
) -> Result<bool, CommandError> {
    let path = Path::new(&entry.path);
    if entry.is_dir || entry.size != links.size() || workspaces.display(path) == path {
        return Ok(false);
    }
    let failed = |error: std::io::Error| CommandError::ArchiveError(error.to_string());
    let file = std::fs::File::open(path).map_err(failed)?;
    let Some(link) = links.find(&file).map_err(failed)? else {
        return Ok(false);
    };
    entry.is_symlink = true;
    entry.is_dir = link.directory;
    entry.size = 0;
    let leaves = leaving.map(|place| links.leaving(&file, place)).transpose();
    Ok(matches!(
        leaves.map_err(failed)?.flatten(),
        Some(Leaving::Left(_))
    ))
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
    dated: bool,
    members: HashMap<String, Member>,
}

impl Contents {
    /// None when the view would refuse the archive, or might.
    fn read(archive: &Archive, op: &Arc<Mutex<FileOperation>>) -> Option<Self> {
        let Archive {
            path: archive,
            format,
        } = archive;
        let checkpoint =
            || FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other);
        let entries =
            crate::commands::archive::index_and_keep(archive, PATIENCE, &checkpoint).ok()?;
        let limits = ArchiveLimits::WORKSPACE;
        let bytes = entries
            .iter()
            .fold(0u64, |bytes, entry| bytes.saturating_add(entry.size));
        if entries.len() > limits.max_entries || bytes > limits.max_bytes {
            return None;
        }
        let mut members = HashMap::with_capacity(entries.len());
        for entry in entries {
            // What the view holds of it is told by the view.
            if !matches!(
                entry.archive_member.as_deref(),
                None | Some(ArchiveMember::HardLink(_)) if !entry.is_symlink
            ) {
                return None;
            }
            let path = Path::new(&entry.path)
                .strip_prefix(archive)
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
            archive: archive.clone(),
            dated: dated(*format),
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

/// An archive of the request: read once, however many of its members are transferred.
struct Archive {
    path: PathBuf,
    format: ArchiveFormat,
}

impl Archive {
    /// None when the view would refuse the archive, or only a view tells its password: a
    /// split RAR refuses a wrong one only while it decodes.
    fn new(path: PathBuf) -> Option<Self> {
        let format = ArchiveFormat::from_path(&path)?;
        (!crate::utils::archive_volumes::is_rar_volume_set(&path)).then_some(Self { path, format })
    }

    /// Whether the index is worth asking a worker for. `merge`: a view is all but certain to
    /// follow, and would decode a compressed TAR a second time.
    fn worth_reading(&self, merge: bool) -> bool {
        let secret = crate::utils::archive_password::for_archive(&self.path);
        if archive_index::kept(&self.path, secret.as_ref()) {
            return true;
        }
        // One that cannot be kept is read again by the next check and by the listings.
        let cheaper = || {
            has_directory(self.format)
                && self
                    .path
                    .metadata()
                    .is_ok_and(|metadata| metadata.len() >= LARGE)
        };
        !merge && (archive_index::keepable(&self.path) || cheaper())
    }

    /// Names in clear say nothing of the password the transfer will need.
    fn unlocked(&self, op: &Arc<Mutex<FileOperation>>) -> bool {
        let checkpoint = crate::systems::archive_workspace::unless_cancelled(op);
        !matches!(
            self.format,
            ArchiveFormat::Zip | ArchiveFormat::SevenZip | ArchiveFormat::Rar
        ) || crate::commands::archive::verify_password(&self.path, PATIENCE, &checkpoint).is_ok()
    }
}

/// The format's index gives a file the date its extraction sets.
fn dated(format: ArchiveFormat) -> bool {
    format.is_tar() || matches!(format, ArchiveFormat::Zip | ArchiveFormat::Rar)
}

/// The members are listed apart from their content.
fn has_directory(format: ArchiveFormat) -> bool {
    matches!(
        format,
        ArchiveFormat::Zip | ArchiveFormat::SevenZip | ArchiveFormat::Rar | ArchiveFormat::Iso
    )
}

/// The archives of the request, under a key two paths of one share, as they share a view.
#[derive(Default)]
struct Archives(HashMap<PathBuf, Archive>);

impl Archives {
    fn add(&mut self, path: PathBuf) -> Option<PathBuf> {
        let key = std::fs::canonicalize(&path).ok()?;
        if !self.0.contains_key(&key) {
            self.0.insert(key.clone(), Archive::new(path)?);
        }
        Some(key)
    }
}

enum Target {
    Archive(PathBuf, PathBuf),
    Folder(PathBuf),
}

enum Item {
    Member(PathBuf, PathBuf),
    Real(PathBuf),
}

impl Item {
    fn new(source: &str, target: &Target, archives: &mut Archives) -> Option<Self> {
        if let Some((archive, internal)) = virtual_source(Path::new(source)) {
            return Some(Self::Member(
                archives.add(archive)?,
                relative_archive_path(&internal).ok()?,
            ));
        }
        // Two real paths are the engine's to compare.
        if matches!(target, Target::Folder(_)) {
            return None;
        }
        let path = validate_item(source).ok()?;
        // Win32 would read the item of another name.
        if matches!(literal(&path), Cow::Owned(_)) {
            return None;
        }
        // An item of the trash is transferred under its original name.
        platform()
            .trash_transfer_entries(std::slice::from_ref(&path))
            .ok()?
            .is_empty()
            .then_some(Self::Real(path))
    }

    fn name(&self) -> Option<&OsStr> {
        match self {
            Self::Member(_, path) | Self::Real(path) => path.file_name(),
        }
    }
}

/// Whether a view is all but certain to be needed, told by the destination alone; None when
/// it is certain.
fn merges(items: &[Item], target: &Target, archives: &Archives) -> Option<bool> {
    let Target::Folder(folder) = target else {
        return Some(false);
    };
    let mut merges = false;
    for item in items {
        let path = folder.join(item.name()?);
        if path.symlink_metadata().is_err() {
            continue;
        }
        if let Item::Member(archive, _) = item {
            // The dialog shows the date the view would give.
            if !dated(archives.0[archive].format) {
                return None;
            }
        }
        // A file of the same name as a folder is rare.
        merges |= path.is_dir();
    }
    Some(merges)
}

/// The conflicts of a transfer from or to an archive, or None when only a view tells. What
/// calls for a view is looked for before any worker starts.
pub fn from_indexes(
    op: &Arc<Mutex<FileOperation>>,
    sources: &[String],
    target: &str,
) -> Option<Vec<ConflictEntry>> {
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
            archives.add(archive)?,
            relative_archive_path(&internal).ok()?,
        ),
        None => Target::Folder(validate_path(target).ok()?),
    };
    let items = sources
        .iter()
        .map(|source| Item::new(source, &target, &mut archives))
        .collect::<Option<Vec<_>>>()?;
    let merges = merges(&items, &target, &archives)?;
    if !archives
        .0
        .values()
        .all(|archive| archive.worth_reading(merges))
    {
        return None;
    }
    let contents = archives
        .0
        .iter()
        .map(|(key, archive)| Some((key.clone(), Contents::read(archive, op)?)))
        .collect::<Option<HashMap<_, _>>>()?;
    let mut conflicts = Vec::new();
    for item in &items {
        conflicts.extend(conflict(item, &target, &contents)?);
    }
    archives
        .0
        .values()
        .all(|archive| archive.unlocked(op))
        .then_some(conflicts)
}

/// The conflict of one item, if any; None when only a view tells.
fn conflict(
    item: &Item,
    target: &Target,
    contents: &HashMap<PathBuf, Contents>,
) -> Option<Option<ConflictEntry>> {
    let member = match item {
        // An absent member is the view's error to report.
        Item::Member(archive, path) => Some(contents[archive].find(path)??),
        Item::Real(_) => None,
    };
    let file_name = item.name()?;
    let name = file_name.to_string_lossy();
    let occupant = match target {
        Target::Folder(folder) => {
            let path = folder.join(file_name);
            if path.symlink_metadata().is_err() {
                return Some(None);
            }
            get_file_entry_from_path(&path).ok()?
        }
        Target::Archive(archive, folder) => {
            let path = folder.join(file_name);
            if matches!(item, Item::Member(source, member) if source == archive && *member == path)
            {
                return Some(None);
            }
            let contents = &contents[archive];
            match contents.find(&path)? {
                Some(member) => contents.shown(member, &name)?,
                None => return Some(None),
            }
        }
    };
    let source = match (item, member) {
        (Item::Member(archive, _), Some(member)) => contents[archive].shown(member, &name)?,
        (Item::Real(path), _) => {
            let mut entry = get_file_entry_from_path(path).ok()?;
            // A folder is merged: its totals and children are the engine's to compare.
            if entry.is_dir {
                return None;
            }
            entry.name = name.to_string();
            entry
        }
        (Item::Member(..), None) => return None,
    };
    Some(Some(ConflictEntry {
        name: name.into_owned(),
        source,
        target: occupant,
    }))
}
