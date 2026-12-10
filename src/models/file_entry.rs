use crate::models::CommandError;
use std::path::Path;
use std::time::SystemTime;

#[derive(Debug, Clone, Default)]
pub struct NetworkDetails {
    pub category: String,
    pub workgroup: String,
    pub location: String,
    /// A recent server the network did not announce, which the user can forget.
    pub recent: bool,
}

/// Broad native category, resolved by extension outside the UI thread.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NativeFileKind {
    Documents,
    Images,
    Audio,
    Video,
    Archives,
    Applications,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CloudStatus {
    OnlineOnly,
    LocallyAvailable,
    AlwaysAvailable,
    SyncPending,
    Syncing,
}

/// Requested availability of a cloud file or directory on this device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CloudAvailability {
    Offline,
    OnlineOnly,
}

impl CloudAvailability {
    pub fn is_confirmed_by(self, status: CloudStatus) -> bool {
        matches!(
            (self, status),
            (Self::Offline, CloudStatus::AlwaysAvailable)
                | (Self::OnlineOnly, CloudStatus::OnlineOnly)
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct FileEntry {
    pub native_kind: Option<NativeFileKind>,
    /// Creation timestamp in Unix milliseconds, absent when unavailable.
    pub created: Option<u64>,
    /// Full-resolution filesystem stamp captured by the listing/search worker.
    /// Virtual entries and sources without filesystem metadata leave this unset.
    pub content_stamp: Option<FileStamp>,
    /// Known origin from archive listing/search. None for real filesystem entries.
    /// Shared within a listing; UI capability checks require no filesystem I/O.
    pub archive_path: Option<std::sync::Arc<std::path::PathBuf>>,
    pub network_details: Option<NetworkDetails>,
    pub name: String,
    pub path: String,
    pub is_dir: bool,
    pub is_hidden: bool,
    pub is_system: bool,
    pub is_symlink: bool,
    /// A symbolic link whose target cannot be reached.
    pub is_broken_link: bool,
    pub is_junction: bool,
    /// Content kept by a cloud provider or offline files: reading it downloads it.
    pub is_cloud_placeholder: bool,
    pub cloud_status: Option<CloudStatus>,
    pub size: u64,
    pub folders_count: Option<u64>,
    pub files_count: Option<u64>,
    pub modified: u64,
    pub is_calculated: bool,
    pub original_path: Option<String>,
    pub deleted_time: Option<i64>,
    /// Unix permission and special bits (`0o7777`), without the file type; a link
    /// shows its target's. None outside Unix and for virtual entries.
    pub mode: Option<u32>,
}

/// File revision used by asynchronous consumers; this does not establish object identity.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct FileStamp {
    pub length: u64,
    pub modified: SystemTime,
}

impl FileStamp {
    pub fn from_metadata(metadata: &std::fs::Metadata) -> Option<Self> {
        Some(Self {
            length: metadata.len(),
            modified: metadata.modified().ok()?,
        })
    }

    /// Worker-only: a file link previews its target, so use that target's stamp.
    pub fn for_entry(path: &Path, metadata: &std::fs::Metadata) -> Option<Self> {
        if metadata.file_type().is_symlink() {
            Self::from_metadata(&std::fs::metadata(path).ok()?)
        } else {
            Self::from_metadata(metadata)
        }
    }
}

impl FileEntry {
    pub(crate) fn with_cloud_status(mut self, status: Option<CloudStatus>) -> Self {
        self.cloud_status = status;
        self.is_cloud_placeholder |= status == Some(CloudStatus::OnlineOnly);
        self
    }

    pub fn is_navigable_archive(&self) -> bool {
        !self.is_dir
            && self.archive_path.is_none()
            && crate::utils::archive::navigable_format(Path::new(&self.path))
    }
    pub fn is_writable_archive(&self) -> bool {
        !self.is_dir
            && self.archive_path.is_none()
            && crate::utils::archive::writable_format(Path::new(&self.path))
    }
    pub fn is_disk_image(&self) -> bool {
        !self.is_dir
            && self.archive_path.is_none()
            && crate::utils::disk_image::disk_image_format(Path::new(&self.path))
    }
    /// A disk image this system can mount, as offered in its context menu.
    pub fn can_mount_disk_image(&self) -> bool {
        self.is_disk_image() && crate::utils::disk_image::mountable(Path::new(&self.path))
    }
    pub fn needs_mount_for_browsing(&self) -> bool {
        self.is_disk_image() && crate::utils::disk_image::mount_format(Path::new(&self.path))
    }
    /// The entry's own name is not UTF-8; `name` shows it with U+FFFD.
    pub fn has_invalid_name(&self) -> bool {
        Path::new(&self.path)
            .file_name()
            .is_some_and(|name| crate::utils::path_text::is_encoded(&name.to_string_lossy()))
    }
}

#[cfg(test)]
#[path = "file_entry/tests/archive_capabilities.rs"]
mod archive_capability_tests;

#[cfg(test)]
#[path = "file_entry/tests/content_stamps.rs"]
mod content_stamp_tests;

#[derive(Debug, Clone)]
pub struct ShortcutInfo {
    pub target: String,
    pub arguments: String,
    pub working_dir: String,
    pub description: String,
    pub run_window: i32,
}

#[derive(Debug, Clone)]
pub struct FileProperties {
    pub name: String,
    pub path: String,
    pub parent: String,
    pub is_dir: bool,
    pub size: u64,
    pub is_calculated: bool,
    pub created: u64,
    pub modified: u64,
    pub accessed: u64,
    pub original_path: Option<String>,
    /// Milliseconds since the Unix epoch, matching the other property timestamps.
    pub deleted_time: Option<i64>,
    pub folders_count: Option<u64>,
    pub files_count: Option<u64>,
    pub shortcut: Option<ShortcutInfo>,
    /// Target text of a symbolic link, outside Windows.
    pub link_target: Option<String>,
    pub is_broken_link: bool,
    /// Unix permissions for the Permissions tab, outside Windows.
    pub permissions: Option<crate::models::permissions::UnixPermissions>,
    /// Type from the system's MIME database, outside Windows; filled in the
    /// interface language by `describe_mime_type`.
    pub mime_type: Option<MimeType>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MimeType {
    /// For example `image/png`.
    pub name: String,
    /// For example « image PNG »; None when the database has no description.
    pub description: Option<String>,
    /// Programs and text may run: Nautilus offers execution for these types only.
    pub can_be_executable: bool,
}

#[derive(Debug, Clone)]
pub struct FolderSizeResult {
    pub size: u64,
    pub folders_count: u64,
    pub files_count: u64,
}

#[derive(Debug, Clone)]
pub struct SidebarNode {
    pub name: String,
    pub path: String,
    pub is_hidden: bool,
    pub is_system: bool,
    pub has_subdirs: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DriveInfo {
    pub path: String,
    pub label: String,
    pub drive_type: String,
    pub total_bytes: u64,
    pub free_bytes: u64,
    /// SSD, HDD, USB-SSD, USB, CD/DVD, IMAGE or NAS, as known.
    pub media_type: Option<String>,
    /// The physical disk: `Disk 1` on Windows, its device node (`/dev/nvme1n1`) on Linux.
    pub physical_id: Option<String>,
    pub remote_path: Option<String>,
    /// Display name of the volume format, such as NTFS, FAT32 or ext4.
    pub file_system: Option<String>,
    /// Partition size, which names a volume without label; 0 when unknown.
    pub volume_bytes: u64,
    /// Filesystem UUID (Linux), which keeps the name the user gives the volume in Oxyde
    /// across mounts; `None` where the system tells none.
    pub volume_id: Option<String>,
    /// The volume's device node (Linux `/dev/nvme1n1p3`).
    pub device: Option<String>,
    /// Make and model of the physical disk holding the volume.
    pub disk_model: Option<String>,
}

impl DriveInfo {
    pub fn is_usb(&self) -> bool {
        self.drive_type == "removable"
            || self
                .media_type
                .as_deref()
                .is_some_and(|media| media.starts_with("USB"))
    }
}

#[derive(Debug, Clone)]
pub struct QuickAccessItem {
    pub name: String,
    pub path: String,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WinMenuItem {
    pub id: i32,
    pub label: String,
    pub verb: Option<String>,
    pub has_submenu: bool,
    /// This command comes from the displayed folder's own sharing submenu.
    pub is_folder_sharing_command: bool,
    pub children: Vec<WinMenuItem>,
    /// The bitmap Windows shows beside the entry.
    pub icon: Option<MenuIcon>,
    /// A submenu its extension fills only when it opens: its number in the menu's session,
    /// to ask for its entries then. `children` stays empty until they come.
    pub lazy: Option<u32>,
}

/// A Windows menu read once and kept by the Shell for its commands and late submenus.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct NativeMenu {
    pub session: u64,
    pub items: Vec<WinMenuItem>,
}

/// A Windows menu bitmap, in BGRA order as the Shell's New submenu gives it. Copies of an
/// entry share it, and with it what the interface made of it once (`rendered`).
#[derive(Clone)]
pub struct MenuIcon(std::sync::Arc<MenuIconData>);

struct MenuIconData {
    pixels: image::RgbaImage,
    rendered: std::sync::OnceLock<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
}

impl MenuIcon {
    pub fn new(pixels: image::RgbaImage) -> Self {
        Self(std::sync::Arc::new(MenuIconData {
            pixels,
            rendered: std::sync::OnceLock::new(),
        }))
    }

    pub fn pixels(&self) -> &image::RgbaImage {
        &self.0.pixels
    }

    /// `make` applied to the pixels on the first call; later calls share its result.
    /// `None` if an earlier call made another type.
    pub fn rendered<T: std::any::Any + Send + Sync>(
        &self,
        make: impl FnOnce(&image::RgbaImage) -> T,
    ) -> Option<std::sync::Arc<T>> {
        self.0
            .rendered
            .get_or_init(|| std::sync::Arc::new(make(&self.0.pixels)))
            .clone()
            .downcast()
            .ok()
    }
}

impl PartialEq for MenuIcon {
    fn eq(&self, other: &Self) -> bool {
        std::sync::Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for MenuIcon {}

impl std::fmt::Debug for MenuIcon {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (width, height) = self.0.pixels.dimensions();
        write!(formatter, "MenuIcon({width}x{height})")
    }
}

#[derive(Debug, Clone)]
pub struct ConflictEntry {
    pub name: String,
    pub source: FileEntry,
    pub target: FileEntry,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum ConflictAction {
    Replace,
    Skip,
}

#[derive(Debug, Clone)]
pub struct TrashEntry {
    pub name: String,
    pub original_path: String,
    pub deleted_time: u64,
    pub is_dir: bool,
    pub size: u64,
    pub path: String,
    pub modified: u64,
}

#[derive(Debug, Clone)]
pub struct NetResource {
    pub network_details: Option<NetworkDetails>,
    pub name: String,
    pub remote_path: String,
    pub resource_type: u32, // 1 = Disk, 2 = Print, etc.
    pub is_media_device: Option<bool>,
}

pub fn get_file_entry_from_path(path: &Path) -> Result<FileEntry, CommandError> {
    // Use symlink_metadata to get attributes of the link itself (e.g. Hidden/System on 'Documents and Settings')
    let metadata =
        std::fs::symlink_metadata(path).map_err(|e| CommandError::IoError(e.to_string()))?;
    Ok(file_entry_from_metadata(path, &metadata))
}

pub(crate) fn file_entry_from_metadata(path: &Path, metadata: &std::fs::Metadata) -> FileEntry {
    let name = path
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let modified = metadata
        .modified()
        .unwrap_or(SystemTime::UNIX_EPOCH)
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64;

    let (is_hidden, is_system, is_reparse_point) =
        crate::utils::get_file_attributes(metadata, &name);

    let is_symlink = metadata.file_type().is_symlink();

    // For is_dir, we want to know if it behaves like a directory.
    // On Windows, a Junction/SymlinkDir has the Directory attribute in its symlink_metadata too.
    // Unix describes the link itself: follow it, so that a link to a folder opens like one
    // and a link to a file shows that file's size. A broken link stays a plain link.
    #[cfg(not(target_os = "windows"))]
    let target = is_symlink.then(|| std::fs::metadata(path).ok()).flatten();
    #[cfg(target_os = "windows")]
    let target: Option<std::fs::Metadata> = None;
    let is_dir = target
        .as_ref()
        .map_or(metadata.is_dir(), std::fs::Metadata::is_dir)
        || is_directory_link(metadata, is_reparse_point);

    // Junctions and directory symlinks are name-surrogate reparse points, which std
    // reports as symlinks. Other reparse tags mark ordinary folders that Explorer
    // opens and measures: the OneDrive root and other cloud sync roots, deduplicated
    // or WCI folders. Calling them junctions kept them out of size calculations.
    let is_junction = is_symlink && is_directory_link(metadata, is_reparse_point);

    // Retrieve size: if it's a file, get len. If symlink/junction, size is usually 0/irrelevant for listing.
    let size = if is_dir {
        0
    } else {
        target.as_ref().unwrap_or(metadata).len()
    };

    FileEntry {
        native_kind: None,
        created: metadata
            .created()
            .ok()
            .and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
            .and_then(|duration| duration.as_millis().try_into().ok()),
        content_stamp: FileStamp::for_entry(path, metadata),
        archive_path: None,
        name,
        path: crate::utils::path_text::encode(path),
        is_dir,
        is_hidden,
        is_system,
        is_symlink,
        is_broken_link: is_symlink && cfg!(not(target_os = "windows")) && target.is_none(),
        is_junction,
        is_cloud_placeholder: is_cloud_placeholder(metadata),
        cloud_status: None,
        size,
        folders_count: None,
        files_count: None,
        modified,
        is_calculated: false,
        original_path: None,
        network_details: None,
        deleted_time: None,
        mode: unix_mode(target.as_ref().unwrap_or(metadata)),
    }
}

/// A file whose content is not on this disk (OneDrive Files On-Demand, offline files):
/// opening it for reading triggers a download.
#[cfg(target_os = "windows")]
pub(crate) fn is_cloud_placeholder(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x40000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    metadata.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}
#[cfg(not(target_os = "windows"))]
pub(crate) fn is_cloud_placeholder(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// Whether a Windows junction or folder link, which Rust does not report as a directory.
pub(crate) fn is_directory_link(metadata: &std::fs::Metadata, is_reparse_point: bool) -> bool {
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::MetadataExt;
        const FILE_ATTRIBUTE_DIRECTORY: u32 = 0x10;
        is_reparse_point && metadata.file_attributes() & FILE_ATTRIBUTE_DIRECTORY != 0
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = (metadata, is_reparse_point);
        false
    }
}

/// Permission bits for the details column, read from metadata already fetched.
pub(crate) fn unix_mode(metadata: &std::fs::Metadata) -> Option<u32> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        Some(metadata.permissions().mode() & 0o7777)
    }
    #[cfg(not(unix))]
    {
        let _ = metadata;
        None
    }
}

#[cfg(test)]
#[path = "file_entry/tests/listing_metadata.rs"]
mod listing_metadata_tests;

#[cfg(test)]
#[path = "file_entry/tests/cloud_placeholders.rs"]
mod cloud_placeholder_tests;
