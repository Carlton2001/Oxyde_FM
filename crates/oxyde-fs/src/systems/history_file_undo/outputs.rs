//! What proves each file an operation left, before Undo touches any of them.
use super::super::history_move::{hash, hash_file, Proof};
use crate::models::content::{FileStamp, SharedCopy};
use crate::models::transaction::TransactionDetails;
use crate::platform::platform;
use crate::utils::path_text::decode;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::{fs, io};

/// The proof of each created file still to remove.
pub(super) fn verified_outputs(
    created: &[String],
    hashes: &HashMap<PathBuf, &String>,
    details: &TransactionDetails,
    excluded: &HashSet<PathBuf>,
) -> io::Result<Vec<(PathBuf, Proof)>> {
    let shared: HashMap<&Path, &SharedCopy> = details
        .shared_copies
        .iter()
        .flatten()
        .map(|copy| (copy.path.as_path(), copy))
        .collect();
    let mut outputs = Vec::new();
    let mut seen = HashSet::new();
    for path in created.iter().map(|path| decode(path)) {
        if excluded.contains(&path) || !seen.insert(path.clone()) {
            continue;
        }
        let proof = match (hashes.get(&path), shared.get(path.as_path())) {
            (Some(expected), _) => read_output(&path, expected)?,
            (None, Some(copy)) => shared_output(copy)?,
            (None, None) => {
                return Err(io::Error::other(format!(
                    "Cannot undo unverified copy/move output: {}",
                    path.display()
                )))
            }
        };
        outputs.push((path, proof));
    }
    Ok(outputs)
}

/// Refuses to remove a copy that a move left beside its source, unless the source still holds
/// what was moved. The sources that are gone went before: their copy goes back.
pub(super) fn still_doubled(
    outputs: &[(PathBuf, Proof)],
    hashes: &HashMap<PathBuf, &String>,
    details: &TransactionDetails,
) -> io::Result<()> {
    let sources: HashMap<PathBuf, PathBuf> = details
        .copied_files
        .iter()
        .flatten()
        .map(|(source, copy)| (decode(copy), decode(source)))
        .collect();
    let shared: HashMap<&Path, &SharedCopy> = details
        .shared_copies
        .iter()
        .flatten()
        .map(|copy| (copy.path.as_path(), copy))
        .collect();
    for (path, _) in outputs {
        let Some(source) = sources.get(path.as_path()) else {
            continue;
        };
        let same = fs::symlink_metadata(source)?.is_file()
            && match (hashes.get(path), shared.get(path.as_path())) {
                (Some(moved), _) => hash_file(source)? == **moved,
                (None, Some(copy)) => {
                    let mut source = platform().open_archive_source(source, false)?;
                    FileStamp::of(&source)? == Some(copy.content.source)
                        || hash(&mut source)? == hash_file(path)?
                }
                (None, None) => false,
            };
        if !same {
            return Err(super::last_copy(path));
        }
    }
    Ok(())
}

fn ordinary_file(path: &Path) -> io::Result<()> {
    if !fs::symlink_metadata(path)?.is_file() {
        return Err(io::Error::other(format!(
            "Not an ordinary journal file: {}",
            path.display()
        )));
    }
    Ok(())
}

fn file_changed(path: &Path) -> io::Error {
    io::Error::other(format!(
        "Cannot undo move; file changed: {}",
        path.display()
    ))
}

pub(super) fn verified_file(path: &Path, expected: Option<&String>) -> io::Result<String> {
    ordinary_file(path)?;
    let hash = hash_file(path)?;
    if expected.is_some_and(|expected| expected != &hash) {
        return Err(file_changed(path));
    }
    Ok(hash)
}

/// A copy read once: as long as its state does not move, the next steps need no read.
fn read_output(path: &Path, expected: &str) -> io::Result<Proof> {
    ordinary_file(path)?;
    let mut output = fs::File::open(path)?;
    let before = FileStamp::of(&output)?;
    let content = hash(&mut output)?;
    if content != expected {
        return Err(file_changed(path));
    }
    Ok(match before {
        Some(before) if FileStamp::of(&output)? == Some(before) => Proof::Stamp(before),
        _ => Proof::Hash(content),
    })
}

/// A copy made without being read. Written, renamed or given other permissions since, it
/// is still ours while it holds the same bytes as a source nothing touched.
fn shared_output(copy: &SharedCopy) -> io::Result<Proof> {
    let path = copy.path.as_path();
    ordinary_file(path)?;
    let mut output = fs::File::open(path)?;
    let Some(stamp) = FileStamp::of(&output)? else {
        return Err(file_changed(path));
    };
    if stamp == copy.content.copy {
        return Ok(Proof::Stamp(stamp));
    }
    let mut source = platform()
        .open_archive_source(&copy.source, false)
        .map_err(|error| {
            log::info!(
                "Undo cannot compare {} with its source: {error}",
                path.display()
            );
            file_changed(path)
        })?;
    let untouched =
        |source: &fs::File| FileStamp::of(source).map(|now| now == Some(copy.content.source));
    if stamp.length() != copy.content.source.length()
        || !untouched(&source)?
        || hash(&mut output)? != hash(&mut source)?
        || !untouched(&source)?
        || FileStamp::of(&output)? != Some(stamp)
    {
        return Err(file_changed(path));
    }
    Ok(Proof::Stamp(stamp))
}
