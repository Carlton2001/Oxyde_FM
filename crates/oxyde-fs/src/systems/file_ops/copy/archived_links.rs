//! The links that enter or leave an archive: a small file stands for each in its view.
use super::super::archives::{ArchiveViewLinks, Leaving};
use super::super::failures::{Failure, Failures, Next, Refusal};
use super::super::{FileOperation, FileOperationManager, FILE_OPS_LOG_TARGET};
use super::administered;
use super::planned::step;
use crate::models::error::{ArchiveLinkRefusal, MemberLeft};
use crate::models::transaction::{HistoryLink, HistoryLinkIdentity};
use crate::platform::{platform, LinkTarget, ProtectedChange};
use crate::systems::archive_move_sources::{ArchiveMoveSources, LinkSource, MovedLink};
use crate::systems::copied_source::CopiedSource;
use crate::systems::destination_tree::DestinationTree;
use crate::systems::file_copy::check_replacement;
use crate::systems::given_names::GivenNames;
use crate::systems::path_parents::HeldParents;
use crate::systems::source_selection::{SelectedEntry, SelectedFile, SelectedLink};
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

/// A link transferred from or to an archive.
pub(super) struct ArchivedLink {
    source: Source,
    made: Made,
    pub(super) destination: PathBuf,
    replaces: bool,
}

enum Source {
    /// The file that stands for it in a view.
    Held(SelectedFile),
    Disk(SelectedLink),
}

enum Made {
    Link(LinkTarget),
    /// The file that stands for it in a view.
    Held(Vec<u8>),
}

/// What becomes of an item of a transfer from or to an archive.
pub(super) enum Archived {
    /// As without archive.
    Ordinary,
    Link(Found),
    /// It stays where it is: in the archive, or on the disk.
    Left(MemberLeft),
}

/// Such a link, before its place is known.
pub(super) struct Found(Source, Made);

impl Found {
    pub(super) fn to(self, destination: PathBuf, replaces: bool) -> ArchivedLink {
        let Self(source, made) = self;
        ArchivedLink {
            source,
            made,
            destination,
            replaces,
        }
    }
}

impl ArchivedLink {
    pub(super) fn path(&self) -> &Path {
        match &self.source {
            Source::Held(file) => file.path(),
            Source::Disk(link) => link.path(),
        }
    }

    /// What the end of a move removes: `held` is its source in a view, `created` the link made.
    fn moved(
        self,
        tree: &DestinationTree,
        held: Option<CopiedSource>,
        created: Option<File>,
    ) -> io::Result<MovedLink> {
        let path = self.path().to_path_buf();
        let source = match (held, self.source) {
            (Some(held), _) => LinkSource::Held(held),
            (None, Source::Disk(link)) => LinkSource::Disk(link),
            (None, Source::Held(_)) => return Err(io::Error::other("A moved link is not held")),
        };
        let created = match self.made {
            Made::Link(target) => created.map(|file| (file, target)),
            Made::Held(_) => None,
        };
        let room = tree.room();
        Ok(MovedLink {
            path,
            source,
            destination: self.destination,
            created,
            _handles: [room.keep()?, room.keep()?],
        })
    }
}

/// The links of a transfer from or to an archive, and where it leads.
pub(super) struct ViewLinks {
    links: Option<Arc<dyn ArchiveViewLinks>>,
    views: Vec<PathBuf>,
    /// The destination from its archive, when it is a view.
    enters: Option<PathBuf>,
    moves: bool,
}

impl ViewLinks {
    pub(super) fn new(op: &Mutex<FileOperation>, destination: &Path, moves: bool) -> Self {
        let locked = op.lock().unwrap();
        let views = locked.archive_path_mappings.iter();
        let views: Vec<_> = views.map(|(root, _)| root.clone()).collect();
        let mut inside = views
            .iter()
            .filter_map(|it| destination.strip_prefix(it).ok());
        Self {
            links: locked.archive_links.clone(),
            enters: inside.next().map(Path::to_path_buf),
            views,
            moves,
        }
    }

    /// Whether `entry` may be such a link: `find` tells.
    pub(super) fn concern(&self, entry: &SelectedEntry) -> bool {
        if entry.is_link() {
            return self.enters.is_some() || self.moves;
        }
        self.enters.is_none()
            && !entry.is_dir()
            && (self.links.as_ref()).is_some_and(|links| entry.size() == links.size())
            && self.views.iter().any(|root| entry.path().starts_with(root))
    }

    /// What becomes of `entry`, which goes to `place` from the destination.
    pub(super) fn find(&self, entry: &SelectedEntry, place: &Path) -> io::Result<Archived> {
        if let Some(link) = entry.link() {
            let source = Source::Disk(link.clone());
            if let Some(folder) = &self.enters {
                let refused = || ArchiveLinkRefusal::error(link.path());
                let links = self.links.as_ref().ok_or_else(refused)?;
                // The disk loses a moved link: only one that can come back goes.
                let returns_to = self.moves.then(|| folder.join(place));
                let content = links.entering(link.path(), link.target(), returns_to.as_deref())?;
                return Ok(match content {
                    Some(content) => Archived::Link(Found(source, Made::Held(content))),
                    None => Archived::Left(MemberLeft::NoReturn),
                });
            }
            // Removed with the other sources, once the archives are written.
            let made = Made::Link(link.target().clone());
            return Ok(Archived::Link(Found(source, made)));
        }
        let Some(links) = &self.links else {
            return Ok(Archived::Ordinary);
        };
        let file = entry.clone().into_file()?;
        let (_parents, opened) = file.open_copy()?;
        Ok(match links.leaving(&opened, place)? {
            None => Archived::Ordinary,
            Some(Leaving::Left(cause)) => Archived::Left(cause),
            Some(Leaving::Link(target)) => {
                Archived::Link(Found(Source::Held(file), Made::Link(target)))
            }
        })
    }
}

/// Holds the source of a link that moves, before anything is made of it.
fn hold(source: &Source) -> io::Result<Option<CopiedSource>> {
    match source {
        Source::Held(file) => CopiedSource::open_selected(file).map(Some),
        Source::Disk(link) => link.verify().map(|()| None),
    }
}

impl FileOperationManager {
    /// Makes each link once all the files are there. The first refusal of the system holds for
    /// all of them: those that leave an archive stay in it, and are told.
    pub(super) fn transfer_archived_links(
        op: &Arc<Mutex<FileOperation>>,
        tree: &DestinationTree,
        links: Vec<ArchivedLink>,
        names: &GivenNames,
        moves: Option<&Mutex<ArchiveMoveSources>>,
        failures: &Failures,
        processed_files: &AtomicUsize,
    ) -> Result<(), String> {
        let mut refused: Option<MemberLeft> = None;
        for mut link in links {
            Self::archive_checkpoint(op)?;
            op.lock().unwrap().item_started(link.path());
            let failed = |error: io::Error, link: &ArchivedLink| match error.kind() {
                io::ErrorKind::PermissionDenied => "error_access_denied".to_string(),
                io::ErrorKind::StorageFull => "error_disk_full".into(),
                _ => {
                    let (from, to) = (link.path(), &link.destination);
                    format!("Cannot copy {from:?} to {to:?}: {error}")
                }
            };
            let ask = |error: io::Error, link: &ArchivedLink| {
                let message = failed(io::Error::new(error.kind(), error.to_string()), link);
                let failure = Failure {
                    step: step(op),
                    source: link.path(),
                    destination: &link.destination,
                    reading: false,
                    size: 0,
                    others: failures.several(),
                    refusal: Refusal::new(error, message),
                    change: None,
                };
                failures.decide(failure, &|| false)
            };
            let leaves = matches!(link.source, Source::Held(_));
            let mut replaced = false;
            loop {
                let held = match moves.map(|_| hold(&link.source)).transpose() {
                    Ok(held) => held.flatten(),
                    Err(error) => {
                        if ask(error, &link)? == Next::LeftOut {
                            break;
                        }
                        continue;
                    }
                };
                let cause = match refused.filter(|_| leaves) {
                    Some(cause) => cause,
                    None => match Self::make_archived(op, tree, &link, failures, &mut replaced) {
                        Ok(created) => {
                            Self::record_archived(op, &link, created.as_ref(), moves.is_none());
                            processed_files.fetch_add(1, Ordering::Relaxed);
                            if let Some(moves) = moves {
                                let moved = link.moved(tree, held, created);
                                let moved = moved.map_err(|error| error.to_string())?;
                                moves.lock().unwrap().record_link(moved);
                            }
                            break;
                        }
                        // Written again without the link, the archive would lose the member too.
                        Err(error) if replaced => return Err(failed(error, &link)),
                        Err(error) => {
                            let place = (link.path(), link.destination.as_path());
                            if let Some(next) = Self::another_name(op, names, place, &error) {
                                link.destination = next;
                                continue;
                            }
                            let folder = link.destination.parent().unwrap_or(tree.path());
                            let change = ProtectedChange::AddLink { folder };
                            if leaves && failures.closed(change) {
                                let message = failed(io::Error::from(error.kind()), &link);
                                let failure = Failure {
                                    step: step(op),
                                    source: link.path(),
                                    destination: &link.destination,
                                    reading: false,
                                    size: 0,
                                    others: false,
                                    refusal: Refusal::new(error, message),
                                    change: Some(change),
                                };
                                failures.decide(failure, &|| false)?;
                                continue;
                            }
                            let cause = Self::link_left(&error, folder, failures);
                            match cause.filter(|_| leaves) {
                                Some(cause) => cause,
                                None if ask(error, &link)? == Next::LeftOut => break,
                                None => continue,
                            }
                        }
                    },
                };
                if cause.holds_for_all() {
                    refused = Some(cause);
                }
                let mut journal = op.lock().unwrap();
                let place = link.destination.strip_prefix(tree.path());
                let name = place.unwrap_or(&link.destination).to_string_lossy();
                journal.archived_left.push((name.replace('\\', "/"), cause));
                journal.item_skipped(link.path());
                journal.total_files -= 1;
                break;
            }
        }
        Ok(())
    }

    /// Why a link stays in its archive. None when nothing explains `error`.
    fn link_left(error: &io::Error, folder: &Path, failures: &Failures) -> Option<MemberLeft> {
        let known = MemberLeft::for_link(error);
        let refused = error.kind() == io::ErrorKind::PermissionDenied
            || known == Some(MemberLeft::RightMissing);
        if refused && failures.closed(ProtectedChange::AddFile { folder }) {
            Some(MemberLeft::Protected)
        } else {
            known
        }
    }

    /// The link created on the disk, or None for the file that stands for it in a view.
    /// `replaced` tells that a view no longer holds the member whose place it takes.
    fn make_archived(
        op: &Arc<Mutex<FileOperation>>,
        tree: &DestinationTree,
        link: &ArchivedLink,
        failures: &Failures,
        replaced: &mut bool,
    ) -> io::Result<Option<File>> {
        let destination = &link.destination;
        let parents = tree.file_parents(
            destination,
            &mut || Self::archive_checkpoint(op).map_err(io::Error::other),
            &mut |created| Self::record_created_copy_directory(op, tree, created, false),
        )?;
        let (content, target) = match &link.made {
            Made::Held(content) => (content, None),
            Made::Link(target) => (&Vec::new(), Some(target)),
        };
        if let Some(target) = target {
            let (folder, replaces) = (parents.directory(), link.replaces);
            let holder = destination.parent().unwrap_or(destination);
            let side = failures.administrator(ProtectedChange::AddLink { folder: holder });
            let created = match side {
                Some(side) => {
                    let agreement = failures.agreement();
                    administered::create_link(
                        &*side,
                        agreement,
                        folder,
                        destination,
                        target,
                        replaces,
                    )
                    // Raw, a missing right would be asked for again.
                    .map_err(|error| agreement.refusal(error.into()))?
                }
                None => platform().create_link(folder, destination, target, replaces)?,
            };
            crate::systems::archive_recovery::published(tree.path());
            return Ok(Some(created));
        }
        let path = parents.resolved_path(destination)?;
        // Before anything is replaced, as the link may have changed.
        let modified = match &link.source {
            Source::Disk(source) => source.proof()?.metadata()?.modified().ok(),
            Source::Held(_) => None,
        };
        if link.replaces {
            Self::make_way(op, &parents, &path, destination)?;
            *replaced = true;
        }
        let mut file = File::options().write(true).create_new(true).open(&path)?;
        let filled = (|| {
            file.write_all(content)?;
            if let Some(modified) = modified {
                file.set_modified(modified)?;
            }
            #[cfg(all(target_os = "windows", not(test)))]
            Self::capture_archive_creation(op, destination, &file, false)?;
            Ok(())
        })();
        if let Err(error) = filled {
            // The archive would hold it as an ordinary file, and another try needs its name.
            drop(file);
            #[cfg(all(target_os = "windows", not(test)))]
            let _ = Self::remove_archive_replacement(op, destination);
            let _ = std::fs::remove_file(&path);
            return Err(error);
        }
        Ok(None)
    }

    /// Removes from a view the file whose place a link takes.
    fn make_way(
        _op: &Arc<Mutex<FileOperation>>,
        parents: &HeldParents,
        path: &Path,
        _destination: &Path,
    ) -> io::Result<()> {
        check_replacement(parents.directory(), path)?;
        #[cfg(all(target_os = "windows", not(test)))]
        if Self::remove_archive_replacement(_op, _destination)? {
            return Ok(());
        }
        match std::fs::remove_file(path) {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            removed => removed,
        }
    }

    fn record_archived(
        op: &Mutex<FileOperation>,
        link: &ArchivedLink,
        created: Option<&File>,
        done: bool,
    ) {
        let (source, destination) = (link.path(), &link.destination);
        let record = match (&link.made, created) {
            (Made::Link(target), Some(created)) if !link.replaces => {
                let identity = HistoryLinkIdentity::from_file(created).unwrap_or_else(|error| {
                    log::warn!(
                        target: FILE_OPS_LOG_TARGET,
                        "Link identity unavailable for {}: {error}",
                        destination.display()
                    );
                    HistoryLinkIdentity::vacant()
                });
                Some(HistoryLink {
                    source: source.to_path_buf(),
                    path: destination.clone(),
                    target: target.clone(),
                    identity,
                })
            }
            _ => None,
        };
        let mut journal = op.lock().unwrap();
        if link.replaces {
            journal.overwritten_files.push(destination.clone());
        }
        journal.created_links.extend(record);
        if matches!(link.made, Made::Held(_)) {
            let copied = (source.to_path_buf(), destination.clone());
            journal.copied_files.push(copied);
        }
        journal.current_file = Some(source.to_string_lossy().into_owned());
        journal.item_effect(source);
        if done {
            journal.item_done(source);
        }
    }
}
