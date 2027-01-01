mod administered;
mod archived_links;
mod concurrency;
mod destinations;
mod directories;
mod emptied;
mod extracted;
mod links;
mod out_of_trash;
mod places;
mod planned;
mod renames;
mod whole_moves;
mod worker;

pub use concurrency::with_copy_workers_for_benchmark;
pub(super) use destinations::Destinations;

use self::archived_links::{Archived, ViewLinks};
use self::out_of_trash::OutOfTrash;
use self::places::{Batch, Folder, Places};
use super::archives::archive_operations;
use super::decisions::Decisions;
use super::failures::{Asked, Failure, Failures, Next, Refusal};
use super::{space, FileOperation, FileOperationManager, OpStatus, FILE_OPS_LOG_TARGET};
use crate::models::error::{ArchiveLimitFailure, FilesNotGiven};
use crate::models::ConflictAction;
use crate::platform::{follow_turbo_priority, platform, ProtectedChange, ThreadPriority};
use crate::systems::given_names::{on_disk, GivenNames, Reason};
use crate::systems::kept_handles::HandleRoom;
use crate::systems::transfer_naming::target_in;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

impl FileOperationManager {
    pub(super) fn record_created_copy_directory(
        operation: &Arc<Mutex<FileOperation>>,
        tree: &crate::systems::destination_tree::DestinationTree,
        path: &std::path::Path,
        _is_move: bool,
    ) {
        {
            let mappings = operation.lock().unwrap().archive_path_mappings.clone();
            if !mappings.is_empty() && !mappings.iter().any(|(root, _)| path.starts_with(root)) {
                crate::systems::archive_recovery::published(tree.path());
            }
        }
        #[cfg(all(target_os = "windows", not(test)))]
        if let Err(error) = tree
            .retained_directory(path)
            .and_then(|file| Self::capture_archive_creation(operation, path, &file, true))
        {
            operation.lock().unwrap().archive_cleanup_error = Some(error.to_string());
        }
        let identity = tree
            .directory_identity(path)
            .map_err(|error| {
                log::warn!(
                    target: FILE_OPS_LOG_TARGET,
                    "Copy/Move directory identity unavailable for {}: {error}",
                    path.display()
                )
            })
            .ok();
        let mut journal = operation.lock().unwrap();
        journal.created_dirs.push(path.to_path_buf());
        journal.item_directory_created(path);
        if let Some(identity) = identity {
            journal
                .copied_directory_identities
                .push((path.to_path_buf(), identity));
        }
    }

    #[cfg(all(target_os = "windows", not(test)))]
    fn capture_archive_creation(
        operation: &Arc<Mutex<FileOperation>>,
        path: &Path,
        file: &std::fs::File,
        directory: bool,
    ) -> std::io::Result<()> {
        let owners = operation.lock().unwrap().archive_owned_roots.clone();
        for (root, owner) in owners {
            if path.starts_with(root) {
                owner.adopt_created(path, file, directory)?;
            }
        }
        Ok(())
    }

    #[cfg(all(target_os = "windows", not(test)))]
    fn verify_archive_item(
        operation: &Arc<Mutex<FileOperation>>,
        path: &Path,
        file: &std::fs::File,
    ) -> std::io::Result<()> {
        let owners = operation.lock().unwrap().archive_owned_roots.clone();
        for (root, owner) in owners {
            if path.starts_with(root) {
                owner.verify(path, file)?;
            }
        }
        Ok(())
    }

    #[cfg(all(target_os = "windows", not(test)))]
    fn remove_archive_replacement(
        operation: &Arc<Mutex<FileOperation>>,
        path: &Path,
    ) -> std::io::Result<bool> {
        Self::archive_checkpoint(operation).map_err(std::io::Error::other)?;
        let owners = operation.lock().unwrap().archive_owned_roots.clone();
        for (root, owner) in owners {
            if path.starts_with(root) {
                owner.remove_replacement(path)?;
                return Ok(true);
            }
        }
        Ok(false)
    }

    #[doc(hidden)]
    pub fn perform_copy(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
        is_move: bool,
        resolutions: Option<HashMap<String, ConflictAction>>,
    ) -> Result<(), String> {
        crate::systems::archive_recovery::scope(|| {
            Self::perform_copy_scoped(op, sources, destination, is_move, resolutions)
        })
    }
    fn perform_copy_scoped(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
        is_move: bool,
        resolutions: Option<HashMap<String, ConflictAction>>,
    ) -> Result<(), String> {
        let (sources, missing) = Self::find_again(op, sources)?;
        let archives = archive_operations();
        let portable = destination
            .as_ref()
            .is_some_and(|target| super::portable::reaches(&sources, target));
        if portable
            && (sources.iter().any(|path| archives.virtual_source(path))
                || destination
                    .as_ref()
                    .is_some_and(|path| archives.virtual_destination(path)))
        {
            return Err(crate::models::error::PORTABLE_ARCHIVE_TRANSFER.into());
        }
        let trash_entries = platform().trash_transfer_entries(&sources)?;
        let into_archive = destination
            .as_ref()
            .is_some_and(|path| archives.virtual_destination(path));
        let virtual_effects =
            into_archive || sources.iter().any(|path| archives.virtual_source(path)) || portable;
        let result = Self::perform_copy_real(
            op,
            sources,
            destination,
            is_move,
            resolutions,
            &trash_entries,
            None,
        )
        .and_then(|()| {
            let mut operation = op.lock().unwrap();
            operation.not_found_again(&missing);
            operation.without_left_out()
        });
        // An archive keeps its own account of its folders. A move from one, or from a phone,
        // may have removed the source of an empty folder.
        if let Err(error) = &result {
            if !into_archive && !(is_move && virtual_effects) && !FilesNotGiven::reported_by(error)
            {
                Self::remove_emptied_directories(op);
            }
        }
        let mut metadata_errors = Vec::new();
        if is_move {
            // Also finalize fully moved entries after a later cancellation/error.
            for entry in &trash_entries {
                match platform().detach_trash_metadata(entry) {
                    Ok(Some(metadata)) if virtual_effects => {
                        // Archive transfers have no filesystem Undo, but cleanup
                        // still requires the actual detached object's proof/hash.
                        if let Err(error) =
                            crate::systems::file_copy::remove_verified_output_identity(
                                &metadata.backup,
                                &metadata.hash,
                                metadata.identity.snapshot(),
                            )
                        {
                            metadata_errors.push(error.to_string());
                        }
                    }
                    Ok(Some(metadata)) => {
                        let mut locked = op.lock().unwrap();
                        locked.trash_metadata_backups.push(metadata.backup.clone());
                        locked
                            .moved_file_identities
                            .push((metadata.backup.clone(), metadata.identity));
                        locked
                            .copied_file_hashes
                            .push((metadata.backup.clone(), metadata.hash));
                        locked.moved_files.push((metadata.source, metadata.backup));
                    }
                    Ok(None) => {}
                    Err(error) => metadata_errors.push(error),
                }
            }
        }
        if metadata_errors.is_empty() {
            return result;
        }
        let metadata_errors = metadata_errors.join("; ");
        match result {
            // The interface reads the list of what was left out, which stays as it is.
            Err(left) if FilesNotGiven::reported_by(&left) => {
                log::warn!("Trash metadata left: {metadata_errors}");
                Err(left)
            }
            result => Err(format!(
                "{}; trash metadata: {metadata_errors}",
                result.err().unwrap_or_default(),
            )),
        }
    }
    /// Copy already resolved native paths without dispatching to archives again.
    /// The caller retains the temporary views and, for moves, defers removal
    /// until the rebuilt archives have been published.
    pub fn perform_copy_real(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
        is_move: bool,
        resolutions: Option<HashMap<String, ConflictAction>>,
        trash_entries: &[crate::platform::TrashTransferEntry],
        deferred_moves: Option<
            Arc<Mutex<crate::systems::archive_move_sources::ArchiveMoveSources>>,
        >,
    ) -> Result<(), String> {
        Self::transfer_items(
            op,
            sources,
            destination,
            is_move,
            resolutions,
            trash_entries,
            deferred_moves,
            None,
        )
    }

    /// `opened` holds the folders a whole rename could not move, which go item by item,
    /// and the names already given.
    #[allow(clippy::too_many_arguments)]
    fn transfer_items(
        op: &Arc<Mutex<FileOperation>>,
        sources: Vec<PathBuf>,
        destination: Option<PathBuf>,
        is_move: bool,
        resolutions: Option<HashMap<String, ConflictAction>>,
        trash_entries: &[crate::platform::TrashTransferEntry],
        deferred_moves: Option<
            Arc<Mutex<crate::systems::archive_move_sources::ArchiveMoveSources>>,
        >,
        opened: Option<(&whole_moves::Opened, GivenNames)>,
    ) -> Result<(), String> {
        // The first entry wins when a path is listed twice, as a linear search did.
        let originals: std::collections::HashMap<&Path, &Path> = trash_entries
            .iter()
            .rev()
            .map(|entry| (entry.path.as_path(), entry.original_path.as_path()))
            .collect();
        let source_name = |source: &Path| -> Result<std::ffi::OsString, String> {
            originals
                .get(source)
                .copied()
                .unwrap_or(source)
                .file_name()
                .map(|name| name.to_os_string())
                .ok_or("Invalid source name".into())
        };
        let archives = archive_operations();
        if sources.iter().any(|p| archives.virtual_source(p))
            || destination
                .as_ref()
                .is_some_and(|p| archives.virtual_destination(p))
        {
            return archives.transfer(op, sources, destination, is_move, resolutions);
        }
        if let Some(target) = destination
            .as_ref()
            .filter(|target| super::portable::reaches(&sources, target))
        {
            return super::portable::transfer(
                op,
                sources,
                target,
                is_move,
                resolutions,
                trash_entries,
            );
        }
        if op.lock().unwrap().cancel_flag.load(Ordering::Relaxed) {
            return Ok(());
        }
        let target_dir = destination.ok_or("No destination provided for copy/move".to_string())?;

        // What an archive transfer keeps open is bounded; a plain copy is never refused for it.
        let room = Arc::new(if op.lock().unwrap().archive_path_mappings.is_empty() {
            HandleRoom::unbounded()
        } else {
            HandleRoom::counted()
        });
        let destination_tree = Arc::new(
            crate::systems::destination_tree::DestinationTree::counted_in(
                &target_dir,
                room.clone(),
            )
            .map_err(|e| format!("Cannot hold destination {:?}: {e}", target_dir))?,
        );
        let target_dir = destination_tree.path().to_path_buf();
        let failures = {
            let locked = op.lock().unwrap();
            let mut views = locked.archive_path_mappings.iter();
            let asked = if views.any(|(root, _)| target_dir.starts_with(root)) {
                Asked::Items
            } else if deferred_moves.is_some() {
                Asked::Room
            } else {
                Asked::All
            };
            drop(locked);
            Failures::new(op, &target_dir, Some(destination_tree.directory()), asked)
        };
        let left_before = op.lock().unwrap().left_out.files.len();
        #[cfg(all(target_os = "windows", not(test)))]
        let archive_budget =
            (!op.lock().unwrap().archive_owned_roots.is_empty()).then(|| archives.view_budget());
        #[cfg(all(target_os = "windows", not(test)))]
        if let Some(budget) = &archive_budget {
            budget
                .check_entry_count(sources.len())
                .map_err(|e| e.to_string())?;
        }
        // The time the user takes to answer is not that of the views.
        let decide = |failure: Failure<'_>| {
            #[cfg(all(target_os = "windows", not(test)))]
            let since = std::time::Instant::now();
            let next = failures.decide(failure, &|| false);
            #[cfg(all(target_os = "windows", not(test)))]
            if let Some(budget) = &archive_budget {
                budget.exclude_wait(since.elapsed());
            }
            next
        };
        let mut selected_sources = Vec::with_capacity(sources.len());
        let mut canonical_sources = Vec::with_capacity(sources.len());
        let mut source_paths = crate::systems::source_path_set::SourcePathSet::default();
        let selection_started = std::time::Instant::now();
        let mut selection_parents =
            crate::systems::source_selection::SelectionParents::counted_in(room.clone());
        // Counted in the plan, which goes on without them.
        let mut left_out = 0;
        for source in &sources {
            Self::archive_checkpoint(op)?;
            let selected = loop {
                let error = match crate::systems::source_selection::SelectedEntry::select_in(
                    source,
                    &mut selection_parents,
                ) {
                    Ok(selected) => break Some(selected),
                    Err(error) => error,
                };
                let message = format!("Cannot select source {:?}: {error}", source);
                let failure = Failure {
                    step: planned::step(op),
                    source,
                    destination: &Self::planned_root(
                        op,
                        &target_dir,
                        source,
                        &source_name(source)?,
                    ),
                    reading: true,
                    size: 0,
                    others: sources.len() > 1,
                    refusal: Refusal::new(error, message),
                    change: None,
                };
                if decide(failure)? == Next::LeftOut {
                    break None;
                }
            };
            let Some(selected) = selected else {
                left_out += 1;
                continue;
            };
            let planned = opened.as_ref().and_then(|(folders, _)| folders.get(source));
            if let Some((expected, _)) = planned {
                if selected.directory_identity().ok() != Some(*expected) {
                    return Err(
                        crate::models::error::SourceSelectionFailure::changed(source).to_string(),
                    );
                }
            }
            let canonical = selected.resolved_path();
            if canonical == target_dir || target_dir.starts_with(&canonical) {
                return Err(format!(
                    "Destination {:?} {} {:?}",
                    target_dir,
                    crate::models::error::DESTINATION_INSIDE_SOURCE,
                    canonical
                ));
            }
            if !source_paths.insert(canonical.clone()) {
                return Err(format!(
                    "{}: {:?}",
                    crate::models::error::OVERLAPPING_SOURCES,
                    source
                ));
            }
            canonical_sources.push(canonical);
            selected_sources.push(selected);
        }

        log::info!(target: "oxyde::copy_timing",
            "copy_source_selection op={} selected_roots={} wall_s={:.6}",
            op.lock().unwrap().id, sources.len(), selection_started.elapsed().as_secs_f64());

        let mut total_bytes = 0;
        let mut total_files = left_out;

        // Build the conflict-aware plan before changing any source.
        if selected_sources.is_empty() {
            op.lock().unwrap().total_files = total_files;
            return Ok(());
        }

        // 2. Calculate size and build file list with resolution checks
        let mut planned = planned::Planned::default();
        let mut directory_sources = HashMap::new();
        let mut whole_folders = Vec::new();
        let rules = crate::platform::platform()
            .file_name_rules(destination_tree.directory())
            .map_err(|error| error.to_string())?;
        // Folders of one name selected in several places merge into one destination.
        let mut shared_names = HashMap::new();
        for folder in selected_sources.iter().filter(|source| source.is_dir()) {
            let name = rules.key(&source_name(folder.path())?);
            *shared_names.entry(name).or_insert(0) += 1;
        }
        let archive_destination = op
            .lock()
            .unwrap()
            .archive_path_mappings
            .iter()
            .any(|(root, _)| target_dir.starts_with(root));
        let mut source_directories =
            crate::systems::source_directories::SourceDirectories::counted_in(room.clone());
        let (names, folders, decisions) = {
            let locked = op.lock().unwrap();
            let names = opened.as_ref().map(|(_, names)| names.clone());
            let names = names.unwrap_or_else(|| GivenNames::new(&locked.copy_name_suffix, rules));
            let decisions = Decisions::new(resolutions.as_ref(), locked.retried());
            (names, locked.folders.clone(), decisions)
        };
        let settles = |path: &Path| failures.asks() || names.gave(path);
        let places = Destinations::new(&target_dir, &settles).map_err(|error| error.to_string())?;
        let mut roots = Vec::with_capacity(sources.len());
        for source in &sources {
            let destination = Self::planned_root(op, &target_dir, source, &source_name(source)?);
            roots.push((source.clone(), destination));
        }
        let batch = Batch::new(op, &names, &decisions, places, roots);

        let view_links = ViewLinks::new(op, &target_dir, deferred_moves.is_some());
        let drag_out = op.lock().unwrap().for_drag;
        let modes = op.lock().unwrap().extracted_modes.clone();
        let traversal_started = std::time::Instant::now();
        for (selected, canonical_src) in selected_sources.iter().zip(&canonical_sources) {
            let first_planned = planned.len();
            let mut left_below = 0;
            let mut skipped = false;
            Self::archive_checkpoint(op)?;
            let src = selected.path();
            let folder = folders
                .get(src)
                .filter(|folder| !folder.as_os_str().is_empty());
            let mut dest_root = Self::planned_root(op, &target_dir, src, &source_name(src)?);
            let dest_folder = dest_root.parent().unwrap_or(&target_dir).to_path_buf();
            // What a link may lead to stays within what is received: the folder of a drag
            // out that takes the item is not part of it.
            let links_within = if drag_out { &dest_folder } else { &target_dir };
            let self_transfer = crate::systems::transfer_naming::same_entry(src, &dest_root)
                || dest_root == src
                || (dest_root.exists()
                    && std::fs::canonicalize(&dest_root)
                        .is_ok_and(|destination| destination == *canonical_src));
            if self_transfer && is_move {
                op.lock().unwrap().item_skipped(src);
                continue;
            }
            let planned_before = opened.as_ref().and_then(|(folders, _)| folders.get(src));
            if let Some((_, destination)) = planned_before {
                dest_root = destination.clone();
            } else if self_transfer {
                dest_root = names
                    .give(
                        &dest_root,
                        selected.is_dir(),
                        Reason::BesideSource,
                        &mut on_disk,
                    )
                    .map_err(|error| error.to_string())?;
            }
            if let Some(folder) = folder.filter(|_| is_move || deferred_moves.is_some()) {
                for (path, moved) in super::retry::moved_folders(src, &dest_root, folder) {
                    crate::systems::source_selection::SelectedEntry::select_in(
                        &path,
                        &mut selection_parents,
                    )
                    .and_then(|entry| entry.capture_directory(&moved, &mut source_directories))
                    .map_err(|error| {
                        format!("Cannot prepare source directory {path:?} for move: {error}")
                    })?;
                }
            }
            let named = names.gave(&dest_root);
            let mut places = Places::new(&batch, src, source_name(src)?, dest_root, named);
            // As Explorer and Nautilus, a folder is renamed whole when its name is free on
            // the same volume; a merge, another volume, the trash or an archive keep the
            // item-by-item path.
            let renames = is_move
                && selected.is_dir()
                && planned_before.is_none()
                && trash_entries.is_empty()
                && deferred_moves.is_none()
                && !archive_destination
                && op.lock().unwrap().archive_path_mappings.is_empty()
                && (folder.is_none() || dest_folder.is_dir())
                && matches!(places.folder(src)?, Folder::Goes(_));
            let shared = shared_names.get(&rules.key(&source_name(src)?)) > Some(&1);
            if renames
                && places.whole(shared)
                && places
                    .destination()
                    .symlink_metadata()
                    .is_err_and(|error| error.kind() == std::io::ErrorKind::NotFound)
                && selected
                    .renames_into(destination_tree.directory())
                    .unwrap_or(false)
            {
                let destination = places.destination().to_path_buf();
                total_files += 1;
                op.lock()
                    .unwrap()
                    .item_plan(src, destination.clone(), 1, false, false);
                let identity = selected
                    .directory_identity()
                    .map_err(|error| format!("Cannot hold source {:?}: {error}", src))?;
                whole_folders.push(whole_moves::WholeFolder {
                    source: src.to_path_buf(),
                    identity,
                    destination,
                });
                continue;
            }
            #[cfg(all(target_os = "windows", not(test)))]
            let archive_roots: Vec<PathBuf> = op
                .lock()
                .unwrap()
                .archive_owned_roots
                .iter()
                .map(|(root, _)| root.clone())
                .collect();
            let mut walker =
                crate::systems::source_selection::SourceWalk::new(selected.clone()).naming_unread();
            let examined = op.lock().unwrap().examined.clone();
            loop {
                #[cfg(all(target_os = "windows", not(test)))]
                if let Some(budget) = &archive_budget {
                    let (remaining, limit) = budget.remaining_entries();
                    walker.bound_pending(remaining, limit);
                }
                let read = walker.next(&mut || {
                    #[cfg(all(target_os = "windows", not(test)))]
                    if let Some(budget) = &archive_budget {
                        return budget.checkpoint(&mut || {
                            Self::archive_checkpoint(op).map_err(std::io::Error::other)
                        });
                    }
                    Self::archive_checkpoint(op).map_err(std::io::Error::other)
                });
                let entry = match read {
                    Ok(Some(entry)) => entry,
                    Ok(None) => break,
                    Err(error) => {
                        // A limit of the archive is not about the folder being listed.
                        let limit = ArchiveLimitFailure::from_message(&error.to_string());
                        let unread = walker.unread().filter(|_| limit.is_none());
                        let Some((path, listed)) = unread else {
                            return Err(format!("Cannot enumerate source {:?}: {error}", src));
                        };
                        let message = format!("Cannot enumerate source {path:?}: {error}");
                        let dest_path = places.of(path)?;
                        let failure = Failure {
                            step: planned::step(op),
                            source: path,
                            destination: &dest_path,
                            reading: true,
                            size: 0,
                            others: path != src || sources.len() > 1,
                            refusal: Refusal::new(error, message),
                            change: None,
                        };
                        if decide(failure)? == Next::Again {
                            walker.again();
                            continue;
                        }
                        if listed {
                            planned.directories.pop();
                            directory_sources.remove(&dest_path);
                            source_directories.forget(path);
                        }
                        left_below += 1;
                        continue;
                    }
                };
                examined.fetch_add(1, Ordering::Relaxed);
                // Only archive workspace items have an owner to check: other
                // entries are not opened at planning.
                #[cfg(all(target_os = "windows", not(test)))]
                if archive_roots
                    .iter()
                    .any(|root| entry.resolved_path().starts_with(root))
                {
                    let (_parents, file) = entry.open_archive().map_err(|e| e.to_string())?;
                    Self::verify_archive_item(op, &entry.resolved_path(), &file)
                        .map_err(|e| e.to_string())?;
                }
                #[cfg(all(target_os = "windows", not(test)))]
                if let Some(budget) = &archive_budget {
                    let name = places
                        .of(entry.path())?
                        .strip_prefix(&target_dir)
                        .map_err(|e| e.to_string())?
                        .to_string_lossy()
                        .replace('\\', "/");
                    budget.entry(&name, entry.size())?;
                }
                if archive_destination {
                    let place = places.of(entry.path())?;
                    if let Some(mut refused) = archives.refused_name(&place) {
                        refused.path = entry.path().to_string_lossy().into_owned();
                        loop {
                            let failure = Failure {
                                step: planned::step(op),
                                source: entry.path(),
                                destination: &place,
                                reading: true,
                                size: 0,
                                others: entry.path() != src || sources.len() > 1,
                                refusal: Refusal::new(
                                    std::io::Error::other(refused.clone()),
                                    refused.to_string(),
                                ),
                                change: None,
                            };
                            // Another try would read the same name: only leaving it goes on.
                            if decide(failure)? == Next::LeftOut {
                                break;
                            }
                        }
                        left_below += 1;
                        if entry.is_dir() {
                            walker.skip_current_dir();
                        }
                        continue;
                    }
                }
                if entry.is_dir() {
                    let dest_path = match places.folder(entry.path())? {
                        Folder::Goes(place) => place,
                        Folder::Opened(place) => {
                            skipped = true;
                            planned
                                .directories
                                .push((entry.path().to_path_buf(), place));
                            continue;
                        }
                        Folder::Left => {
                            skipped = true;
                            walker.skip_current_dir();
                            continue;
                        }
                    };
                    let mut held = !is_move && deferred_moves.is_none();
                    while !held {
                        let captured = entry.capture_directory(&dest_path, &mut source_directories);
                        let Err(error) = captured else {
                            held = true;
                            continue;
                        };
                        let message = format!(
                            "Cannot prepare source directory {:?} for move: {error}",
                            entry.path()
                        );
                        let failure = Failure {
                            step: planned::step(op),
                            source: entry.path(),
                            destination: &dest_path,
                            reading: true,
                            size: 0,
                            others: entry.path() != src || sources.len() > 1,
                            refusal: Refusal::new(error, message),
                            change: None,
                        };
                        if decide(failure)? == Next::LeftOut {
                            break;
                        }
                    }
                    if !held {
                        left_below += 1;
                        walker.skip_current_dir();
                        continue;
                    }
                    match entry.directory_attributes() {
                        Ok(mut attributes) => {
                            attributes.mode = modes.get(entry.path()).copied();
                            directory_sources.insert(dest_path.clone(), attributes);
                        }
                        Err(error) => log::warn!(
                            target: FILE_OPS_LOG_TARGET,
                            "Source directory attributes unavailable for {}: {error}",
                            entry.path().display()
                        ),
                    }
                    planned
                        .directories
                        .push((entry.path().to_path_buf(), dest_path));
                    continue;
                }
                if let Some(link) = entry.link() {
                    let archived = deferred_moves.is_some() || archive_destination;
                    if link.goes_quietly(&sources) {
                        if is_move && !archived && !decisions.skips(entry.path()) {
                            total_files += 1;
                            let dest_path = places.of(entry.path())?;
                            planned.quiet.push((link.clone(), dest_path, false));
                        } else {
                            skipped |= entry.path() == src;
                        }
                        continue;
                    }
                }
                if view_links.concern(&entry) {
                    // Asked about its name, the user left it: nothing is told of it.
                    if decisions.skips(entry.path()) {
                        skipped = true;
                        continue;
                    }
                    let place = places.of(entry.path())?;
                    let place = place.strip_prefix(links_within).unwrap_or(&place);
                    match view_links
                        .find(&entry, place)
                        .map_err(|error| error.to_string())?
                    {
                        Archived::Ordinary => {}
                        Archived::Left(cause) => {
                            // In a move, a folder that keeps one of its links stays too.
                            skipped |= entry.path() == src || deferred_moves.is_some();
                            let name = place.to_string_lossy().replace('\\', "/");
                            op.lock().unwrap().archived_left.push((name, cause));
                            continue;
                        }
                        Archived::Link(found) => {
                            let Some((place, replaces)) = places.item(entry.path())? else {
                                skipped = true;
                                continue;
                            };
                            total_files += 1;
                            planned.archived.push(found.to(place, replaces));
                            continue;
                        }
                    }
                }
                if let Some(link) = entry.link() {
                    let Some((dest_path, replace_existing)) = places.item(entry.path())? else {
                        skipped = true;
                        continue;
                    };
                    total_files += 1;
                    planned
                        .links
                        .push((link.clone(), dest_path, replace_existing));
                    continue;
                }
                let Some((dest_path, replace_existing)) = places.item(entry.path())? else {
                    skipped = true;
                    continue;
                };
                let file = entry.into_file().map_err(|error| error.to_string())?;
                total_bytes += file.size;
                total_files += 1;
                planned.files.push((file, dest_path, replace_existing));
            }
            total_files += left_below;
            op.lock().unwrap().item_plan(
                src,
                places.destination().to_path_buf(),
                planned.len() - first_planned + left_below,
                skipped,
                is_move && selected.is_dir(),
            );
        }

        Self::archive_checkpoint(op)?;
        // No folder of the destination stays open while it changes.
        let mounted = batch.mounted();

        // All that the transfer will keep open, set aside before it creates anything.
        let kept_files = if deferred_moves.is_some() {
            2 * (planned.files.len() + planned.archived.len())
        } else {
            0
        };
        room.set_aside(planned.directories.len() + kept_files)
            .map_err(|error| error.to_string())?;
        #[cfg(all(target_os = "windows", not(test)))]
        {
            let owners = op.lock().unwrap().archive_owned_roots.clone();
            for (_, owner) in owners
                .iter()
                .filter(|(root, _)| target_dir.starts_with(root))
            {
                owner
                    .set_aside(planned.len())
                    .map_err(|error| error.to_string())?;
            }
        }

        log::info!(target: "oxyde::copy_timing",
            "copy_plan_traversal op={} files={} directories={} wall_s={:.6}",
            op.lock().unwrap().id, total_files, planned.directories.len(), traversal_started.elapsed().as_secs_f64());

        {
            let mut locked = op.lock().unwrap();
            locked.total_bytes = total_bytes;
            locked.total_files = total_files;
            // A move reads its sources back too, before removing them; archive moves
            // verify theirs once compressed.
            let sources_read = is_move && deferred_moves.is_none();
            locked.verification_total = total_bytes * if sources_read { 2 } else { 1 };
            locked.copy_stages.reset();
            locked.status = if locked.pause_flag.load(Ordering::Relaxed) {
                OpStatus::Paused
            } else {
                OpStatus::Running
            };
        }

        let target = space::Target {
            op,
            folder: &target_dir,
            mounted,
            // What an administrator brings there is always copied.
            is_move: is_move
                && !failures.closed(ProtectedChange::AddFile {
                    folder: &target_dir,
                }),
        };
        target.make_room(total_bytes, || {
            let files = planned.files.iter();
            files.map(|(file, destination, replaces)| space::Incoming {
                source: file.resolved_path(),
                volume: Some(file.volume()),
                size: file.size,
                destination,
                replaces: *replaces,
            })
        })?;

        // 3. Perform Copy (for remaining or non-move ops)
        let processed_bytes_atomic = Arc::new(AtomicU64::new(0));
        let processed_files_atomic = Arc::new(AtomicUsize::new(0));

        let mut last_processed_bytes = 0;
        let mut last_emit = std::time::Instant::now();
        let mut speed_samples: std::collections::VecDeque<u64> =
            std::collections::VecDeque::with_capacity(4);

        // Cache flags to avoid locking in tight loops
        let (cancel_flag, pause_flag, turbo_flag, copy_stages) = {
            let locked = op.lock().unwrap();
            (
                locked.cancel_flag.clone(),
                locked.pause_flag.clone(),
                locked.turbo_flag.clone(),
                locked.copy_stages.clone(),
            )
        };

        follow_turbo_priority(turbo_flag.load(Ordering::Relaxed), ThreadPriority::Normal);

        // Windows renames no folder one of its own handles keeps from being deleted. The
        // identity taken from that handle still proves the folder when it is renamed.
        #[cfg(target_os = "windows")]
        if !whole_folders.is_empty() {
            let whole: std::collections::HashSet<&Path> = whole_folders
                .iter()
                .map(|folder| folder.source.as_path())
                .collect();
            selected_sources.retain(|selected| !whole.contains(selected.path()));
        }
        let opened = Self::move_whole_directories(
            op,
            &mut whole_folders,
            &names,
            &failures,
            &processed_files_atomic,
        )?;
        if !opened.is_empty() {
            let folders = whole_folders
                .iter()
                .filter(|folder| opened.contains_key(&folder.source))
                .map(|folder| folder.source.clone())
                .collect::<Vec<_>>();
            total_files -= folders.len();
            {
                // It counts its own items, or none when it can select no folder.
                let mut locked = op.lock().unwrap();
                locked.total_bytes = 0;
                locked.verification_total = 0;
                locked.total_files = 0;
                locked.processed_files = 0;
            }
            Self::transfer_items(
                op,
                folders,
                Some(target_dir.clone()),
                is_move,
                resolutions,
                trash_entries,
                None,
                Some((&opened, names.clone())),
            )?;
            // It planned and counted those folders alone.
            let mut locked = op.lock().unwrap();
            processed_bytes_atomic.fetch_add(locked.total_bytes, Ordering::Relaxed);
            processed_files_atomic.fetch_add(locked.processed_files, Ordering::Relaxed);
            locked.total_bytes += total_bytes;
            locked.total_files += total_files;
            locked.verification_total += total_bytes * 2;
        }
        drop(whole_folders);
        Self::create_directories(
            op,
            &destination_tree,
            &mut planned,
            &names,
            (&mut source_directories, &mut directory_sources),
            &failures,
            is_move,
        )?;
        if archive_destination {
            op.lock().unwrap().view_folders = planned.directories.clone();
        }
        let bin = OutOfTrash::new(if is_move { trash_entries } else { &[] });
        Self::transfer_links(
            op,
            &destination_tree,
            planned.links,
            &names,
            &failures,
            &processed_files_atomic,
            (is_move, &bin),
        )?;
        // Only what a move finds on another volume is copied.
        let files_to_process = if is_move {
            Self::rename_files(
                op,
                &destination_tree,
                planned.files,
                &names,
                &failures,
                (&processed_bytes_atomic, &processed_files_atomic),
                (&copy_stages, &bin),
            )?
        } else {
            planned.files
        };
        // Alone, and first: an administrator is asked for once.
        let durability = {
            let locked = op.lock().unwrap();
            let items =
                files_to_process.len() + locked.created_dirs.len() + locked.created_links.len();
            Arc::new(crate::systems::copy_durability::Pending::for_items(items))
        };
        let files_to_process = Self::copy_closed_files(
            administered::Inputs {
                op,
                tree: &destination_tree,
                names: &names,
                failures: &failures,
                attributes: &directory_sources,
                processed: (&processed_bytes_atomic, &processed_files_atomic),
                stages: &copy_stages,
                durability: &durability,
                is_move,
            },
            files_to_process,
        )?;
        let num_tasks = files_to_process.len();
        let files_to_process_arc = Arc::new(files_to_process);
        let current_index = Arc::new(AtomicUsize::new(0));

        let storage = if num_tasks > 1 {
            let sources = files_to_process_arc
                .iter()
                .map(|(selected, _, _)| (Some(selected.volume()), selected.path()));
            let volume = platform().file_identity(destination_tree.directory()).ok();
            let target = (volume.map(|it| it.volume()), target_dir.as_path());
            concurrency::storage(std::iter::once(target).chain(sources))
        } else {
            concurrency::Storage::Solid
        };
        let concurrency = concurrency::copy_workers(num_tasks, total_bytes, storage);

        log::info!(target: "oxyde::copy_timing",
            "copy_plan op={} copying_files={} total_bytes={} workers_available={} storage={:?} turbo={} normal_workers=1",
            op.lock().unwrap().id, num_tasks, total_bytes, concurrency, storage,
            turbo_flag.load(Ordering::Relaxed));

        let mut handles = Vec::with_capacity(concurrency);
        let recovery_target = {
            let mappings = op.lock().unwrap().archive_path_mappings.clone();
            (!mappings.is_empty()
                && !mappings
                    .iter()
                    .any(|(root, _)| target_dir.starts_with(root)))
            .then(|| target_dir.clone())
        };

        let error_captured = Arc::new(Mutex::new(None));

        // Never sent on: it disconnects when the last worker ends, even by a panic.
        let (working, ended) = std::sync::mpsc::channel::<()>();
        let idle = Arc::new(super::idle_workers::IdleWorkers::default());

        for thread_idx in 0..concurrency {
            let working = working.clone();
            let durability = durability.clone();
            let files = files_to_process_arc.clone();
            let names = names.clone();
            let processed_bytes = processed_bytes_atomic.clone();
            let processed_files = processed_files_atomic.clone();
            let cancel = cancel_flag.clone();
            let pause = pause_flag.clone();
            let turbo = turbo_flag.clone();
            let idx = current_index.clone();
            let idle = idle.clone();
            let error_share = error_captured.clone();
            let operation = op.clone();
            let destination_tree = destination_tree.clone();
            let deferred_moves = deferred_moves.clone();
            let recovery_context = crate::systems::archive_recovery::context();
            let recovery_target = recovery_target.clone();
            let failure = error_captured.clone();
            let copy_stages = copy_stages.clone();
            let failures = failures.clone();

            let handle = std::thread::spawn(move || {
                let _working = working;
                crate::systems::archive_recovery::with_context(recovery_context, || {
                    Self::run_copy_worker(worker::CopyWorkerInputs {
                        thread_idx,
                        num_tasks,
                        is_move,
                        files,
                        names,
                        processed_bytes,
                        processed_files,
                        cancel,
                        pause,
                        turbo,
                        idx,
                        idle,
                        error_share,
                        operation,
                        destination_tree,
                        deferred_moves,
                        recovery_target,
                        copy_stages,
                        durability,
                        failures,
                    })
                    .inspect_err(|error| {
                        failure.lock().unwrap().get_or_insert_with(|| error.clone());
                    })
                })
            });
            handles.push(handle);
        }

        // Emit progress every 500 ms, but notice the end at once.
        drop(working);
        while ended.recv_timeout(std::time::Duration::from_millis(20))
            == Err(std::sync::mpsc::RecvTimeoutError::Timeout)
        {
            if let Err(error) = durability.flush_aged() {
                let message = format!("Cannot write the copies to their device: {error}");
                error_captured.lock().unwrap().get_or_insert(message);
            }
            if cancel_flag.load(Ordering::Relaxed) || error_captured.lock().unwrap().is_some() {
                break;
            }
            if last_emit.elapsed() < std::time::Duration::from_millis(500) {
                continue;
            }
            Self::emit_progress(
                op,
                &processed_bytes_atomic,
                &processed_files_atomic,
                &mut last_processed_bytes,
                &mut last_emit,
                &mut speed_samples,
            );
        }

        // Wait for all threads
        let mut worker_error = None;
        for handle in handles {
            match handle.join() {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    worker_error.get_or_insert(error);
                }
                Err(_) => {
                    worker_error.get_or_insert("Copy worker panicked".to_string());
                }
            }
        }

        // Files kept before a stop stay: Windows owes them only the flush of the device's
        // cache. Linux writes them back within seconds, without holding up the stop.
        #[cfg(target_os = "windows")]
        if let Err(error) = durability.flush() {
            let message = format!("Cannot write the copies to their device: {error}");
            error_captured.lock().unwrap().get_or_insert(message);
        }

        // Check if any error was captured
        if let Some(e) = error_captured.lock().unwrap().clone() {
            if e == crate::models::error::PORTABLE_DEVICE_GONE {
                let files = files_to_process_arc
                    .iter()
                    .map(|(source, destination, _)| (source.path(), destination.as_path()));
                op.lock().unwrap().device_left(files, &target_dir);
            }
            return Err(e);
        }
        if let Some(error) = worker_error {
            return Err(error);
        }
        if cancel_flag.load(Ordering::Relaxed) {
            return Err("Operation cancelled".to_string());
        }
        Self::transfer_archived_links(
            op,
            &destination_tree,
            planned.archived,
            &names,
            deferred_moves.as_deref(),
            &failures,
            &processed_files_atomic,
        )?;
        Self::transfer_links(
            op,
            &destination_tree,
            planned.quiet,
            &names,
            &failures,
            &processed_files_atomic,
            (is_move, &bin),
        )?;
        Self::restore_created_directories(op, &destination_tree, &directory_sources, &failures);
        {
            let _writing = copy_stages.enter(crate::systems::copy_stages::CopyStage::Writing);
            // A move flushed its files before their folders took their attributes, and the
            // source folders that still hold them are about to go.
            #[cfg(target_os = "linux")]
            if is_move && deferred_moves.is_none() {
                let created = op.lock().unwrap().created_dirs.clone();
                destination_tree
                    .record_folders(&created, &durability)
                    .map_err(|error| format!("Cannot hold a created folder: {error}"))?;
            }
            durability
                .flush_in(|flush| destination_tree.each_folder(flush))
                .map_err(|error| format!("Cannot write the copies to their device: {error}"))?;
        }

        // Release planned source directory pins before bottom-up cleanup. Deferred
        // archive sources retain only the ancestors of their still-held files.
        drop(files_to_process_arc);
        drop(selected_sources);
        drop(selection_parents);

        // Final update to ensure 100% progress is shown before completion
        {
            let mut locked = op.lock().unwrap();
            locked.processed_bytes = locked.total_bytes;
            locked.processed_files =
                locked.total_files - (locked.left_out.files.len() - left_before);
            locked.bytes_per_second = 0;
            // Every file was read back: sizes changed since the plan do not leave it short.
            copy_stages.add_verified(
                locked
                    .verification_total
                    .saturating_sub(copy_stages.verified()),
            );
        }

        if let Some(deferred_moves) = deferred_moves {
            deferred_moves
                .lock()
                .unwrap()
                .retain_directories(source_directories, destination_tree);
        } else if is_move {
            let _removing =
                copy_stages.enter(crate::systems::copy_stages::CopyStage::RemovingSource);
            Self::remove_source_directories(op, source_directories, &failures)?;
        }

        Ok(())
    }

    /// Where `source`, named `name`, goes: a retry gives each the folder that lacks it.
    fn planned_root(
        op: &Arc<Mutex<FileOperation>>,
        target: &Path,
        source: &Path,
        name: &std::ffi::OsStr,
    ) -> PathBuf {
        let locked = op.lock().unwrap();
        let folder = locked
            .folders
            .get(source)
            .filter(|folder| !folder.as_os_str().is_empty());
        let folder = folder.map_or_else(|| target.to_path_buf(), |folder| target.join(folder));
        drop(locked);
        target_in(&folder, name)
    }

    pub(super) fn emit_progress(
        op: &Arc<Mutex<FileOperation>>,
        processed_bytes_atomic: &Arc<AtomicU64>,
        processed_files_atomic: &Arc<AtomicUsize>,
        last_processed_bytes: &mut u64,
        last_emit: &mut std::time::Instant,
        speed_samples: &mut std::collections::VecDeque<u64>,
    ) {
        let elapsed = last_emit.elapsed();
        if elapsed.as_millis() < 500 {
            return;
        }

        let current_bytes = processed_bytes_atomic.load(Ordering::Relaxed);
        let current_files = processed_files_atomic.load(Ordering::Relaxed);

        let mut locked = op.lock().unwrap();

        // Calculate speed (average over last 2 seconds / 4 samples)
        let bytes_diff = current_bytes.saturating_sub(*last_processed_bytes);
        let secs = elapsed.as_secs_f64();
        if secs > 0.0 {
            let current_speed = (bytes_diff as f64 / secs) as u64;
            locked.record_speed(current_speed);
            speed_samples.push_back(current_speed);
            if speed_samples.len() > 4 {
                speed_samples.pop_front();
            }

            let sum: u64 = speed_samples.iter().sum();
            locked.bytes_per_second = sum / speed_samples.len() as u64;
        }

        if (locked.processed_bytes, locked.processed_files) != (current_bytes, current_files) {
            locked.progressed_at = Some(std::time::Instant::now());
        }
        locked.processed_bytes = current_bytes;
        locked.processed_files = current_files;

        *last_processed_bytes = current_bytes;
        *last_emit = std::time::Instant::now();
    }
}
