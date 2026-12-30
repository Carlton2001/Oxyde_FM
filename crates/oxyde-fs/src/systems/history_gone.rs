//! Tells an item deleted since its creation, whose Undo has nothing left to do, from one that
//! is only out of reach for now.
use super::path_parents::HeldParents;
use crate::models::transaction::HistoryFileIdentity;
use crate::platform::platform;
use std::io;
use std::path::Path;

/// Whether nothing is at `path` any more on the volume where the item `created` was made. An
/// unplugged drive, a disconnected share and an unmounted folder show another volume, or none.
pub(super) fn gone(path: &Path, created: Option<HistoryFileIdentity>) -> bool {
    created.is_some_and(|created| gone_from(path, created.volume()))
}

fn gone_from(path: &Path, volume: u64) -> bool {
    // The nearest folder still there answers for those that went with the item.
    for item in path.ancestors() {
        let parents = match HeldParents::new(item) {
            Ok(parents) => parents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return false,
        };
        let folder = parents.directory();
        return platform()
            .file_identity(folder)
            .is_ok_and(|identity| identity.volume() == volume)
            && parents.resolved_path(item).is_ok_and(|item| {
                platform()
                    .track_source_item(folder, &item)
                    .is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
            });
    }
    false
}

#[cfg(test)]
#[path = "history_gone/tests/reach.rs"]
mod tests;
