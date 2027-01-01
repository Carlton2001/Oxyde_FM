//! Linux volume domain: UDisks2 inventory, unmounting and ejection, mount table fallback
//! and notifications.
use super::{
    DriveActions, MountedDiskImage, PasswordSave, UnmountedVolume, VeraCryptOptions, VolumeError,
    VolumeSpace, Volumes, WriteProtection,
};
use crate::models::DriveInfo;

mod actions;
mod apple;
pub(super) use apple::gives_originals;
mod devices;
pub(super) use devices::mount_again as mount_device_again;
pub(super) use disks::plugged;
pub(super) use usb::node_of as device_node;
mod disks;
mod fallback;
mod format;
mod holders;
mod images;
mod inventory;
mod kiod;
mod layers;
mod mounts;
pub(super) use mounts::{unescape, unescape_bytes};
mod protection;
mod secrets;
mod signals;
mod space;
mod udisks;
mod usb;
mod watch;

pub struct LinuxVolumes;

/// Shares GVfs mounted, for Oxyde or Nautilus, as GTK's sidebar lists them.
fn gvfs_shares() -> Vec<DriveInfo> {
    super::linux_gio::mounts()
        .into_iter()
        .map(|mount| DriveInfo {
            file_system: protocol(&mount.uri).map(str::to_string),
            path: mount.path.to_string_lossy().into_owned(),
            label: mount.name,
            drive_type: "remote".into(),
            total_bytes: 0,
            free_bytes: 0,
            media_type: None,
            physical_id: None,
            remote_path: Some(mount.uri),
            volume_bytes: 0,
            volume_id: None,
            device: None,
            disk_model: None,
            locked: false,
        })
        .collect()
}

fn protocol(uri: &str) -> Option<&'static str> {
    let scheme = uri.split_once("://")?.0.to_ascii_lowercase();
    Some(match scheme.as_str() {
        "smb" => "SMB",
        "sftp" => "SFTP",
        "ftp" | "ftps" => "FTP",
        "dav" | "davs" => "WebDAV",
        "afp" => "AFP",
        "nfs" => "NFS",
        _ => return None,
    })
}

/// Whether `path` is the folder of a share or a device GVfs mounted.
fn gvfs_mount(path: &str) -> bool {
    use super::linux_gio::{fuse_root, network_mount_name, on_device};
    let path = std::path::Path::new(path);
    fuse_root().is_some_and(|root| path.parent() == Some(root.as_path()))
        && (path.file_name().is_some_and(network_mount_name) || on_device(path))
}

/// Read through GVfs or a network, which may keep any call waiting.
fn answers_late(drive: &DriveInfo) -> bool {
    matches!(drive.drive_type.as_str(), "remote" | super::PORTABLE_DRIVE)
}

impl Volumes for LinuxVolumes {
    fn list(&self, skip_hardware_info: bool) -> Vec<DriveInfo> {
        let table = mounts::table();
        let mut drives = match udisks::blocks() {
            Ok(blocks) => {
                format::probe();
                let mut drives = inventory::mounted(&blocks, &inventory::Session::current());
                drives.extend(fallback::remote(&table));
                drives.extend(gvfs_shares());
                drives.extend(devices::mounted());
                drives
            }
            Err(error) => {
                static REPORTED: std::sync::Once = std::sync::Once::new();
                REPORTED.call_once(|| {
                    log::warn!("UDisks2 unavailable, listing the mount table: {error}")
                });
                let mut drives = fallback::drives(&table);
                drives.extend(gvfs_shares());
                drives.extend(devices::mounted());
                drives
            }
        };
        if !skip_hardware_info {
            // Network mounts can block statvfs indefinitely; they keep unknown capacities.
            for drive in drives.iter_mut().filter(|drive| !answers_late(drive)) {
                if let Ok(stats) = rustix::fs::statvfs(drive.path.as_str()) {
                    drive.total_bytes = stats.f_blocks.saturating_mul(stats.f_frsize);
                    drive.free_bytes = stats.f_bavail.saturating_mul(stats.f_frsize);
                }
            }
        }
        drives
    }

    fn space(&self, folder: &std::path::Path) -> Option<VolumeSpace> {
        space::space(folder)
    }

    fn mounted_at(&self, folder: &std::path::Path) -> Option<std::path::PathBuf> {
        space::mounted_at(folder)
    }

    fn occupied(&self, path: &std::path::Path) -> Option<u64> {
        space::occupied(path)
    }

    fn mount_points(&self) -> Vec<String> {
        mounts::mount_points()
    }

    fn write_protection(&self, roots: &[DriveInfo]) -> WriteProtection {
        let mut protection = protection::write_protection(&mounts::table(), roots);
        devices::protect(&mut protection);
        protection
    }

    fn watch(
        &self,
        revision: std::sync::Arc<crate::utils::change_signal::ChangeSignal>,
    ) -> Result<Option<Box<dyn Send>>, String> {
        watch::start(revision).map(|watch| Some(Box::new(watch) as Box<dyn Send>))
    }

    /// inotify keeps nothing open and sees local changes, FUSE mounts included; only a
    /// network share changed by another machine needs polling. What a phone changes
    /// itself shows on F5: listing it again and again would keep it busy.
    fn polls(&self, drive: &DriveInfo) -> bool {
        drive.drive_type == "remote"
    }

    /// As GTK's places sidebar: a removable or optical drive is ejected, another volume
    /// unmounted. Without UDisks2, the mount table offers neither. As Nautilus, a volume
    /// with a device can be formatted when Disks is there.
    fn actions(&self, drive: &DriveInfo) -> DriveActions {
        if gvfs_mount(&drive.path) {
            return DriveActions {
                unmount: true,
                ..DriveActions::default()
            };
        }
        if !udisks::available() || drive.path == "/" || answers_late(drive) {
            return DriveActions::default();
        }
        // An unmounted volume (`UnmountedVolume::as_drive`) has nothing to release.
        let mounted = !drive.path.is_empty();
        let eject = matches!(drive.drive_type.as_str(), "removable" | "cdrom");
        DriveActions {
            unmount: mounted && !eject,
            eject: mounted && eject,
            format: drive.device.is_some() && format::available(),
            own_format: false,
        }
    }

    fn unmounted(&self) -> Vec<UnmountedVolume> {
        let mut volumes = udisks::blocks()
            .map(|blocks| inventory::unmounted(&blocks, &inventory::Session::current()))
            .unwrap_or_default();
        volumes.extend(devices::unmounted());
        volumes
    }

    fn mount(&self, id: &str) -> Result<String, VolumeError> {
        if devices::is_device(id) {
            return devices::mount(id);
        }
        actions::mount(id)
    }

    fn unlock(
        &self,
        id: &str,
        password: &str,
        options: VeraCryptOptions,
    ) -> Result<String, VolumeError> {
        actions::unlock(id, password, options)
    }

    fn save_password(
        &self,
        id: &str,
        password: &str,
        save: PasswordSave,
        label: &str,
    ) -> Result<(), VolumeError> {
        actions::save_password(id, password, save, label)
    }

    fn unmount(&self, path: &str) -> Result<(), VolumeError> {
        if gvfs_mount(path) {
            return super::linux_gio::unmount(std::path::Path::new(path));
        }
        // A mounted image releases its loop device too, as from the image's own menu.
        if let Some(image) = udisks::blocks()
            .ok()
            .and_then(|blocks| images::image_at(&blocks, path))
        {
            return images::unmount(std::path::Path::new(&image));
        }
        actions::unmount(path)
    }

    fn eject(&self, path: &str) -> Result<(), VolumeError> {
        actions::eject(path)
    }

    fn format(&self, drive: &DriveInfo, _owner: Option<u64>) -> Result<(), VolumeError> {
        if !self.actions(drive).format {
            return Err(VolumeError::Other("This volume cannot be formatted".into()));
        }
        format::open(drive.device.as_deref().unwrap_or_default())
    }

    fn physical_disk_id(&self, path: &std::path::Path) -> u64 {
        disks::disk(path).id
    }

    fn is_ssd(&self, path: &std::path::Path) -> bool {
        disks::disk(path).ssd
    }

    fn is_internal_ssd(&self, path: &std::path::Path) -> bool {
        disks::disk(path).internal_ssd
    }

    fn mounted_disk_images(&self) -> Result<Vec<MountedDiskImage>, String> {
        udisks::blocks()
            .map(|blocks| images::mounted(&blocks))
            .map_err(|error| error.to_string())
    }
    fn mount_disk_image(&self, path: &str) -> Result<Vec<String>, String> {
        images::mount(std::path::Path::new(path)).map_err(|error| error.to_string())
    }
    fn unmount_disk_image(&self, path: &str) -> Result<(), String> {
        images::unmount(std::path::Path::new(path)).map_err(|error| error.to_string())
    }
}

#[cfg(test)]
#[path = "linux_volumes/tests/encrypted.rs"]
mod encrypted_tests;
