//! What an administrator copied, read back with the user's rights: kept once compared with its
//! source, removed otherwise. And what the administrator is given to read when the source is on
//! a share.
use super::super::super::agreement::{lost, Agreement};
use super::{Ready, Refused, Stage};
use crate::models::content::CopiedContent;
use crate::models::error::COPY_DIFFERS_FROM_SOURCE;
use crate::platform::{platform, Administrator, LinkTarget, ProtectedRemoval};
use crate::systems::administered_partial::{note, Partial};
use crate::systems::copied_source::CopiedSource;
use crate::systems::copy_durability::Pending;
use crate::systems::copy_hash;
use crate::systems::copy_output::{random_suffix, temporary_name, with_sharing_retries};
use crate::systems::copy_stages::{self, CopyStage};
use crate::systems::file_copy::{check_replacement, copy_with_parents_observed, identity_changed};
use crate::systems::path_parents::HeldParents;
use crate::systems::source_reading::{Compare, Reading, SourceRead, State};
use crate::systems::staging_journal;
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// A source of a share, brought to a folder of the user: the administrator may be another
/// account, unknown to the server.
pub(super) struct Brought {
    pub(super) path: PathBuf,
    hash: String,
    /// Has the next start remove it, should this one not.
    note: Option<staging_journal::Entry>,
}

impl Drop for Brought {
    fn drop(&mut self) {
        let folder = self.path.parent().unwrap_or(&self.path);
        let removed = std::fs::remove_file(&self.path).and_then(|()| std::fs::remove_dir(folder));
        if let Err(error) = removed {
            log::warn!("{} was left: {error}", folder.display());
        }
        drop(self.note.take());
    }
}

/// A copy read back and found right.
pub(super) struct Verified {
    pub(super) file: File,
    pub(super) hash: String,
    pub(super) source: Option<SourceRead>,
    /// Through a handle that reads it.
    open: bool,
}

impl Stage<'_> {
    pub(super) fn bring(&self, source: &CopiedSource) -> io::Result<Brought> {
        let name = format!("oxyde-{}", uuid::Uuid::new_v4());
        let folder = platform().protected_temporary_dir()?.join(name);
        std::fs::create_dir(&folder)?;
        let mut brought = Brought {
            path: folder.join("copy"),
            hash: String::new(),
            note: None,
        };
        let path = &brought.path;
        let copied = copy_with_parents_observed(
            source.path(),
            path,
            false,
            Some(source.file()),
            Some(source.parents()),
            HeldParents::new(path)?,
            &mut |_| self.going(),
            None,
            false,
            Compare::Copy,
        )
        // Not the destination that lacks room.
        .map_err(|error| match error.kind() {
            io::ErrorKind::StorageFull => {
                io::Error::other(format!("{}: {error}", folder.display()))
            }
            _ => error,
        })?;
        let CopiedContent::Hash(hash) = copied.content else {
            return Err(io::Error::other("Copy was not read back"));
        };
        brought.note = note(copied._parents.directory(), path);
        brought.hash = hash;
        Ok(brought)
    }

    /// The copy under its final name, or why not.
    pub(super) fn keep(
        &self,
        side: &dyn Administrator,
        ready: &Ready,
        made: &Path,
        stopped: bool,
    ) -> Result<Verified, Refused> {
        let folder = ready.parents.directory();
        let proof = platform().track_source_item(folder, made)?;
        let kept = (|| {
            if made != ready.output {
                return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
            }
            if stopped {
                return Err(io::Error::from(io::ErrorKind::Interrupted).into());
            }
            let verified = self.verified(side, ready, made)?;
            let same = |file: &File| -> io::Result<()> {
                if platform().file_identity(file)? == platform().file_identity(&proof)? {
                    Ok(())
                } else {
                    Err(identity_changed(made))
                }
            };
            same(&verified.file)?;
            self.flushed(ready, &verified)?;
            if !ready.job.replaces {
                return Ok(verified);
            }
            // Windows renames nothing that a handle holds so.
            let Verified {
                file, hash, source, ..
            } = verified;
            drop(file);
            self.going()?;
            // Held before the change: no refusal to open it may come after.
            let volume = (self.inputs.is_move && !cfg!(target_os = "windows"))
                .then(|| File::open(ready.parents.resolved_directory()).ok())
                .flatten();
            check_replacement(folder, &ready.place)?;
            side.replace_file(made, &ready.place)
                .map_err(|error| self.inputs.failures.agreement().refusal(error))?;
            let opened =
                with_sharing_retries(|| platform().open_copied_output(folder, &ready.place));
            let open = opened.is_ok();
            let file = opened.or_else(|_| platform().track_source_item(folder, &ready.place))?;
            same(&file)?;
            let verified = Verified {
                file,
                hash,
                source,
                open,
            };
            // Its new name too, before the source goes.
            if self.inputs.is_move {
                match volume.filter(|_| !verified.open) {
                    Some(volume) => self.moves.volumes.record_volume(&volume)?,
                    None => owe_flush(&self.moves.volumes, ready, &verified)?,
                }
            }
            Ok(verified)
        })();
        kept.map_err(|refused: Refused| {
            let Refused { error, reading } = refused;
            let partial = Partial::new(folder, made, proof);
            let agreement = self.inputs.failures.agreement();
            let removed = partial.discard(side);
            match removed.map_err(|left| agreement.refusal(left)) {
                Ok(()) => Refused { error, reading },
                Err(left) if lost(&left) => {
                    agreement.left(Some(partial));
                    left.into()
                }
                Err(left) => {
                    let named = partial.path().display();
                    log::warn!("{named} was left: {left}");
                    let error = io::Error::other(format!("{error}; {named} was left: {left}"));
                    Refused { error, reading }
                }
            }
        })
    }

    /// Reads back `made` and compares it with its source.
    fn verified(
        &self,
        side: &dyn Administrator,
        ready: &Ready,
        made: &Path,
    ) -> Result<Verified, Refused> {
        let folder = ready.parents.directory();
        let source = ready.source.file();
        let check = &mut || self.going();
        let _verifying = copy_stages::enter(CopyStage::Verifying);
        let opened = with_sharing_retries(|| platform().open_copied_output(folder, made));
        let file = match opened {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::PermissionDenied => {
                return self.verified_closed(side, ready, made);
            }
            Err(error) => return Err(error.into()),
        };
        if !platform().is_ordinary_file(&file, &file.metadata()?) {
            return Err(identity_changed(made).into());
        }
        let length = file.metadata()?.len();
        let differs = || io::Error::new(io::ErrorKind::InvalidData, COPY_DIFFERS_FROM_SOURCE);
        if let Some(brought) = &ready.brought {
            // The source is on a share: a move reads it again before removing it.
            let hash = copy_hash::hash(&file, check)?.0;
            if hash != brought.hash {
                return Err(differs().into());
            }
            return Ok(Verified {
                file,
                hash,
                source: None,
                open: true,
            });
        }
        let compare = if self.inputs.is_move {
            Compare::Move
        } else {
            Compare::Copy
        };
        let reading = Reading::start(Some(source), compare)?.ok_or_else(differs)?;
        let read = copy_hash::hash_beside(&file, reading.beside(length).as_ref(), check)?;
        let source = reading.compare(&file, &read, check)?;
        Ok(Verified {
            file,
            hash: read.hash,
            source,
            open: true,
        })
    }

    /// As `verified` for a copy that only its owner, the administrator, may read.
    fn verified_closed(
        &self,
        side: &dyn Administrator,
        ready: &Ready,
        made: &Path,
    ) -> Result<Verified, Refused> {
        let source = ready.source.file();
        let mut hasher = blake3::Hasher::new();
        side.read(made, &mut |block| {
            self.going()?;
            hasher.update(block);
            copy_stages::verified(block.len() as u64);
            Ok(())
        })
        .map_err(|error| self.inputs.failures.agreement().refusal(error))?;
        let hash = hasher.finalize().to_hex().to_string();
        let before = State::of(source)?;
        let check = &mut || self.going();
        let read = if self.inputs.is_move {
            copy_hash::hash(source, check)?.0
        } else {
            copy_hash::hash_uncounted(source, check)?.0
        };
        if read != hash {
            let differs = io::Error::new(io::ErrorKind::InvalidData, COPY_DIFFERS_FROM_SOURCE);
            return Err(differs.into());
        }
        let unchanged = State::of(source)? == before;
        Ok(Verified {
            file: platform().track_source_item(ready.parents.directory(), made)?,
            source: unchanged.then(|| SourceRead {
                hash: hash.clone(),
                state: before,
            }),
            hash,
            open: false,
        })
    }

    /// Has the copy reach its device: before it replaces a file, with the others before the
    /// sources of a move go, or at the end. Windows only lets who may write a file flush it,
    /// which is not the user here.
    fn flushed(&self, ready: &Ready, copy: &Verified) -> io::Result<()> {
        let pending = if ready.job.replaces {
            &self.inputs.durability.another()
        } else if self.inputs.is_move {
            &self.moves.volumes
        } else {
            self.inputs.durability
        };
        owe_flush(pending, ready, copy)?;
        if ready.job.replaces {
            pending.flush()?;
        }
        Ok(())
    }
}

/// Leaves the flush of `copy` to `pending`, where the user may ask for it.
fn owe_flush(pending: &Pending, ready: &Ready, copy: &Verified) -> io::Result<()> {
    if cfg!(target_os = "windows") {
        Ok(())
    } else if copy.open {
        pending.record(&copy.file)
    } else {
        pending.record_volume(&File::open(ready.parents.resolved_directory())?)
    }
}

/// Has the administrator create the link `destination` to `target`, in place of the item there
/// when it is to be replaced.
pub(in super::super) fn create_link(
    side: &dyn Administrator,
    agreement: &Agreement,
    parent: &File,
    destination: &Path,
    target: &LinkTarget,
    replace: bool,
) -> io::Result<File> {
    let refusal = |error| agreement.refusal(error);
    if !replace {
        side.create_link(destination, target).map_err(refusal)?;
        return platform().track_source_item(parent, destination);
    }
    check_replacement(parent, destination)?;
    let name = destination.file_name().unwrap_or_default();
    let beside = destination.with_file_name(temporary_name(name, &random_suffix()));
    side.create_link(&beside, target).map_err(refusal)?;
    let made = platform().track_source_item(parent, &beside)?;
    if let Err(error) = side.replace_file(&beside, destination).map_err(refusal) {
        let removal = ProtectedRemoval {
            path: beside.clone(),
            file: Arc::new(made),
            checked: None,
        };
        let mut removed = side.remove_files(vec![removal], &Arc::default());
        if let Err(left) = agreement.outcome(removed.pop()) {
            log::warn!("{} was left: {left}", beside.display());
        }
        return Err(error);
    }
    let there = platform().track_source_item(parent, destination)?;
    if platform().file_identity(&there)? != platform().file_identity(&made)? {
        return Err(identity_changed(destination));
    }
    Ok(there)
}
