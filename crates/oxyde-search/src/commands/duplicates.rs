use crate::models::file_entry::{
    file_entry_from_metadata, is_cloud_placeholder, DuplicateContent, DuplicateMember,
};
use crate::models::{CommandError, FileEntry};
use rayon::prelude::*;
use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::commands::search::disk_turns::Disks;
use crate::utils::hardware::get_physical_disk_id;
use listing::{list_files, ListedFile};
use scope::Scope;
use turns::{in_own_pool, read_all, Turn, Turns};

mod listing;
mod results;
mod scope;
mod turns;

pub use results::{
    add_missed, compare_contents, is_one_file, is_unchanged, last_copies, still_duplicated,
    take_back, Comparison, FoundFile, Loss, Remaining,
};
pub use scope::Shown;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DuplicateStage {
    #[default]
    Scanning,
    Hashing,
}

#[derive(Clone, Default)]
pub struct DuplicatesProgress {
    pub stage: DuplicateStage,
    pub current: usize,
    pub total: usize,
    /// Files left out of the comparison because they could not be read.
    pub unreadable: usize,
    /// Files left out of the comparison because reading them would download them.
    pub online_only: usize,
}

pub struct DuplicateSearchState(pub Arc<AtomicBool>, pub Arc<Mutex<DuplicatesProgress>>);

impl DuplicateSearchState {
    pub fn new() -> Self {
        Self(
            Arc::new(AtomicBool::new(false)),
            Arc::new(Mutex::new(DuplicatesProgress::default())),
        )
    }
}

impl Default for DuplicateSearchState {
    fn default() -> Self {
        Self::new()
    }
}

pub struct DuplicateGroup {
    /// Smallest member size; a name-only group may contain other sizes.
    pub size: u64,
    /// Each names its group, ranked as the groups are.
    pub files: Vec<FileEntry>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct DuplicateSearchOptions {
    pub by_name: bool,
    pub by_size: bool,
    pub by_content: bool,
    /// Leaves out the folders the system and the applications fill, unless given.
    #[serde(default)]
    pub skip_managed_folders: bool,
    /// Leaves out the groups that are one file under several names, which free nothing.
    #[serde(default)]
    pub skip_hard_links: bool,
}

impl DuplicateSearchOptions {
    /// What files have in common before any content is read.
    fn key(&self, name: &OsStr, size: u64) -> GroupKey {
        GroupKey {
            name: self.by_name.then(|| name.to_string_lossy().to_lowercase()),
            size: (self.by_size || self.by_content).then_some(size),
        }
    }
}

#[derive(PartialEq, Eq, Hash)]
struct GroupKey {
    name: Option<String>,
    size: Option<u64>,
}

fn by_key<F>(
    files: impl IntoIterator<Item = F>,
    key: impl Fn(&F) -> GroupKey,
) -> HashMap<GroupKey, Vec<F>> {
    let mut groups: HashMap<GroupKey, Vec<F>> = HashMap::new();
    for file in files {
        groups.entry(key(&file)).or_default().push(file);
    }
    groups
}

/// The groups of at least two files, each with its size, 0 when no size is compared.
fn alike<F>(groups: HashMap<GroupKey, Vec<F>>) -> Vec<(u64, Vec<F>)> {
    groups
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|(key, files)| (key.size.unwrap_or(0), files))
        .collect()
}

const PARTIAL_HASH_SIZE: usize = 4096;

/// Files up to this size are read whole at once: on a hard disk or a share, opening one takes
/// far longer than reading it.
const WHOLE_AT_ONCE: u64 = 64 * 1024;

/// A file as it was before its content was first read.
#[derive(Clone, Debug)]
struct ScannedFile {
    path: PathBuf,
    /// The size and the date are the file's own, never those its folder lists.
    size: u64,
    /// `None` where the file system keeps no date: the size alone is then compared.
    modified: Option<SystemTime>,
    /// Taken for each read of it.
    turn: Turn,
}

impl ScannedFile {
    /// `metadata` comes from the same query as the scan's, so that both dates do too.
    fn is_unchanged(&self, metadata: &std::fs::Metadata) -> bool {
        metadata.is_file()
            && metadata.len() == self.size
            && self
                .modified
                .is_none_or(|scanned| metadata.modified().is_ok_and(|date| date == scanned))
    }
}

fn calculate_hash<P: AsRef<Path>>(
    path: P,
    limit: Option<usize>,
    from_end: bool,
    cancellation: &AtomicBool,
) -> Result<blake3::Hash, std::io::Error> {
    let mut file = File::open(path.as_ref())?;
    let mut hasher = blake3::Hasher::new();

    if let Some(limit) = limit {
        if from_end {
            let metadata = file.metadata()?;
            let size = metadata.len();
            if size > limit as u64 {
                use std::io::Seek;
                file.seek(std::io::SeekFrom::End(-(limit as i64)))?;
            }
        }

        let mut reader = BufReader::new(file);
        let mut buffer = vec![0; limit];
        // A share or a FUSE mount may return less than asked in one read.
        let mut bytes_read = 0;
        while bytes_read < limit {
            match reader.read(&mut buffer[bytes_read..]) {
                Ok(0) => break,
                Ok(read) => bytes_read += read,
                Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        hasher.update(&buffer[..bytes_read]);
    } else {
        let mut reader = BufReader::new(file);
        let mut buffer = [0u8; 64 * 1024];
        loop {
            if cancellation.load(Ordering::Relaxed) {
                return Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "Search cancelled",
                ));
            }
            let read = reader.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
    }

    Ok(hasher.finalize())
}

/// Hash of the whole file, which decides. `None` when it is no longer the file the scan
/// found: a read cannot notice a change by itself, so the size and date are compared after it.
fn hash_whole_file(
    file: &ScannedFile,
    cancellation: &AtomicBool,
) -> std::io::Result<Option<blake3::Hash>> {
    let hash = if file.size <= PARTIAL_HASH_SIZE as u64 {
        let mut content = Vec::with_capacity(PARTIAL_HASH_SIZE + 1);
        File::open(&file.path)?
            .take(PARTIAL_HASH_SIZE as u64 + 1)
            .read_to_end(&mut content)?;
        (content.len() as u64 == file.size).then(|| blake3::hash(&content))
    } else {
        Some(calculate_hash(&file.path, None, false, cancellation)?)
    };
    let metadata = std::fs::symlink_metadata(&file.path)?;
    Ok(hash.filter(|_| file.is_unchanged(&metadata)))
}

/// A file of a group about to be shown.
trait Member: Send + Sync {
    /// How the list describes it, `None` once it is not what was compared any more.
    fn entry(&self) -> Option<FileEntry>;

    /// The turn `entry` takes, `None` when it reads nothing.
    fn entry_turn(&self) -> Option<&Turn>;

    fn turn(&self) -> &Turn;

    fn path(&self) -> PathBuf;
}

impl Member for ScannedFile {
    /// Asks the file again: users delete on the strength of its content.
    fn entry(&self) -> Option<FileEntry> {
        let metadata = self
            .turn
            .read(|| std::fs::symlink_metadata(&self.path))
            .ok()?;
        self.is_unchanged(&metadata)
            .then(|| file_entry_from_metadata(&self.path, &metadata))
    }

    fn entry_turn(&self) -> Option<&Turn> {
        Some(&self.turn)
    }

    fn turn(&self) -> &Turn {
        &self.turn
    }

    fn path(&self) -> PathBuf {
        self.path.clone()
    }
}

/// The groups shown, from which the user deletes files: those that keep two members.
fn publish<F: Member>(
    groups: Vec<(u64, Vec<F>)>,
    options: &DuplicateSearchOptions,
    cancel: &AtomicBool,
) -> Vec<DuplicateGroup> {
    let members = groups
        .iter()
        .enumerate()
        .flat_map(|(rank, (_, members))| members.iter().map(move |member| (rank, member)));
    let entries = read_all(
        members,
        |(_, member)| member.entry_turn(),
        |(_, member)| member.path(),
        |(rank, member)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            Some((rank, member.entry()?))
        },
    );
    let mut found: Vec<Vec<FileEntry>> = Vec::new();
    found.resize_with(groups.len(), Vec::new);
    for (rank, entry) in entries {
        found[rank].push(entry);
    }
    let alike = groups
        .into_iter()
        .zip(found)
        .filter(|(_, files)| files.len() > 1);
    let mut result_groups: Vec<DuplicateGroup> = read_all(
        alike,
        |((_, members), _)| options.skip_hard_links.then(|| members[0].turn()),
        |((_, members), _)| members[0].path(),
        |((size, members), mut files)| {
            // Names of one file are on one disk: a file on another one ends the check.
            let one_file = options.skip_hard_links
                && members[0]
                    .turn()
                    .read(|| is_one_file(files.iter().map(|file| file.path.as_str()), cancel));
            if one_file {
                return None;
            }
            files.sort_by(|a, b| a.path.cmp(&b.path));
            Some(DuplicateGroup {
                size: if options.by_size || options.by_content {
                    size
                } else {
                    files.iter().map(|file| file.size).min().unwrap_or(0)
                },
                files,
            })
        },
    );
    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }
    result_groups.sort_by(|a, b| {
        b.size
            .cmp(&a.size)
            .then_with(|| a.files[0].path.cmp(&b.files[0].path))
    });
    let content = if options.by_content {
        DuplicateContent::Identical
    } else {
        DuplicateContent::NotCompared
    };
    for (group, rank) in result_groups.iter_mut().zip(0..) {
        for file in &mut group.files {
            file.duplicate = Some(DuplicateMember {
                group: rank,
                part: 0,
                content,
            });
        }
    }
    result_groups
}

fn report(
    progress: &Mutex<DuplicatesProgress>,
    stage: DuplicateStage,
    current: usize,
    total: usize,
) {
    if let Ok(mut value) = progress.lock() {
        value.stage = stage;
        value.current = current;
        value.total = total;
    }
}

/// Counts one more file done of a pass over `total`, reported from time to time.
fn advance(progress: &Mutex<DuplicatesProgress>, done: &AtomicUsize, total: usize) {
    let count = done.fetch_add(1, Ordering::Relaxed) + 1;
    if count.is_multiple_of(20) {
        report(progress, DuplicateStage::Hashing, count, total);
    }
}

/// A locked or vanished file is skipped, but the window says the result is incomplete.
fn skip_unreadable(progress: &Mutex<DuplicatesProgress>, cancel: &AtomicBool) {
    if !cancel.load(Ordering::Relaxed) {
        if let Ok(mut value) = progress.lock() {
            value.unreadable += 1;
        }
    }
}

/// Nothing downloads a file to compare it, but the window says the result is incomplete.
fn skip_online_only(progress: &Mutex<DuplicatesProgress>) {
    if let Ok(mut value) = progress.lock() {
        value.online_only += 1;
    }
}

/// The candidates as they are before any content is read, asked of each file: what follows is
/// compared to it, and a folder may list a late size or date, which would hide a change. A
/// file listed with another size than its own joins those of that size, even one that was
/// `listed` alone. Those whose content is not on this disk are left out.
fn ask_files(
    listed: HashMap<GroupKey, Vec<&ListedFile>>,
    options: &DuplicateSearchOptions,
    progress: &Mutex<DuplicatesProgress>,
    cancel: &AtomicBool,
) -> Vec<(u64, Vec<ScannedFile>)> {
    let key =
        |file: &ScannedFile| options.key(file.path.file_name().unwrap_or_default(), file.size);
    let (candidates, mut alone): (HashMap<_, _>, HashMap<_, _>) =
        listed.into_iter().partition(|(_, files)| files.len() > 1);
    let mut to_ask: Vec<&ListedFile> = candidates.into_values().flatten().collect();
    let mut files: Vec<ScannedFile> = Vec::new();
    while !to_ask.is_empty() {
        let (asked, total) = (AtomicUsize::new(0), to_ask.len());
        report(progress, DuplicateStage::Hashing, 0, total);
        let answers: Vec<(bool, ScannedFile)> = read_all(
            to_ask,
            |file| Some(file.turn()),
            |file| file.path(),
            |file| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let path = file.path();
                let turn = file.turn().clone();
                let Ok(metadata) = turn.read(|| std::fs::symlink_metadata(&path)) else {
                    skip_unreadable(progress, cancel);
                    return None;
                };
                advance(progress, &asked, total);
                if file.is_online_only() || is_cloud_placeholder(&metadata) {
                    skip_online_only(progress);
                    return None;
                }
                metadata.is_file().then(|| {
                    let resized = metadata.len() != file.size();
                    let file = ScannedFile {
                        path,
                        size: metadata.len(),
                        modified: metadata.modified().ok(),
                        turn,
                    };
                    (resized, file)
                })
            },
        );
        to_ask = answers
            .iter()
            .filter(|(resized, _)| *resized)
            .filter_map(|(_, file)| alone.remove(&key(file)))
            .flatten()
            .collect();
        files.extend(answers.into_iter().map(|(_, file)| file));
    }
    alike(by_key(files, key))
}

/// Groups of at least two files whose whole contents have the same hash.
fn identical_files(
    groups_to_process: Vec<(u64, Vec<ScannedFile>)>,
    by_name: bool,
    progress: &Mutex<DuplicatesProgress>,
    cancel: &AtomicBool,
) -> Vec<(u64, Vec<ScannedFile>)> {
    let hash_or_skip = |result: std::io::Result<blake3::Hash>| {
        result.map_err(|_| skip_unreadable(progress, cancel)).ok()
    };
    // Small files wait for the last pass and are read once, as late as the full hash that
    // decides for the larger ones.
    let mut final_check_list = Vec::new();
    let mut flat_potential = Vec::new();
    for (size, files) in groups_to_process {
        if size <= WHOLE_AT_ONCE {
            final_check_list.extend(files.into_iter().map(|file| (size, file)));
        } else {
            flat_potential.extend(files.into_iter().map(|file| (size, file)));
        }
    }

    let hashed = AtomicUsize::new(0);
    let hash_total = flat_potential.len();
    if hash_total > 0 {
        report(progress, DuplicateStage::Hashing, 0, hash_total);
    }
    let partial_results: Vec<(u64, ScannedFile, blake3::Hash)> = read_all(
        flat_potential,
        |(_, file)| Some(&file.turn),
        |(_, file)| file.path.clone(),
        |(size, file)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let hash = hash_or_skip(
                file.turn
                    .read(|| calculate_hash(&file.path, Some(PARTIAL_HASH_SIZE), false, cancel)),
            )?;
            advance(progress, &hashed, hash_total);
            Some((size, file, hash))
        },
    );

    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }

    let mut partial_start_groups: HashMap<(u64, blake3::Hash), Vec<ScannedFile>> = HashMap::new();
    for res in partial_results {
        partial_start_groups
            .entry((res.0, res.2))
            .or_default()
            .push(res.1);
    }

    // The start hash stays in the key: files that only share their end
    // are not sent to the full hash together.
    let mut end_check_list = Vec::new();
    for ((size, start), files) in partial_start_groups {
        if files.len() > 1 {
            for file in files {
                end_check_list.push((size, start, file));
            }
        }
    }

    hashed.store(0, Ordering::Relaxed);
    let hash_total = end_check_list.len();
    if hash_total > 0 {
        report(progress, DuplicateStage::Hashing, 0, hash_total);
    }
    let partial_end_results: Vec<(u64, blake3::Hash, ScannedFile, blake3::Hash)> = read_all(
        end_check_list,
        |(.., file)| Some(&file.turn),
        |(.., file)| file.path.clone(),
        |(size, start, file)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let hash = hash_or_skip(
                file.turn
                    .read(|| calculate_hash(&file.path, Some(PARTIAL_HASH_SIZE), true, cancel)),
            )?;
            advance(progress, &hashed, hash_total);
            Some((size, start, file, hash))
        },
    );

    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }

    let mut partial_end_groups: HashMap<(u64, blake3::Hash, blake3::Hash), Vec<ScannedFile>> =
        HashMap::new();
    for (size, start, file, end) in partial_end_results {
        partial_end_groups
            .entry((size, start, end))
            .or_default()
            .push(file);
    }

    for ((size, _, _), files) in partial_end_groups {
        if files.len() > 1 {
            final_check_list.extend(files.into_iter().map(|file| (size, file)));
        }
    }

    let hash_total = final_check_list.len();
    if hash_total == 0 {
        return vec![];
    }

    hashed.store(0, Ordering::Relaxed);
    report(progress, DuplicateStage::Hashing, 0, hash_total);
    let full_results: Vec<(u64, ScannedFile, blake3::Hash)> = read_all(
        final_check_list,
        |(_, file)| Some(&file.turn),
        |(_, file)| file.path.clone(),
        |(size, file)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            // A file that changed since the scan is dropped, without counting as unreadable.
            let hash = file
                .turn
                .read(|| hash_whole_file(&file, cancel))
                .unwrap_or_else(|_| {
                    skip_unreadable(progress, cancel);
                    None
                })?;
            advance(progress, &hashed, hash_total);
            Some((size, file, hash))
        },
    );

    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }

    let mut final_groups: HashMap<(u64, blake3::Hash, Option<String>), Vec<ScannedFile>> =
        HashMap::new();
    for res in full_results {
        let name = by_name.then(|| {
            res.1
                .path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .to_lowercase()
        });
        final_groups
            .entry((res.0, res.2, name))
            .or_default()
            .push(res.1);
    }
    final_groups
        .into_iter()
        .filter(|(_, files)| files.len() > 1)
        .map(|((size, _, _), files)| (size, files))
        .collect()
}

pub async fn find_duplicates(
    state: &DuplicateSearchState,
    paths: Vec<String>,
    options: DuplicateSearchOptions,
    shown: Shown,
) -> Result<Vec<DuplicateGroup>, CommandError> {
    let scope = Scope {
        shown,
        managed: options
            .skip_managed_folders
            .then_some(|folder: &Path| crate::platform::platform().is_managed_folder(folder)),
    };
    find_in_scope(state, paths, options, scope).await
}

async fn find_in_scope(
    state: &DuplicateSearchState,
    paths: Vec<String>,
    options: DuplicateSearchOptions,
    scope: Scope,
) -> Result<Vec<DuplicateGroup>, CommandError> {
    // Each run owns its token; never reset a token cancelled before the worker starts.
    let progress = state.1.clone();
    let cancel_flag = state.0.clone();

    let search = move || {
        if cancel_flag.load(Ordering::Relaxed) {
            return Ok(vec![]);
        }
        if !options.by_name && !options.by_size && !options.by_content {
            return Err(CommandError::IoError(
                "Select at least one duplicate criterion".into(),
            ));
        }
        // Canonical roots eliminate aliases and overlapping selections before scanning.
        // A location out of reach (unplugged drive, archive tab) is left out; the search
        // fails only when none is left.
        let mut roots = Vec::new();
        let mut unreachable = None;
        for path in paths {
            let path = if cfg!(windows) && path.len() == 2 && path.ends_with(':') {
                format!("{path}\\")
            } else {
                path
            };
            let root = match std::fs::canonicalize(&path) {
                Ok(root) => root,
                Err(e) => {
                    log::warn!("Duplicate search leaves out {path}: {e}");
                    unreachable = Some(CommandError::IoError(format!("{path}: {e}")));
                    continue;
                }
            };
            if scope::is_inside_recycle_bin(&root) {
                continue;
            }
            // Keep ordinary volume paths for hardware detection and navigation.
            let root = match root.to_str() {
                Some(text) if text.starts_with(r"\\?\") => {
                    PathBuf::from(crate::utils::path_text::without_verbatim_prefix(text))
                }
                _ => root,
            };
            if !root.is_dir() {
                log::warn!("Duplicate search leaves out {path}: not a directory");
                unreachable = Some(CommandError::IoError(format!("{path}: not a directory")));
                continue;
            }
            if roots.iter().any(|existing: &PathBuf| {
                root.starts_with(existing) && scope.reaches(existing, &root)
            }) {
                continue;
            }
            roots.retain(|existing| {
                !(existing.starts_with(&root) && scope.reaches(&root, existing))
            });
            roots.push(root);
        }
        if roots.is_empty() {
            if let Some(error) = unreachable {
                return Err(error);
            }
        }
        report(&progress, DuplicateStage::Scanning, 0, 0);
        // The locations of one disk are walked one after the other, all disks at once.
        let mut by_disk: BTreeMap<u64, Vec<PathBuf>> = BTreeMap::new();
        for root in roots {
            let disk = get_physical_disk_id(&root);
            by_disk.entry(disk).or_default().push(root);
        }
        let turns = Turns::new();
        let file_count = AtomicUsize::new(0);
        let count = || {
            let count = file_count.fetch_add(1, Ordering::Relaxed) + 1;
            if count.is_multiple_of(100) {
                report(&progress, DuplicateStage::Scanning, count, 0);
            }
        };
        let listed: Vec<Vec<ListedFile>> = by_disk
            .into_par_iter()
            .flat_map_iter(|(_, roots)| {
                roots.into_iter().map(|root| {
                    let disks = Disks::new(&root);
                    list_files(&root, &disks, &turns, scope, &cancel_flag, &count)
                })
            })
            .collect();
        report(
            &progress,
            DuplicateStage::Scanning,
            file_count.load(Ordering::Relaxed),
            0,
        );
        if cancel_flag.load(Ordering::Relaxed) {
            return Ok(vec![]);
        }

        let groups = by_key(listed.iter().flatten(), |file| {
            options.key(file.name(), file.size())
        });
        if !options.by_content {
            return Ok(publish(alike(groups), &options, &cancel_flag));
        }
        let candidates = ask_files(groups, &options, &progress, &cancel_flag);
        drop(listed);
        if cancel_flag.load(Ordering::Relaxed) {
            return Ok(vec![]);
        }
        let identical = identical_files(candidates, options.by_name, &progress, &cancel_flag);
        Ok(publish(identical, &options, &cancel_flag))
    };
    tokio::task::spawn_blocking(move || in_own_pool(search))
        .await
        .map_err(|e| CommandError::IoError(format!("Task execution failed: {}", e)))?
}

pub fn cancel_find_duplicates(state: &DuplicateSearchState) {
    state.0.store(true, Ordering::Relaxed);
}

/// Hidden and system entries included.
#[cfg(test)]
const EVERYTHING: Shown = Shown {
    hidden: true,
    system: true,
};

#[cfg(test)]
#[path = "duplicates/tests/exclusions.rs"]
mod exclusion_tests;

#[cfg(test)]
#[path = "duplicates/tests/scope.rs"]
mod scope_tests;

#[cfg(test)]
#[path = "duplicates/tests/content.rs"]
mod content_tests;

#[cfg(test)]
#[path = "duplicates/tests/sizes.rs"]
mod size_tests;

#[cfg(test)]
mod tests {
    use super::*;

    fn search(
        paths: Vec<String>,
        name: bool,
        size: bool,
        content: bool,
        cancelled: bool,
    ) -> Vec<DuplicateGroup> {
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let state = DuplicateSearchState::new();
        if cancelled {
            cancel_find_duplicates(&state);
        }
        runtime
            .block_on(find_duplicates(
                &state,
                paths,
                DuplicateSearchOptions {
                    by_name: name,
                    by_size: size,
                    by_content: content,
                    ..Default::default()
                },
                EVERYTHING,
            ))
            .unwrap()
    }

    #[test]
    fn overlapping_roots_do_not_duplicate_a_single_file() {
        let dir = tempfile::tempdir().unwrap();
        let nested = dir.path().join("nested");
        std::fs::create_dir(&nested).unwrap();
        std::fs::write(nested.join("only.txt"), b"unique").unwrap();
        assert!(search(
            vec![
                nested.to_string_lossy().into_owned(),
                dir.path().to_string_lossy().into_owned()
            ],
            false,
            true,
            true,
            false
        )
        .is_empty());
    }

    #[test]
    fn content_and_name_criteria_are_combined() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("nested")).unwrap();
        std::fs::write(dir.path().join("same.txt"), b"identical").unwrap();
        std::fs::write(dir.path().join("nested/same.txt"), b"identical").unwrap();
        std::fs::write(dir.path().join("other.txt"), b"identical").unwrap();
        let paths = vec![dir.path().to_string_lossy().into_owned()];
        let groups = search(paths.clone(), true, true, true, false);
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(search(paths, false, true, true, false)[0].files.len(), 3);
    }

    #[test]
    fn full_hash_rejects_matching_headers_and_footers() {
        let dir = tempfile::tempdir().unwrap();
        let mut a = vec![0u8; 100_000];
        std::fs::write(dir.path().join("a.bin"), &a).unwrap();
        a[50_000] = 1;
        std::fs::write(dir.path().join("b.bin"), &a).unwrap();
        let paths = vec![dir.path().to_string_lossy().into_owned()];
        assert_eq!(search(paths.clone(), false, true, false, false).len(), 1);
        assert!(search(paths, false, true, true, false).is_empty());
    }

    #[test]
    fn cancellation_before_worker_start_is_preserved() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), b"same").unwrap();
        std::fs::write(dir.path().join("b"), b"same").unwrap();
        assert!(search(
            vec![dir.path().to_string_lossy().into_owned()],
            false,
            true,
            true,
            true
        )
        .is_empty());
    }

    #[test]
    fn content_search_includes_empty_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), b"").unwrap();
        std::fs::write(dir.path().join("b"), b"").unwrap();
        let groups = search(
            vec![dir.path().to_string_lossy().into_owned()],
            false,
            false,
            true,
            false,
        );
        assert_eq!(groups.len(), 1);
        assert_eq!(groups[0].files.len(), 2);
        assert_eq!(groups[0].size, 0);
    }
}
