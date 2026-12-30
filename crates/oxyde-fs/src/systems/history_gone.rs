//! Tells an item deleted since its creation, whose Undo has nothing left to do, from one that
//! is only out of reach for now.
use super::path_parents::HeldParents;
use crate::models::transaction::HistoryFileIdentity;
use crate::platform::platform;
use std::fs::File;
use std::io;
use std::path::Path;

/// Whether nothing is at `path` any more on the volume where the item `created` was made. An
/// unplugged drive, a disconnected share and an unmounted folder show another volume, or none.
/// Linux tells a volume by its device number, which another key mounted at the same place may
/// get: the history records no UUID, that only the list of all volumes gives.
pub(super) fn gone(path: &Path, created: Option<HistoryFileIdentity>) -> bool {
    created.is_some_and(|created| {
        gone_from(path, created.volume(), &|folder| {
            platform().shows_many_volumes(folder)
        })
    })
}

fn gone_from(path: &Path, volume: u64, many_volumes: &dyn Fn(&File) -> bool) -> bool {
    // The nearest folder still there answers for those that went with the item.
    for (climbed, item) in path.ancestors().enumerate() {
        let parents = match HeldParents::new(item) {
            Ok(parents) => parents,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(_) => return false,
        };
        let folder = parents.directory();
        // GVfs shows every share and phone in one volume, where the folder of one that is
        // disconnected goes like a deleted one.
        if climbed > 0 && many_volumes(folder) {
            return false;
        }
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
