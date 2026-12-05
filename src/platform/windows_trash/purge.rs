//! Permanent deletion of Recycle Bin items that goes past those that refuse. The Shell
//! stops a deletion at its first failure: the items are deleted by halves, so an item
//! that cannot go holds back only itself. `SHEmptyRecycleBinW` is not used: it asks about
//! an item in use in a window of its own, then drops the record of each item it could
//! not delete and reports success, leaving the content on disk out of sight.
use std::path::PathBuf;

/// Deletes the Recycle Bin items `ids` name, content and record, past those that
/// refuse. The Shell deletes the `$R…` content alone: its `$I…` record goes after it, or
/// it would stay in the bin unseen.
pub(in crate::platform) fn items(
    ids: Vec<PathBuf>,
    delete: &dyn Fn(&[PathBuf]) -> Result<(), String>,
) -> Result<(), String> {
    let result = what_can_go(ids.clone(), delete);
    for id in &ids {
        if std::fs::symlink_metadata(id).is_ok() {
            continue;
        }
        let Some(record) = super::record_of(id) else {
            continue;
        };
        match std::fs::remove_file(&record) {
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                log::warn!(target: "oxyde_lib::trash_purge", "stage=record_left record={record:?} error={error}");
            }
            _ => {}
        }
    }
    result
}

/// Deletes all it can of `paths` through `delete`, which handles a batch at once. The
/// error names the first item left.
fn what_can_go(
    paths: Vec<PathBuf>,
    delete: &dyn Fn(&[PathBuf]) -> Result<(), String>,
) -> Result<(), String> {
    let mut first_left = None;
    let mut pending = vec![paths];
    while let Some(batch) = pending.pop() {
        // A batch stopped partway has already deleted some of its items.
        let batch: Vec<_> = batch
            .into_iter()
            .filter(|path| std::fs::symlink_metadata(path).is_ok())
            .collect();
        let Err(error) = (match batch.as_slice() {
            [] => continue,
            batch => delete(batch),
        }) else {
            continue;
        };
        if let [path] = batch.as_slice() {
            log::warn!(target: "oxyde_lib::trash_purge", "stage=item_left path={path:?} error={error}");
            first_left.get_or_insert_with(|| format!("{}: {error}", path.display()));
            continue;
        }
        let mut first = batch;
        let second = first.split_off(first.len() / 2);
        pending.push(second);
        pending.push(first);
    }
    first_left.map_or(Ok(()), Err)
}

#[cfg(test)]
#[path = "purge/tests/halves.rs"]
mod tests;
