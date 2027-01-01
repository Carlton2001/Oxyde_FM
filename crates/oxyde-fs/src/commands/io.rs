use crate::models::{CommandError, FileEntry, FileProperties, FolderSizeResult};
use crate::utils::path_security::validate_path;
use std::fs;
use std::time::SystemTime;

/// A bare server is enumerated through the network provider, not filesystem metadata:
pub use oxyde_platform_api::commands::io::is_network_server;

/// BitLocker's `FVE_E_LOCKED_VOLUME`, for every access to the files of a locked drive.
#[cfg(windows)]
const LOCKED_VOLUME: i32 = 0x8031_0000_u32 as i32;

/// Why a directory cannot be listed.
fn listing_error(path: &str, error: std::io::Error) -> CommandError {
    #[cfg(windows)]
    if error.raw_os_error() == Some(LOCKED_VOLUME) {
        return CommandError::VolumeLocked(path.to_owned());
    }
    match error.kind() {
        std::io::ErrorKind::NotFound => CommandError::PathNotFound(path.to_owned()),
        std::io::ErrorKind::PermissionDenied => CommandError::AccessDenied(path.to_owned()),
        _ => CommandError::IoError(error.to_string()),
    }
}

/// Visible entries of a local directory, stopping after `limit` of them when given.
/// The flag tells whether the directory was read to its end.
pub fn read_local_entries(
    path_buf: &std::path::Path,
    path: &str,
    show_hidden: bool,
    show_system: bool,
    limit: Option<usize>,
) -> Result<(Vec<FileEntry>, bool), CommandError> {
    let mut entries = Vec::new();
    let dir = std::fs::read_dir(path_buf).map_err(|error| listing_error(path, error))?;
    let attributes = crate::utils::visibility::DirectoryAttributes::load(path_buf);
    let cloud_status = crate::platform::platform().cloud_status_probe(path_buf);
    let mut unreadable = 0;
    for entry in dir {
        // An entry that cannot be read, or that vanished before its metadata (a temporary
        // file), is left out; the others are still listed.
        let entry = match entry {
            Ok(entry) => entry,
            Err(error) => {
                skip_unreadable_entry(&mut unreadable, path, error)?;
                continue;
            }
        };
        let metadata = match entry.metadata() {
            Ok(metadata) => metadata,
            Err(error) => {
                log::debug!("Skipping {:?}: {error}", entry.path());
                continue;
            }
        };
        let name = entry.file_name().to_string_lossy().to_string();

        let (is_hidden, is_system, _) = attributes.of(&metadata, &name);

        if !crate::utils::visibility::is_visible(is_hidden, is_system, show_hidden, show_system) {
            continue;
        }
        // One visible entry past the limit proves the directory goes on.
        if limit.is_some_and(|limit| entries.len() >= limit) {
            return Ok((entries, false));
        }

        let entry_path = entry.path();
        let mut file_entry =
            crate::models::file_entry::file_entry_from_metadata(&entry_path, &metadata)
                .with_cloud_status(
                    cloud_status
                        .as_ref()
                        .and_then(|probe| probe(&entry_path, &metadata)),
                );
        file_entry.is_hidden = is_hidden;
        entries.push(file_entry);
    }
    Ok((entries, true))
}

/// Entries that cannot be read past this many make the folder fail: a listing that silently
/// lacks more of them would pass for the whole folder.
const MAX_UNREADABLE_ENTRIES: usize = 64;

/// Counts an entry the directory could not give, and fails once there are too many.
fn skip_unreadable_entry(
    unreadable: &mut usize,
    path: &str,
    error: std::io::Error,
) -> Result<(), CommandError> {
    *unreadable += 1;
    if *unreadable > MAX_UNREADABLE_ENTRIES {
        return Err(CommandError::IoError(error.to_string()));
    }
    log::debug!("Skipping an unreadable entry of {path}: {error}");
    Ok(())
}

/// Viewer folder previews: at most `limit` visible entries of a local directory, in
/// reading order, and whether the directory ended within them. Blocking.
pub fn list_local_dir_bounded(
    path: &str,
    show_hidden: bool,
    show_system: bool,
    limit: usize,
) -> Result<(Vec<FileEntry>, bool), CommandError> {
    let path_buf = crate::utils::path_text::decode(path);
    read_local_entries(&path_buf, path, show_hidden, show_system, Some(limit))
}

/// Whether a local directory holds any visible entry, and a visible subdirectory.
/// Reading stops at the first visible subdirectory; files are looked at only until
/// one visible entry is found. Unreadable directories count as empty. Blocking.
pub fn visible_contents(path: &str, show_hidden: bool, show_system: bool) -> (bool, bool) {
    let path_buf = crate::utils::path_text::decode(path);
    let Ok(dir) = std::fs::read_dir(&path_buf) else {
        return (false, false);
    };
    let attributes = crate::utils::visibility::DirectoryAttributes::load(&path_buf);
    let mut any = false;
    for entry in dir.filter_map(Result::ok) {
        // The directory entry type avoids a stat for files once one is visible.
        let directory = entry.file_type().is_ok_and(|kind| kind.is_dir());
        if any && !directory {
            continue;
        }
        let Ok(metadata) = entry.metadata() else {
            continue;
        };
        let name = entry.file_name().to_string_lossy().into_owned();
        let (hidden, system, _) = attributes.of(&metadata, &name);
        if crate::utils::visibility::is_visible(hidden, system, show_hidden, show_system) {
            any = true;
            if directory {
                return (true, true);
            }
        }
    }
    (any, false)
}

/// Visible content of a whole local tree, links not followed.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ContentTotals {
    pub folders: u64,
    pub files: u64,
    pub bytes: u64,
}

/// Counts a local tree depth first, reporting partial totals about every 200 ms.
/// Stops after `max_entries` entries, `max_time` or `cancelled`; returns whether the
/// whole tree was counted. Unreadable folders are skipped. Blocking.
pub fn walk_contents(
    path: &str,
    show_hidden: bool,
    show_system: bool,
    max_entries: u64,
    max_time: std::time::Duration,
    cancelled: &std::sync::atomic::AtomicBool,
    report: &mut dyn FnMut(&ContentTotals),
) -> bool {
    let started = std::time::Instant::now();
    let mut reported = started;
    let mut totals = ContentTotals::default();
    let mut pending = vec![crate::utils::path_text::decode(path)];
    while let Some(directory) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&directory) else {
            continue;
        };
        let attributes = crate::utils::visibility::DirectoryAttributes::load(&directory);
        for entry in entries.filter_map(Result::ok) {
            if cancelled.load(std::sync::atomic::Ordering::Relaxed)
                || totals.folders + totals.files >= max_entries
                || started.elapsed() >= max_time
            {
                report(&totals);
                return false;
            }
            let Ok(metadata) = entry.metadata() else {
                continue;
            };
            let name = entry.file_name().to_string_lossy().into_owned();
            let (hidden, system, _) = attributes.of(&metadata, &name);
            if !crate::utils::visibility::is_visible(hidden, system, show_hidden, show_system) {
                continue;
            }
            if metadata.is_dir() {
                totals.folders += 1;
                pending.push(entry.path());
            } else {
                totals.files += 1;
                totals.bytes += metadata.len();
            }
            if reported.elapsed() >= std::time::Duration::from_millis(200) {
                reported = std::time::Instant::now();
                report(&totals);
            }
        }
    }
    report(&totals);
    true
}

pub fn sort_file_entries(entries: &mut [FileEntry]) {
    entries.sort_unstable_by(|a, b| {
        b.is_dir
            .cmp(&a.is_dir)
            .then_with(|| crate::utils::compare_natural(&a.name, &b.name))
    });
}

#[cfg(test)]
#[path = "io/tests/bounded_listing.rs"]
mod bounded_listing_tests;

#[cfg(test)]
#[path = "io/tests/unreadable_entries.rs"]
mod unreadable_entry_tests;

/// Worker-only local creation: capture the newly created object before closing it.
pub fn create_local_folder(
    path: &std::path::Path,
) -> std::io::Result<Option<crate::models::transaction::HistoryFileIdentity>> {
    if crate::utils::archive::resolve_virtual_path(path).is_some() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Local folder creation requires a filesystem path",
        ));
    }
    crate::systems::new_folder_history::create(path)
}

/// Worker-only local creation of an empty file; an existing name is never reused.
pub fn create_local_file(path: &std::path::Path) -> std::io::Result<()> {
    if crate::utils::archive::resolve_virtual_path(path).is_some() {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "Local file creation requires a filesystem path",
        ));
    }
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map(drop)
}

/// Worker-only relocation using the proof captured by the original rename.
pub fn record_captured_folder_rename(
    history: &crate::models::HistoryManager,
    old: &str,
    new: &str,
    identity: crate::models::transaction::HistoryFileIdentity,
) -> bool {
    history.relocate_created_folder(old, new, identity)
}

/// Records a local rename for Undo, with the proof captured on its handle. Naming a
/// folder just created belongs to its creation: its New folder entry follows the name
/// instead, and undoing removes it.
pub fn record_captured_rename(
    history: &crate::models::HistoryManager,
    old: &str,
    new: &str,
    identity: crate::models::transaction::HistoryFileIdentity,
) {
    if history.relocate_created_folder(old, new, identity) {
        return;
    }
    use crate::models::transaction::{Transaction, TransactionDetails, TransactionType};
    history.push(Transaction::new(
        TransactionType::Rename,
        TransactionDetails {
            paths: vec![new.to_owned()],
            deleted_items: None,
            target_dir: None,
            old_path: Some(old.to_owned()),
            new_path: Some(new.to_owned()),
            created_files: None,
            created_dirs: None,
            overwritten_files: None,
            moved_files: None,
            moved_file_identities: None,
            trash_metadata_backups: None,
            renamed_item_identity: Some(identity.into()),
            moved_directory_identities: None,
            moved_dirs: None,
            copied_files: None,
            copied_file_hashes: None,
            shared_copies: None,
            copied_file_identities: None,
            copied_directory_identities: None,
            created_links: None,
            moved_links: None,
            directory_attributes: None,
            renamed_dirs: None,
            new_folder_identity: None,
            new_links: Vec::new(),
            pasted_file: None,
            left_links: Vec::new(),
            undo_left: Vec::new(),
        },
    ));
}

/// Worker-only journal relocation; an independently replaced destination is never adopted.
pub fn record_created_folder_rename(
    history: &crate::models::HistoryManager,
    old: &str,
    new: &str,
) -> bool {
    let captured = (|| {
        let path = std::path::Path::new(new);
        let parents = crate::systems::path_parents::HeldParents::new(path)?;
        let file = crate::platform::platform()
            .track_operation_directory(parents.directory(), &parents.resolved_path(path)?)?;
        crate::models::transaction::HistoryFileIdentity::from_file(&file)
    })();
    match captured {
        Ok(identity) => history.relocate_created_folder(old, new, identity),
        Err(_) => false,
    }
}

pub fn get_file_properties(path: String) -> Result<FileProperties, CommandError> {
    get_file_properties_with(path, &mut TrashItems::default())
}

/// The items of the Recycle Bin by place, listed once for all those whose properties are read.
/// The Linux trash keeps its own listing.
#[derive(Default)]
pub struct TrashItems {
    #[cfg(target_os = "windows")]
    listed: Option<std::collections::HashMap<String, trash::TrashItem>>,
}

#[cfg(target_os = "windows")]
impl TrashItems {
    fn item(&mut self, path: &str, decoded: &std::path::Path) -> Option<&trash::TrashItem> {
        use super::ops::normalize_restore_path;
        if !path.to_lowercase().contains("$recycle.bin") {
            return None;
        }
        let listed = self.listed.get_or_insert_with(|| {
            let items = crate::platform::platform().list_trash_items();
            let place = |item: &trash::TrashItem| normalize_restore_path(item.id.as_ref());
            let items = items.unwrap_or_default().into_iter();
            items.map(|item| (place(&item), item)).collect()
        });
        listed.get(&normalize_restore_path(decoded))
    }
}

/// As `get_file_properties`, for one item of a selection.
pub fn get_file_properties_with(
    path: String,
    trash: &mut TrashItems,
) -> Result<FileProperties, CommandError> {
    #[cfg(not(target_os = "windows"))]
    let _ = trash;
    if path.starts_with("::{")
        || path.starts_with("?")
        || (path.starts_with("\\\\") && path.split('\\').filter(|s| !s.is_empty()).count() == 1)
    {
        // Handle shell items (Network devices or Computer roots)
        let mut props = FileProperties {
            name: path.split('\\').next_back().unwrap_or(&path).to_string(), // Best effort name
            path: path.clone(),
            // The network place; the interface shows it by its translated name.
            parent: "__network_vincinity__".to_string(),
            is_dir: false,
            size: 0,
            is_calculated: true,
            created: 0,
            modified: 0,
            accessed: 0,
            original_path: None,
            deleted_time: None,
            folders_count: None,
            files_count: None,
            shortcut: None,
            link_target: None,
            is_broken_link: false,
            permissions: None,
            mime_type: None,
        };

        if let Ok(Some(name)) = crate::platform::platform().shell_item_friendly_name(&path) {
            props.name = name;
        }

        return Ok(props);
    }

    // Reading keeps the bytes of a name that is not UTF-8.
    let path_buf = crate::utils::path_text::decode(&validate_path(&path)?.to_string_lossy());
    // Outside Windows a link describes its target, as in Nautilus; a broken link
    // falls back to the link itself.
    #[cfg(not(target_os = "windows"))]
    let link_target = fs::symlink_metadata(&path_buf)?
        .file_type()
        .is_symlink()
        .then(|| fs::read_link(&path_buf))
        .transpose()?
        .map(|target| target.to_string_lossy().into_owned());
    #[cfg(target_os = "windows")]
    let link_target: Option<String> = None;
    let (metadata, is_broken_link) = match fs::metadata(&path_buf) {
        Ok(metadata) => (metadata, false),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound && link_target.is_some() => {
            (fs::symlink_metadata(&path_buf)?, true)
        }
        Err(error) => return Err(error.into()),
    };

    let name = path_buf
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let parent = path_buf
        .parent()
        .map(|p: &std::path::Path| p.to_string_lossy().to_string())
        .unwrap_or_default();

    let created = metadata
        .created()
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let modified = metadata
        .modified()
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let accessed = metadata
        .accessed()
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let is_dir = metadata.is_dir();
    let size = if is_dir { 0 } else { metadata.len() };

    // Check if this is a trash item and populate trash metadata
    #[cfg(not(target_os = "windows"))]
    let (original_path, deleted_time) = crate::commands::ops::trash_properties_metadata(&path_buf)
        .map_or((None, None), |(original, deleted)| {
            (Some(original), deleted)
        });
    #[cfg(target_os = "windows")]
    let (original_path, deleted_time) = match trash.item(&path, &path_buf) {
        Some(item) => {
            let (original, deleted) = trash_properties_metadata(item);
            (Some(original), deleted)
        }
        None => (None, None),
    };

    let shortcut = get_shortcut_info(&path_buf);
    let permissions = (!is_broken_link)
        .then(|| crate::platform::platform().unix_permissions(&path_buf))
        .flatten();

    Ok(FileProperties {
        name,
        path,
        parent,
        is_dir,
        size,
        is_calculated: false,
        created,
        modified,
        accessed,
        original_path,
        deleted_time,
        folders_count: None,
        files_count: None,
        shortcut,
        link_target,
        is_broken_link,
        permissions,
        mime_type: None,
    })
}

/// Type of a listed item in the interface language, where the system has a MIME
/// database. Reads the start of a file whose name says nothing.
pub fn describe_mime_type(
    path: &str,
    is_dir: bool,
    language: &str,
) -> Option<crate::models::MimeType> {
    crate::platform::platform().mime_type(&crate::utils::path_text::decode(path), is_dir, language)
}

/// Applies the Permissions tab; the platform checks it still reaches the object read.
pub async fn set_unix_permissions(
    path: String,
    change: crate::models::permissions::PermissionChange,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<(), crate::models::permissions::PermissionError> {
    use crate::models::permissions::PermissionError;
    let path = validate_path(&path).map_err(|error| PermissionError::Failed(error.to_string()))?;
    let path = crate::utils::path_text::decode(&path.to_string_lossy());
    tokio::task::spawn_blocking(move || {
        crate::platform::platform().set_unix_permissions(&path, &change, &cancel)
    })
    .await
    .map_err(|error| PermissionError::Failed(error.to_string()))?
}

/// Levels Nautilus proposes for enclosed items, from the umask (`022` when unknown).
pub fn enclosed_defaults() -> crate::models::permissions::Levels {
    crate::models::permissions::Levels::from_umask(
        crate::platform::platform().umask().unwrap_or(0o022),
    )
}

/// Applies the Permissions tab of a selection, one item after the other, each with
/// its own result; stops once `cancel` is set.
pub async fn set_selection_permissions(
    changes: Vec<(String, crate::models::permissions::PermissionChange)>,
    cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Vec<(
    String,
    Result<(), crate::models::permissions::PermissionError>,
)> {
    let mut results = Vec::with_capacity(changes.len());
    for (path, change) in changes {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        let result = set_unix_permissions(path.clone(), change, cancel.clone()).await;
        results.push((path, result));
    }
    results
}

#[cfg(target_os = "windows")]
fn trash_properties_metadata(item: &trash::TrashItem) -> (String, Option<i64>) {
    let original = super::ops::original_trash_path(item)
        .to_string_lossy()
        .into_owned();
    let deleted = item
        .time_deleted
        .checked_mul(1000)
        .filter(|time| *time >= 0);
    (original, deleted)
}

fn get_shortcut_info(path: &std::path::Path) -> Option<crate::models::ShortcutInfo> {
    crate::platform::platform().shortcut_info(path)
}

pub async fn calculate_folder_size(path: String) -> Result<FolderSizeResult, CommandError> {
    calculate_folder_size_cancellable(
        path,
        std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
    )
    .await
}

/// Applies the general Turbo preference to all size scans, including Properties.
pub fn set_folder_size_turbo(enabled: bool) {
    crate::systems::folder_sizes::set_turbo(enabled);
}

pub async fn calculate_folder_size_cancellable(
    path: String,
    cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<FolderSizeResult, CommandError> {
    calculate_folder_size_within(path, None, cancellation)
        .await?
        .ok_or_else(|| CommandError::Other("Folder size calculation stopped early".into()))
}

/// The same, or `None` for a folder too large to be measured within `limit`.
pub async fn calculate_folder_size_within(
    path: String,
    limit: Option<std::time::Duration>,
    cancellation: std::sync::Arc<std::sync::atomic::AtomicBool>,
) -> Result<Option<FolderSizeResult>, CommandError> {
    crate::systems::folder_sizes::calculate(validate_path(&path)?, limit, cancellation).await
}

pub async fn set_shortcut_info(
    path: String,
    info: crate::models::ShortcutInfo,
) -> Result<(), CommandError> {
    tokio::task::spawn_blocking(move || crate::platform::platform().set_shortcut_info(&path, &info))
        .await
        .map_err(|error| CommandError::SystemError(error.to_string()))?
        .map_err(CommandError::SystemError)
}

#[cfg(test)]
use crate::systems::folder_sizes::excluded as size_scan_excluded;

#[cfg(test)]
mod size_scan_tests {
    use super::*;

    #[test]
    fn excludes_system_branches_without_excluding_similar_user_names() {
        for path in [
            r"C:\SYSTEM VOLUME INFORMATION\data",
            r"C:\Users\user\Microsoft\Windows\Containers\data",
        ] {
            assert!(size_scan_excluded(std::path::Path::new(path)));
        }
        for path in [
            r"C:\Windows",
            r"C:\Program Files",
            r"C:\System Volume Information backup",
            r"C:\Microsoft\Windows\Containers backup",
        ] {
            assert!(!size_scan_excluded(std::path::Path::new(path)));
        }
    }

    #[test]
    fn recursive_size_ignores_excluded_content_and_counts_nested_files() {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join("normal")).unwrap();
        std::fs::create_dir(root.path().join("System Volume Information")).unwrap();
        std::fs::write(root.path().join("normal/file"), b"12345").unwrap();
        std::fs::write(
            root.path().join("System Volume Information/ignored"),
            b"123456789",
        )
        .unwrap();
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let result = runtime
            .block_on(calculate_folder_size(
                root.path().to_string_lossy().into_owned(),
            ))
            .unwrap();
        assert_eq!(result.size, 5);
        assert_eq!(result.files_count, 1);
        assert_eq!(result.folders_count, 1);
    }

    #[test]
    fn concurrent_scans_keep_exact_independent_totals_including_hidden_files() {
        let root = tempfile::tempdir().unwrap();
        for name in ["first", "second"] {
            for index in 0..32 {
                let directory = root.path().join(name).join(format!(".branch-{index}"));
                std::fs::create_dir_all(&directory).unwrap();
                std::fs::write(directory.join(".file"), vec![0; index + 1]).unwrap();
            }
        }
        let runtime = tokio::runtime::Runtime::new().unwrap();
        let results =
            runtime.block_on(futures::future::join_all(["first", "second"].map(|name| {
                calculate_folder_size(root.path().join(name).to_string_lossy().into_owned())
            })));
        for result in results {
            let result = result.unwrap();
            assert_eq!(result.size, 528);
            assert_eq!(result.files_count, 32);
            assert_eq!(result.folders_count, 32);
        }
    }
}

#[cfg(all(test, target_os = "windows"))]
mod trash_properties_tests {
    use super::trash_properties_metadata;

    fn fixture() -> trash::TrashItem {
        trash::TrashItem {
            id: std::env::temp_dir()
                .join("missing-trash-properties-fixture")
                .join("$Rfixture.lnk")
                .into_os_string(),
            name: "Raccourci école".into(),
            original_parent: std::env::temp_dir().join("Documents"),
            time_deleted: 1_791_370_123,
        }
    }

    #[test]
    fn properties_use_restore_name_rules_and_millisecond_deletion_time() {
        let item = fixture();
        let (original, deleted) = trash_properties_metadata(&item);
        assert_eq!(
            original,
            item.original_parent
                .join("Raccourci école.lnk")
                .to_string_lossy()
        );
        assert_eq!(deleted, Some(1_791_370_123_000));
    }

    #[test]
    fn missing_or_overflowing_deletion_times_are_not_published_as_dates() {
        let mut item = fixture();
        for seconds in [-1, i64::MAX, i64::MIN] {
            item.time_deleted = seconds;
            assert_eq!(trash_properties_metadata(&item).1, None);
        }
    }

    #[cfg(target_os = "windows")]
    #[test]
    fn properties_prefer_the_sidecar_original_name_over_the_shell_label() {
        let temp = tempfile::tempdir().unwrap();
        let original = temp.path().join("Documents").join("Rapport école 🦀.txt");
        let wide: Vec<_> = original
            .to_string_lossy()
            .encode_utf16()
            .chain([0])
            .collect();
        let mut metadata = 2u64.to_le_bytes().to_vec();
        metadata.resize(24, 0);
        metadata.extend_from_slice(&(wide.len() as u32).to_le_bytes());
        for unit in wide {
            metadata.extend_from_slice(&unit.to_le_bytes());
        }
        std::fs::write(temp.path().join("$Ifixture.txt"), metadata).unwrap();
        let mut item = fixture();
        item.id = temp.path().join("$Rfixture.txt").into_os_string();
        item.name = "Shell label".into();
        let (name, deleted) = trash_properties_metadata(&item);
        assert_eq!(std::path::Path::new(&name), original);
        assert_eq!(deleted, Some(1_791_370_123_000));
    }
}

#[cfg(all(test, target_os = "windows"))]
#[path = "io/tests/trash_items.rs"]
mod trash_item_tests;
