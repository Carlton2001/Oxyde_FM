//! Freedesktop trash commands. Entries are identified by their content path in
//! `$trash/files`, compared exactly; mutations go through the item's `.trashinfo` record.
use super::ItemToMove;
use crate::models::error::{TrashRestoreFailure, TrashRestoreIssue};
use crate::models::{CommandError, TrashEntry};
use crate::platform::platform;
use crate::utils::path_text::encode;
use log::info;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

pub fn list_trash() -> Result<Vec<TrashEntry>, CommandError> {
    let mut entries = list_trash_unsorted()?;
    entries.sort_by_cached_key(|entry| (!entry.is_dir, entry.name.to_lowercase()));
    Ok(entries)
}

/// Retry after a failed progressive listing (which is this same listing on Linux).
pub fn list_trash_fallback() -> Result<Vec<TrashEntry>, CommandError> {
    list_trash_unsorted()
}

/// The tab applies its configured sort; avoid sorting the same listing twice.
pub fn list_trash_unsorted() -> Result<Vec<TrashEntry>, CommandError> {
    let started = std::time::Instant::now();
    let items = platform()
        .list_trash_items()
        .map_err(CommandError::TrashError)?;
    let entries: Vec<_> = items.iter().filter_map(entry).collect();
    info!(target: "oxyde::trash_listing", "mode=freedesktop items={} records={} total_s={:.6}",
        entries.len(), items.len(), started.elapsed().as_secs_f64());
    Ok(entries)
}

/// A record whose content is gone is a stale leftover, not a restorable item.
fn entry(item: &trash::TrashItem) -> Option<TrashEntry> {
    let content = platform().trash_content_path(item)?;
    let metadata = std::fs::symlink_metadata(&content).ok()?;
    let deleted_time = (item.time_deleted.max(0) as u64).saturating_mul(1000);
    let is_dir = metadata.is_dir();
    Some(TrashEntry {
        name: item.name.to_string_lossy().into_owned(),
        path: encode(&content),
        original_path: encode(&item.original_path()),
        is_dir,
        size: if is_dir { 0 } else { metadata.len() },
        deleted_time,
        modified: metadata
            .modified()
            .ok()
            .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(deleted_time, |time| time.as_millis() as u64),
    })
}

/// Original location and deletion time of a listed content path, for Properties.
pub(crate) fn trash_properties_metadata(path: &Path) -> Option<(String, Option<i64>)> {
    // Listed content is `$trash/files/<name>`, beside its record
    // `$trash/info/<name>.trashinfo`: without that record, skip the listing.
    let parent = path.parent()?;
    if parent.file_name()? != "files" {
        return None;
    }
    let mut record = parent
        .parent()?
        .join("info")
        .join(path.file_name()?)
        .into_os_string();
    record.push(".trashinfo");
    let stamp = RecordStamp::of(Path::new(&record))?;
    // The properties of a selection ask once per item: one listing serves them all
    // while each record stays the one it was read from.
    /// Each item's record stamp, original path and deletion date.
    type Listing = HashMap<PathBuf, (RecordStamp, String, Option<i64>)>;
    static LISTED: Mutex<Option<Listing>> = Mutex::new(None);
    let mut listed = LISTED.lock().unwrap_or_else(PoisonError::into_inner);
    let known = |listed: &Option<Listing>| {
        listed
            .as_ref()
            .and_then(|items| items.get(path))
            .filter(|(known, _, _)| *known == stamp)
            .map(|(_, original, deleted)| (original.clone(), *deleted))
    };
    if let Some(found) = known(&listed) {
        return Some(found);
    }
    let items = platform().list_trash_items().ok()?;
    *listed = Some(
        items
            .iter()
            .filter_map(|item| {
                let stamp = RecordStamp::of(Path::new(&item.id))?;
                let deleted = item
                    .time_deleted
                    .checked_mul(1000)
                    .filter(|time| *time >= 0);
                Some((
                    platform().trash_content_path(item)?,
                    (stamp, encode(&item.original_path()), deleted),
                ))
            })
            .collect(),
    );
    known(&listed)
}

/// Identifies a `.trashinfo` record: a record written again, or another item trashed
/// under the same name, differs.
#[derive(Clone, Copy, PartialEq, Eq)]
struct RecordStamp {
    device: u64,
    inode: u64,
    modified: (i64, i64),
    len: u64,
}

impl RecordStamp {
    fn of(record: &Path) -> Option<Self> {
        use std::os::unix::fs::MetadataExt;
        let metadata = std::fs::symlink_metadata(record)
            .ok()
            .filter(std::fs::Metadata::is_file)?;
        Some(Self {
            device: metadata.dev(),
            inode: metadata.ino(),
            modified: (metadata.mtime(), metadata.mtime_nsec()),
            len: metadata.len(),
        })
    }
}

/// A request names an item by its content path, or by its original path when exactly
/// one item came from there (Undo of a deletion); lossy display names may collide.
fn select(
    items: Vec<trash::TrashItem>,
    paths: Vec<String>,
) -> (Vec<trash::TrashItem>, Vec<(String, TrashRestoreIssue)>) {
    select_keyed(keyed(items), paths)
}

/// Each item with the content path that names it.
fn keyed(items: Vec<trash::TrashItem>) -> Vec<(String, trash::TrashItem)> {
    items
        .into_iter()
        .filter_map(|item| {
            let content = encode(&platform().trash_content_path(&item)?);
            Some((content, item))
        })
        .collect()
}

fn select_keyed(
    items: Vec<(String, trash::TrashItem)>,
    paths: Vec<String>,
) -> (Vec<trash::TrashItem>, Vec<(String, TrashRestoreIssue)>) {
    let mut by_content: HashMap<&str, Vec<usize>> = HashMap::new();
    let mut by_original: HashMap<String, Vec<usize>> = HashMap::new();
    for (index, (content, item)) in items.iter().enumerate() {
        by_content.entry(content.as_str()).or_default().push(index);
        by_original
            .entry(encode(&item.original_path()))
            .or_default()
            .push(index);
    }
    let mut chosen = Vec::new();
    let mut failures = Vec::new();
    let mut seen = HashSet::new();
    for path in paths {
        if !seen.insert(path.clone()) {
            continue;
        }
        let matches = by_content
            .get(path.as_str())
            .or_else(|| by_original.get(&path));
        match matches.map(Vec::as_slice) {
            // An item requested under both of its paths is still selected once: the
            // second take below finds it gone.
            Some([index]) => chosen.push(*index),
            Some(_) => failures.push((path, TrashRestoreIssue::Ambiguous)),
            None => failures.push((path, TrashRestoreIssue::Unavailable)),
        }
    }
    let mut items: Vec<_> = items.into_iter().map(|(_, item)| Some(item)).collect();
    (
        chosen
            .into_iter()
            .filter_map(|index| items[index].take())
            .collect(),
        failures,
    )
}

fn selection_failure(path: String, issue: TrashRestoreIssue) -> (String, String) {
    let detail = "Selection does not identify exactly one trash item".into();
    let error = TrashRestoreFailure {
        issue,
        path: path.clone(),
        detail,
    }
    .to_string();
    (path, error)
}

/// Permanently deletes those of `counted` that are still there, and nothing else: the prompt
/// gave their number, and a drive silent then may have answered since, with a trash of its own.
pub async fn empty_trash(counted: Vec<String>) -> Result<(), CommandError> {
    let started = std::time::Instant::now();
    info!(target: "oxyde::trash_purge", "stage=start mode=empty counted={}", counted.len());
    let items = platform()
        .list_trash_items()
        .map_err(CommandError::TrashError)?;
    let items = still_there(keyed(items), counted);
    platform()
        .purge_trash_items(items)
        .map_err(CommandError::TrashError)?;
    info!(target: "oxyde::trash_purge", "stage=end mode=empty wall_s={:.6}", started.elapsed().as_secs_f64());
    Ok(())
}

fn still_there(
    items: Vec<(String, trash::TrashItem)>,
    counted: Vec<String>,
) -> Vec<trash::TrashItem> {
    let counted: HashSet<String> = counted.into_iter().collect();
    items
        .into_iter()
        .filter_map(|(content, item)| counted.contains(&content).then_some(item))
        .collect()
}

/// Permanently delete the selected items; unknown or ambiguous selections are skipped,
/// then reported as an error.
pub async fn purge_recycle_bin(paths: Vec<String>) -> Result<(), CommandError> {
    let started = std::time::Instant::now();
    let items = platform()
        .list_trash_items()
        .map_err(CommandError::TrashError)?;
    let (selected, failures) = select(items, paths);
    for (path, issue) in &failures {
        log::warn!(target: "oxyde::trash_purge", "stage=selection_unavailable id={path:?} issue={issue:?}");
    }
    if !selected.is_empty() {
        platform()
            .purge_trash_items(selected)
            .map_err(CommandError::TrashError)?;
    }
    info!(target: "oxyde::trash_purge", "stage=end mode=selected wall_s={:.6}", started.elapsed().as_secs_f64());
    super::unavailable_selection(failures.len())
}

#[derive(Default)]
pub struct TrashRestoreReport {
    pub restored: Vec<String>,
    pub failures: Vec<(String, String)>,
    /// Always empty: only the Recycle Bin of Windows keeps what an administrator deletes.
    pub closed: Vec<crate::commands::administered::ClosedItem>,
    /// Always empty: a rename keeps the rights an item had.
    pub rights: Vec<String>,
    /// Those whose place is taken or on another volume, for a move.
    pub to_move: Vec<ItemToMove>,
}

/// Whether the item's content and its original folder lie on different file systems.
fn on_other_volume(item: &trash::TrashItem) -> bool {
    use std::os::unix::fs::MetadataExt;
    let device = |path: &std::path::Path| {
        std::fs::symlink_metadata(path)
            .ok()
            .map(|metadata| metadata.dev())
    };
    platform()
        .trash_content_path(item)
        .and_then(|content| device(&content))
        .zip(device(&item.original_parent))
        .is_some_and(|(content, parent)| content != parent)
}

/// Restore each item independently; failures leave the item and its record in the trash.
pub async fn restore_items_report(paths: Vec<String>) -> Result<TrashRestoreReport, CommandError> {
    let started = std::time::Instant::now();
    let items = platform()
        .list_trash_items()
        .map_err(CommandError::TrashError)?;
    let (selected, failures) = select(items, paths);
    let mut report = TrashRestoreReport {
        failures: failures
            .into_iter()
            .map(|(path, issue)| selection_failure(path, issue))
            .collect(),
        ..Default::default()
    };
    for item in selected {
        let original = encode(&item.original_path());
        let content = platform().trash_content_path(&item);
        if let Some(content) = content.as_ref().filter(|_| on_other_volume(&item)) {
            let error = TrashRestoreFailure {
                issue: TrashRestoreIssue::Unavailable,
                path: encode(&item.original_parent),
                detail: "The trash and the original folder are on different file systems".into(),
            };
            let item = ItemToMove::new(content, &item, error.to_string());
            report.to_move.push(item);
            continue;
        }
        match (platform().restore_trash_items(vec![item.clone()]), content) {
            (Ok(()), _) => report.restored.push(original),
            (Err(error), Some(content)) if ItemToMove::taken(&item, &error) => {
                report.to_move.push(ItemToMove::new(&content, &item, error));
            }
            (Err(error), _) => {
                log::warn!(target: "oxyde::trash_restore", "stage=item_failed destination={original:?} error={error}");
                report.failures.push((original, error));
            }
        }
    }
    info!(target: "oxyde::trash_restore", "stage=end restored={} failed={} wall_s={:.6}",
        report.restored.len(), report.failures.len(), started.elapsed().as_secs_f64());
    Ok(report)
}

pub async fn restore_items(paths: Vec<String>) -> Result<Vec<String>, CommandError> {
    let report = restore_items_report(paths).await?;
    let failures = report.failures.into_iter().map(|(_, error)| error);
    // Undo asks nothing, and has no operation to show a transfer's progress: the trash view
    // offers both.
    let mut failures = failures.chain(report.to_move.into_iter().map(|item| item.error));
    if let Some(error) = failures.next() {
        return Err(CommandError::TrashError(error));
    }
    Ok(report.restored)
}

/// What the trash holds, as its Properties show it.
#[derive(Default)]
pub struct TrashContents {
    pub size: u64,
    pub count: u64,
    /// The content paths of the items counted, for `empty_trash`. Those of records left without
    /// a content are there too, which `count` leaves out.
    pub paths: Vec<String>,
}

pub async fn trash_contents() -> Result<TrashContents, CommandError> {
    let items = platform()
        .list_trash_items()
        .map_err(CommandError::SystemError)?;
    let (size, count) = platform().trash_usage(&items);
    let paths = keyed(items).into_iter().map(|(content, _)| content);
    Ok(TrashContents {
        size,
        count,
        paths: paths.collect(),
    })
}

#[cfg(test)]
#[path = "tests/linux_selection.rs"]
mod tests;
