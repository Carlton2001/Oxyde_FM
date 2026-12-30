//! Whether the files of a move fit where Undo or Redo is about to take them.
use super::file_ops::room_to_move;
use crate::models::{CommandError, TransactionDetails};
use std::collections::BTreeSet;
use std::path::Path;

/// Refuses it before the first effect. Undo has no operation to ask from: the user makes some
/// room, then does it again.
pub(super) fn check(details: &TransactionDetails, undo: bool) -> Result<(), CommandError> {
    let (Some(moved), Some(target)) = (&details.moved_files, &details.target_dir) else {
        return Ok(());
    };
    let sources: BTreeSet<_> = details
        .paths
        .iter()
        .filter_map(|path| Path::new(path).parent())
        .collect();
    let sources: Vec<_> = sources.into_iter().collect();
    let target = [Path::new(target)];
    let moved = moved.iter().map(|(source, destination)| {
        let (source, destination) = (Path::new(source), Path::new(destination));
        if undo {
            (destination, source)
        } else {
            (source, destination)
        }
    });
    let moved: Vec<_> = moved.collect();
    let room = if undo {
        room_to_move(&moved, &target, &sources)
    } else {
        room_to_move(&moved, &sources, &target)
    };
    room.map_err(|missing| CommandError::IoError(missing.to_string()))
}
