use super::*;
use crate::systems::transfer_naming::target_in;
use summaries::TreeSummaries;
mod summaries;

#[cfg(test)]
#[path = "conflicts/tests/entries.rs"]
mod tests;

pub(super) fn check_conflicts_real(
    paths: Vec<String>,
    target_dir: String,
) -> Result<Vec<ConflictEntry>, CommandError> {
    let mut conflicts = Vec::new();
    let mut summaries = TreeSummaries::default();
    crate::models::error::UnrepresentablePathFailure::check(
        paths.iter().chain([&target_dir]).map(String::as_str),
    )
    .map_err(|failure| CommandError::PathError(failure.to_string()))?;
    let target_base = validate_path(&target_dir)?;

    let sources: Vec<_> = paths.iter().map(PathBuf::from).collect();
    let trash_entries = crate::platform::platform()
        .trash_transfer_entries(&sources)
        .map_err(CommandError::TrashError)?;
    for path_str in paths {
        let source_path = validate_path(&path_str)?;

        // Conflict check
        let display_path = trash_entries
            .iter()
            .find(|entry| entry.path == source_path)
            .map(|entry| entry.original_path.as_path())
            .unwrap_or(&source_path);
        if let Some(file_name) = display_path.file_name() {
            let target_path = target_in(&target_base, file_name, &source_path);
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
                )?;
            }
        }
    }

    Ok(conflicts)
}

// A broken link still takes its name: publishing there would be refused, so
// the user is asked. Outside Windows a link is also copied as a link, and a link
// to a folder is one item rather than a merged folder.
fn occupied(path: &std::path::Path) -> bool {
    path.symlink_metadata().is_ok()
}
#[cfg(not(target_os = "windows"))]
fn copied_as_link(path: &std::path::Path) -> bool {
    path.symlink_metadata()
        .is_ok_and(|metadata| metadata.file_type().is_symlink())
}
#[cfg(target_os = "windows")]
fn copied_as_link(_path: &std::path::Path) -> bool {
    false
}

/// Folders nested deeper are not compared, which also bounds a loop through a junction.
const MAX_CONFLICT_DEPTH: usize = 128;

fn add_conflict_recursive(
    source_path: &std::path::Path,
    target_path: &std::path::Path,
    conflicts: &mut Vec<ConflictEntry>,
    summaries: &mut TreeSummaries,
    depth: usize,
) -> Result<(), CommandError> {
    let mut source_entry = get_file_entry_from_path(source_path)?;
    let mut target_entry = get_file_entry_from_path(target_path)?;
    source_entry.name = target_entry.name.clone();

    if source_entry.is_dir && !copied_as_link(source_path) {
        summaries.get(source_path).apply(&mut source_entry);
        summaries.get(target_path).apply(&mut target_entry);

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
        if depth >= MAX_CONFLICT_DEPTH {
            return Ok(());
        }
        let children = match std::fs::read_dir(source_path) {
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
            let entry_path = entry.path();
            let entry_name = entry.file_name();
            let target_child_path = target_in(target_path, &entry_name, &entry_path);

            if occupied(&target_child_path) {
                add_conflict_recursive(
                    &entry_path,
                    &target_child_path,
                    conflicts,
                    summaries,
                    depth + 1,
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
