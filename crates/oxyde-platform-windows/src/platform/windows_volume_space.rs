//! The room a transfer finds in a folder. It is asked of the folder itself, which may be on
//! another volume than its drive, and the quota of the user counts.
use super::windows_copy_flush::{on_network, shares_blocks, volume_information};
use super::VolumeSpace;
use std::fs::File;
use std::io;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FileStandardInfo, GetFileInformationByHandleEx, FILE_ATTRIBUTE_COMPRESSED,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
    FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_STANDARD_INFO,
};

/// `FILE_FS_FULL_SIZE_INFORMATION`, which `GetDiskFreeSpaceEx` reads too.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct FullSize {
    total: i64,
    /// Those of a quota when the user has one.
    left_to_user: i64,
    free: i64,
    sectors_per_unit: u32,
    bytes_per_sector: u32,
}

fn open(path: &Path, flags: u32) -> io::Result<File> {
    std::fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0 | flags)
        .open(path)
}

pub(super) fn space(folder: &Path) -> Option<VolumeSpace> {
    let folder = open(folder, 0).ok()?;
    // A server of files without identity, such as WebDAV, invents its numbers.
    let identity = super::windows_archive_source::identity(&folder).ok()?;
    if identity.is_path() {
        return None;
    }
    let mut size = FullSize::default();
    // FileFsFullSizeInformation.
    if !volume_information(&folder, &mut size, 7) {
        return None;
    }
    let network = on_network(&folder);
    Some(VolumeSpace {
        free: left(size, network)?,
        volume: identity.volume(),
        compresses: folder.metadata().ok()?.file_attributes() & FILE_ATTRIBUTE_COMPRESSED.0 != 0,
        shares_blocks: network || shares_blocks(&folder),
        // `CopyFileEx` writes them.
        keeps_holes: false,
    })
}

/// None for numbers that contradict each other, and for the 0 of a server that does not know.
fn left(size: FullSize, network: bool) -> Option<u64> {
    let unit = u64::from(size.sectors_per_unit) * u64::from(size.bytes_per_sector);
    let left = u64::try_from(size.left_to_user).ok()?;
    let told = unit > 0 && size.total > 0 && size.left_to_user <= size.total;
    (told && !(network && left == 0)).then(|| left.saturating_mul(unit))
}

pub(super) fn occupied(path: &Path) -> Option<u64> {
    let file = open(path, FILE_FLAG_OPEN_REPARSE_POINT.0).ok()?;
    let mut info = FILE_STANDARD_INFO::default();
    unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileStandardInfo,
            (&raw mut info).cast(),
            size_of::<FILE_STANDARD_INFO>() as u32,
        )
    }
    .ok()?;
    u64::try_from(info.AllocationSize).ok()
}

#[cfg(test)]
#[path = "windows_volume_space/tests/space.rs"]
mod tests;
