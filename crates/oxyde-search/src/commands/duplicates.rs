use crate::models::file_entry::{DuplicateContent, DuplicateMember};
use crate::models::{CommandError, FileEntry};
use dashmap::DashMap;
use jwalk::WalkDir;
use rayon::prelude::*;
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::SystemTime;

use crate::utils::hardware::{get_physical_disk_id, is_ssd};
use scope::Scope;

mod results;
mod scope;

pub use results::{
    compare_contents, is_one_file, is_unchanged, last_copies, still_duplicated, Comparison,
    FoundFile, Loss, Remaining,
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

const PARTIAL_HASH_SIZE: usize = 4096;

/// A file as the scan found it.
#[derive(Clone, Debug)]
struct ScannedFile {
    path: PathBuf,
    size: u64,
    /// `None` where the file system keeps no date: the size alone is then compared.
    modified: Option<SystemTime>,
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

/// The groups shown, from which the user deletes files: each entry describes its file now.
/// A file compared by content is left out unless it is still the one that was read, and a
/// file compared by size unless it still has that size.
fn publish(
    groups: Vec<(u64, Vec<ScannedFile>)>,
    options: &DuplicateSearchOptions,
    cancel: &AtomicBool,
) -> Vec<DuplicateGroup> {
    let mut result_groups = Vec::new();
    for (size, scanned) in groups {
        let mut files = Vec::new();
        for file in scanned {
            if cancel.load(Ordering::Relaxed) {
                return vec![];
            }
            let Ok(metadata) = std::fs::symlink_metadata(&file.path) else {
                continue;
            };
            let changed = if options.by_content {
                !file.is_unchanged(&metadata)
            } else {
                options.by_size && metadata.len() != file.size
            };
            if !changed {
                files.push(crate::models::file_entry::file_entry_from_metadata(
                    &file.path, &metadata,
                ));
            }
        }
        let one_file = options.skip_hard_links
            && is_one_file(files.iter().map(|file| file.path.as_str()), cancel);
        if files.len() > 1 && !one_file {
            files.sort_by(|a, b| a.path.cmp(&b.path));
            result_groups.push(DuplicateGroup {
                size: if options.by_size || options.by_content {
                    size
                } else {
                    files.iter().map(|file| file.size).min().unwrap_or(0)
                },
                files,
            });
        }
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

/// Groups of at least two files whose whole contents have the same hash.
fn identical_files(
    groups_to_process: Vec<(u64, Vec<ScannedFile>)>,
    by_name: bool,
    progress: &Mutex<DuplicatesProgress>,
    cancel: &AtomicBool,
) -> Vec<(u64, Vec<ScannedFile>)> {
    // A locked or vanished file is skipped, but the window says the result is incomplete.
    let skip_unreadable = |_error: std::io::Error| {
        if !cancel.load(Ordering::Relaxed) {
            if let Ok(mut value) = progress.lock() {
                value.unreadable += 1;
            }
        }
    };
    let hash_or_skip = |result: std::io::Result<blake3::Hash>| result.map_err(skip_unreadable).ok();
    // A partial hash of a small file already reads all of it. Small files wait for the last
    // pass and are read once, as late as the full hash that decides for the larger ones.
    let mut final_check_list = Vec::new();
    let mut flat_potential = Vec::new();
    for (size, files) in groups_to_process {
        if size <= PARTIAL_HASH_SIZE as u64 {
            final_check_list.extend(files.into_iter().map(|file| (size, file)));
        } else {
            flat_potential.extend(files.into_iter().map(|file| (size, file)));
        }
    }

    // One file at a time per disk that pays for seeks; a solid-state disk
    // reads several at once, bounded by the pool.
    let vol_semaphores: Arc<DashMap<u64, Option<Arc<Mutex<()>>>>> = Arc::new(DashMap::new());
    let disk_lock = |path: &Path| {
        vol_semaphores
            .entry(get_physical_disk_id(path))
            .or_insert_with(|| (!is_ssd(path)).then(|| Arc::new(Mutex::new(()))))
            .clone()
    };
    let hashed = AtomicUsize::new(0);
    let hash_total = flat_potential.len();
    if hash_total > 0 {
        report(progress, DuplicateStage::Hashing, 0, hash_total);
    }
    let partial_results: Vec<Option<(u64, ScannedFile, blake3::Hash)>> = flat_potential
        .into_par_iter()
        .map(|(size, file)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let lock = disk_lock(&file.path);
            let _guard = lock.as_ref().map(|lock| lock.lock().unwrap());
            let hash = hash_or_skip(calculate_hash(
                &file.path,
                Some(PARTIAL_HASH_SIZE),
                false,
                cancel,
            ))?;
            let count = hashed.fetch_add(1, Ordering::Relaxed) + 1;
            if count.is_multiple_of(20) {
                report(progress, DuplicateStage::Hashing, count, hash_total);
            }
            Some((size, file, hash))
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }

    let mut partial_start_groups: HashMap<(u64, blake3::Hash), Vec<ScannedFile>> = HashMap::new();
    for res in partial_results.into_iter().flatten() {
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
    let partial_end_results: Vec<Option<(u64, blake3::Hash, ScannedFile, blake3::Hash)>> =
        end_check_list
            .into_par_iter()
            .map(|(size, start, file)| {
                if cancel.load(Ordering::Relaxed) {
                    return None;
                }
                let lock = disk_lock(&file.path);
                let _guard = lock.as_ref().map(|lock| lock.lock().unwrap());
                let hash = hash_or_skip(calculate_hash(
                    &file.path,
                    Some(PARTIAL_HASH_SIZE),
                    true,
                    cancel,
                ))?;
                let count = hashed.fetch_add(1, Ordering::Relaxed) + 1;
                if count.is_multiple_of(20) {
                    report(progress, DuplicateStage::Hashing, count, hash_total);
                }
                Some((size, start, file, hash))
            })
            .collect();

    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }

    let mut partial_end_groups: HashMap<(u64, blake3::Hash, blake3::Hash), Vec<ScannedFile>> =
        HashMap::new();
    for (size, start, file, end) in partial_end_results.into_iter().flatten() {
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
    let full_results: Vec<Option<(u64, ScannedFile, blake3::Hash)>> = final_check_list
        .into_par_iter()
        .map(|(size, file)| {
            if cancel.load(Ordering::Relaxed) {
                return None;
            }
            let lock = disk_lock(&file.path);
            let _guard = lock.as_ref().map(|lock| lock.lock().unwrap());
            // A file that changed since the scan is dropped, without counting as unreadable.
            let hash = hash_whole_file(&file, cancel).unwrap_or_else(|error| {
                skip_unreadable(error);
                None
            })?;
            let count = hashed.fetch_add(1, Ordering::Relaxed) + 1;
            if count.is_multiple_of(20) {
                report(progress, DuplicateStage::Hashing, count, hash_total);
            }
            Some((size, file, hash))
        })
        .collect();

    if cancel.load(Ordering::Relaxed) {
        return vec![];
    }

    let mut final_groups: HashMap<(u64, blake3::Hash, Option<String>), Vec<ScannedFile>> =
        HashMap::new();
    for res in full_results.into_iter().flatten() {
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

    tokio::task::spawn_blocking(move || {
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
        // 1. Collect all files and group by selected criteria (Parallel Scan)
        #[derive(PartialEq, Eq, Hash, Debug)]
        struct GroupKey {
            name: Option<String>,
            size: Option<u64>,
        }

        let initial_groups: Arc<Mutex<HashMap<GroupKey, Vec<ScannedFile>>>> =
            Arc::new(Mutex::new(HashMap::new()));
        let file_count = Arc::new(AtomicUsize::new(0));

        roots.par_iter().for_each(|root_path| {
            if cancel_flag.load(Ordering::Relaxed) {
                return;
            }

            let is_target_ssd = is_ssd(root_path);
            let num_threads = if is_target_ssd { 16 } else { 2 };

            let mut attributes = crate::utils::visibility::WalkAttributes::default();
            for entry in WalkDir::new(root_path)
                // `scope` decides: the walker only knows names starting with a dot.
                .skip_hidden(false)
                .parallelism(jwalk::Parallelism::RayonNewPool(num_threads))
                .process_read_dir(move |depth, folder, _, children| {
                    // Without a depth, the entry is the folder given, always walked.
                    if depth.is_some() {
                        scope.prune(folder, children);
                    }
                })
                .into_iter()
                .filter_map(|e| e.ok())
            {
                if cancel_flag.load(Ordering::Relaxed) {
                    break;
                }
                if entry.file_type().is_file() {
                    if let Ok(metadata) = entry.metadata() {
                        let size = metadata.len();
                        let path = entry.path();
                        if !scope.admits_file(&mut attributes, &path, &metadata) {
                            continue;
                        }
                        let mut key = GroupKey {
                            name: None,
                            size: None,
                        };
                        if options.by_name {
                            key.name = Some(
                                entry
                                    .file_name()
                                    .to_string_lossy()
                                    .to_string()
                                    .to_lowercase(),
                            );
                        }
                        if options.by_size || options.by_content {
                            key.size = Some(size);
                        }

                        let mut groups = initial_groups.lock().unwrap();
                        groups.entry(key).or_default().push(ScannedFile {
                            path,
                            size,
                            modified: metadata.modified().ok(),
                        });
                        let count = file_count.fetch_add(1, Ordering::Relaxed) + 1;
                        if count.is_multiple_of(100) {
                            report(&progress, DuplicateStage::Scanning, count, 0);
                        }
                    }
                }
            }
        });

        report(
            &progress,
            DuplicateStage::Scanning,
            file_count.load(Ordering::Relaxed),
            0,
        );
        let initial_groups = Arc::try_unwrap(initial_groups)
            .unwrap()
            .into_inner()
            .unwrap();

        if cancel_flag.load(Ordering::Relaxed) {
            return Ok(vec![]);
        }

        // Filter groups with at least 2 files
        let groups_to_process: Vec<(u64, Vec<ScannedFile>)> = initial_groups
            .into_iter()
            .filter(|(_, files)| files.len() > 1)
            .map(|(key, files)| (key.size.unwrap_or(0), files))
            .collect();

        // If not checking content, we are done
        if !options.by_content {
            return Ok(publish(groups_to_process, &options, &cancel_flag));
        }

        let final_groups =
            identical_files(groups_to_process, options.by_name, &progress, &cancel_flag);
        Ok(publish(final_groups, &options, &cancel_flag))
    })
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
        let mut a = vec![0u8; 16384];
        std::fs::write(dir.path().join("a.bin"), &a).unwrap();
        a[8192] = 1;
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
