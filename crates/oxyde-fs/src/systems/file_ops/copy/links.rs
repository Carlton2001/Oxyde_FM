//! Copy or move links as links: never followed, kept with the same target.
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::left_out;
use super::super::questions::FailedStep;
use super::super::{FileOperation, FileOperationManager, FILE_OPS_LOG_TARGET};
use super::out_of_trash::OutOfTrash;
use super::planned::step;
use crate::models::error::LINKS_NOT_HELD;
use crate::models::transaction::{HistoryLink, HistoryLinkIdentity};
use crate::platform::{platform, ProtectedChange, ProtectedRemoval};
use crate::systems::{
    destination_tree::DestinationTree,
    given_names::GivenNames,
    link_moves::{NotMoved, SourceKept},
    source_selection::SelectedLink,
};
use std::fs::File;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// What a transfer leaves of a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kept {
    Copied,
    Moved,
    /// The one of a move beside its source, which stays.
    Beside,
    /// Its source only: another program took the new one away.
    Gone,
}

/// Why a link did not go.
enum Refused {
    /// Nothing changed. The destination has no place for it, or something else failed.
    Whole(Refusal, Place),
    /// It is at its destination, and its source could not be removed.
    Source(File, io::Error),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    None,
    Unknown,
}

impl Place {
    /// None where the volume holds no link, the name is taken, or the destination, not the
    /// source, is closed to the user.
    fn of(error: &io::Error, by_destination: bool) -> Self {
        let none = match error.kind() {
            io::ErrorKind::AlreadyExists => true,
            io::ErrorKind::PermissionDenied => by_destination,
            _ => error.to_string().contains(LINKS_NOT_HELD),
        };
        match none {
            true => Self::None,
            false => Self::Unknown,
        }
    }
}

/// What an administrator would have to do for `link` to leave. Not one Windows takes for a
/// folder, whose removal could reach what it leads to.
fn removal(link: &SelectedLink) -> Option<ProtectedChange<'_>> {
    (!link.target().is_directory()).then_some(ProtectedChange::Remove { item: link.path() })
}

impl FileOperationManager {
    /// Each link with its destination and whether it replaces one.
    pub(super) fn transfer_links(
        op: &Arc<Mutex<FileOperation>>,
        tree: &DestinationTree,
        links: Vec<(SelectedLink, PathBuf, bool)>,
        names: &GivenNames,
        failures: &Failures,
        processed_files: &AtomicUsize,
        (is_move, bin): (bool, &OutOfTrash),
    ) -> Result<(), String> {
        let sources = op.lock().unwrap().sources.clone();
        for (mut link, mut destination, replace) in links {
            Self::archive_checkpoint(op)?;
            loop {
                match Self::transfer_link(
                    op,
                    tree,
                    &link,
                    &destination,
                    (replace, is_move),
                    failures,
                ) {
                    Ok(published) => {
                        bin.take_rights(link.path(), &destination, tree, |item| {
                            let platform = platform();
                            Ok(platform.file_identity(item)?
                                == platform.file_identity(&published)?)
                        });
                        let transferred = if is_move { Kept::Moved } else { Kept::Copied };
                        Self::record_link(
                            op,
                            &link,
                            &destination,
                            replace,
                            &published,
                            transferred,
                        );
                        processed_files.fetch_add(1, Ordering::Relaxed);
                    }
                    Err(Refused::Whole(_, Place::None)) if link.goes_quietly(&sources) => {
                        let mut journal = op.lock().unwrap();
                        journal.item_done(link.path());
                        journal.left_out.links.push(link.found());
                        drop(journal);
                        processed_files.fetch_add(1, Ordering::Relaxed);
                        break;
                    }
                    Err(Refused::Source(created, error)) => {
                        let settled = Self::remove_moved_link(
                            op,
                            tree,
                            &link,
                            &destination,
                            (&created, error),
                            failures,
                        );
                        let kept = settled.as_ref().map_or(Kept::Beside, |kept| *kept);
                        Self::record_link(op, &link, &destination, replace, &created, kept);
                        if settled? == Kept::Moved {
                            processed_files.fetch_add(1, Ordering::Relaxed);
                        }
                    }
                    Err(Refused::Whole(refusal, _)) => {
                        let place = (link.path(), destination.as_path());
                        if let Some(next) = Self::another_name(op, names, place, &refusal.error) {
                            destination = next;
                            continue;
                        }
                        let holder = destination.parent().unwrap_or(&destination);
                        let add = ProtectedChange::AddLink { folder: holder };
                        let change = if failures.closed(add) {
                            Some(add)
                        } else {
                            removal(&link).filter(|_| is_move)
                        };
                        let failure = Failure {
                            step: step(op),
                            source: link.path(),
                            destination: &destination,
                            reading: false,
                            size: 0,
                            others: failures.several(),
                            refusal,
                            change,
                        };
                        if failures.decide(failure, &|| false)? == Next::Again {
                            link = link.again();
                            continue;
                        }
                    }
                }
                break;
            }
        }
        Ok(())
    }

    /// Asks about the source of a link already at its destination, until it goes or stays.
    fn remove_moved_link(
        op: &Arc<Mutex<FileOperation>>,
        tree: &DestinationTree,
        link: &SelectedLink,
        destination: &Path,
        (created, mut error): (&File, io::Error),
        failures: &Failures,
    ) -> Result<Kept, String> {
        let source = link.path();
        loop {
            let message = format!("Copied destination, but cannot remove {source:?}: {error}");
            let failure = Failure {
                step: FailedStep::Removal,
                source,
                destination,
                reading: true,
                size: 0,
                others: true,
                refusal: Refusal::new(error, message),
                change: removal(link),
            };
            let next = failures.decide(failure, &|| false)?;
            Self::archive_checkpoint(op)?;
            let there = platform().leads_to(destination, created).unwrap_or(false);
            if next == Next::LeftOut {
                if !there {
                    return Ok(Kept::Gone);
                }
                let mut journal = op.lock().unwrap();
                journal.left_out.settled.push(source.to_path_buf());
                return Ok(Kept::Beside);
            }
            if !there {
                let folder = left_out::folder_in(tree.path(), destination);
                op.lock().unwrap().copy_gone(source, destination, folder);
                return Ok(Kept::Gone);
            }
            let side = removal(link).and_then(|change| failures.administrator(change));
            let removed = match side {
                Some(side) => {
                    let agreement = failures.agreement();
                    let proof = link.proof();
                    let removed = proof
                        .map_err(|error| agreement.refusal(error.into()))
                        .and_then(|proof| {
                            let link = ProtectedRemoval {
                                path: link.resolved_path(),
                                file: Arc::new(proof),
                                checked: None,
                            };
                            let mut removed = side.remove_files(vec![link], &Arc::default());
                            agreement.outcome(removed.pop()).map(drop)
                        });
                    // It may be gone without its answer.
                    removed.or_else(|error| link.gone().then_some(()).ok_or(error))
                }
                None => link.remove(),
            };
            match removed {
                Ok(()) => return Ok(Kept::Moved),
                Err(again) => error = again,
            }
        }
    }

    fn transfer_link(
        op: &Arc<Mutex<FileOperation>>,
        tree: &DestinationTree,
        link: &SelectedLink,
        destination: &Path,
        (replace_existing, is_move): (bool, bool),
        failures: &Failures,
    ) -> Result<File, Refused> {
        let source = link.path();
        op.lock().unwrap().item_started(source);
        let parents = tree
            .file_parents(
                destination,
                &mut || Self::archive_checkpoint(op).map_err(std::io::Error::other),
                &mut |created| Self::record_created_copy_directory(op, tree, created, is_move),
            )
            .map_err(|error| {
                // Raw, it would be tried again without a word.
                let error = match failures.agreement().granted() {
                    true => failures.agreement().refusal(error.into()),
                    false => error,
                };
                let message = format!("Cannot hold destination {destination:?}: {error}");
                let place = Place::of(&error, true);
                Refused::Whole(Refusal::new(error, message), place)
            })?;
        let transferred = |verb: &str, error: std::io::Error, by_destination: bool| {
            let place = Place::of(&error, by_destination);
            let message = match error.kind() {
                std::io::ErrorKind::PermissionDenied => "error_access_denied".to_string(),
                _ => format!("Cannot {verb} {source:?} to {destination:?}: {error}"),
            };
            Refused::Whole(Refusal::new(error, message), place)
        };
        let holder = destination.parent().unwrap_or(destination);
        let adds = failures.administrator(ProtectedChange::AddLink { folder: holder });
        let removes = removal(link)
            .filter(|_| is_move)
            .and_then(|change| failures.administrator(change));
        if adds.is_some() || removes.is_some() {
            link.verify().map_err(|error| {
                transferred("hold", failures.agreement().refusal(error.into()), false)
            })?;
            let created = match adds {
                Some(side) => super::administered::create_link(
                    &*side,
                    failures.agreement(),
                    parents.directory(),
                    destination,
                    link.target(),
                    replace_existing,
                ),
                None => platform().create_link(
                    parents.directory(),
                    destination,
                    link.target(),
                    replace_existing,
                ),
            };
            let created = created.map_err(|error| {
                transferred("copy", failures.agreement().refusal(error.into()), true)
            })?;
            if !is_move {
                return Ok(created);
            }
            // Asked about, or removed by the administrator, once the new one is recorded.
            let removed = match removes {
                Some(_) => Err(io::ErrorKind::PermissionDenied.into()),
                None => link.remove(),
            };
            return match removed {
                Ok(()) => Ok(created),
                Err(error) => Err(Refused::Source(created, error)),
            };
        }
        if is_move {
            link.move_to(parents.directory(), destination, replace_existing)
                .map_err(
                    |NotMoved {
                         error,
                         by_destination,
                     }| {
                        match error.downcast::<SourceKept>() {
                            Ok(kept) => Refused::Source(kept.created, kept.error),
                            Err(error) => transferred("move", error, by_destination),
                        }
                    },
                )
        } else {
            link.verify().map_err(|error| {
                let message = format!("Cannot hold copy source {source:?}: {error}");
                Refused::Whole(Refusal::new(error, message), Place::Unknown)
            })?;
            platform()
                .create_link(
                    parents.directory(),
                    destination,
                    link.target(),
                    replace_existing,
                )
                .map_err(|error| transferred("copy", error, true))
        }
    }

    fn record_link(
        op: &Arc<Mutex<FileOperation>>,
        link: &SelectedLink,
        destination: &Path,
        replace_existing: bool,
        published: &File,
        kept: Kept,
    ) {
        let source = link.path();
        let identity = HistoryLinkIdentity::from_file(published).unwrap_or_else(|error| {
            log::warn!(
                target: FILE_OPS_LOG_TARGET,
                "Link identity unavailable for {}: {error}",
                destination.display()
            );
            HistoryLinkIdentity::vacant()
        });
        let record = HistoryLink {
            source: source.to_path_buf(),
            path: destination.to_path_buf(),
            target: link.target().clone(),
            identity,
        };
        let mut journal = op.lock().unwrap();
        if replace_existing {
            journal.overwritten_files.push(destination.to_path_buf());
        }
        match kept {
            Kept::Moved => journal.moved_links.push(record),
            Kept::Copied | Kept::Beside if !replace_existing => journal.created_links.push(record),
            Kept::Copied | Kept::Beside | Kept::Gone => {}
        }
        journal.current_file = Some(source.to_string_lossy().into_owned());
        journal.item_effect(source);
        if matches!(kept, Kept::Moved | Kept::Copied) {
            journal.item_done(source);
        }
    }
}
