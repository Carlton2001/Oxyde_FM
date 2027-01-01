//! What becomes of the files a search found: whether they are still there, what comparing
//! a group's contents tells, and which deletions would take the last copy.
use super::{
    identical_files,
    turns::{in_own_pool, Turn, Turns},
    DuplicatesProgress, ScannedFile,
};
use crate::models::file_entry::{
    file_entry_from_metadata, is_cloud_placeholder, DuplicateContent, DuplicateMember, FileEntry,
};
use crate::utils::{open_regular::open_to_identify, path_text};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::SystemTime;

/// A file as the search found it. It stays known once deleted: undone, the deletion brings
/// it back into its group.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FoundFile {
    pub path: String,
    size: u64,
    /// Milliseconds since the epoch, as listed.
    modified: u64,
    pub member: DuplicateMember,
}

/// Why a file found is no copy any more.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Loss {
    /// Deleted, moved away or renamed.
    Gone,
    /// Still there, with another size or date than what was compared.
    Changed,
}

/// What is left of the files a search found.
pub struct Remaining {
    /// Those still to be listed.
    pub entries: Vec<FileEntry>,
    /// By path, every file found that is no copy any more.
    pub lost: HashMap<String, Loss>,
}

impl FoundFile {
    /// `None` for an entry no duplicate search listed.
    pub fn of(entry: &FileEntry) -> Option<Self> {
        Some(Self {
            path: entry.path.clone(),
            size: entry.size,
            modified: entry.modified,
            member: entry.duplicate?,
        })
    }

    fn key(&self) -> (u32, u32) {
        (self.member.group, self.member.part)
    }

    /// The file as it is now, unless it is gone or no longer what made it a member.
    fn current(&self, by_size: bool) -> Result<FileEntry, Loss> {
        let path = path_text::decode(&self.path);
        let metadata = std::fs::symlink_metadata(&path)
            .ok()
            .filter(|metadata| metadata.is_file())
            .ok_or(Loss::Gone)?;
        let mut entry = file_entry_from_metadata(&path, &metadata);
        let same = if self.member.content == DuplicateContent::NotCompared {
            !by_size || entry.size == self.size
        } else {
            entry.size == self.size && entry.modified == self.modified
        };
        entry.duplicate = Some(self.member);
        same.then_some(entry).ok_or(Loss::Changed)
    }
}

/// Whether every file of `group` is still what was compared. Blocking.
pub fn is_unchanged(group: &[FoundFile], by_size: bool) -> bool {
    group.iter().all(|file| file.current(by_size).is_ok())
}

/// What remains of `found`: the files that are still what was compared, in a group that
/// keeps two of them, and those lost. A group whose comparison found no copy stays, to say
/// so. `None` once cancelled. Blocking.
pub fn still_duplicated(
    found: &[FoundFile],
    by_size: bool,
    cancel: &AtomicBool,
) -> Option<Remaining> {
    let (mut entries, lost): (Vec<FileEntry>, HashMap<String, Loss>) = found
        .par_iter()
        .filter(|_| !cancel.load(Ordering::Relaxed))
        .partition_map(|file| match file.current(by_size) {
            Ok(entry) => rayon::iter::Either::Left(entry),
            Err(loss) => rayon::iter::Either::Right((file.path.clone(), loss)),
        });
    if cancel.load(Ordering::Relaxed) {
        return None;
    }
    let mut parts: HashMap<(u32, u32), usize> = HashMap::new();
    for member in entries.iter().filter_map(|entry| entry.duplicate) {
        *parts.entry((member.group, member.part)).or_default() += 1;
    }
    let with_copies: HashSet<u32> = found
        .iter()
        .filter(|file| file.member.content != DuplicateContent::Different)
        .map(|file| file.member.group)
        .collect();
    // Files unlike all others explain where a comparison put them, beside the copies left.
    let copied: HashSet<u32> = entries
        .iter()
        .filter_map(|entry| entry.duplicate)
        .filter(|member| {
            member.content != DuplicateContent::Different && parts[&(member.group, member.part)] > 1
        })
        .map(|member| member.group)
        .collect();
    entries.retain(|entry| {
        entry.duplicate.is_some_and(|member| {
            if member.content == DuplicateContent::Different && with_copies.contains(&member.group)
            {
                copied.contains(&member.group)
            } else {
                parts[&(member.group, member.part)] > 1
            }
        })
    });
    Some(Remaining { entries, lost })
}

/// Of the files `missed`, gone when their group was compared, those that are back, and the
/// others with what became of them. Blocking.
pub fn take_back(missed: Vec<FoundFile>, by_size: bool) -> (Vec<FoundFile>, HashMap<String, Loss>) {
    missed
        .into_par_iter()
        .partition_map(|file| match file.current(by_size) {
            Ok(_) => rayon::iter::Either::Left(file),
            Err(loss) => rayon::iter::Either::Right((file.path, loss)),
        })
}

/// Adds to `found` the files `back`, which the comparison of their group missed: none of the
/// group is known to be a copy of them, and it is as if it had not been compared. By size,
/// a file the comparison found with another one is no candidate any more.
pub fn add_missed(found: &mut Vec<FoundFile>, back: Vec<FoundFile>, by_size: bool) {
    let sizes: HashMap<u32, u64> = back
        .iter()
        .map(|file| (file.member.group, file.size))
        .collect();
    found.retain_mut(|file| {
        let Some(size) = sizes.get(&file.member.group) else {
            return true;
        };
        file.member = DuplicateMember {
            group: file.member.group,
            part: 0,
            content: DuplicateContent::NotCompared,
        };
        !by_size || file.size == *size
    });
    let known: HashSet<String> = found.iter().map(|file| file.path.clone()).collect();
    found.extend(back.into_iter().filter(|file| !known.contains(&file.path)));
}

/// What comparing the contents of a group tells.
#[derive(Debug, PartialEq, Eq)]
pub enum Comparison {
    Cancelled,
    /// Some files could not be read: nothing is said of the group.
    Unreadable(usize),
    /// Reading some files would download them: nothing is read, nor said of the group.
    OnlineOnly(usize),
    Done {
        /// The group's files in their parts, as compared. One changed meanwhile is absent.
        compared: Vec<FoundFile>,
        /// Those that were no longer there, as they were known.
        gone: Vec<FoundFile>,
    },
}

/// Reads the files of one group and tells the identical ones from the others. Blocking.
pub fn compare_contents(group: &[FoundFile], cancel: &AtomicBool) -> Comparison {
    let mut by_size: HashMap<u64, Vec<ScannedFile>> = HashMap::new();
    let mut names: HashMap<PathBuf, &FoundFile> = HashMap::new();
    let mut online_only: HashMap<u64, usize> = HashMap::new();
    let mut gone = Vec::new();
    let turns = Turns::new();
    // The disk of each folder: files come from anywhere.
    let mut folders: HashMap<Option<PathBuf>, Turn> = HashMap::new();
    for file in group {
        let path = path_text::decode(&file.path);
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            gone.push(file.clone());
            continue;
        };
        if metadata.is_file() {
            if is_cloud_placeholder(&metadata) {
                *online_only.entry(metadata.len()).or_default() += 1;
            }
            by_size
                .entry(metadata.len())
                .or_default()
                .push(ScannedFile {
                    path: path.clone(),
                    size: metadata.len(),
                    modified: metadata.modified().ok(),
                    turn: folders
                        .entry(path.parent().map(Path::to_path_buf))
                        .or_insert_with(|| turns.of(&path))
                        .clone(),
                });
            names.insert(path, file);
        }
    }
    // One that no other file has the size of differs from them all without being read.
    let online_only = online_only
        .into_iter()
        .filter(|(size, _)| by_size[size].len() > 1)
        .map(|(_, files)| files)
        .sum();
    if online_only > 0 {
        return Comparison::OnlineOnly(online_only);
    }
    let scanned: Vec<ScannedFile> = by_size.values().flatten().cloned().collect();
    let candidates = by_size.into_iter().filter(|(_, files)| files.len() > 1);
    let progress = Mutex::new(DuplicatesProgress::default());
    let candidates = candidates.collect();
    let mut identical: Vec<Vec<PathBuf>> =
        in_own_pool(|| identical_files(candidates, false, &progress, cancel))
            .into_iter()
            .map(|(_, files)| {
                let mut paths: Vec<_> = files.into_iter().map(|file| file.path).collect();
                paths.sort();
                paths
            })
            .collect();
    if cancel.load(Ordering::Relaxed) {
        return Comparison::Cancelled;
    }
    let unreadable = progress.into_inner().map_or(0, |value| value.unreadable);
    if unreadable > 0 {
        return Comparison::Unreadable(unreadable);
    }
    identical.sort_by(|a, b| b.len().cmp(&a.len()).then_with(|| a.cmp(b)));
    let parts: HashMap<&Path, u32> = identical
        .iter()
        .zip(0..)
        .flat_map(|(paths, part)| paths.iter().map(move |path| (path.as_path(), part)))
        .collect();
    let others = identical.len() as u32;
    let mut done: Vec<FoundFile> = scanned
        .iter()
        // Written during the comparison, a file is not known to differ.
        .filter(|file| match std::fs::symlink_metadata(&file.path) {
            Ok(metadata) => file.is_unchanged(&metadata),
            Err(_) => {
                gone.extend(names.get(&file.path).map(|&file| file.clone()));
                false
            }
        })
        .filter_map(|file| {
            let found = names.get(&file.path)?;
            let part = parts.get(file.path.as_path()).copied();
            Some(FoundFile {
                path: found.path.clone(),
                size: file.size,
                modified: milliseconds(file.modified),
                member: DuplicateMember {
                    group: found.member.group,
                    part: part.unwrap_or(others),
                    content: if part.is_some() {
                        DuplicateContent::Identical
                    } else {
                        DuplicateContent::Different
                    },
                },
            })
        })
        .collect();
    done.sort_by(|a, b| a.path.cmp(&b.path));
    Comparison::Done {
        compared: done,
        gone,
    }
}

/// As a listing gives a date.
pub(super) fn milliseconds(date: Option<SystemTime>) -> u64 {
    date.and_then(|date| date.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |elapsed| elapsed.as_millis() as u64)
}

/// The files of which deleting `doomed` would leave no copy, one for each group it empties.
/// What is left is read from the disk: a copy deleted elsewhere since the search is none,
/// nor is a second path to a deleted file, even through a share mounted twice. Blocking.
pub fn last_copies(found: &[FoundFile], doomed: &HashSet<String>, by_size: bool) -> Vec<String> {
    let mut parts: BTreeMap<(u32, u32), Vec<&FoundFile>> = BTreeMap::new();
    let concerned: HashSet<(u32, u32)> = found
        .iter()
        .filter(|file| doomed.contains(&file.path))
        .map(FoundFile::key)
        .collect();
    for file in found.iter().filter(|file| concerned.contains(&file.key())) {
        parts.entry(file.key()).or_default().push(file);
    }
    let mut last = Vec::new();
    for files in parts.into_values() {
        let (deleted, kept): (Vec<_>, Vec<_>) = files
            .into_iter()
            .partition(|file| doomed.contains(&file.path));
        // Unlike every other file of its group, each is the only one of its content.
        if deleted[0].member.content == DuplicateContent::Different {
            last.extend(deleted.iter().map(|file| file.path.clone()));
            continue;
        }
        let identities: Vec<_> = deleted
            .iter()
            .filter_map(|file| Some((*file, identity(&file.path)?)))
            .collect();
        let copied = kept.iter().any(|file| {
            file.current(by_size).is_ok()
                && identity(&file.path).is_none_or(|kept| {
                    !identities.iter().any(|&(other, deleted)| {
                        kept == deleted || is_seen_twice((file, kept), (other, deleted), on_network)
                    })
                })
        });
        if !copied {
            last.push(deleted[0].path.clone());
        }
    }
    last
}

/// Whether all `paths` are names of one file on the disk, its hard links: deleting some of
/// them frees nothing. `false` where a volume does not tell, or once cancelled. Blocking.
pub fn is_one_file<'a>(paths: impl IntoIterator<Item = &'a str>, cancel: &AtomicBool) -> bool {
    let mut first = None;
    let mut names = 0;
    for path in paths {
        if cancel.load(Ordering::Relaxed) {
            return false;
        }
        let Some(identity) = identity(path) else {
            return false;
        };
        // The first file unlike the others settles it: few groups are read whole.
        if *first.get_or_insert(identity) != identity {
            return false;
        }
        names += 1;
    }
    names > 1
}

/// Whether two files of a group are most likely one, on a share mounted at two places as two
/// volumes: it then has the same number, size and date in both.
fn is_seen_twice(
    (one, its): (&FoundFile, crate::platform::FileIdentity),
    (other, others): (&FoundFile, crate::platform::FileIdentity),
    on_network: impl Fn(&str) -> bool,
) -> bool {
    its.same_number_elsewhere(&others)
        && (one.size, one.modified) == (other.size, other.modified)
        && on_network(&one.path)
        && on_network(&other.path)
}

/// Whether a server numbers the file at `path`. A volume in user space, as SSHFS, numbers its
/// files itself in the order they are met: two servers then give the same numbers.
fn on_network(path: &str) -> bool {
    let platform = crate::platform::platform();
    open_to_identify(&path_text::decode(path))
        .is_ok_and(|file| platform.on_network(&file) && !platform.shows_many_volumes(&file))
}

/// Which file on the disk a path names, where the volume tells.
fn identity(path: &str) -> Option<crate::platform::FileIdentity> {
    let opened = open_to_identify(&path_text::decode(path)).ok()?;
    crate::platform::platform()
        .file_identity(&opened)
        .ok()
        .filter(|identity| !identity.is_path())
}

#[cfg(test)]
#[path = "tests/results.rs"]
mod tests;
