pub use oxyde_platform_api::platform::hardware_paths::is_network_path;
use oxyde_platform_api::platform::hardware_paths::{drive_letter, plain_path};
use std::path::Path;

use std::{
    collections::hash_map::DefaultHasher,
    hash::{Hash, Hasher},
};
use windows::core::PCWSTR;
use windows::Win32::Foundation::{CloseHandle, HANDLE};
use windows::Win32::Storage::FileSystem::{
    BusTypeAta, BusTypeNvme, BusTypeRAID, BusTypeSata, BusTypeUfs, CreateFileW,
    GetVolumeNameForVolumeMountPointW, GetVolumePathNameW, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_SHARE_READ, FILE_SHARE_WRITE, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, OPEN_EXISTING,
    STORAGE_BUS_TYPE,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, StorageDeviceSeekPenaltyProperty,
    DEVICE_SEEK_PENALTY_DESCRIPTOR, DISK_EXTENT, IOCTL_STORAGE_GET_DEVICE_NUMBER,
    IOCTL_STORAGE_QUERY_PROPERTY, STORAGE_DEVICE_DESCRIPTOR, STORAGE_DEVICE_NUMBER,
    STORAGE_PROPERTY_QUERY, VOLUME_DISK_EXTENTS,
};
use windows::Win32::System::IO::DeviceIoControl;

/// Linux answers from `linux_volumes::disks`.
pub fn get_physical_disk_id(path: &Path) -> u64 {
    let path_str = plain_path(path);
    if let Some(stripped) = path_str.strip_prefix(r"\\") {
        // UNC path: one ID per server, high bit set for network IDs.
        let Some(host) = stripped.split('\\').next() else {
            return 0;
        };
        let mut hasher = DefaultHasher::new();
        host.hash(&mut hasher);
        return hasher.finish() | (1u64 << 63);
    }
    let Some(letter) = drive_letter(&path_str) else {
        return 0;
    };
    // Callers ask once per file: the files of one folder share its answer.
    let folder = Path::new(&*path_str)
        .parent()
        .unwrap_or(Path::new(&*path_str))
        .to_path_buf();
    if let Some(id) = DISK_IDS.get(&folder) {
        return id;
    }
    let volume = folder_mounted_volume(&path_str);
    let device = volume.clone().unwrap_or_else(|| format!(r"\\.\{letter}:"));
    let id = with_device(&device, device_number).unwrap_or_else(|| match volume {
        // A volume mounted in a folder must not share the throttle of its host drive.
        Some(volume) => {
            let mut hasher = DefaultHasher::new();
            volume.hash(&mut hasher);
            hasher.finish() | (1u64 << 62)
        }
        None => letter as u64 + 1000,
    });
    DISK_IDS.insert(folder, id);
    id
}

/// Linux answers from `linux_volumes::disks`.
pub fn is_ssd(path: &Path) -> bool {
    if is_network_path(path) {
        return false;
    }
    let path_str = plain_path(path);
    let Some(letter) = drive_letter(&path_str) else {
        return false;
    };
    let device = folder_mounted_volume(&path_str).unwrap_or_else(|| format!(r"\\.\{letter}:"));
    with_device(&device, no_seek_penalty).unwrap_or(false)
}

/// Every disk of the volume must qualify: a spanned volume is as slow as its slowest disk.
/// Linux answers from `linux_volumes::disks`.
pub fn is_internal_ssd(path: &Path) -> bool {
    if is_network_path(path) {
        return false;
    }
    let path_str = plain_path(path);
    let Some(letter) = drive_letter(&path_str) else {
        return false;
    };
    let volume = folder_mounted_volume(&path_str).unwrap_or_else(|| format!(r"\\.\{letter}:"));
    let disks = with_device(&volume, volume_disks).unwrap_or_default();
    !disks.is_empty()
        && disks.into_iter().all(|disk| {
            with_device(&format!(r"\\.\PhysicalDrive{disk}"), |handle| {
                Some(on_internal_bus(handle)? && no_seek_penalty(handle)?)
            })
            .unwrap_or(false)
        })
}

/// Answers per folder, kept briefly: a drive can be replugged or remounted.
struct FolderCache(
    std::sync::LazyLock<
        std::sync::Mutex<std::collections::HashMap<std::path::PathBuf, (u64, std::time::Instant)>>,
    >,
);

static DISK_IDS: FolderCache = FolderCache(std::sync::LazyLock::new(Default::default));

impl FolderCache {
    const LIFETIME: std::time::Duration = std::time::Duration::from_secs(30);
    const CAPACITY: usize = 4096;

    fn get(&self, folder: &Path) -> Option<u64> {
        let cache = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        cache
            .get(folder)
            .filter(|(_, at)| at.elapsed() < Self::LIFETIME)
            .map(|(id, _)| *id)
    }

    fn insert(&self, folder: std::path::PathBuf, id: u64) {
        let mut cache = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if cache.len() >= Self::CAPACITY {
            cache.retain(|_, (_, at)| at.elapsed() < Self::LIFETIME);
            if cache.len() >= Self::CAPACITY {
                cache.clear();
            }
        }
        cache.insert(folder, (id, std::time::Instant::now()));
    }
}

/// `\\?\Volume{…}` when `path` lies on a volume mounted in a folder such as
/// `C:\mnt\hdd\`; `None` on a drive root, where the letter names the volume.
fn folder_mounted_volume(path: &str) -> Option<String> {
    let wide = crate::utils::path_text::wide(path).ok()?;
    let mut mount = vec![0u16; wide.len() + 1];
    unsafe { GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut mount) }.ok()?;
    if mount.iter().position(|c| *c == 0)? <= 3 {
        return None;
    }
    let mut volume = [0u16; 64];
    unsafe { GetVolumeNameForVolumeMountPointW(PCWSTR(mount.as_ptr()), &mut volume) }.ok()?;
    let length = volume.iter().position(|c| *c == 0)?;
    let name = String::from_utf16(&volume[..length]).ok()?;
    // Without its final separator the name opens the volume device, not its root folder.
    Some(name.trim_end_matches('\\').to_owned())
}

fn with_device<T>(device: &str, query: impl FnOnce(HANDLE) -> Option<T>) -> Option<T> {
    let wide: Vec<u16> = device.encode_utf16().chain(std::iter::once(0)).collect();
    let handle = unsafe {
        CreateFileW(
            PCWSTR(wide.as_ptr()),
            0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAG_BACKUP_SEMANTICS,
            None,
        )
    }
    .ok()
    .filter(|handle| !handle.is_invalid())?;
    let result = query(handle);
    let _ = unsafe { CloseHandle(handle) };
    result
}

fn device_number(handle: HANDLE) -> Option<u64> {
    let mut device_number = STORAGE_DEVICE_NUMBER::default();
    let mut bytes_returned = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_GET_DEVICE_NUMBER,
            None,
            0,
            Some(&mut device_number as *mut _ as *mut _),
            std::mem::size_of::<STORAGE_DEVICE_NUMBER>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    }
    .ok()?;
    // Numbers count per device type: CD-ROM 0 (a mounted ISO) is not disk 0.
    Some(((device_number.DeviceType as u64) << 32) | (device_number.DeviceNumber as u64 + 1))
}

fn no_seek_penalty(handle: HANDLE) -> Option<bool> {
    let mut query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceSeekPenaltyProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    let mut descriptor = DEVICE_SEEK_PENALTY_DESCRIPTOR::default();
    let mut bytes_returned = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&mut query as *mut _ as *mut _),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(&mut descriptor as *mut _ as *mut _),
            std::mem::size_of::<DEVICE_SEEK_PENALTY_DESCRIPTOR>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    }
    .ok()?;
    Some(!descriptor.IncursSeekPenalty)
}

/// The numbers of the physical disks holding a volume; `None` past 32 extents.
fn volume_disks(handle: HANDLE) -> Option<Vec<u32>> {
    const EXTENTS: usize = 32;
    #[repr(C)]
    struct Reply {
        head: VOLUME_DISK_EXTENTS,
        rest: [DISK_EXTENT; EXTENTS - 1],
    }
    let mut reply = Reply {
        head: VOLUME_DISK_EXTENTS::default(),
        rest: [DISK_EXTENT::default(); EXTENTS - 1],
    };
    let mut bytes_returned = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS,
            None,
            0,
            Some(&mut reply as *mut _ as *mut _),
            std::mem::size_of::<Reply>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    }
    .ok()?;
    let mut extents = reply.head.Extents.iter().chain(&reply.rest);
    (0..reply.head.NumberOfDiskExtents)
        .map(|_| extents.next().map(|extent| extent.DiskNumber))
        .collect()
}

fn on_internal_bus(handle: HANDLE) -> Option<bool> {
    let mut query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        ..Default::default()
    };
    // The identification strings that follow the descriptor are left out.
    let mut descriptor = STORAGE_DEVICE_DESCRIPTOR::default();
    let mut bytes_returned = 0u32;
    unsafe {
        DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            Some(&mut query as *mut _ as *mut _),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>() as u32,
            Some(&mut descriptor as *mut _ as *mut _),
            std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>() as u32,
            Some(&mut bytes_returned),
            None,
        )
    }
    .ok()?;
    Some(!descriptor.RemovableMedia && is_internal_bus(descriptor.BusType))
}

/// RAID is the machine's own storage controller, as Intel RST presents its NVMe and SATA
/// disks; a USB enclosure reports USB whatever it holds. UFS is flash soldered to the board.
/// USB, 1394, SD, MMC, iSCSI, Fibre Channel, SAS shelves, storage spaces, virtual disks and
/// unknown or future buses are not known to be internal.
fn is_internal_bus(bus: STORAGE_BUS_TYPE) -> bool {
    [
        BusTypeNvme,
        BusTypeSata,
        BusTypeAta,
        BusTypeRAID,
        BusTypeUfs,
    ]
    .contains(&bus)
}

#[cfg(test)]
#[path = "hardware/tests/paths.rs"]
mod tests;
