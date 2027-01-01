//! The items a transfer would meet at its destination, asked about before it starts.
use super::names::local;
use super::{is_portable, text, Devices};
use crate::models::{get_file_entry_from_path, CommandError, ConflictEntry, FileEntry};
use crate::platform::TrashTransferEntry;
use crate::utils::portable_path;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

pub(crate) fn check_conflicts(
    sources: &[PathBuf],
    target: &Path,
) -> Result<Vec<ConflictEntry>, CommandError> {
    let trash_entries = crate::platform::platform()
        .trash_transfer_entries(sources)
        .map_err(CommandError::TrashError)?;
    let named = trashed(&trash_entries);
    let mut devices = Devices::default();
    let mut conflicts = Vec::new();
    for source in sources {
        let name = named.get(source.as_path()).copied().unwrap_or(source);
        let name = name.file_name();
        let Some(name) = name.map(|name| name.to_string_lossy().into_owned()) else {
            continue;
        };
        // Depth first: a folder comes before what conflicts in it.
        let mut pending = vec![(source.clone(), child(target, &name))];
        while let Some((source, target)) = pending.pop() {
            if portable_path::same_path(text(&source), text(&target)) {
                continue;
            }
            let Some(existing) = entry(&mut devices, &target)? else {
                continue;
            };
            let Some(mut incoming) = entry(&mut devices, &source)? else {
                return Err(CommandError::PathNotFound(
                    source.to_string_lossy().into_owned(),
                ));
            };
            // Nothing merges into the folder a link leads to.
            if incoming.is_dir && existing.is_dir && !existing.is_symlink {
                let children = children(&mut devices, &source)?;
                pending.extend(children.into_iter().rev().map(|(path, name)| {
                    let target = child(&target, &name);
                    (path, target)
                }));
            }
            incoming.name = existing.name.clone();
            conflicts.push(ConflictEntry {
                name: existing.name.clone(),
                source: incoming,
                target: existing,
            });
        }
    }
    Ok(conflicts)
}

/// The path each item taken out of the trash had, by its path there.
pub(super) fn trashed(entries: &[TrashTransferEntry]) -> HashMap<&Path, &Path> {
    entries
        .iter()
        .map(|entry| (entry.path.as_path(), entry.original_path.as_path()))
        .collect()
}

fn child(folder: &Path, name: &str) -> PathBuf {
    if is_portable(folder) {
        portable_path::child(text(folder), name).into()
    } else {
        folder.join(local(name))
    }
}

fn entry(devices: &mut Devices, path: &Path) -> Result<Option<FileEntry>, CommandError> {
    if is_portable(path) {
        return Ok(devices.entry(text(path))?);
    }
    match path.symlink_metadata() {
        Ok(_) => get_file_entry_from_path(path).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error.into()),
    }
}

/// The items of a folder: their path and their name.
fn children(devices: &mut Devices, folder: &Path) -> Result<Vec<(PathBuf, String)>, CommandError> {
    if is_portable(folder) {
        let folder = text(folder);
        let entries = devices.holding(folder)?.list(folder, &Default::default())?;
        return Ok(entries
            .into_iter()
            .map(|entry| (entry.path.into(), entry.name))
            .collect());
    }
    let mut children = Vec::new();
    for entry in std::fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        children.push((entry.path(), name));
    }
    Ok(children)
}
