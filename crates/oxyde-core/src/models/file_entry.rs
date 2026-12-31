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

/// What a duplicate search knows of the contents of a group.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DuplicateContent {
    /// Only the names or the sizes were compared.
    #[default]
    NotCompared,
    Identical,
    /// Compared, and like no other file of the group.
    Different,
}

/// What an archive says of a member that is neither a plain file nor a folder. The text
/// comes from the archive: shown and resolved inside it, never followed on the disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ArchiveMember {
    /// A symbolic link and its target. None when the archive keeps it with the content,
    /// which a listing does not decode (7z, encrypted ZIP).
    SymbolicLink(Option<Box<str>>),
    /// The same file as an earlier member, whose name it gives.
    HardLink(Box<str>),
    /// A link whose target cannot be read, or not represented here.
    UnreadableLink,
    /// A pipe, a socket or a device.
    Special,
}

impl ArchiveMember {
    pub fn target(&self) -> Option<&str> {
        match self {
            Self::SymbolicLink(target) => target.as_deref(),
            Self::HardLink(target) => Some(target),
            Self::UnreadableLink | Self::Special => None,
        }
    }
}

/// The group of a duplicate search a file belongs to.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub struct DuplicateMember {
    /// The group's rank in the results.
    pub group: u32,
    /// Its part, once comparing the contents has told some of its files apart.
    pub part: u32,
    pub content: DuplicateContent,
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
    /// Set for the links and the special files of an archive.
    pub archive_member: Option<Box<ArchiveMember>>,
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
    /// The file's group in the results of a duplicate search, unset elsewhere.
    pub duplicate: Option<DuplicateMember>,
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
    pub fn with_cloud_status(mut self, status: Option<CloudStatus>) -> Self {
        self.cloud_status = status;
        self.is_cloud_placeholder |= status == Some(CloudStatus::OnlineOnly);
        self
    }

    /// Files of a phone or a camera are browsed and mounted by no path.
    fn has_system_path(&self) -> bool {
        self.archive_path.is_none() && crate::utils::portable_path::segments(&self.path).is_none()
    }
    /// The format of an archive of the system, by its name.
    pub fn archive_format(&self) -> Option<crate::utils::archive::ArchiveFormat> {
        if self.is_dir || !self.has_system_path() {
            return None;
        }
        crate::utils::archive::ArchiveFormat::from_path(Path::new(&self.path))
    }
    pub fn is_navigable_archive(&self) -> bool {
        self.archive_format().is_some()
    }
    pub fn is_writable_archive(&self) -> bool {
        self.archive_format()
            .is_some_and(crate::utils::archive::ArchiveFormat::writable)
    }
    pub fn is_disk_image(&self) -> bool {
        !self.is_dir
            && self.has_system_path()
            && crate::utils::disk_image::disk_image_format(Path::new(&self.path))
    }
    /// A disk image this system can mount, as offered in its context menu.
    pub fn can_mount_disk_image(&self) -> bool {
        self.is_disk_image() && crate::utils::disk_image::mountable(Path::new(&self.path))
    }
    pub fn needs_mount_for_browsing(&self) -> bool {
        crate::utils::disk_image::mount_format(Path::new(&self.path)) && self.is_disk_image()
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
    /// Encrypted and still locked: the system knows the volume, and reads nothing of it.
    pub locked: bool,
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
    width: u32,
    height: u32,
    pixels: Vec<u8>,
    rendered: std::sync::OnceLock<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
}

impl MenuIcon {
    /// Accepts exactly four bytes per pixel, in Shell BGRA order.
    ///
    /// ```
    /// use oxyde_core::models::MenuIcon;
    /// assert!(MenuIcon::new(1, 1, vec![0; 3]).is_none());
    /// let icon = MenuIcon::new(1, 1, vec![10, 20, 30, 255]).unwrap();
    /// let pixel = icon.rendered(|w, h, bytes| ((w, h), bytes.to_vec())).unwrap();
    /// assert_eq!(*pixel, ((1, 1), vec![10, 20, 30, 255]));
    /// let cached = icon.clone().rendered(|_, _, _| -> ((u32, u32), Vec<u8>) { unreachable!() }).unwrap();
    /// assert!(std::sync::Arc::ptr_eq(&pixel, &cached));
    /// ```
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Option<Self> {
        let bytes = (width as usize)
            .checked_mul(height as usize)?
            .checked_mul(4)?;
        if bytes != pixels.len() {
            return None;
        }
        Some(Self(std::sync::Arc::new(MenuIconData {
            width,
            height,
            pixels,
            rendered: std::sync::OnceLock::new(),
        })))
    }

    pub fn pixels(&self) -> &[u8] {
        &self.0.pixels
    }

    /// `make` applied to the pixels on the first call; later calls share its result.
    /// `None` if an earlier call made another type.
    pub fn rendered<T: std::any::Any + Send + Sync>(
        &self,
        make: impl FnOnce(u32, u32, &[u8]) -> T,
    ) -> Option<std::sync::Arc<T>> {
        self.0
            .rendered
            .get_or_init(|| std::sync::Arc::new(make(self.0.width, self.0.height, self.pixels())))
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
        let (width, height) = (self.0.width, self.0.height);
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
    /// The incoming item takes a free name, and a folder all it holds with it.
    KeepBoth,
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

/// A file whose content is not on this disk (OneDrive Files On-Demand, offline files):
/// opening it for reading triggers a download.
#[cfg(target_os = "windows")]
pub fn is_cloud_placeholder(metadata: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    const OFFLINE: u32 = 0x1000;
    const RECALL_ON_OPEN: u32 = 0x40000;
    const RECALL_ON_DATA_ACCESS: u32 = 0x400000;
    metadata.file_attributes() & (OFFLINE | RECALL_ON_OPEN | RECALL_ON_DATA_ACCESS) != 0
}
#[cfg(not(target_os = "windows"))]
pub fn is_cloud_placeholder(_metadata: &std::fs::Metadata) -> bool {
    false
}

/// Whether a Windows junction or folder link, which Rust does not report as a directory.
pub fn is_directory_link(metadata: &std::fs::Metadata, is_reparse_point: bool) -> bool {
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
pub fn unix_mode(metadata: &std::fs::Metadata) -> Option<u32> {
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
