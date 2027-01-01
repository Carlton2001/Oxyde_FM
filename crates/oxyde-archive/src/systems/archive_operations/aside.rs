//! An archive decoded in a private folder, on its way to a folder that only takes it from an
//! administrator: these never read the archive, nor write what it says.
use crate::models::error::MemberLeft;
use crate::platform::platform;
use crate::systems::archive_io::Decoded;
use crate::systems::archive_links::LinkPolicy;
use crate::systems::archive_owned_tree::OwnedTree;
use crate::systems::archive_recovery::untold;
use crate::systems::file_ops::{FileOperation, FileOperationManager, OpStatus};
use crate::systems::output_durability::Durability;
use crate::systems::path_parents::HeldParents;
use crate::utils::archive_limits::ArchiveBudget;
use oxyde_fs::systems::private_folder::PrivateFolder;
use std::collections::HashMap;
use std::fs::File;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// What was decoded. Removed with its private folder on drop, brought or not.
pub(super) struct Aside {
    /// What goes to `folder`: the folder of the archive, or its only file.
    item: PathBuf,
    folder: PathBuf,
    /// The permissions that only the copies take: here, all has to be read.
    modes: HashMap<PathBuf, u32>,
    // Dropped in this order: the second holds the first.
    content: Option<OwnedTree>,
    _private: PrivateFolder,
}

impl Drop for Aside {
    fn drop(&mut self) {
        untold(|| drop(self.content.take()));
    }
}

/// Decodes `source` to be copied at `place`. `stream` names the only file of one that holds
/// no folder. Also returns what it told of the archive.
pub(super) fn decode(
    op: &Arc<Mutex<FileOperation>>,
    (source, file): (&Path, File),
    place: &Path,
    stream: Option<String>,
    budget: &ArchiveBudget,
) -> Result<(Aside, Decoded), String> {
    let private = PrivateFolder::new("oxyde-extract-").map_err(|error| error.to_string())?;
    {
        let mut op = op.lock().unwrap();
        op.destination = Some(place.to_path_buf());
        op.total_files = 0;
        op.total_bytes = 0;
        op.status = OpStatus::Running;
    }
    let (content, mut decoded) = untold(|| decode_in(&private, op, (source, file), place, budget))
        .map_err(|error| FileOperationManager::stopped_by(op, private.path(), &error))?;
    let aside = Aside {
        item: match stream {
            Some(member) => content.path().join(member),
            None => content.path().to_path_buf(),
        },
        folder: place.parent().unwrap_or(place).to_path_buf(),
        modes: std::mem::take(&mut decoded.modes),
        content: Some(content),
        _private: private,
    };
    Ok((aside, decoded))
}

fn decode_in(
    private: &PrivateFolder,
    op: &Arc<Mutex<FileOperation>>,
    (source, file): (&Path, File),
    place: &Path,
    budget: &ArchiveBudget,
) -> std::io::Result<(OwnedTree, Decoded)> {
    let invalid = || std::io::Error::other("Invalid extraction name");
    // Named as it will be: only the way there changes in what is shown.
    let root = private.path().join(place.file_name().ok_or_else(invalid)?);
    let tracking = {
        let parents = HeldParents::new(&root)?;
        platform().create_journal_directory(parents.directory(), &root, false)?
    };
    let mut content = OwnedTree::created(&root, &tracking)?;
    drop(tracking);
    // On Windows, no administrator creates links for Oxyde.
    let links = cfg!(target_os = "windows").then_some(MemberLeft::Protected);
    let decoded = crate::systems::archive_io::decode(
        source,
        file,
        &mut content,
        None,
        budget,
        Some(op),
        Durability::View,
        LinkPolicy::Aside(links),
    )?;
    // Read by others from here on.
    content.release();
    Ok((content, decoded))
}

impl Aside {
    /// Has it copied to its place, where `left` members of the archive are missing.
    pub(super) fn bring(
        mut self,
        op: &Arc<Mutex<FileOperation>>,
        left: usize,
    ) -> Result<(), String> {
        let modes = std::mem::take(&mut self.modes);
        let place = FileOperationManager::bring_extracted(op, &self.item, &self.folder, modes)?;
        let mut locked = op.lock().unwrap();
        locked.destination = Some(place);
        // The copy only counted what it had to do.
        locked.total_files += left;
        Ok(())
    }
}
