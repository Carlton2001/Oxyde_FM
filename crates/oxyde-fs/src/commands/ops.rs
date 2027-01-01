use crate::models::content::CopiedContent;
use crate::models::{CommandError, ConflictEntry, HistoryManager, Transaction, TransactionType};
use crate::utils::path_security::validate_path;
use log::info;
use std::path::PathBuf;
#[cfg(target_os = "windows")]
struct RestorationPaths {
    corrected_path: PathBuf,
}

#[cfg(target_os = "windows")]
fn get_restoration_paths(item: &trash::TrashItem) -> RestorationPaths {
    let crate_path = crate::platform::platform()
        .trash_original_path(std::path::Path::new(&item.id))
        .unwrap_or_else(|| item.original_path());
    let mut corrected_path = crate_path.clone();

    let trash_path = PathBuf::from(&item.id);
    if let Some(ext) = trash_path.extension() {
        let ext_str = ext.to_string_lossy().to_lowercase();
        if ext_str == "lnk" || ext_str == "url" {
            let name = corrected_path
                .file_name()
                .map(|n| n.to_string_lossy().to_lowercase())
                .unwrap_or_default();
            if !name.ends_with(&format!(".{}", ext_str)) {
                let mut new_name = corrected_path
                    .file_name()
                    .unwrap_or_default()
                    .to_os_string();
                new_name.push(".");
                new_name.push(ext);
                corrected_path.set_file_name(new_name);
            }
        }
    }

    RestorationPaths { corrected_path }
}

#[cfg(target_os = "windows")]
/// Shares the original identity used by trash listings, restore, and properties.
pub(crate) fn original_trash_path(item: &trash::TrashItem) -> PathBuf {
    get_restoration_paths(item).corrected_path
}

#[cfg(target_os = "windows")]
pub(crate) fn item_with_correct_restore_name(item: &trash::TrashItem) -> trash::TrashItem {
    let mut item = item.clone();
    let original_path = original_trash_path(&item);
    if let Some(name) = original_path.file_name() {
        item.name = name.to_os_string();
        if let Some(parent) = original_path.parent() {
            item.original_parent = parent.to_path_buf();
        }
    }
    item
}

pub fn stream_trash_entries(
    emit: &mut dyn FnMut(Vec<crate::models::TrashEntry>) -> bool,
) -> Result<(), String> {
    if let Some(result) = crate::platform::platform().stream_trash_entries(emit) {
        return result;
    }
    emit(list_trash_unsorted().map_err(|error| error.to_string())?);
    Ok(())
}

mod trash_moves;
pub use trash_moves::ItemToMove;

#[cfg(target_os = "windows")]
mod trash_listing;
#[cfg(target_os = "windows")]
pub use trash_listing::list_trash_unsorted;
#[cfg(target_os = "windows")]
pub use trash_listing::{list_trash, list_trash_fallback};
#[cfg(not(target_os = "windows"))]
mod linux_trash;
#[cfg(not(target_os = "windows"))]
pub use linux_trash::list_trash_unsorted;
#[cfg(not(target_os = "windows"))]
pub(crate) use linux_trash::trash_properties_metadata;
#[cfg(not(target_os = "windows"))]
pub use linux_trash::{
    empty_trash, list_trash, list_trash_fallback, purge_recycle_bin, restore_items,
    restore_items_report, trash_contents, TrashContents, TrashRestoreReport,
};

#[cfg(target_os = "windows")]
/// Empty the Recycle Bin (permanently delete all items)
pub async fn empty_trash() -> Result<(), CommandError> {
    let started = std::time::Instant::now();
    info!(target: "oxyde::trash_purge", "stage=start mode=empty");

    crate::platform::platform()
        .empty_trash()
        .map_err(|error| {
            log::warn!(target: "oxyde::trash_purge", "stage=empty_failed wall_s={:.6} error={error}", started.elapsed().as_secs_f64());
            CommandError::TrashError(error)
        })?;

    info!(target: "oxyde::trash_purge", "stage=end mode=empty wall_s={:.6}", started.elapsed().as_secs_f64());

    Ok(())
}

#[cfg(target_os = "windows")]
/// Permanently delete specific items from the Recycle Bin
pub async fn purge_recycle_bin(paths: Vec<String>) -> Result<(), CommandError> {
    let started = std::time::Instant::now();
    info!(target: "oxyde::trash_purge", "stage=start mode=selected requested={}", paths.len());
    let trash_items = crate::platform::platform()
        .list_trash_items()
        .map_err(|error| {
            log::warn!(target: "oxyde::trash_purge", "stage=enumeration_failed wall_s={:.6} error={error}", started.elapsed().as_secs_f64());
            CommandError::TrashError(error)
        })?;

    info!(target: "oxyde::trash_purge", "stage=enumerated available={} wall_s={:.6}", trash_items.len(), started.elapsed().as_secs_f64());

    let normalize = |p: &std::path::Path| -> String {
        p.to_string_lossy()
            .to_lowercase()
            .replace("/", "\\")
            .trim_start_matches("\\\\?\\")
            .to_string()
    };

    use std::collections::HashMap;
    let mut items_to_purge = Vec::new();
    let trash_map: HashMap<String, trash::TrashItem> = trash_items
        .into_iter()
        .map(|item| (normalize(&PathBuf::from(&item.id)), item))
        .collect();

    let mut unavailable = 0usize;
    for path_str in paths {
        let path = PathBuf::from(&path_str);
        let normalized_target = normalize(&path);

        if let Some(item) = trash_map.get(&normalized_target) {
            items_to_purge.push(item.clone());
        } else {
            unavailable += 1;
            log::warn!(target: "oxyde::trash_purge", "stage=selection_unavailable id={path_str:?}");
        }
    }

    if !items_to_purge.is_empty() {
        info!(target: "oxyde::trash_purge", "stage=shell_delete_start selected={} preparation_s={:.6}", items_to_purge.len(), started.elapsed().as_secs_f64());
        crate::platform::platform()
            .purge_trash_items(items_to_purge)
            .map_err(|error| {
                log::warn!(target: "oxyde::trash_purge", "stage=shell_delete_failed wall_s={:.6} error={error}", started.elapsed().as_secs_f64());
                CommandError::TrashError(error)
            })?;
    }

    info!(target: "oxyde::trash_purge", "stage=end mode=selected wall_s={:.6}", started.elapsed().as_secs_f64());
    unavailable_selection(unavailable)
}

/// A selection the Recycle Bin no longer holds (restored or purged meanwhile) was not
/// purged: the caller must not announce it as done.
pub(crate) fn unavailable_selection(count: usize) -> Result<(), CommandError> {
    if count == 0 {
        return Ok(());
    }
    Err(CommandError::TrashError(
        crate::models::error::TrashSelectionUnavailable { count }.to_string(),
    ))
}

mod conflicts;
use crate::systems::file_ops::{
    leaves_folders, portable, FileOpType, FileOperation, FileOperationManager,
};
use crate::utils::path_text::decoded;
use conflicts::check_conflicts_real;
use std::sync::{Arc, Mutex};

pub async fn check_conflicts(
    paths: Vec<String>,
    target_dir: String,
) -> Result<Vec<ConflictEntry>, CommandError> {
    let op = FileOperation::new(FileOpType::Copy, Vec::new(), None, None);
    conflicts_for(&Arc::new(Mutex::new(op)), paths, target_dir, true)
}

/// The conflicts of a transfer, looked for as `op`, which may be paused or stopped. With
/// `totals`, what the folders in conflict hold is counted, for the user who compares them.
pub(crate) fn conflicts_for(
    op: &Arc<Mutex<FileOperation>>,
    paths: Vec<String>,
    target_dir: String,
    totals: bool,
) -> Result<Vec<ConflictEntry>, CommandError> {
    let checkpoint =
        || FileOperationManager::archive_checkpoint(op).map_err(CommandError::ArchiveError);
    let archives = crate::systems::file_ops::archives::archive_operations();
    let decode = crate::utils::path_text::decode;
    let (sources, target) = (
        paths.iter().map(|path| decode(path)).collect::<Vec<_>>(),
        decode(&target_dir),
    );
    if leaves_folders(&sources, Some(&target)) {
        crate::models::error::UnrepresentablePathFailure::check(
            paths.iter().chain([&target_dir]).map(String::as_str),
        )
        .map_err(|failure| CommandError::PathError(failure.to_string()))?;
    }
    if portable::reaches(&sources, &target) {
        return portable::check_conflicts(&sources, &target);
    }
    if paths
        .iter()
        .any(|p| archives.virtual_source(std::path::Path::new(p)))
        || archives.virtual_destination(std::path::Path::new(&target_dir))
    {
        return archives.check_conflicts(op, paths, target_dir, &mut |paths, target| {
            check_conflicts_real(paths, target, totals, &checkpoint)
        });
    }
    check_conflicts_real(paths, target_dir, totals, &checkpoint)
}

/// UI preparation only: the executor repeats this classification on held sources.
pub fn is_self_transfer(source: &std::path::Path, target_dir: &std::path::Path) -> bool {
    let (source, target_dir) = (&*decoded(source), &*decoded(target_dir));
    if portable::is_portable(source) {
        return source.parent().is_some_and(|folder| {
            crate::utils::portable_path::same_path(
                &folder.to_string_lossy(),
                &target_dir.to_string_lossy(),
            )
        });
    }
    source.file_name().is_some_and(|name| {
        crate::systems::transfer_naming::same_entry(source, &target_dir.join(name))
    })
}

pub use oxyde_platform_api::commands::ops::TrashSystemConfig;

#[cfg(target_os = "windows")]
pub async fn get_total_recycle_bin_usage() -> Result<(u64, u64), CommandError> {
    crate::platform::platform()
        .recycle_bin_usage()
        .map_err(CommandError::SystemError)
}

#[cfg(target_os = "windows")]
pub(crate) fn normalize_restore_path(path: &std::path::Path) -> String {
    path.to_string_lossy()
        .to_lowercase()
        .replace('/', "\\")
        .trim_start_matches("\\\\?\\")
        .to_string()
}
#[cfg(all(test, target_os = "windows"))]
fn select_restoration_tasks(
    items: &[trash::TrashItem],
    paths: Vec<String>,
) -> Result<Vec<trash::TrashItem>, CommandError> {
    use crate::models::error::{TrashRestoreFailure, TrashRestoreIssue};
    let mut selected = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for path in paths {
        let normalized = normalize_restore_path(std::path::Path::new(&path));
        // An explicit ID always wins over another item's original path.
        let exact = items
            .iter()
            .filter(|item| normalize_restore_path(std::path::Path::new(&item.id)) == normalized)
            .collect::<Vec<_>>();
        let candidates = if !exact.is_empty() {
            exact
        } else {
            items
                .iter()
                .filter(|item| normalize_restore_path(&item.original_path()) == normalized)
                .collect::<Vec<_>>()
        };
        if candidates.len() != 1 {
            return Err(CommandError::TrashError(
                TrashRestoreFailure {
                    issue: if candidates.is_empty() {
                        TrashRestoreIssue::Unavailable
                    } else {
                        TrashRestoreIssue::Ambiguous
                    },
                    path,
                    detail: "Selection does not identify exactly one trash item".into(),
                }
                .to_string(),
            ));
        }
        let item = candidates[0];
        if seen.insert(normalize_restore_path(std::path::Path::new(&item.id))) {
            selected.push(item.clone());
        }
    }
    Ok(selected)
}
#[cfg(target_os = "windows")]
mod trash_restore;
#[cfg(target_os = "windows")]
pub use trash_restore::{restore_items_report, TrashRestoreReport};

#[cfg(target_os = "windows")]
pub async fn restore_items(paths: Vec<String>) -> Result<Vec<String>, CommandError> {
    let report = restore_items_report(paths).await?;
    let failures = report.failures.into_iter().map(|(_, error)| error);
    // Undo asks nothing: a place taken since is a failure.
    let mut failures = failures.chain(report.to_move.into_iter().map(|item| item.error));
    if let Some(error) = failures.next() {
        return Err(CommandError::TrashError(error));
    }
    Ok(report.restored)
}
/// Replay the same system deletion policy used by the operation queue.
/// Recycle Bin capacity is decided by the OS, without a fixed size or item limit.
#[cfg(not(target_os = "windows"))]
fn recycle_history_paths(paths: Vec<PathBuf>) -> Result<(), CommandError> {
    if paths.is_empty() {
        return Ok(());
    }
    crate::platform::platform()
        .shell_delete(&paths, true)
        .map_err(CommandError::TrashError)
}

/// A completed undo, with the staged copies it could not remove afterwards
/// (an antivirus holding them open, for example), the deleted items left in the
/// Recycle Bin because their identity was not recorded, and those whose rights were
/// not put back.
#[derive(Default)]
pub struct UndoReport {
    pub transaction: Option<Transaction>,
    pub retained: Vec<PathBuf>,
    pub left_in_trash: Vec<PathBuf>,
    /// Back without all the rights their folder gives.
    pub rights_left: Vec<PathBuf>,
    /// The links Windows keeps for old programs that could not be made again.
    pub links_left: Vec<PathBuf>,
}

pub async fn undo_last_action(
    history: &HistoryManager,
) -> Result<Option<Transaction>, CommandError> {
    undo_last_action_report(history)
        .await
        .map(|report| report.transaction)
}

pub async fn undo_last_action_report(history: &HistoryManager) -> Result<UndoReport, CommandError> {
    let mut retained = Vec::new();
    #[cfg_attr(not(target_os = "windows"), allow(unused_mut))]
    let (mut left_in_trash, mut rights_left) = (Vec::new(), Vec::new());
    let Some(operation) = history
        .begin_undo()
        .map_err(|error| CommandError::Other(error.to_string()))?
    else {
        return Ok(UndoReport {
            transaction: None,
            retained,
            left_in_trash,
            rights_left,
            links_left: Vec::new(),
        });
    };
    let mut transaction = Some(operation.transaction().clone());
    let mut links_left = Vec::new();

    if let Some(ref mut tx) = transaction {
        info!("Undoing transaction: {:?}", tx.op_type);
        match tx.undo_block() {
            Some(crate::models::transaction::UndoBlock::Overwrite) => {
                return Err(CommandError::Other(
                    "This action overwrote existing files and cannot be undone".to_string(),
                ))
            }
            Some(crate::models::transaction::UndoBlock::Archive) => {
                return Err(CommandError::Other(
                    "This archive operation cannot be undone".to_string(),
                ))
            }
            Some(crate::models::transaction::UndoBlock::Portable) => {
                return Err(CommandError::Other(
                    "A transfer with a portable device cannot be undone".to_string(),
                ))
            }
            Some(crate::models::transaction::UndoBlock::Closed) => {
                return Err(CommandError::Other(
                    "A transfer into a folder closed to its user cannot be undone".to_string(),
                ))
            }
            None => {}
        }
        // What was made may be gone already: Redo would then wait for a folder that went too.
        let mut there = true;
        match tx.op_type {
            TransactionType::Copy => {
                retained = crate::systems::history_file_undo::undo_copy(&tx.details)?;
            }
            TransactionType::Move => {
                retained = crate::systems::history_file_undo::undo(&mut tx.details)?;
                links_left = tx.details.links_left();
            }
            TransactionType::Delete => {
                #[cfg(target_os = "windows")]
                {
                    let undone = crate::systems::history_delete::undo(&tx.details)?;
                    (left_in_trash, rights_left) = (undone.left, undone.rights);
                }
                #[cfg(not(target_os = "windows"))]
                match crate::systems::linux_trash_history::journal(&tx.details) {
                    Some(entries) => crate::systems::linux_trash_history::undo(entries).await?,
                    None => drop(restore_items(tx.details.paths.clone()).await?),
                }
            }
            TransactionType::Rename if tx.batch_rename.is_some() => {
                crate::commands::batch_rename::replay(tx.batch_rename.as_deref().unwrap(), false)?;
            }
            TransactionType::Rename => {
                let (Some(old), Some(new)) =
                    (tx.details.old_path.as_ref(), tx.details.new_path.as_ref())
                else {
                    return Err(CommandError::HistoryRename(
                        crate::models::error::HistoryRenameFailure {
                            issue: crate::models::error::HistoryIdentityIssue::Unverified,
                            path: tx.details.paths.first().cloned().unwrap_or_default(),
                        },
                    ));
                };
                // Recorded as `path_text` writes them: a name that is not UTF-8 too.
                let old_pb = crate::utils::path_text::decode(old);
                let new_pb = crate::utils::path_text::decode(new);
                let proof = tx.details.renamed_item_identity.as_ref();
                let renamed = crate::systems::item_rename::rename_from_history(
                    &new_pb,
                    &old_pb,
                    proof.and_then(|proof| proof.snapshot()),
                )?;
                if let Some(proof) = proof {
                    proof.refresh(renamed);
                }
            }
            TransactionType::NewFolder => {
                there = crate::systems::new_folder_history::undo(&tx.details)?;
            }
            TransactionType::PastedImage => {
                there = crate::systems::pasted_file::undo(&mut tx.details, None)
                    .map_err(crate::systems::link_history::plain)?;
            }
            TransactionType::NewLink => {
                let links = &tx.details.new_links;
                there = match crate::systems::link_history::undo(links, None) {
                    Ok(there) => there,
                    Err((left, error)) => {
                        let error = CommandError::from(crate::systems::link_history::plain(error));
                        // What stays is all the entry still tells of.
                        if left.len() < links.len() {
                            tx.details.new_links = left;
                            operation.leave(tx.details.clone());
                        }
                        return Err(error);
                    }
                };
            }
        }
        if there {
            operation.complete_with_details(tx.details.clone());
        } else {
            operation.complete_for_good();
        }
    }
    Ok(UndoReport {
        transaction,
        retained,
        left_in_trash,
        rights_left,
        links_left,
    })
}

pub async fn redo_last_action(
    history: &HistoryManager,
) -> Result<Option<Transaction>, CommandError> {
    redo(history, None).await
}

/// Redo, a copy made again shown in the operations panel. Blocking while it copies.
pub async fn redo_last_action_shown(
    history: &HistoryManager,
    panel: &crate::systems::file_ops::RedoCopyPanel,
) -> Result<Option<Transaction>, CommandError> {
    redo(history, Some(panel)).await
}

async fn redo(
    history: &HistoryManager,
    panel: Option<&crate::systems::file_ops::RedoCopyPanel>,
) -> Result<Option<Transaction>, CommandError> {
    let Some(operation) = history
        .begin_redo()
        .map_err(|error| CommandError::Other(error.to_string()))?
    else {
        return Ok(None);
    };
    let mut transaction = Some(operation.transaction().clone());

    if let Some(ref mut tx) = transaction {
        info!("Redoing transaction: {:?}", tx.op_type);
        match tx.op_type {
            TransactionType::Delete => {
                #[cfg(target_os = "windows")]
                crate::systems::history_delete::redo(&tx.details)?;
                #[cfg(not(target_os = "windows"))]
                match crate::systems::linux_trash_history::journal(&tx.details) {
                    Some(entries) => crate::systems::linux_trash_history::redo(entries)?,
                    None => {
                        let paths = tx.details.paths.iter();
                        recycle_history_paths(
                            paths
                                .map(|path| crate::utils::path_text::decode(path))
                                .collect(),
                        )?
                    }
                }
            }
            TransactionType::Copy => {
                if tx.details.copied_files.is_none()
                    || tx.details.created_dirs.is_none()
                    || tx.details.copied_file_hashes.is_none()
                {
                    return Err(CommandError::Other(
                        "This copy predates the effect journal and cannot be redone safely"
                            .to_string(),
                    ));
                }
                if tx
                    .details
                    .overwritten_files
                    .as_ref()
                    .is_some_and(|files| !files.is_empty())
                {
                    return Err(CommandError::Other(
                        "Redo for replacement operations requires a new conflict resolution"
                            .to_string(),
                    ));
                }
                if let Some(files) = &tx.details.copied_files {
                    let hashes: std::collections::HashMap<&String, &String> = tx
                        .details
                        .copied_file_hashes
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .rev()
                        .map(|(path, hash)| (path, hash))
                        .collect();
                    use crate::utils::path_text::{decode, display, encode};
                    let shared: std::collections::HashMap<&std::path::Path, _> = tx
                        .details
                        .shared_copies
                        .iter()
                        .flatten()
                        .map(|copy| (copy.path.as_path(), copy.content))
                        .collect();
                    let files: Vec<(PathBuf, PathBuf, CopiedContent)> = files
                        .iter()
                        .map(|(source, destination)| {
                            let content = hashes
                                .get(destination)
                                .map(|hash| CopiedContent::Hash((*hash).clone()))
                                .or_else(|| {
                                    shared
                                        .get(decode(destination).as_path())
                                        .map(|content| CopiedContent::Shared(*content))
                                })
                                .ok_or_else(|| {
                                    CommandError::HistoryCopy(
                                        crate::models::error::HistoryCopyFailure {
                                            issue:
                                                crate::models::error::HistoryCopyIssue::Unverified,
                                            path: display(source),
                                        },
                                    )
                                })?;
                            Ok((decode(source), decode(destination), content))
                        })
                        .collect::<Result<_, CommandError>>()?;
                    for (source, destination, _) in &files {
                        if !source.exists() {
                            return Err(CommandError::IoError(format!(
                                "Cannot redo copy; source is missing: {}",
                                source.display()
                            )));
                        }
                        if destination.exists() {
                            return Err(CommandError::IoError(format!(
                                "Cannot redo copy; destination already exists: {}",
                                destination.display()
                            )));
                        }
                    }
                    for (source, _, _) in &files {
                        std::fs::metadata(source)
                            .map_err(|error| CommandError::IoError(error.to_string()))?;
                    }
                    let mut created_dirs: Vec<PathBuf> = tx
                        .details
                        .created_dirs
                        .as_deref()
                        .unwrap_or_default()
                        .iter()
                        .map(|directory| decode(directory))
                        .collect();
                    if let Some(existing) = created_dirs.iter().find(|directory| directory.exists())
                    {
                        return Err(CommandError::IoError(format!(
                            "Cannot redo copy; destination directory already exists: {}",
                            existing.display()
                        )));
                    }
                    created_dirs.sort_by_key(|directory| directory.components().count());
                    let mut made_dirs = Vec::new();
                    let mut directories =
                        crate::systems::history_directories::Directories::prepare(
                            &created_dirs,
                            &created_dirs,
                        )?;
                    let mut identities = Vec::new();
                    for directory in &created_dirs {
                        match directories.create(directory, false) {
                            Ok(file) => {
                                made_dirs.push(directory.clone());
                                match crate::models::transaction::HistoryDirectoryIdentity::from_file(file) {
                                    Ok(identity) => identities.push((encode(directory), identity)),
                                    Err(error) => log::warn!("Redo directory identity unavailable for {}: {error}", directory.display()),
                                }
                            }
                            Err(error) => {
                                return Err(rollback_copy_directories(
                                    &mut directories,
                                    &made_dirs,
                                    CommandError::from(error),
                                ));
                            }
                        }
                    }
                    tx.details.copied_directory_identities = Some(identities);
                    let links = tx.details.created_links.clone().unwrap_or_default();
                    if let Err(error) = crate::systems::history_links::redo(&links) {
                        return Err(rollback_copy_directories(
                            &mut directories,
                            &made_dirs,
                            CommandError::from(error),
                        ));
                    }
                    if !files.is_empty() {
                        let copied = match panel {
                            Some(panel) => panel.copy(
                                tx.details.paths.iter().map(|path| decode(path)).collect(),
                                tx.details.target_dir.as_ref().map(|path| decode(path)),
                                files,
                            ),
                            None => {
                                crate::systems::file_ops::history_redo::copy_files(files, &mut ())
                            }
                        };
                        match copied {
                            Ok(redone) => {
                                tx.details.copied_file_identities = Some(redone.identities);
                                tx.details.copied_file_hashes = Some(redone.hashes);
                                tx.details.shared_copies = Some(redone.shared);
                            }
                            Err(error) => {
                                let error = match crate::systems::history_links::remove(&links) {
                                    Ok(()) => error,
                                    Err(rollback) => CommandError::IoError(format!(
                                        "{error}; rollback incomplete: {rollback}"
                                    )),
                                };
                                return Err(rollback_copy_directories(
                                    &mut directories,
                                    &made_dirs,
                                    error,
                                ));
                            }
                        }
                    }
                    crate::systems::history_directory_attributes::RecordedDirectories::created(
                        &tx.details,
                    )
                    .apply(&mut directories, &made_dirs);
                    #[cfg(target_os = "linux")]
                    crate::systems::file_ops::history_redo::flush_folders(
                        &mut directories,
                        &made_dirs,
                    );
                }
            }
            TransactionType::Move => {
                crate::systems::history_move_redo::redo(&mut tx.details)?;
            }
            TransactionType::Rename if tx.batch_rename.is_some() => {
                crate::commands::batch_rename::replay(tx.batch_rename.as_deref().unwrap(), true)?;
            }
            TransactionType::Rename => {
                let (Some(old), Some(new)) =
                    (tx.details.old_path.as_ref(), tx.details.new_path.as_ref())
                else {
                    return Err(CommandError::HistoryRename(
                        crate::models::error::HistoryRenameFailure {
                            issue: crate::models::error::HistoryIdentityIssue::Unverified,
                            path: tx.details.paths.first().cloned().unwrap_or_default(),
                        },
                    ));
                };
                // Recorded as `path_text` writes them: a name that is not UTF-8 too.
                let old_pb = crate::utils::path_text::decode(old);
                let new_pb = crate::utils::path_text::decode(new);
                let proof = tx.details.renamed_item_identity.as_ref();
                let renamed = crate::systems::item_rename::rename_from_history(
                    &old_pb,
                    &new_pb,
                    proof.and_then(|proof| proof.snapshot()),
                )?;
                if let Some(proof) = proof {
                    proof.refresh(renamed);
                }
            }
            TransactionType::NewFolder => {
                crate::systems::new_folder_history::redo(&mut tx.details)?;
            }
            TransactionType::NewLink => {
                crate::systems::link_history::redo(&mut tx.details, None)
                    .map_err(crate::systems::link_history::plain)?;
            }
            TransactionType::PastedImage => {
                crate::systems::pasted_file::redo(&mut tx.details, None)
                    .map_err(crate::systems::link_history::plain)?;
            }
        }
        operation.complete_with_details(tx.details.clone());
    }
    Ok(transaction)
}

// Clean only retained directories of a failed Redo; report preserved recovery.
fn rollback_copy_directories(
    directories: &mut crate::systems::history_directories::Directories,
    created: &[PathBuf],
    error: CommandError,
) -> CommandError {
    let errors: Vec<_> = created
        .iter()
        .rev()
        .filter_map(|path| match directories.remove(path) {
            Ok(crate::systems::history_directories::Removal::NotEmpty) => Some(format!(
                "{}: recovery content was preserved",
                path.display()
            )),
            Ok(_) => None,
            Err(error) => Some(format!("{}: {error}", path.display())),
        })
        .collect();
    if errors.is_empty() {
        error
    } else {
        CommandError::IoError(format!(
            "{error}; rollback incomplete: {}",
            errors.join("; ")
        ))
    }
}

#[cfg(test)]
#[cfg(target_os = "windows")]
#[path = "ops/tests/trash_restore_tests.rs"]
mod trash_restore_tests;

#[cfg(test)]
#[path = "ops/tests/copy_redo_tests.rs"]
mod copy_redo_tests;

#[cfg(test)]
#[path = "ops/tests/history_concurrency_tests.rs"]
mod history_concurrency_tests;

#[cfg(test)]
#[path = "ops/tests/move_undo_rollback_tests.rs"]
mod move_undo_rollback_tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "ops/tests/restoration_selection_tests.rs"]
mod restoration_selection_tests;
