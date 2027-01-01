use crate::models::ConflictAction;
use crate::platform::platform;
use crate::systems::archive_links::ViewUse;
use crate::systems::file_ops::{FileOperation, FileOperationManager, ItemOutcome};
use crate::systems::output_durability::Durability;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub(in crate::systems) fn transfer(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    is_move: bool,
    resolutions: Option<HashMap<String, ConflictAction>>,
) -> Result<(), String> {
    transfer_with(op, sources, destination, is_move, resolutions, &mut || {
        Ok(())
    })
}

pub(in crate::systems) fn transfer_with(
    op: &Arc<Mutex<FileOperation>>,
    sources: Vec<PathBuf>,
    destination: Option<PathBuf>,
    is_move: bool,
    resolutions: Option<HashMap<String, ConflictAction>>,
    after_copy: &mut dyn FnMut() -> Result<(), String>,
) -> Result<(), String> {
    use crate::systems::archive_workspace::{
        check_writable, lock_for_operation, mutation_locks, virtual_destination, virtual_source,
        ArchiveWorkspace, ArchiveWorkspaces, Rebuild,
    };

    FileOperationManager::archive_checkpoint(op)?;
    let target = destination.ok_or("Missing destination")?;
    let target_archive = virtual_destination(&target)
        .map(|(archive, _)| std::fs::canonicalize(archive).map_err(|e| e.to_string()))
        .transpose()?;
    target_archive.as_deref().map_or(Ok(()), check_writable)?;
    if is_move {
        let mut archives = sources.iter().filter_map(|path| virtual_source(path));
        archives.try_for_each(|(archive, _)| check_writable(&archive))?;
    }
    if target_archive.as_ref().is_some_and(|archive| {
        sources
            .iter()
            // The archive itself, or a folder that holds it: its copy would contain an older self.
            .any(|source| {
                std::fs::canonicalize(source).is_ok_and(|source| archive.starts_with(&source))
            })
    }) {
        return Err("Cannot put an archive inside itself".into());
    }
    let locks = mutation_locks(
        target_archive.iter().cloned().chain(
            sources
                .iter()
                .filter_map(|p| virtual_source(p).map(|(archive, _)| archive)),
        ),
    )?;
    let _guards = locks
        .iter()
        .map(|lock| lock_for_operation(lock, op))
        .collect::<Result<Vec<_>, _>>()?;
    // A move rebuilds the archives it takes from.
    let views = if is_move {
        ViewUse::Moved
    } else {
        ViewUse::Copied
    };
    let mut workspaces = ArchiveWorkspaces::new(Durability::View, views);
    let real_target = workspaces.resolve_for_operation(&target, true, op)?;
    let mut real_sources = Vec::new();
    let mut left = Vec::new();
    // Nothing else of its archive is needed: neither a rebuild nor another item reads the view.
    let only = sources.len() == 1 && !is_move && target_archive.is_none();
    for source in &sources {
        FileOperationManager::archive_checkpoint(op)?;
        let real = if only {
            workspaces.resolve_only_source(source, op)?
        } else {
            workspaces.resolve_for_operation(source, false, op)?
        };
        left.extend(workspaces.left(&real));
        real_sources.push(real);
    }
    // A selected link is not in the view: only told, with those of the selected folders.
    let (links, items): (Vec<_>, Vec<_>) = sources
        .into_iter()
        .zip(real_sources)
        .partition(|(_, real)| workspaces.is_left(real));
    let (sources, real_sources): (Vec<_>, Vec<_>) = items.into_iter().unzip();
    op.lock().unwrap().follow_folders(&sources, &real_sources);
    op.lock().unwrap().set_archive_path_mappings(
        workspaces
            .0
            .values()
            .map(|workspace| (workspace.root().to_path_buf(), workspace.archive.clone()))
            .collect(),
    );
    op.lock()
        .unwrap()
        .set_archive_view_links(workspaces.3.clone());
    #[cfg(all(target_os = "windows", not(test)))]
    {
        op.lock().unwrap().set_archive_view_guards(
            workspaces
                .0
                .values()
                .map(|workspace| (workspace.root().to_path_buf(), workspace.view_guard()))
                .collect(),
        );
    }
    FileOperationManager::archive_checkpoint(op)?;
    let mapped_resolutions = resolutions
        .map(|resolutions| {
            resolutions
                .into_iter()
                .map(|(path, action)| {
                    workspaces
                        .resolve(Path::new(&path), false)
                        .map(|path| (path.to_string_lossy().into_owned(), action))
                })
                .collect::<Result<HashMap<_, _>, _>>()
        })
        .transpose()?;
    // What a file replaces is lost: not for content that may be damaged. Folders merge.
    let replaces = |(path, action): (&String, &ConflictAction)| {
        let path = Path::new(path);
        *action == ConflictAction::Replace && workspaces.unverified_at(path) && !path.is_dir()
    };
    if mapped_resolutions.iter().flatten().any(replaces) {
        return Err(crate::models::error::ArchiveUnverified.to_string());
    }
    let deferred_moves = is_move.then(|| {
        Arc::new(Mutex::new(
            crate::systems::archive_move_sources::ArchiveMoveSources::default(),
        ))
    });
    // A move rebuilds its sources once its files are published: refused now rather than then.
    let mut rebuild = Rebuild::counted();
    if is_move {
        rebuild
            .room
            .set_aside(
                workspaces
                    .0
                    .values()
                    .map(ArchiveWorkspace::rebuild_handles)
                    .sum(),
            )
            .map_err(|error| error.to_string())?;
    }
    let trash_entries = platform().trash_transfer_entries(&real_sources)?;
    // Until here only private views were written: a failure, a refused password
    // among them, left every source untouched.
    {
        let mut locked = op.lock().unwrap();
        locked.follow_in_views(&real_sources);
        for source in &sources {
            locked.item_started(source);
        }
    }
    {
        let mut locked = op.lock().unwrap();
        // Told at the end of the transfer, with what the user may skip meanwhile.
        locked.archived_left = left;
        locked.archive_unverified = workspaces.unverified();
        for (link, _) in links {
            locked.item_outcomes.insert(link, ItemOutcome::Skipped);
        }
    }
    if real_sources.is_empty() {
        // Only links were asked for, and none is copied: the totals are those of the view.
        let mut op = op.lock().unwrap();
        (op.total_files, op.processed_files) = (0, 0);
        (op.total_bytes, op.processed_bytes) = (0, 0);
        return Ok(());
    }
    let copied = FileOperationManager::perform_copy_real(
        op,
        real_sources.clone(),
        Some(real_target.clone()),
        false,
        mapped_resolutions,
        &trash_entries,
        deferred_moves.clone(),
    );
    op.lock().unwrap().left_out_of_views();
    copied?;
    FileOperationManager::archive_checkpoint(op)?;
    after_copy()?;
    let mut changed = HashSet::new();
    if let Some(archive) = &target_archive {
        let received = {
            let locked = op.lock().unwrap();
            // A folder that was there keeps what its archive says of it.
            let created: HashSet<_> = locked.created_dirs.iter().collect();
            let folders = locked.view_folders.iter();
            let folders = folders.filter(|(_, place)| created.contains(place));
            let items = folders.chain(&locked.copied_files);
            // Nothing was given for the archive to be written again.
            if !locked.leaves_out() || !locked.copied_files.is_empty() || !created.is_empty() {
                changed.insert(archive.clone());
            }
            items.cloned().collect::<Vec<_>>()
        };
        workspaces.received(archive, &received, is_move);
    }
    // Stage removals only for files that were actually copied. Skipped conflicts stay put.
    if is_move {
        let mut moves = deferred_moves.as_ref().unwrap().lock().unwrap();
        moves
            .verify_all(&mut || {
                FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other)
            })
            .map_err(|error| error.to_string())?;
        moves
            .remove_matching_observed(
                &|source| workspaces.display(source) != source,
                &mut || FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other),
                &mut |source, _identity| {
                    for (archive, workspace) in &workspaces.0 {
                        if source.starts_with(workspace.root()) {
                            #[cfg(all(target_os = "windows", not(test)))]
                            workspace.forget_removed(source, _identity)?;
                            changed.insert(archive.clone());
                        }
                    }
                    Ok(())
                },
            )
            .map_err(|error| error.to_string())?;
        drop(moves);
        deferred_moves
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .remove_directories_matching_observed(
                &|source| workspaces.display(source) != source,
                &mut || FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other),
                &mut |source, _, _identity| {
                    for (archive, workspace) in &workspaces.0 {
                        if source.starts_with(workspace.root()) {
                            #[cfg(all(target_os = "windows", not(test)))]
                            workspace.forget_removed(source, _identity)?;
                            changed.insert(archive.clone());
                        }
                    }
                    Ok(())
                },
            )
            .map_err(|error| error.to_string())?;
    }
    let moves = deferred_moves.as_ref().map(|moves| moves.lock().unwrap());
    if let Some(moves) = &moves {
        rebuild.outputs = moves
            .retained_outputs()
            .map_err(|error| error.to_string())?;
        rebuild.moves = Some(moves);
    }
    // The target is rebuilt with the folders it received: refused before any publication.
    if target_archive.is_some() {
        let received = op.lock().unwrap().created_dirs.len();
        rebuild
            .room
            .set_aside(received)
            .map_err(|error| error.to_string())?;
    }
    // Prepare every replacement before any original is moved. Stable order
    // keeps the destination first, with rollback across the complete group.
    let target_changed = target_archive
        .clone()
        .filter(|archive| changed.remove(archive));
    let mut remaining: Vec<_> = changed.into_iter().collect();
    remaining.sort();
    let received = target_changed.is_some();
    let ordered: Vec<_> = target_changed.into_iter().chain(remaining).collect();
    // Each archive written again counts its own members: the report is about the transfer.
    let (files, bytes) = {
        let op = op.lock().unwrap();
        let files = (op.processed_files, op.total_files);
        (files, (op.processed_bytes, op.total_bytes))
    };
    let published =
        crate::systems::archive_workspace::commit_group(&workspaces, &ordered, op, &rebuild)?;
    {
        let mut op = op.lock().unwrap();
        (op.processed_files, op.total_files) = files;
        (op.processed_bytes, op.total_bytes) = bytes;
    }
    let mut published = published.into_iter().next().filter(|_| received);
    if let Some(archive) = published.as_mut().filter(|_| is_move) {
        archive.hold();
    }
    drop(rebuild);
    drop(moves);
    if is_move {
        // Outside an archive, each copy tells by itself whether it is there.
        let published = std::cell::RefCell::new(published);
        let stands = || match &mut *published.borrow_mut() {
            Some(archive) => archive.stands(),
            None => Ok(target_archive.is_none()),
        };
        // Sources have remained held since copy, including during reconstruction.
        deferred_moves
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .remove_matching(
                &|source| workspaces.display(source) == source,
                &mut || FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other),
                &mut || stands(),
                &mut |source, destination, error| {
                    let place = destination.strip_prefix(&real_target);
                    let destination = target.join(place.unwrap_or(destination));
                    let item = (source, destination.as_path());
                    let there = &mut || match &target_archive {
                        Some(_) => stands().unwrap_or(true),
                        None => destination.symlink_metadata().is_ok(),
                    };
                    FileOperationManager::source_stays(op, &target, item, error, there)
                },
            )
            .map_err(|error| error.to_string())?;
        deferred_moves
            .as_ref()
            .unwrap()
            .lock()
            .unwrap()
            .remove_directories_matching(
                &|source| workspaces.display(source) == source,
                &mut || FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other),
                &mut |_, _| {},
            )
            .map_err(|error| error.to_string())?;
    }
    let mut locked = op.lock().unwrap();
    locked.views_published(&sources, &real_sources, &target);
    // These effects are not filesystem Undo entries: their paths may belong to a
    // temporary view. A copy into a real folder keeps what it wrote there, for Undo.
    locked.forget_archive_view_effects(target_archive.is_none() && !is_move);
    Ok(())
}

/// Removes the selected entries of archives, one archive after the other, and returns
/// the sources outside archives, or None when cancelled. Each archive rewritten records
/// its sources as done: a later refusal runs again for the others only.
pub(in crate::systems) fn remove_entries(
    op: &Arc<Mutex<FileOperation>>,
    sources: &[PathBuf],
) -> Result<Option<Vec<PathBuf>>, String> {
    let mut real_sources = Vec::new();
    // In path order, the same from one run to the next.
    let mut virtual_sources: BTreeMap<PathBuf, Vec<(PathBuf, String)>> = BTreeMap::new();
    for source in sources {
        match crate::utils::archive::resolve_virtual_path(source) {
            Some((archive, internal)) if !internal.is_empty() => {
                virtual_sources
                    .entry(archive)
                    .or_default()
                    .push((source.clone(), internal));
            }
            _ => real_sources.push(source.clone()),
        }
    }
    let cancel = op.lock().unwrap().cancel_flag.clone();
    for (archive, entries) in virtual_sources {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Ok(None);
        }
        remove_archive_entries(op, archive, &entries)?;
        let mut locked = op.lock().unwrap();
        for (source, _) in entries {
            locked.item_outcomes.insert(source, ItemOutcome::Completed);
        }
    }
    Ok(Some(real_sources))
}

fn remove_archive_entries(
    op: &Arc<Mutex<FileOperation>>,
    archive: PathBuf,
    entries: &[(PathBuf, String)],
) -> Result<(), String> {
    use crate::systems::archive_workspace::{
        check_writable, lock_for_operation, mutation_locks, ArchiveWorkspace,
    };
    let locks = mutation_locks([archive.clone()])?;
    let _lock = lock_for_operation(&locks[0], op)?;
    check_writable(&archive)?;
    FileOperationManager::archive_checkpoint(op)?;
    let workspace = ArchiveWorkspace::open_for_operation(archive, op, Durability::View)?;
    {
        let mut locked = op.lock().unwrap();
        locked.set_archive_path_mappings(vec![(
            workspace.root().to_path_buf(),
            workspace.archive.clone(),
        )]);
        // Opened, so unlocked: from here the archive may be rewritten.
        for (source, _) in entries {
            locked.item_started(source);
        }
    }
    let paths = entries.iter().map(|(_, internal)| workspace.path(internal));
    let paths = paths.collect::<Result<Vec<_>, _>>()?;
    FileOperationManager::archive_checkpoint(op)?;
    workspace
        .remove(&paths, &mut || {
            FileOperationManager::archive_checkpoint(op).map_err(std::io::Error::other)
        })
        .map_err(|e| e.to_string())?;
    workspace.commit(op)
}
