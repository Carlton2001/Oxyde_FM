//! What a move takes out of the Recycle Bin keeps the rights the bin gave it: a rename changes
//! none. Each item takes those of its new folder as soon as it is there, as after a restore.
use super::super::FILE_OPS_LOG_TARGET;
use crate::platform::{platform, TrashTransferEntry};
use crate::systems::destination_tree::DestinationTree;
use std::collections::HashSet;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};

/// The selected items that leave a bin which gave them its rights.
pub(super) struct OutOfTrash(HashSet<PathBuf>);

impl OutOfTrash {
    pub(super) fn new(entries: &[TrashTransferEntry]) -> Self {
        let concerned = cfg!(target_os = "windows");
        let entries = entries.iter().filter(|_| concerned);
        Self(entries.map(|entry| entry.path.clone()).collect())
    }

    /// For the file or the link `source`, renamed to `path`, if it was in the bin; folders are
    /// created anew. `same` tells the one that was moved: another may have its name by now.
    /// One that keeps the rights of the bin is no failure: it is where it was to go.
    pub(super) fn take_rights(
        &self,
        source: &Path,
        path: &Path,
        tree: &DestinationTree,
        same: impl FnOnce(&File) -> io::Result<bool>,
    ) {
        if self.0.is_empty() || !source.ancestors().any(|it| self.0.contains(it)) {
            return;
        }
        let given = (|| -> io::Result<()> {
            let parents = tree.file_parents(path, &mut || Ok(()), &mut |_| {})?;
            let place = parents.resolved_path(path)?;
            let item = platform().track_source_item(parents.directory(), &place)?;
            if same(&item)? {
                platform().inherit_rights(item, &parents)?;
            }
            Ok(())
        })();
        if let Err(error) = given {
            log::warn!(
                target: FILE_OPS_LOG_TARGET,
                "{} keeps the rights of the Recycle Bin: {error}",
                path.display()
            );
        }
    }
}
