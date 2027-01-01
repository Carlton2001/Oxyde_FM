//! Volume domain: drive inventory, change notifications, ejection and disk images.
use super::{MountedDiskImage, PasswordSave};
use crate::commands::volume_format::{
    FormatFailure, FormatProgress, FormatRequest, FormatTarget, VolumeUsers,
};
use crate::models::DriveInfo;

/// What the drive menu offers for a volume.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct DriveActions {
    pub unmount: bool,
    pub eject: bool,
    /// The volume can be formatted: by the system's disk utility, as Nautilus offers it,
    /// or by Oxyde's own window when `own_format`.
    pub format: bool,
    /// Oxyde's Format window formats it (`format_target`, `format_volume`), rather than
    /// the system's utility `format` opens.
    pub own_format: bool,
}

/// A filesystem that the system knows but has not mounted, an encrypted volume still locked
/// (Linux), or a phone or camera not mounted (Linux) or sharing nothing yet; `id` is what
/// `mount` takes, or `unlock` when `locked`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct UnmountedVolume {
    pub id: String,
    pub label: String,
    /// 0 for a phone, which tells its size once mounted.
    pub size: u64,
    pub removable: bool,
    /// A phone or a camera, listed as `PORTABLE_DRIVE` once it shares its files.
    pub portable: bool,
    /// Encrypted: `unlock` opens it with its password.
    pub locked: bool,
    pub file_system: Option<String>,
    /// Filesystem UUID, as `DriveInfo::volume_id`.
    pub volume_id: Option<String>,
    /// As `DriveInfo`: the volume's device node, its disk's model, kind and device.
    pub device: Option<String>,
    pub disk_model: Option<String>,
    pub media_type: Option<String>,
    pub physical_id: Option<String>,
}

impl UnmountedVolume {
    /// The volume as the drive list would show it mounted, with no mount point nor
    /// measured space: for its menu's actions and its properties.
    pub fn as_drive(&self) -> DriveInfo {
        let drive_type = if self.portable {
            super::PORTABLE_DRIVE
        } else if self.media_type.as_deref() == Some("CD/DVD") {
            "cdrom"
        } else if self.removable {
            "removable"
        } else {
            "fixed"
        };
        DriveInfo {
            path: String::new(),
            label: self.label.clone(),
            drive_type: drive_type.into(),
            total_bytes: 0,
            free_bytes: 0,
            media_type: self.media_type.clone(),
            physical_id: self.physical_id.clone(),
            remote_path: None,
            file_system: self.file_system.clone(),
            volume_bytes: self.size,
            volume_id: self.volume_id.clone(),
            device: self.device.clone(),
            disk_model: self.disk_model.clone(),
            locked: self.locked,
        }
    }
}

/// What a transfer reckons with before it writes in a folder.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct VolumeSpace {
    /// Bytes the user may still write there, quotas included.
    pub free: u64,
    /// The same for all the folders of the volume.
    pub volume: u64,
    /// A file written in the folder may take less than its size.
    pub compresses: bool,
    /// A file of the volume may be copied there without writing its content again, by the
    /// file system or by the server.
    pub shares_blocks: bool,
    /// The holes of a sparse file stay holes in its copy.
    pub keeps_holes: bool,
}

/// Where writes are refused, read in the background and consulted while rendering.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct WriteProtection {
    /// Each mount with whether it refuses writes: the innermost holding a path decides.
    pub mounts: Vec<(String, bool)>,
    /// Symbolic links at the top of a read-only drive, with their lexical target: the
    /// read-only `/` of Fedora Atomic reaches the writable `/var/home` through `/home`.
    pub links: Vec<(String, String)>,
    /// Among `mounts` that refuse writes, those whose files can still be deleted: an iPhone
    /// takes none, but lets its photos go.
    pub deletable: Vec<String>,
}

impl WriteProtection {
    /// Which of `roots` refuse writes, asked one by one.
    pub fn of_volumes(roots: &[DriveInfo]) -> Self {
        let platform = super::platform();
        Self {
            mounts: roots
                .iter()
                .map(|drive| {
                    let read_only = drive.drive_type != "remote"
                        && platform.volume_is_read_only(std::path::Path::new(&drive.path));
                    (drive.path.clone(), read_only)
                })
                .collect(),
            ..Self::default()
        }
    }
}

/// What to ask for an encrypted volume beside its password.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PasswordForm {
    /// `save_password` can keep the password.
    pub saving: bool,
    /// A VeraCrypt volume, or what may be one: `VeraCryptOptions` go with its password.
    pub veracrypt: bool,
}

/// What a VeraCrypt volume may need beside its password; ignored for the others.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct VeraCryptOptions {
    /// 0 when it was created without one.
    pub pim: u32,
    /// Opens the volume hidden in the free space of this one.
    pub hidden: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum VolumeError {
    /// The user dismissed the authentication dialog: nothing to report.
    Cancelled,
    /// Files are still open on the volume, or another program holds the phone to mount: the
    /// named processes, when they are known.
    Busy(Vec<String>),
    NotAuthorized,
    /// Windows hibernated, or shut down with Fast Startup, and left its NTFS volume in use.
    WindowsHibernated,
    /// A phone that only charges, or is locked: it is there, and holds nothing.
    SharesNothing,
    /// `mount` was given a `locked` volume whose password the system does not keep.
    PasswordRequired(PasswordForm),
    /// `unlock` was given another password than the volume's.
    WrongPassword,
    /// The volume is unlocked, and holds no filesystem to mount: LVM volumes, or nothing.
    NoFileSystem,
    /// The user's keyring keeps passwords for good only, not for the session.
    NoSessionKeyring,
    Other(String),
}

impl std::fmt::Display for VolumeError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Cancelled => formatter.write_str("Cancelled"),
            // The failure messages already say that an application uses the volume.
            Self::Busy(holders) => formatter.write_str(&holders.join(", ")),
            Self::NotAuthorized => formatter.write_str("Not authorized"),
            Self::WindowsHibernated => formatter.write_str("Windows is hibernated"),
            Self::SharesNothing => formatter.write_str("The device shares no files"),
            Self::PasswordRequired(_) => formatter.write_str("The volume needs its password"),
            Self::WrongPassword => formatter.write_str("Wrong password"),
            Self::NoFileSystem => formatter.write_str("The volume holds no known filesystem"),
            Self::NoSessionKeyring => {
                formatter.write_str("The keyring keeps nothing for the session alone")
            }
            Self::Other(detail) => formatter.write_str(detail),
        }
    }
}

/// Calls may block on the system: run them on a background worker, `actions` excepted.
pub trait Volumes: Send + Sync {
    /// Liste les points de montage / lecteurs disponibles.
    fn list(&self, skip_hardware_info: bool) -> Vec<DriveInfo>;
    /// Fast mount snapshot; detailed hardware/capacity queries run separately.
    fn roots(&self) -> Vec<DriveInfo> {
        self.list(true)
    }
    /// Every mount point, hidden ones included, when roots alone do not separate volumes.
    fn mount_points(&self) -> Vec<String> {
        Vec::new()
    }
    /// Which of `roots`, and of the mounts the list hides, refuse writes. Never stats a
    /// network drive.
    fn write_protection(&self, roots: &[DriveInfo]) -> WriteProtection {
        WriteProtection::of_volumes(roots)
    }
    /// The returned guard owns the registration. Callbacks only notify `revision`.
    fn watch(
        &self,
        _revision: std::sync::Arc<crate::utils::change_signal::ChangeSignal>,
    ) -> Result<Option<Box<dyn Send>>, String> {
        Ok(None)
    }
    /// Whether folders on `drive` are watched by polling rather than system events.
    /// Windows polls removable storage so that no handle blocks its ejection.
    fn polls(&self, drive: &DriveInfo) -> bool {
        drive.is_usb() || drive.media_type.is_none()
    }
    /// Decided from the listed drive alone, without system calls.
    fn actions(&self, drive: &DriveInfo) -> DriveActions {
        DriveActions {
            unmount: false,
            eject: drive.is_usb(),
            format: false,
            own_format: false,
        }
    }
    fn unmounted(&self) -> Vec<UnmountedVolume> {
        Vec::new()
    }
    /// Phones and cameras plugged in without a path (`PORTABLE_DRIVE`, Windows), apart from
    /// `list`. Linux mounts them: `list` has them. One that shares nothing yet is among
    /// `unmounted`, on both systems.
    fn portable(&self) -> Vec<DriveInfo> {
        Vec::new()
    }
    /// Mounts an `UnmountedVolume` and returns its mount point, or the root of a phone.
    fn mount(&self, _id: &str) -> Result<String, VolumeError> {
        Err(VolumeError::Other("Mounting is not supported".into()))
    }
    /// Unlocks a `locked` volume, mounts it and returns its mount point. Unmounting it locks
    /// it again.
    fn unlock(
        &self,
        _id: &str,
        _password: &str,
        _options: VeraCryptOptions,
    ) -> Result<String, VolumeError> {
        Err(VolumeError::Other("Unlocking is not supported".into()))
    }
    /// Keeps the password of an encrypted volume for `mount`, under `label` in the system's
    /// own list, or forgets it.
    fn save_password(
        &self,
        _id: &str,
        _password: &str,
        _save: PasswordSave,
        _label: &str,
    ) -> Result<(), VolumeError> {
        Err(VolumeError::Other(
            "Keeping passwords is not supported".into(),
        ))
    }
    /// Opens the system's own window that unlocks a `locked` drive; blocks until it closes or
    /// the drive opens.
    fn open_unlock_window(&self, _path: &str) -> Result<(), VolumeError> {
        Err(VolumeError::Other("Unlocking is not supported".into()))
    }
    fn unmount(&self, _path: &str) -> Result<(), VolumeError> {
        Err(VolumeError::Other("Unmounting is not supported".into()))
    }
    fn eject(&self, path: &str) -> Result<(), VolumeError>;
    /// Opens the system's format dialog for a drive whose `actions` offer `format`, mounted
    /// or `UnmountedVolume::as_drive`, over the native window `owner` when the system
    /// parents it. The dialog confirms, unmounts and formats; this may block until it closes.
    fn format(&self, _drive: &DriveInfo, _owner: Option<u64>) -> Result<(), VolumeError> {
        Err(VolumeError::Other("Formatting is not supported".into()))
    }
    /// What Oxyde's Format window shows of a drive whose `actions` offer `own_format`.
    fn format_target(&self, drive: &DriveInfo) -> Result<FormatTarget, VolumeError> {
        Err(VolumeError::Other(drive.path.clone()))
    }
    /// Formats as the window asked, reporting to `progress`; blocks until done.
    fn format_volume(
        &self,
        _request: &FormatRequest,
        _progress: &dyn FormatProgress,
    ) -> Result<(), FormatFailure> {
        Err(FormatFailure::Other("Formatting is not supported".into()))
    }
    /// The programs that would keep `root` from being formatted now; blocks briefly.
    fn format_users(&self, _root: &str) -> VolumeUsers {
        VolumeUsers::default()
    }
    /// The room in `folder`; None when its volume does not tell, or tells what cannot be
    /// relied on. A server out of reach may keep it waiting without end.
    fn space(&self, _folder: &std::path::Path) -> Option<VolumeSpace> {
        None
    }
    /// Where the volume holding `folder` is mounted, which may wait as `space` does.
    fn mounted_at(&self, _folder: &std::path::Path) -> Option<std::path::PathBuf> {
        None
    }
    /// The bytes the file at `path`, not followed if it is a link, takes on its volume.
    fn occupied(&self, _path: &std::path::Path) -> Option<u64> {
        None
    }
    fn physical_disk_id(&self, path: &std::path::Path) -> u64;
    fn is_ssd(&self, path: &std::path::Path) -> bool;
    /// Whether every disk behind `path` is solid-state and known to sit on an internal bus.
    /// A USB, network, card or virtual disk is not, nor one that cannot be identified.
    fn is_internal_ssd(&self, path: &std::path::Path) -> bool;
    fn mounted_disk_images(&self) -> Result<Vec<MountedDiskImage>, String>;
    fn mount_disk_image(&self, path: &str) -> Result<Vec<String>, String>;
    fn unmount_disk_image(&self, path: &str) -> Result<(), String>;
}
