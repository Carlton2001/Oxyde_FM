//! Indexes of the archives read lately: navigating between the folders of one, or showing
//! its tree, then reads no archive. Built only from a confined worker's validated reply,
//! served only for the unchanged file and the password they were read with.
//!
//! Names stay in memory: nothing here implements `Debug`, reaches a log or the disk.
mod stamp;

use crate::models::error::ArchivePasswordFailure;
use crate::models::file_entry::ArchiveMember;
use crate::models::{CommandError, FileEntry};
use crate::utils::archive::ArchiveFormat;
use crate::utils::archive_io_state::name_key;
use crate::utils::archive_listing_protocol::{directory_entries, IndexReply};
use crate::utils::archive_password::{same_archive, ArchiveSecret};
use stamp::Stamp;
use std::collections::HashSet;
use std::path::{Path, PathBuf, MAIN_SEPARATOR};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

/// Bounds of what is kept, all archives together.
#[derive(Clone, Copy)]
struct Limits {
    bytes: usize,
    entries: usize,
    /// Without use for this long, an index leaves the memory.
    idle: Duration,
}

const LIMITS: Limits = Limits {
    bytes: 32 * 1024 * 1024,
    entries: 200_000,
    idle: Duration::from_secs(5 * 60),
};

/// A reply this small is validated in some ten milliseconds.
const SMALL_REPLY: usize = 512 * 1024;

/// One entry; its path inside the archive ends at `end` in the shared text.
struct Member {
    end: u32,
    is_dir: bool,
    is_hidden: bool,
    is_system: bool,
    is_symlink: bool,
    is_broken_link: bool,
    size: u64,
    modified: u64,
    archived: Option<Box<ArchiveMember>>,
}

/// A worker's reply in little memory: the fields it carries, in the archive's order.
struct Index {
    paths: String,
    members: Vec<Member>,
}

impl Index {
    /// None for entries a rebuilt one would not equal.
    fn new(archive: &Path, entries: &[FileEntry]) -> Option<Self> {
        // A path that is not Unicode is only known through a lossy text.
        archive.to_str()?;
        let mut paths = String::new();
        let mut members = Vec::with_capacity(entries.len());
        for entry in entries {
            let relative = Path::new(&entry.path).strip_prefix(archive).ok()?;
            paths.push_str(relative.to_str()?);
            members.push(Member {
                end: u32::try_from(paths.len()).ok()?,
                is_dir: entry.is_dir,
                is_hidden: entry.is_hidden,
                is_system: entry.is_system,
                is_symlink: entry.is_symlink,
                is_broken_link: entry.is_broken_link,
                size: entry.size,
                modified: entry.modified,
                archived: entry.archive_member.clone(),
            });
        }
        paths.shrink_to_fit();
        Some(Self { paths, members })
    }

    fn bytes(&self) -> usize {
        let archived = self.members.iter().filter_map(|it| it.archived.as_deref());
        self.paths.capacity()
            + self.members.capacity() * std::mem::size_of::<Member>()
            + archived
                .map(|it| std::mem::size_of_val(it) + it.target().map_or(0, str::len))
                .sum::<usize>()
    }

    /// The entries whose path inside the archive is `wanted`, as the worker's reply gave them.
    fn entries<'a>(
        &'a self,
        archive: &'a Path,
        mut wanted: impl FnMut(&'a str) -> bool + 'a,
    ) -> impl Iterator<Item = FileEntry> + 'a {
        let origin = Arc::new(archive.to_path_buf());
        let mut start = 0;
        self.members.iter().filter_map(move |member| {
            let relative = &self.paths[start..member.end as usize];
            start = member.end as usize;
            wanted(relative).then(|| FileEntry {
                archive_path: Some(origin.clone()),
                name: relative
                    .rsplit(MAIN_SEPARATOR)
                    .next()
                    .unwrap_or(relative)
                    .to_owned(),
                path: archive.join(relative).to_string_lossy().into_owned(),
                is_dir: member.is_dir,
                is_hidden: member.is_hidden,
                is_system: member.is_system,
                is_symlink: member.is_symlink,
                is_broken_link: member.is_broken_link,
                size: member.size,
                modified: member.modified,
                archive_member: member.archived.clone(),
                ..FileEntry::default()
            })
        })
    }
}

struct Kept {
    archive: PathBuf,
    stamp: Stamp,
    secret: Option<ArchiveSecret>,
    index: Index,
    /// What the check of `secret` gave, once it was made: None, it opens the members too.
    checked: OnceLock<Option<ArchivePasswordFailure>>,
}

/// The kept indexes, the last used at the end.
struct Store {
    limits: Limits,
    kept: Vec<(Arc<Kept>, Instant)>,
    /// A thread is waiting to release what is no longer used.
    releasing: bool,
}

impl Store {
    const fn new(limits: Limits) -> Self {
        Self {
            limits,
            kept: Vec::new(),
            releasing: false,
        }
    }

    fn totals(&self) -> (usize, usize) {
        self.kept
            .iter()
            .fold((0, 0), |(bytes, entries), (kept, _)| {
                (
                    bytes + kept.index.bytes(),
                    entries + kept.index.members.len(),
                )
            })
    }

    fn add(&mut self, kept: Kept) {
        self.kept.retain(|(other, _)| other.archive != kept.archive);
        let (bytes, entries) = (kept.index.bytes(), kept.index.members.len());
        // Too large alone: the archive is read at each listing, as if nothing were kept.
        if bytes > self.limits.bytes || entries > self.limits.entries {
            return;
        }
        loop {
            let (kept_bytes, kept_entries) = self.totals();
            if kept_bytes + bytes <= self.limits.bytes
                && kept_entries + entries <= self.limits.entries
            {
                break;
            }
            self.kept.remove(0);
        }
        self.kept.push((Arc::new(kept), Instant::now()));
    }

    fn of(&self, archive: &Path) -> Option<Arc<Kept>> {
        self.kept
            .iter()
            .find(|(kept, _)| kept.archive == archive)
            .map(|(kept, _)| kept.clone())
    }

    /// Marks `kept` as used, unless it was dropped or replaced meanwhile.
    fn touch(&mut self, kept: &Arc<Kept>) -> bool {
        let Some(position) = self
            .kept
            .iter()
            .position(|(other, _)| Arc::ptr_eq(other, kept))
        else {
            return false;
        };
        let (kept, _) = self.kept.remove(position);
        self.kept.push((kept, Instant::now()));
        true
    }

    fn drop_kept(&mut self, kept: &Arc<Kept>) {
        self.kept.retain(|(other, _)| !Arc::ptr_eq(other, kept));
    }

    fn forget(&mut self, archive: &Path) {
        self.kept
            .retain(|(kept, _)| !same_archive(&kept.archive, archive));
    }

    /// Releases what is no longer used; the wait until the next release, if any is left.
    fn release(&mut self, now: Instant) -> Option<Duration> {
        let idle = self.limits.idle;
        self.kept
            .retain(|(_, used)| now.saturating_duration_since(*used) < idle);
        self.kept
            .first()
            .map(|(_, used)| idle.saturating_sub(now.saturating_duration_since(*used)))
    }
}

static STORE: Mutex<Store> = Mutex::new(Store::new(LIMITS));

/// Never held during a disk access or a worker's run.
fn store() -> MutexGuard<'static, Store> {
    STORE
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// The kept index of `archive`, if the file did not change since and `secret` is still
/// the password it was read with. Any doubt drops it.
fn find(archive: &Path, secret: Option<&ArchiveSecret>) -> Option<Arc<Kept>> {
    let kept = store().of(archive)?;
    let valid = kept.secret.as_ref() == secret && Stamp::of(archive).as_ref() == Some(&kept.stamp);
    let mut store = store();
    if !valid {
        store.drop_kept(&kept);
        return None;
    }
    store.touch(&kept).then_some(kept)
}

/// Whether an index of `archive` can be served now, without any worker.
pub(crate) fn kept(archive: &Path, secret: Option<&ArchiveSecret>) -> bool {
    find(archive, secret).is_some()
}

/// Whether an index of `archive` read now would be kept, unless it is too large.
pub(crate) fn keepable(archive: &Path) -> bool {
    Stamp::settled(archive).is_some()
}

/// The direct children of `internal` in `archive`, as its worker lists them.
pub(crate) fn folder(
    archive: &Path,
    internal: &str,
    secret: Option<&ArchiveSecret>,
) -> Option<Result<Vec<FileEntry>, CommandError>> {
    let kept = find(archive, secret)?;
    // Only a first cut on the text: `directory_entries` compares whole components.
    let prefix = crate::utils::archive_security::relative_archive_path(internal).ok()?;
    let entries = kept.index.entries(archive, listed(prefix.to_str()?));
    Some(directory_entries(archive, internal, entries))
}

/// Tells the paths that `directory_entries` may list in the folder `prefix`, each asked in the
/// archive's order: of what is deeper, only the first gives its folder there.
fn listed<'a>(prefix: &str) -> impl FnMut(&'a str) -> bool + use<'a, '_> {
    let mut seen = HashSet::new();
    move |relative| {
        let Some(inside) = relative.strip_prefix(prefix) else {
            return false;
        };
        let inside = match inside.strip_prefix(MAIN_SEPARATOR) {
            Some(inside) => inside,
            None if prefix.is_empty() => inside,
            // The folder itself, or a name that only begins as its own.
            None => return true,
        };
        match inside.split_once(MAIN_SEPARATOR) {
            Some((first, deeper)) if !first.is_empty() && !deeper.is_empty() => seen.insert(first),
            _ => {
                seen.insert(inside);
                true
            }
        }
    }
}

/// Every entry of `archive`.
pub(crate) fn whole(archive: &Path, secret: Option<&ArchiveSecret>) -> Option<Vec<FileEntry>> {
    Some(
        find(archive, secret)?
            .index
            .entries(archive, |_| true)
            .collect(),
    )
}

/// The sizes of the files of `archive`, or that of `selected` alone.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn sizes(
    archive: &Path,
    secret: Option<&ArchiveSecret>,
    selected: Option<&Path>,
) -> Option<Vec<u64>> {
    let kept = find(archive, secret)?;
    let mut start = 0;
    let sizes = kept.index.members.iter().filter_map(|member| {
        let path = Path::new(&kept.index.paths[start..member.end as usize]);
        start = member.end as usize;
        let written = !member.is_dir && !member.is_symlink;
        (written && selected.is_none_or(|selected| selected == path)).then_some(member.size)
    });
    Some(sizes.collect())
}

/// An ordinary file of an archive, with what it takes to reach it.
pub(crate) struct OrdinaryFile {
    size: u64,
    /// The bytes of the members before it.
    before: u64,
    /// What the archive holds besides: files and folders, and their bytes.
    others: u64,
    other_bytes: u64,
}

impl OrdinaryFile {
    /// Whether decoding it alone is less work than decoding the whole archive once. A TAR is read
    /// whole first to check it, then up to this file again: the slowest codecs read these bytes
    /// in the time it takes to write one file at most.
    pub fn is_less_alone(&self, format: ArchiveFormat) -> bool {
        const PER_FILE: u64 = 64 * 1024;
        let spared = self.others.saturating_mul(PER_FILE);
        match format {
            // It is the archive.
            ArchiveFormat::Stream(_) => false,
            ArchiveFormat::Tar => self.size <= self.other_bytes.saturating_add(spared),
            format if format.is_tar() => self.before.saturating_add(self.size) <= spared,
            _ => true,
        }
    }
}

/// The member `internal` of `archive`, when the kept index tells that it is a file as any other
/// and that no member wants its place, or that of a folder on its way.
pub(crate) fn ordinary_file(
    archive: &Path,
    secret: Option<&ArchiveSecret>,
    internal: &Path,
) -> Option<OrdinaryFile> {
    let kept = find(archive, secret)?;
    let wanted_key = PathBuf::from(name_key(internal));
    let (mut start, mut bytes) = (0, 0u64);
    let mut found = None;
    for member in &kept.index.members {
        let path = &kept.index.paths[start..member.end as usize];
        start = member.end as usize;
        let key = PathBuf::from(name_key(Path::new(path)));
        if key == wanted_key {
            let ordinary = !member.is_dir && !member.is_symlink && member.archived.is_none();
            if !ordinary || found.is_some() || Path::new(path) != internal {
                return None;
            }
            found = Some((member.size, bytes));
        } else if key.starts_with(&wanted_key) || (wanted_key.starts_with(&key) && !member.is_dir) {
            return None;
        }
        bytes = bytes.saturating_add(member.size);
    }
    found.map(|(size, before)| OrdinaryFile {
        size,
        before,
        others: kept.index.members.len() as u64 - 1,
        other_bytes: bytes - size,
    })
}

/// What `check` tells of `secret`, asked once for an archive whose index is kept: nothing it
/// depends on changes as long as that index is served.
#[cfg_attr(test, allow(dead_code))]
pub(crate) fn checked(
    archive: &Path,
    secret: Option<&ArchiveSecret>,
    check: impl FnOnce() -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    let Some(kept) = find(archive, secret) else {
        return check();
    };
    if let Some(known) = kept.checked.get() {
        return known.map_or(Ok(()), |failure| Err(failure.into()));
    }
    let result = check();
    let answer = match &result {
        Ok(()) => None,
        Err(error) => match ArchivePasswordFailure::from_message(&error.to_string()) {
            Some(ArchivePasswordFailure::Required) if secret.is_none() => {
                Some(ArchivePasswordFailure::Required)
            }
            _ => return result,
        },
    };
    // The check may have read another file than the one of the index.
    if find(archive, secret).is_some_and(|now| Arc::ptr_eq(&now, &kept)) {
        let _ = kept.checked.set(answer);
    }
    result
}

/// Whether the names of `archive` are in memory, up to date or not.
pub(crate) fn holds(archive: &Path) -> bool {
    store()
        .kept
        .iter()
        .any(|(kept, _)| same_archive(&kept.archive, archive))
}

/// Drops the index of `archive`: Oxyde changed the file or its password.
pub(crate) fn forget(archive: &Path) {
    store().forget(archive);
}

/// A read of an archive under way, whose index may be kept.
pub(crate) struct Reading {
    archive: PathBuf,
    secret: Option<ArchiveSecret>,
    stamp: Stamp,
    /// Held during the read: on Windows, no program writes or replaces the file meanwhile.
    files: Vec<std::fs::File>,
}

impl Reading {
    /// None when no index of `archive` can be proved up to date later.
    pub(crate) fn begin(archive: &Path, secret: Option<&ArchiveSecret>) -> Option<Self> {
        let (stamp, files) = Stamp::settled(archive)?;
        Some(Self {
            archive: archive.to_path_buf(),
            secret: secret.cloned(),
            stamp,
            files,
        })
    }

    /// Keeps the index received beside a folder; a large one is validated aside, so the
    /// folder shows at once.
    pub(crate) fn keep_reply(mut self, reply: IndexReply) {
        // The folder shows from here: the user may rename the archive while its index is
        // validated. The second stamp tells a change.
        self.files.clear();
        let small = reply.size() <= SMALL_REPLY;
        let keep = move || {
            if let Some(entries) = reply.validate(&self.archive) {
                self.keep(&entries);
            }
        };
        if small {
            keep();
        } else {
            // Without a thread, the next listing reads the archive again.
            let _ = std::thread::Builder::new()
                .name("archive-index".into())
                .spawn(keep);
        }
    }

    /// Keeps the validated `entries` read since [`Reading::begin`], unless the file changed.
    pub(crate) fn keep(mut self, entries: &[FileEntry]) {
        self.files.clear();
        let Some(index) = Index::new(&self.archive, entries) else {
            return;
        };
        if Stamp::of(&self.archive).as_ref() != Some(&self.stamp) {
            return;
        }
        // Compared under the lock that `forget` takes: a password forgotten during the
        // read either differs here or drops what is added.
        let mut store = store();
        if crate::utils::archive_password::for_archive(&self.archive) != self.secret {
            return;
        }
        store.add(Kept {
            archive: self.archive,
            stamp: self.stamp,
            secret: self.secret,
            index,
            checked: OnceLock::new(),
        });
        if !store.releasing && !store.kept.is_empty() {
            store.releasing = std::thread::Builder::new()
                .name("archive-index-release".into())
                .spawn(release_unused)
                .is_ok();
            if !store.releasing {
                store.kept.clear();
            }
        }
    }
}

/// Ends with the last kept index.
fn release_unused() {
    loop {
        let wait = {
            let mut store = store();
            let Some(wait) = store.release(Instant::now()) else {
                store.releasing = false;
                return;
            };
            wait
        };
        std::thread::sleep(wait.max(Duration::from_millis(100)));
    }
}

#[cfg(test)]
#[path = "archive_index/tests/keeping.rs"]
mod tests;
