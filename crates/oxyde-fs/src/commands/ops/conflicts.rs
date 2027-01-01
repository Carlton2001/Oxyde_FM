use super::*;
use crate::systems::transfer_naming::target_in;
use crate::utils::path_security::{literal, validate_item};
use crate::utils::path_text::{decode, decoded};
use summaries::TreeSummaries;
mod summaries;

#[cfg(test)]
#[path = "conflicts/tests/entries.rs"]
mod tests;

/// `checkpoint` refuses to go on once the user stops it. Without `totals`, the folders keep the
/// size their listing gives.
pub(super) fn check_conflicts_real(
    paths: Vec<String>,
    target_dir: String,
    totals: bool,
    checkpoint: &dyn Fn() -> Result<(), CommandError>,
) -> Result<Vec<ConflictEntry>, CommandError> {
    let mut conflicts = Vec::new();
    let mut summaries = totals.then(TreeSummaries::default);
    let target_base = decoded(&validate_path(&target_dir)?).into_owned();

    let sources: Vec<_> = paths.iter().map(|path| decode(path)).collect();
    let trash_entries = crate::platform::platform()
        .trash_transfer_entries(&sources)
        .map_err(CommandError::TrashError)?;
    let original_paths: std::collections::HashMap<_, _> = trash_entries
        .iter()
        .map(|entry| (entry.path.as_path(), entry.original_path.as_path()))
        .collect();
    for path_str in paths {
        checkpoint()?;
        let source_path = decoded(&validate_item(&path_str)?).into_owned();

        // Conflict check
        let display_path = original_paths
            .get(source_path.as_path())
            .copied()
            .unwrap_or(&source_path);
        if let Some(file_name) = display_path.file_name() {
            let target_path = target_in(&target_base, file_name);
            if crate::systems::transfer_naming::same_entry(&source_path, &target_path) {
                continue;
            }
            if occupied(&target_path) {
                // Initial top-level conflict found
                add_conflict_recursive(
                    &source_path,
                    &target_path,
                    &mut conflicts,
                    &mut summaries,
                    0,
                    checkpoint,
                )?;
            }
        }
    }

    Ok(conflicts)
}

// A broken link still takes its name: publishing there would be refused, so
// the user is asked.
fn occupied(path: &std::path::Path) -> bool {
    literal(path).symlink_metadata().is_ok()
}

/// The entry of the item of that very name, under the path given.
fn entry_of(path: &std::path::Path) -> Result<crate::models::FileEntry, CommandError> {
    let metadata = literal(path)
        .symlink_metadata()
        .map_err(|error| CommandError::IoError(error.to_string()))?;
    Ok(crate::models::file_entry::file_entry_from_metadata(
        path, &metadata,
    ))
}

/// Whether `target` holds the name of `source`, an item of a chosen folder. Transfers never
/// ask about a hidden system link to a folder there (`My Music` in Documents).
fn conflicting(source: &std::path::Path, target: &std::path::Path) -> bool {
    let quiet =
        |entry: crate::models::FileEntry| entry.is_junction && entry.is_hidden && entry.is_system;
    occupied(target) && !entry_of(source).is_ok_and(quiet)
}

/// Folders nested deeper are not compared.
const MAX_CONFLICT_DEPTH: usize = 128;

fn add_conflict_recursive(
    source_path: &std::path::Path,
    target_path: &std::path::Path,
    conflicts: &mut Vec<ConflictEntry>,
    summaries: &mut Option<TreeSummaries>,
    depth: usize,
    checkpoint: &dyn Fn() -> Result<(), CommandError>,
) -> Result<(), CommandError> {
    checkpoint()?;
    let mut source_entry = entry_of(source_path)?;
    let mut target_entry = entry_of(target_path)?;
    source_entry.name = target_entry.name.clone();

    // A link is copied as a link: one to a folder is one item rather than a merged folder.
    if source_entry.is_dir && !source_entry.is_symlink {
        if let Some(summaries) = summaries {
            summaries
                .get(&literal(source_path), checkpoint)?
                .apply(&mut source_entry);
            summaries
                .get(&literal(target_path), checkpoint)?
                .apply(&mut target_entry);
        }
        let merges = !target_entry.is_symlink;

        // Add the folder conflict itself
        conflicts.push(ConflictEntry {
            name: target_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            source: source_entry,
            target: target_entry,
        });

        // Now recursively check children for conflicts. A folder looping back on itself, or
        // nested absurdly deep, stops at the limit; an unreadable subfolder is left unchecked
        // (its conflicts surface when it is copied) rather than blocking the whole transfer.
        // Nothing merges into the folder a link leads to.
        if depth >= MAX_CONFLICT_DEPTH || !merges {
            return Ok(());
        }
        let children = match std::fs::read_dir(literal(source_path)) {
            Ok(children) => children,
            Err(error) if depth > 0 => {
                log::debug!(
                    "Conflicts not checked in {}: {error}",
                    source_path.display()
                );
                return Ok(());
            }
            Err(error) => return Err(error.into()),
        };
        for entry in children {
            let Ok(entry) = entry else { continue };
            let entry_name = entry.file_name();
            let entry_path = source_path.join(&entry_name);
            let target_child_path = target_in(target_path, &entry_name);

            if conflicting(&entry_path, &target_child_path) {
                add_conflict_recursive(
                    &entry_path,
                    &target_child_path,
                    conflicts,
                    summaries,
                    depth + 1,
                    checkpoint,
                )?;
            }
        }
    } else {
        // Individual file conflict
        conflicts.push(ConflictEntry {
            name: target_path
                .file_name()
                .map(|n| n.to_string_lossy().to_string())
                .unwrap_or_default(),
            source: source_entry,
            target: target_entry,
        });
    }

    Ok(())
}
