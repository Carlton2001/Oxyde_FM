//! The extraction of an archive where only an administrator may put it: decoded in a private
//! folder with the user's rights, then copied from there as any other file. What was brought
//! before a stop is removed.
use super::super::failures::{Asked, Failure, Failures, Refusal};
use super::super::questions::FailedStep;
use super::super::{FileOperation, FileOperationManager};
use crate::models::{ConflictAction, TransactionType};
use crate::platform::{AdministratorError, ProtectedChange};
use crate::systems::administered_undo::Undo;
use crate::systems::path_parents::HeldParents;
use crate::utils::path_text;
use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

/// What bringing an extracted item into `folder` asks of it.
fn addition(folder: &Path, is_directory: bool) -> ProtectedChange<'_> {
    if is_directory {
        ProtectedChange::AddFolder { folder }
    } else {
        ProtectedChange::AddFile { folder }
    }
}

impl FileOperationManager {
    /// Whether the extraction to `place`, a folder or a file, has to go through a private
    /// folder and `bring_extracted`. The user is asked for the administrator now, rather than
    /// once all is decoded.
    pub fn extracts_aside(
        op: &Arc<Mutex<FileOperation>>,
        place: &Path,
        is_directory: bool,
    ) -> Result<bool, String> {
        let parents = HeldParents::new(place).map_err(|error| error.to_string())?;
        let folder = place.parent().unwrap_or(place);
        let failures = Failures::new(op, folder, Some(parents.directory()), Asked::All);
        let change = addition(folder, is_directory);
        if !failures.closed(change) {
            return Ok(false);
        }
        let archive = op.lock().unwrap().sources.first().cloned();
        while !failures.agreement().granted() {
            let error = io::Error::from(io::ErrorKind::PermissionDenied);
            let failure = Failure {
                step: FailedStep::Extraction,
                source: archive.as_deref().unwrap_or(place),
                destination: place,
                reading: false,
                size: 0,
                others: false,
                refusal: Refusal::new(error, "error_access_denied".into()),
                change: Some(change),
            };
            failures.decide(failure, &|| false)?;
        }
        op.lock().unwrap().brought_into = Some(folder.to_path_buf());
        Ok(true)
    }

    /// Copies `item`, decoded in a private folder, into `folder`, under its name or the next
    /// free one, with the `modes` its archive gives where the private folder has others.
    /// Returns its place.
    pub fn bring_extracted(
        op: &Arc<Mutex<FileOperation>>,
        item: &Path,
        folder: &Path,
        modes: HashMap<PathBuf, u32>,
    ) -> Result<PathBuf, String> {
        {
            let mut locked = op.lock().unwrap();
            let archive = locked.sources.first().cloned().unwrap_or_default();
            locked.extracted = Some((item.to_path_buf(), archive));
            locked.extracted_modes = Arc::new(modes);
            locked.restart_progress();
        }
        let taken = HashMap::from([(path_text::encode(item), ConflictAction::KeepBoth)]);
        let brought = Self::transfer_items(
            op,
            vec![item.to_path_buf()],
            Some(folder.to_path_buf()),
            false,
            Some(taken),
            &[],
            None,
            None,
        )
        .and_then(|()| Self::archive_checkpoint(op))
        .and_then(|()| {
            let locked = op.lock().unwrap();
            let mut created = locked.created_dirs.iter().chain(&locked.created_files);
            let name = created.next().and_then(|path| path.file_name());
            let place = name.map(|name| folder.join(name));
            place.ok_or_else(|| "Nothing was extracted".to_string())
        });
        if brought.is_err() {
            let is_directory = item.symlink_metadata().is_ok_and(|item| item.is_dir());
            Self::take_back(op, addition(folder, is_directory));
        }
        let mut locked = op.lock().unwrap();
        locked.left_out_of_views();
        locked.forget_archive_view_effects(brought.is_ok());
        brought
    }

    /// Removes what was brought before a stop, each item still as it was made, with the
    /// administrator agreed to for `change`.
    fn take_back(op: &Arc<Mutex<FileOperation>>, change: ProtectedChange<'_>) {
        let (mut effects, agreement) = {
            let locked = op.lock().unwrap();
            let effects = locked.effects();
            (effects, locked.agreement.clone())
        };
        let created = [&effects.created_dirs, &effects.created_files];
        let first = created.into_iter().flatten().flatten().next().cloned();
        let links = effects.created_links.iter().flatten();
        let Some(first) = first
            .map(PathBuf::from)
            .or_else(|| links.map(|link| link.path.clone()).next())
        else {
            return;
        };
        let removed = match agreement.side_for(change) {
            None => Err(AdministratorError::Lost("No longer there".into())),
            Some(side) => Undo::plan(TransactionType::Copy, &effects)
                .map_err(AdministratorError::from)
                .and_then(|undo| {
                    undo.run(&mut effects, &*side, &|change| agreement.needed(change))
                }),
        };
        if let Err(error) = removed {
            log::warn!("{} was left: {error}", first.display());
            crate::systems::archive_recovery::retained(&first);
        }
    }
}
