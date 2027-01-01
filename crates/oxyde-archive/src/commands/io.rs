//! Listing and rename in the combined native and archive namespace.
pub use super::member_properties::PropertiesReader;
use crate::models::{CommandError, FileEntry, FileProperties};
use crate::utils::path_security::validate_path;
use log::info;
pub use oxyde_fs::commands::io::*;
#[cfg(test)]
use std::fs;

/// The properties of an item, one inside an archive included.
pub fn get_file_properties(path: String) -> Result<FileProperties, CommandError> {
    let decoded = crate::utils::path_text::decode(&path);
    match crate::systems::archive_workspace::virtual_source(&decoded) {
        Some((archive, internal)) => {
            super::member_properties::member_properties(&archive, &internal, &path)
        }
        None => oxyde_fs::commands::io::get_file_properties(path),
    }
}

pub async fn list_dir(
    path: String,
    show_hidden: Option<bool>,
    show_system: Option<bool>,
) -> Result<Vec<FileEntry>, CommandError> {
    list_dir_impl(path, show_hidden, show_system, true, None).await
}

/// UI preparation supplies its own stable sort in the background.
pub async fn list_dir_unsorted(
    path: String,
    show_hidden: Option<bool>,
    show_system: Option<bool>,
) -> Result<Vec<FileEntry>, CommandError> {
    list_dir_impl(path, show_hidden, show_system, false, None).await
}

/// Like [`list_dir_unsorted`], given up once `cancelled` is set: an archive
/// listing then stops waiting for its worker slot and stops its worker.
pub async fn list_dir_unsorted_until(
    path: String,
    show_hidden: Option<bool>,
    show_system: Option<bool>,
    cancelled: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<Vec<FileEntry>, CommandError> {
    list_dir_impl(path, show_hidden, show_system, false, Some(cancelled)).await
}

async fn list_dir_impl(
    path: String,
    show_hidden: Option<bool>,
    show_system: Option<bool>,
    ordered: bool,
    cancelled: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Vec<FileEntry>, CommandError> {
    let show_hidden = show_hidden.unwrap_or(false);
    let show_system = show_system.unwrap_or(false);

    if path == "trash://" {
        let trash_items = tokio::task::spawn_blocking(crate::commands::ops::list_trash_unsorted)
            .await
            .map_err(|error| CommandError::IoError(error.to_string()))??;
        let entries = trash_items
            .into_iter()
            .map(|t| FileEntry {
                native_kind: None,
                created: None,
                content_stamp: None,
                archive_path: None,
                archive_member: None,
                name: t.name,
                path: t.path,
                is_dir: t.is_dir,
                is_hidden: false,
                is_system: false,
                is_symlink: false,
                is_broken_link: false,
                is_junction: false,
                is_cloud_placeholder: false,
                cloud_status: None,
                size: t.size,
                modified: t.modified,
                is_calculated: true,
                folders_count: None,
                files_count: None,
                original_path: Some(t.original_path),
                network_details: None,
                deleted_time: Some(t.deleted_time as i64),
                mode: None,
                duplicate: None,
            })
            .collect();
        return Ok(entries);
    }

    if crate::platform::platform().is_portable_path(&path) {
        return tokio::task::spawn_blocking(move || {
            let mut entries =
                crate::platform::platform().list_portable(&path, cancelled.unwrap_or_default())?;
            entries.retain(|entry| {
                (show_hidden || !entry.is_hidden) && (show_system || !entry.is_system)
            });
            if ordered {
                sort_file_entries(&mut entries);
            }
            Ok(entries)
        })
        .await
        .map_err(|error| CommandError::IoError(error.to_string()))?;
    }

    if path == "__network_vincinity__"
        || is_network_server(&path)
        || crate::platform::platform().is_remote_uri(&path)
    {
        let network_path = path.clone();
        let entries = tokio::task::spawn_blocking(move || {
            if network_path == "__network_vincinity__" {
                crate::platform::platform().list_network_vicinity()
            } else {
                crate::platform::platform().list_network_shares(network_path.trim_end_matches('\\'))
            }
        })
        .await
        .map_err(|error| CommandError::IoError(error.to_string()))?
        .map_err(CommandError::SystemError)?;
        return Ok(entries);
    }

    tokio::task::spawn_blocking(move || {
        list_dir_blocking(path, show_hidden, show_system, ordered, cancelled)
    })
    .await
    .map_err(|e| CommandError::IoError(e.to_string()))?
}

fn list_dir_blocking(
    path: String,
    show_hidden: bool,
    show_system: bool,
    ordered: bool,
    cancelled: Option<std::sync::Arc<std::sync::atomic::AtomicBool>>,
) -> Result<Vec<FileEntry>, CommandError> {
    let path_buf = crate::utils::path_text::decode(&path);
    if let Some((archive, internal)) = crate::utils::archive::resolve_virtual_path(&path_buf) {
        if archive.is_file() {
            let checkpoint = || match &cancelled {
                Some(flag) if flag.load(std::sync::atomic::Ordering::Acquire) => {
                    Err(std::io::Error::new(
                        std::io::ErrorKind::Interrupted,
                        "Listing no longer wanted",
                    ))
                }
                _ => Ok(()),
            };
            let probed = internal
                .is_empty()
                .then(|| super::archive_probe::take(&archive))
                .flatten();
            let mut entries = match probed {
                Some(entries) => entries,
                None => crate::commands::archive::list_archive_contents_checked(
                    archive.to_string_lossy().into_owned(),
                    internal,
                    &checkpoint,
                )?,
            };
            if ordered {
                sort_file_entries(&mut entries);
            }
            return Ok(entries);
        }
    }
    let (mut entries, _) = read_local_entries(&path_buf, &path, show_hidden, show_system, None)?;
    if ordered {
        sort_file_entries(&mut entries);
    }
    Ok(entries)
}

#[cfg(test)]
#[path = "io/tests/listing_preparation.rs"]
mod listing_preparation_tests;

#[cfg(all(test, unix))]
#[path = "io/tests/invalid_names.rs"]
mod invalid_name_tests;

pub async fn rename_item_controlled(
    old_path: String,
    new_path: String,
    quality: String,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<(), CommandError> {
    rename_item_controlled_with_identity(old_path, new_path, quality, cancel)
        .await
        .map(|_| ())
}

/// Local renames return a proof captured on their original handle. Archive renames
/// do not create filesystem history and return None.
pub async fn rename_item_controlled_with_identity(
    old_path: String,
    new_path: String,
    quality: String,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<Option<crate::models::transaction::HistoryFileIdentity>, CommandError> {
    if cancel.load(std::sync::atomic::Ordering::Relaxed) {
        return Err(CommandError::IoError("Cancelled".into()));
    }
    // Nothing on a phone proves later that it is the item renamed: no history either.
    if crate::platform::platform().is_portable_path(&old_path) {
        return oxyde_fs::commands::portable::rename(&old_path, &new_path).map(|()| None);
    }
    // Renaming is how a name that is not UTF-8 gets fixed, so both sides keep its bytes.
    // The item as listed: on Windows `notes.` is not its neighbour `notes`.
    let old_pb = crate::utils::path_security::validate_item(&old_path)?;
    let old_pb = crate::utils::path_text::decode(&old_pb.to_string_lossy());
    let new_pb = validate_path(&new_path)?;
    let new_pb = crate::utils::path_text::decode(&new_pb.to_string_lossy());
    if let Some((archive, internal)) = crate::systems::archive_workspace::virtual_source(&old_pb) {
        return crate::systems::archive_recovery::scope(|| {
            use crate::systems::archive_workspace::{
                check_writable, mutation_locks, mutation_operation, virtual_source,
                ArchiveWorkspace,
            };
            use crate::systems::output_durability::Durability;
            let Some((target_archive, target_internal)) = virtual_source(&new_pb) else {
                return Err(CommandError::PathError(
                    "Rename must stay inside the archive".into(),
                ));
            };
            if archive != target_archive {
                return Err(CommandError::PathError(
                    "Rename must stay inside the archive".into(),
                ));
            }
            check_writable(&archive).map_err(CommandError::ArchiveError)?;
            let locks = mutation_locks([archive.clone()]).map_err(CommandError::ArchiveError)?;
            let operation = mutation_operation(&quality);
            operation.lock().unwrap().cancel_flag = cancel;
            let _lock =
                crate::systems::archive_workspace::lock_for_operation(&locks[0], &operation)
                    .map_err(CommandError::ArchiveError)?;
            let workspace =
                ArchiveWorkspace::open_for_operation(archive, &operation, Durability::View)
                    .map_err(CommandError::ArchiveError)?;
            let source = workspace.path(&internal).map_err(CommandError::PathError)?;
            let destination = workspace
                .path(&target_internal)
                .map_err(CommandError::PathError)?;
            validate_rename_target(&source, &destination)?;
            workspace.rename(&source, &destination, &mut || {
                crate::systems::file_ops::FileOperationManager::archive_checkpoint(&operation)
                    .map_err(std::io::Error::other)
            })?;
            workspace
                .commit(&operation)
                .map(|_| None)
                .map_err(CommandError::ArchiveError)
        });
    }
    validate_rename_shape(&old_pb, &new_pb)?;
    info!("Renaming {:?} to {:?}", old_pb, new_pb);
    let identity = crate::systems::item_rename::rename_captured_with_checkpoint(
        &old_pb,
        &new_pb,
        None,
        &mut || {
            if cancel.load(std::sync::atomic::Ordering::Relaxed) {
                Err(std::io::Error::new(
                    std::io::ErrorKind::Interrupted,
                    "Cancelled",
                ))
            } else {
                Ok(())
            }
        },
    )?;

    Ok(identity)
}

fn validate_rename_target(
    old_path: &std::path::Path,
    new_path: &std::path::Path,
) -> Result<(), CommandError> {
    validate_rename_shape(old_path, new_path)?;
    // Archive edits retain their existing requirement for an absent entry, other than the
    // item itself where the view ignores case.
    if new_path.exists() && !crate::systems::item_rename::changes_only_case(old_path, new_path)? {
        return Err(CommandError::IoError(format!(
            "Rename target already exists: {}",
            new_path.display()
        )));
    }
    Ok(())
}

fn validate_rename_shape(
    old_path: &std::path::Path,
    new_path: &std::path::Path,
) -> Result<(), CommandError> {
    if old_path.parent() != new_path.parent() {
        return Err(CommandError::PathError(
            "Rename target must stay in the source directory".to_string(),
        ));
    }
    if old_path == new_path {
        return Err(CommandError::PathError(
            "Source and rename target are identical".to_string(),
        ));
    }
    if new_path.file_name().is_none() {
        return Err(CommandError::PathError(
            "Rename target must have a file name".to_string(),
        ));
    }
    Ok(())
}

#[cfg(test)]
mod directory_tests {
    use super::*;
    use crate::systems::archive_workspace::mutation_operation;
    use crate::systems::file_ops::FileOperationManager;

    #[test]
    #[cfg(not(target_os = "windows"))]
    fn network_servers_are_remote_uris_without_a_share() {
        for path in ["smb://server", "smb://server/", "sftp://user@host:22/"] {
            assert!(is_network_server(path));
        }
        for path in [
            "smb://server/share",
            "smb:///",
            "network:///",
            "/srv/server",
            "\\\\server",
        ] {
            assert!(!is_network_server(path));
        }
    }

    #[test]
    #[cfg(target_os = "windows")]
    fn network_server_detection_keeps_share_paths_in_the_file_system() {
        for path in [
            "\\\\server",
            "\\\\server\\",
            "\\\\192.168.1.2",
            "\\\\SERVEUR",
            "\\\\SERVEUR\\",
        ] {
            assert!(is_network_server(path));
        }
        for path in [
            "\\\\server\\share",
            "\\\\server\\share\\folder",
            "\\\\SERVEUR\\Partage commun",
            "\\\\",
            "\\\\?\\C:\\",
            "\\\\.\\pipe",
            "C:\\",
            "::{device}",
        ] {
            assert!(!is_network_server(path));
        }
    }

    #[test]
    fn missing_directory_is_an_error_instead_of_an_empty_listing() {
        let root = tempfile::tempdir().unwrap();
        let missing = root.path().join("missing").to_string_lossy().into_owned();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        assert!(runtime.block_on(list_dir(missing, None, None)).is_err());
    }

    #[test]
    fn archive_directory_listing_keeps_virtual_folder_levels() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("folder");
        fs::create_dir_all(source.join("nested")).unwrap();
        fs::write(source.join("nested/file.txt"), b"data").unwrap();
        fs::write(source.join("nested/File10.txt"), b"ten").unwrap();
        fs::write(source.join("nested/file2.txt"), b"two").unwrap();
        fs::create_dir(source.join("nested/child")).unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let ordinary = runtime
            .block_on(list_dir(
                source.join("nested").to_string_lossy().into_owned(),
                None,
                None,
            ))
            .unwrap();
        let expected = ["child", "file.txt", "file2.txt", "File10.txt"];
        assert_eq!(
            ordinary
                .iter()
                .map(|entry| entry.name.as_str())
                .collect::<Vec<_>>(),
            expected,
        );
        for format in ["zip", "7z", "tar", "tar.zst"] {
            let archive = directory.path().join(format!("listing.{format}"));
            FileOperationManager::perform_compress(
                &mutation_operation("normal"),
                vec![source.clone()],
                Some(archive.clone()),
            )
            .unwrap();
            let root = runtime
                .block_on(list_dir(archive.to_string_lossy().into_owned(), None, None))
                .unwrap();
            assert_eq!(root.len(), 1);
            // Batch rename must not treat a virtual member as a native source.
            let virtual_folder = archive.join("folder");
            assert!(matches!(
                oxyde_fs::commands::batch_rename::Source::capture(virtual_folder),
                Err(error) if error.kind() == std::io::ErrorKind::InvalidInput
            ));
            assert_eq!(root[0].path, archive.join("folder").to_string_lossy());
            let nested = runtime
                .block_on(list_dir(
                    archive.join("folder/nested").to_string_lossy().into_owned(),
                    None,
                    None,
                ))
                .unwrap();
            assert_eq!(
                nested
                    .iter()
                    .map(|entry| entry.name.as_str())
                    .collect::<Vec<_>>(),
                expected,
            );
            assert_eq!(
                std::path::PathBuf::from(&nested[1].path),
                archive.join("folder").join("nested").join("file.txt")
            );
        }
    }

    #[test]
    fn cancelled_archive_rename_preserves_original() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("file.txt");
        fs::write(&source, b"source").unwrap();
        let archive = directory.path().join("cancel.7z");
        let runtime = tokio::runtime::Runtime::new().unwrap();
        FileOperationManager::perform_compress(
            &mutation_operation("normal"),
            vec![source],
            Some(archive.clone()),
        )
        .unwrap();
        let original = fs::read(&archive).unwrap();
        let cancel = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        assert!(runtime
            .block_on(rename_item_controlled(
                archive.join("file.txt").to_string_lossy().into_owned(),
                archive.join("renamed.txt").to_string_lossy().into_owned(),
                "normal".into(),
                cancel
            ))
            .is_err());
        assert_eq!(fs::read(&archive).unwrap(), original);
    }

    #[test]
    fn rename_target_cannot_escape_or_overwrite() {
        let root = tempfile::tempdir().unwrap();
        let source = root.path().join("source.txt");
        let existing = root.path().join("existing.txt");
        let outside = root.path().parent().unwrap().join("outside.txt");
        std::fs::write(&source, b"source").unwrap();
        std::fs::write(&existing, b"existing").unwrap();

        assert!(validate_rename_target(&source, &root.path().join("nested/target.txt")).is_err());
        assert!(validate_rename_target(&source, &existing).is_err());
        assert!(validate_rename_target(&source, &outside).is_err());
        assert_eq!(std::fs::read(&source).unwrap(), b"source");
        assert_eq!(std::fs::read(&existing).unwrap(), b"existing");
    }
}

#[cfg(all(test, windows))]
#[path = "io/tests/case_only.rs"]
mod case_only_tests;
#[cfg(all(test, target_os = "windows"))]
#[path = "io/tests/new_folder_history_tests.rs"]
mod new_folder_history_tests;
#[cfg(test)]
#[path = "io/tests/rename_history_tests.rs"]
mod rename_history_tests;
#[cfg(all(test, target_os = "windows"))]
#[path = "io/tests/twin_names.rs"]
mod twin_name_tests;
