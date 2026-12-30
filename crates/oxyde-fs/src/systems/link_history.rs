//! Links and shortcuts created on demand, their Undo and their Redo. An item is removed only
//! while it is the one that was created, unchanged, and nothing is ever replaced. Where the
//! user's rights do not reach, an administrator makes the change. Blocking.
use super::administered_undo::Reach;
use super::path_parents::HeldParents;
use crate::models::error::{LinkHistoryFailure, NewFolderHistoryIssue as Issue};
use crate::models::transaction::{HistoryFileIdentity, NewLink, TransactionType};
use crate::models::{Transaction, TransactionDetails};
use crate::platform::{
    platform, Administrator, AdministratorError, BatchOutcome, NewLinkContent, ProtectedChange,
    ProtectedRemoval,
};
use std::ffi::OsString;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// The administrator to go through for what it reaches, when the user agreed to one.
pub type Side<'a> = Option<(&'a dyn Administrator, Reach<'a>)>;

/// A name is looked for among the first of the numbered ones only.
const NAMES: usize = 10_000;

fn failure(issue: Issue, path: &Path) -> AdministratorError {
    io::Error::other(LinkHistoryFailure {
        issue,
        path: path.to_string_lossy().into_owned(),
    })
    .into()
}

/// Whether the items of an archive are asked to be linked: they are no files yet.
fn in_archive(target: &Path, folder: &Path) -> bool {
    let inside = |path: &Path| crate::utils::archive::resolve_virtual_path(path);
    inside(folder).is_some() || inside(target).is_some_and(|(_, entry)| !entry.is_empty())
}

/// Creates a link to `target` in `folder`, under the first of `names` that is free.
pub fn create(
    target: &Path,
    folder: &Path,
    names: &mut dyn Iterator<Item = OsString>,
    side: Side<'_>,
) -> Result<NewLink, AdministratorError> {
    if in_archive(target, folder) {
        return Err(io::Error::from(io::ErrorKind::Unsupported).into());
    }
    let content = platform().new_link_content(target)?;
    let mut held = None;
    for name in names.take(NAMES) {
        let path = folder.join(&name);
        if path.file_name() != Some(&name) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput).into());
        }
        let parents = match &held {
            Some(parents) => parents,
            None => held.insert(HeldParents::new(&path)?),
        };
        match add(parents, &path, &content, side) {
            Ok(made) => {
                return Ok(NewLink {
                    path: made.0,
                    content,
                    identity: made.1,
                })
            }
            Err(AdministratorError::Failed(error))
                if error.kind() == io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error),
        }
    }
    Err(io::Error::from(io::ErrorKind::AlreadyExists).into())
}

/// Creates `content` at `path`, taken by nothing. Returns where it is, a name an
/// administrator's system numbered included, and its proof.
fn add(
    parents: &HeldParents,
    path: &Path,
    content: &NewLinkContent,
    side: Side<'_>,
) -> Result<(PathBuf, Option<HistoryFileIdentity>), AdministratorError> {
    let resolved = parents.resolved_path(path)?;
    // Creating a file over a folder is a refusal on Windows, not a taken name.
    if found(parents, &resolved)?.is_some() {
        return Err(io::Error::from(io::ErrorKind::AlreadyExists).into());
    }
    let folder = resolved.parent().unwrap_or(Path::new(""));
    let change = match content {
        NewLinkContent::Symbolic(_) => ProtectedChange::AddLink { folder },
        NewLinkContent::Shortcut(_) => ProtectedChange::AddFile { folder },
    };
    let file = match side.filter(|(_, reach)| reach(change)) {
        Some((side, _)) => {
            let made = match content {
                NewLinkContent::Symbolic(target) => {
                    side.create_link(&resolved, target)?;
                    resolved.clone()
                }
                NewLinkContent::Shortcut(bytes) => {
                    // Written with the user's rights beside, then copied under its name.
                    // In a folder of the user's own: the contents may be private.
                    let folder = super::pasted_file::private_folder()?;
                    let beside = folder.path().join("contents");
                    write_new(&beside, bytes)?;
                    side.create_file(&resolved, Some(&beside))?
                }
            };
            let file = found(parents, &parents.resolved_path(&made)?)?.ok_or_else(|| {
                io::Error::other(format!(
                    "{} was not found once created as administrator",
                    made.display()
                ))
            })?;
            let name = made.file_name().unwrap_or_default();
            return Ok((path.with_file_name(name), identity_of(&file)));
        }
        None => match content {
            NewLinkContent::Symbolic(target) => {
                platform().create_link(parents.directory(), &resolved, target, false)?
            }
            NewLinkContent::Shortcut(bytes) => write_new(&resolved, bytes)?,
        },
    };
    Ok((path.to_path_buf(), identity_of(&file)))
}

pub(super) fn write_new(path: &Path, bytes: &[u8]) -> io::Result<File> {
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create_new(true)
        .open(path)?;
    // On disk before it counts as written: a full quota or a lost device tells late.
    if let Err(error) = file.write_all(bytes).and_then(|()| file.sync_all()) {
        drop(file);
        // Created by this call: nothing of the user's is removed.
        if let Err(kept) = std::fs::remove_file(path) {
            log::warn!("Unfinished file kept: {kept}");
        }
        return Err(error);
    }
    Ok(file)
}

/// An administrator's failure as an Undo or a Redo reports it.
pub(crate) fn plain(error: AdministratorError) -> io::Error {
    match error {
        AdministratorError::Failed(error) => error,
        error => io::Error::other(error),
    }
}

/// The history entry of the links one action created.
pub fn transaction(links: Vec<NewLink>) -> Transaction {
    Transaction::new(TransactionType::NewLink, details(links))
}

fn details(links: Vec<NewLink>) -> TransactionDetails {
    TransactionDetails {
        paths: links
            .iter()
            .map(|link| crate::utils::path_text::encode(&link.path))
            .collect(),
        new_links: links,
        ..Default::default()
    }
}

/// Whether the administrator is gone, or gave up: nothing else is asked of them.
fn administrator_gone(error: &AdministratorError) -> bool {
    !matches!(
        error,
        AdministratorError::Failed(_)
            | AdministratorError::Refused(_)
            | AdministratorError::Unnamed(_)
    )
}

/// Removes every link still as it was created, one already gone counting as removed. Those
/// that stay, with the first reason, are left in the entry. An entry of which nothing can be
/// reached any more says so. False when all were deleted since: Redo has nothing to give back.
pub(crate) fn undo(
    links: &[NewLink],
    side: Side<'_>,
) -> Result<bool, (Vec<NewLink>, AdministratorError)> {
    let mut left = Vec::new();
    let mut first = None;
    let mut removed = false;
    for (index, link) in links.iter().enumerate().rev() {
        match remove(link, side) {
            Ok(there) => removed |= there,
            Err(error) => {
                left.insert(0, link.clone());
                let over = administrator_gone(&error);
                first.get_or_insert(error);
                if over {
                    left.splice(0..0, links[..index].iter().cloned());
                    break;
                }
            }
        }
    }
    match first {
        Some(error) => Err((left, error)),
        None if removed => Ok(true),
        None => {
            let gone = |link: &&NewLink| super::history_gone::gone(&link.path, link.identity);
            match links.iter().find(|link| !gone(link)) {
                Some(link) => Err((links.to_vec(), failure(Issue::Missing, &link.path))),
                None => Ok(false),
            }
        }
    }
}

/// Creates every link again, at its own path. All or none: a name taken creates nothing.
/// Links the administrator made and did not take back are told as `Lost`: the folder is to
/// be checked.
pub(crate) fn redo(
    details: &mut TransactionDetails,
    side: Side<'_>,
) -> Result<(), AdministratorError> {
    let mut made: Vec<NewLink> = Vec::new();
    for link in &details.new_links {
        match again(link, side) {
            Ok(link) => made.push(link),
            Err(error) => {
                let mut over = administrator_gone(&error);
                let mut left = 0;
                for link in made.iter().rev() {
                    if over {
                        log::warn!("Link kept after a failed Redo: {}", link.path.display());
                        left += 1;
                    } else if let Err(kept) = remove(link, side) {
                        log::warn!("Link kept after a failed Redo: {kept}");
                        left += 1;
                        over = administrator_gone(&kept);
                    }
                }
                if left == 0 || side.is_none() {
                    return Err(error);
                }
                log::warn!("Redo of links failed: {error}");
                return Err(AdministratorError::Lost(format!("{left} links kept")));
            }
        }
    }
    details.new_links = made;
    Ok(())
}

pub(super) fn again(link: &NewLink, side: Side<'_>) -> Result<NewLink, AdministratorError> {
    let parents = HeldParents::new(&link.path).map_err(|error| match error.kind() {
        io::ErrorKind::NotFound => failure(Issue::ParentMissing, &link.path),
        _ => error.into(),
    })?;
    let conflict = || failure(Issue::Conflict, &link.path);
    let (path, identity) =
        add(&parents, &link.path, &link.content, side).map_err(|error| match error {
            AdministratorError::Failed(error) if error.kind() == io::ErrorKind::AlreadyExists => {
                conflict()
            }
            AdministratorError::Failed(error) if error.kind() == io::ErrorKind::NotFound => {
                failure(Issue::ParentMissing, &link.path)
            }
            error => error,
        })?;
    let made = NewLink {
        path,
        content: link.content.clone(),
        identity,
    };
    if made.path != link.path {
        // Taken meanwhile, and numbered by Windows: a Redo gives back that very name.
        remove(&made, side)?;
        return Err(conflict());
    }
    Ok(made)
}

/// The folder of an entry an administrator would undo or redo, when it reaches it.
pub(crate) fn administered(links: &[NewLink], undoing: bool, reach: Reach<'_>) -> Option<PathBuf> {
    let link = links.first()?;
    let folder = link.path.parent()?;
    let change = match (&link.content, undoing) {
        (_, true) => ProtectedChange::Remove { item: &link.path },
        (NewLinkContent::Symbolic(_), false) => ProtectedChange::AddLink { folder },
        (NewLinkContent::Shortcut(_), false) => ProtectedChange::AddFile { folder },
    };
    reach(change).then(|| link.path.clone())
}

/// Whether `found`, at `path`, is the item `link` created, unchanged.
fn verify(link: &NewLink, found: &File, path: &Path) -> io::Result<()> {
    let changed = || {
        io::Error::other(LinkHistoryFailure {
            issue: Issue::Changed,
            path: link.path.to_string_lossy().into_owned(),
        })
    };
    let identity = link.identity.ok_or_else(|| {
        io::Error::other(LinkHistoryFailure {
            issue: Issue::Unverified,
            path: link.path.to_string_lossy().into_owned(),
        })
    })?;
    let metadata = found.metadata()?;
    let same = match &link.content {
        NewLinkContent::Symbolic(target) => matches!(
            platform().source_link_target(found, &metadata),
            Some(Ok(current)) if current == *target
        ),
        NewLinkContent::Shortcut(bytes) => {
            metadata.is_file()
                && metadata.len() == bytes.len() as u64
                && std::fs::read(path)? == **bytes
        }
    };
    if same && identity.matches(found)? {
        Ok(())
    } else {
        Err(changed())
    }
}

/// Removes `link` if it is as it was created. False when nothing is there any more.
fn remove(link: &NewLink, side: Side<'_>) -> Result<bool, AdministratorError> {
    let symbolic = matches!(link.content, NewLinkContent::Symbolic(_));
    let checked = |found: &File, path: &Path| verify(link, found, path);
    remove_verified(&link.path, symbolic, &checked, side)
}

/// Removes the file or the link at `path` that `verify` recognizes. False when nothing is
/// there any more.
pub(super) fn remove_verified(
    path: &Path,
    symbolic: bool,
    verify: &dyn Fn(&File, &Path) -> io::Result<()>,
    side: Side<'_>,
) -> Result<bool, AdministratorError> {
    let parents = match HeldParents::new(path) {
        Ok(parents) => parents,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    let resolved = parents.resolved_path(path)?;
    let administrator = side.filter(|(_, reach)| reach(ProtectedChange::Remove { item: path }));
    // A file removed by the user is held so that nothing takes its place meanwhile; an
    // administrator proves it itself, and takes a handle that shares its deletion.
    let opened = if symbolic || administrator.is_some() {
        platform().track_source_item(parents.directory(), &resolved)
    } else {
        platform().open_rename_item(parents.directory(), &resolved)
    };
    let held = match opened {
        Ok(held) => held,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
        Err(error) => return Err(error.into()),
    };
    verify(&held, &resolved)?;
    if let Some((side, _)) = administrator {
        let removal = ProtectedRemoval {
            path: resolved.clone(),
            file: Arc::new(held),
            checked: None,
        };
        let answer = side.remove_files(vec![removal], &Arc::default());
        return match answer.into_iter().next() {
            Some(BatchOutcome::Done(_)) => Ok(true),
            // It may be gone without its answer.
            _ if found(&parents, &resolved)?.is_none() => Ok(true),
            Some(BatchOutcome::Failed(error)) => Err(error),
            _ => Err(io::Error::other("The change was not begun").into()),
        };
    }
    if symbolic {
        drop(held);
        platform().remove_link(parents.directory(), &resolved, &mut |current| {
            verify(current, &resolved)
        })?;
    } else {
        platform().remove_open_file(&held, &resolved)?;
    }
    Ok(true)
}

/// The entry itself, never followed.
fn found(parents: &HeldParents, resolved: &Path) -> io::Result<Option<File>> {
    match platform().track_source_item(parents.directory(), resolved) {
        Ok(file) => Ok(Some(file)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// Without a proof the link stands, and the history leaves it alone.
fn identity_of(file: &File) -> Option<HistoryFileIdentity> {
    HistoryFileIdentity::from_file(file)
        .map_err(|error| log::warn!("No identity for a new link: {error}"))
        .ok()
}

#[cfg(test)]
#[path = "link_history/tests/history.rs"]
mod tests;
