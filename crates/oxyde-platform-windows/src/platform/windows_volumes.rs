//! Windows volume domain: assembles drives, hardware queries and disk images.
use super::{
    DriveActions, MountedDiskImage, UnmountedVolume, VolumeError, VolumeSpace, Volumes,
    WriteProtection,
};
use crate::commands::volume_format::{
    FormatFailure, FormatProgress, FormatRequest, FormatTarget, VolumeUsers,
};
use crate::models::DriveInfo;

pub struct WindowsVolumes;

impl Volumes for WindowsVolumes {
    fn list(&self, skip_hardware_info: bool) -> Vec<DriveInfo> {
        super::windows_drives::list_drives(skip_hardware_info)
    }

    fn roots(&self) -> Vec<DriveInfo> {
        super::windows_drives::list_drive_roots()
    }

    fn portable(&self) -> Vec<DriveInfo> {
        super::windows_portable::drives()
    }

    fn unmounted(&self) -> Vec<UnmountedVolume> {
        super::windows_portable::unshared()
    }

    fn mount(&self, id: &str) -> Result<String, VolumeError> {
        super::windows_portable::shared(id)
    }

    fn open_unlock_window(&self, path: &str) -> Result<(), VolumeError> {
        super::windows_bitlocker::open_unlock_window(path)
    }

    fn write_protection(&self, roots: &[DriveInfo]) -> WriteProtection {
        let mut protection = WriteProtection::of_volumes(roots);
        super::windows_portable::protect(&mut protection);
        protection
    }

    fn mount_points(&self) -> Vec<String> {
        mount_points()
    }

    fn watch(
        &self,
        revision: std::sync::Arc<crate::utils::change_signal::ChangeSignal>,
    ) -> Result<Option<Box<dyn Send>>, String> {
        super::windows_drives::watch_drive_changes(revision).map(Some)
    }

    /// As Explorer: USB drives and discs eject, local drives with a letter format, removable
    /// ones in Oxyde's window and the others in Disk Management.
    fn actions(&self, drive: &DriveInfo) -> DriveActions {
        DriveActions {
            unmount: false,
            eject: drive.is_usb() || drive.drive_type == "cdrom",
            format: super::windows_format::letter(drive).is_some(),
            own_format: super::windows_format::own(drive),
        }
    }

    fn eject(&self, path: &str) -> Result<(), VolumeError> {
        if super::windows_drives::is_disc_drive(path) {
            super::windows_format::eject_disc(path)
        } else {
            super::windows_drives::eject_drive(path)
        }
    }

    fn format(&self, drive: &DriveInfo, owner: Option<u64>) -> Result<(), VolumeError> {
        super::windows_format::open_disk_management(drive, owner)
    }

    fn format_target(&self, drive: &DriveInfo) -> Result<FormatTarget, VolumeError> {
        super::windows_format::target(drive)
    }

    fn format_volume(
        &self,
        request: &FormatRequest,
        progress: &dyn FormatProgress,
    ) -> Result<(), FormatFailure> {
        super::windows_format::format_volume(request, progress)
    }

    fn format_users(&self, root: &str) -> VolumeUsers {
        super::windows_format::format_users(root)
    }

    fn space(&self, folder: &std::path::Path) -> Option<VolumeSpace> {
        super::windows_volume_space::space(folder)
    }

    fn mounted_at(&self, folder: &std::path::Path) -> Option<std::path::PathBuf> {
        super::windows_no_reparse::volume_path(folder)
    }

    fn occupied(&self, path: &std::path::Path) -> Option<u64> {
        super::windows_volume_space::occupied(path)
    }

    fn physical_disk_id(&self, path: &std::path::Path) -> u64 {
        super::hardware::get_physical_disk_id(path)
    }

    fn is_ssd(&self, path: &std::path::Path) -> bool {
        super::hardware::is_ssd(path)
    }

    fn is_internal_ssd(&self, path: &std::path::Path) -> bool {
        super::hardware::is_internal_ssd(path)
    }

    fn mounted_disk_images(&self) -> Result<Vec<MountedDiskImage>, String> {
        super::windows_disk_images::mounted_images()
    }

    fn mount_disk_image(&self, path: &str) -> Result<Vec<String>, String> {
        super::windows_disk_images::mount(path)
    }

    fn unmount_disk_image(&self, path: &str) -> Result<(), String> {
        super::windows_disk_images::unmount(path)
    }
}

/// Every drive and folder where a local volume is mounted, e.g. `C:\` and `C:\Data\`.
fn mount_points() -> Vec<String> {
    use windows::core::PCWSTR;
    use windows::Win32::Storage::FileSystem::{
        FindFirstVolumeW, FindNextVolumeW, FindVolumeClose, GetVolumePathNamesForVolumeNameW,
    };
    let mut volume = [0u16; 64];
    let Ok(search) = (unsafe { FindFirstVolumeW(&mut volume) }) else {
        return Vec::new();
    };
    let mut points = Vec::new();
    let mut names = vec![0u16; 1024];
    loop {
        let mut required = 0;
        let listed = loop {
            match unsafe {
                GetVolumePathNamesForVolumeNameW(
                    PCWSTR(volume.as_ptr()),
                    Some(&mut names),
                    &mut required,
                )
            } {
                Ok(()) => break true,
                Err(_) if required as usize > names.len() && required <= 1 << 20 => {
                    names.resize(required as usize, 0)
                }
                Err(_) => break false,
            }
        };
        if listed {
            points.extend(
                names
                    .split(|c| *c == 0)
                    .take_while(|name| !name.is_empty())
                    .map(String::from_utf16_lossy),
            );
        }
        if unsafe { FindNextVolumeW(search, &mut volume) }.is_err() {
            break;
        }
    }
    let _ = unsafe { FindVolumeClose(search) };
    points.sort();
    points.dedup();
    points
}
