//! A whole-disk reset, run by the elevated Oxyde: every volume of the disk taken and
//! dismounted, its first and last MiB zeroed (partition tables, an ISO image's or
//! Ventoy's start), a new table holding one partition (`disk_partition`), then the new
//! volume formatted as any other.
use super::device::Device;
use super::lock::{claim, failure};
use super::sectors::Unbuffered;
use super::volume::VolumeName;
use crate::commands::volume_format::fat32::Sectors;
use crate::commands::volume_format::{
    disk_partition, FileSystem, FormatFailure, FormatProgress, FormatRequest, FormatStage,
    PartitionScheme,
};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Storage::FileSystem::{
    BusTypeMmc, BusTypeSd, BusTypeUsb, FindFirstVolumeW, FindNextVolumeW, FindVolumeClose,
    FILE_FLAGS_AND_ATTRIBUTES, IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, PARTITION_BASIC_DATA_GUID,
};
use windows::Win32::System::Ioctl::{
    PropertyStandardQuery, StorageDeviceProperty, CREATE_DISK, CREATE_DISK_0, CREATE_DISK_GPT,
    CREATE_DISK_MBR, DISK_GEOMETRY_EX, DRIVE_LAYOUT_INFORMATION_EX, FSCTL_DISMOUNT_VOLUME,
    IOCTL_DISK_CREATE_DISK, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_LAYOUT_EX,
    IOCTL_DISK_SET_DRIVE_LAYOUT_EX, IOCTL_DISK_UPDATE_PROPERTIES, IOCTL_STORAGE_QUERY_PROPERTY,
    PARTITION_INFORMATION_EX, PARTITION_INFORMATION_EX_0, PARTITION_INFORMATION_GPT,
    PARTITION_INFORMATION_MBR, PARTITION_STYLE, PARTITION_STYLE_GPT, PARTITION_STYLE_MBR,
    STORAGE_DEVICE_DESCRIPTOR, STORAGE_PROPERTY_QUERY, VOLUME_DISK_EXTENTS,
};

const MIB: u64 = 1024 * 1024;
/// MBR types: FAT32 with LBA, and exFAT or NTFS.
const MBR_FAT32: u8 = 0x0C;
const MBR_IFS: u8 = 0x07;
/// Windows takes a moment to make the new partition a volume.
const NEW_VOLUME_WAIT: Duration = Duration::from_secs(30);

/// Resets disk `request.disk_number` and formats its new volume.
pub(super) fn reset(
    request: &FormatRequest,
    progress: &dyn FormatProgress,
) -> Result<(), FormatFailure> {
    progress.report(FormatStage::Preparing, 0, 1);
    let number = request.disk_number.ok_or(FormatFailure::Replaced)?;
    let scheme = request.disk.ok_or(FormatFailure::Replaced)?;
    let (offset, length) = disk_partition(request.disk_bytes);
    if length != request.volume_bytes || length == 0 {
        return Err(FormatFailure::Replaced);
    }
    let disk = Device::open(
        &format!(r"\\.\PhysicalDrive{number}"),
        (GENERIC_READ | GENERIC_WRITE).0,
    )
    .map_err(|error| failure(&error, FormatFailure::AccessDenied))?;
    let sector_bytes = check_disk(&disk, number, request)?;
    // A disk without a table has no identifier: the volume shown tells it then, which must
    // still be on that disk.
    let letter = super::root_letter(&request.root).ok_or(FormatFailure::Replaced)?;
    super::shown(&super::VolumeName::letter(letter), request)?;
    if !request.same_volume(super::probe::volume_information(letter).1) {
        return Err(FormatFailure::Replaced);
    }
    if !scheme.fits(request.disk_bytes, sector_bytes) {
        return Err(FormatFailure::Size);
    }
    // Every volume of the disk, held until the new table replaces them.
    let mut held = Vec::new();
    for name in volumes_on(number) {
        let volume = claim(&name, FILE_FLAGS_AND_ATTRIBUTES(0), request.force, progress)?;
        volume
            .control(FSCTL_DISMOUNT_VOLUME)
            .map_err(|error| failure(&error, FormatFailure::Busy(Vec::new())))?;
        log::info!("Took {name} off disk {number}");
        held.push(volume);
    }
    if progress.cancelled() {
        return Err(FormatFailure::Cancelled);
    }
    // A card may have been changed in its reader while the volumes were awaited.
    check_disk(&disk, number, request)?;
    log::info!(
        "Resetting disk {number} ({} bytes) to one {scheme:?} partition of {length} bytes",
        request.disk_bytes
    );
    wipe(&disk, request.disk_bytes, sector_bytes)?;
    write_table(
        &disk,
        scheme,
        request.file_system,
        offset,
        length,
        sector_bytes,
    )?;
    drop(held);
    let name = wait_volume(number, offset, length, progress)?;
    log::info!("Disk {number} now holds {name}");
    let identity =
        super::probe::identify(&name).map_err(|error| failure(&error, FormatFailure::NoMedia))?;
    let mut request = request.clone();
    // The new volume holds nothing: no program can have opened it.
    request.force = true;
    super::format_named(&name, identity.media, &request, progress)
}

/// The disk is still the one the window showed, removable, and not Windows' own;
/// answers its sector size.
fn check_disk(disk: &Device, number: u32, request: &FormatRequest) -> Result<u32, FormatFailure> {
    let geometry = disk
        .query::<DISK_GEOMETRY_EX>(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX)
        .map_err(|error| failure(&error, FormatFailure::NoMedia))?;
    if geometry.DiskSize.max(0) as u64 != request.disk_bytes
        || !request.same_disk(disk_id(disk).as_deref())
    {
        return Err(FormatFailure::Replaced);
    }
    let removable = descriptor(disk).is_some_and(|descriptor| {
        descriptor.RemovableMedia
            || [BusTypeUsb, BusTypeSd, BusTypeMmc].contains(&descriptor.BusType)
    });
    if !removable {
        log::warn!("Disk {number} is neither removable nor on USB or a card reader");
        return Err(FormatFailure::AccessDenied);
    }
    if system_disk() == Some(number) {
        log::warn!("Disk {number} holds Windows");
        return Err(FormatFailure::AccessDenied);
    }
    Ok(geometry.Geometry.BytesPerSector.max(512))
}

/// What the disk's partition table identifies it by, when it has one.
pub(super) fn disk_id(disk: &Device) -> Option<String> {
    table_id(&layout_header(disk).ok()?)
}

fn table_id(layout: &DRIVE_LAYOUT_INFORMATION_EX) -> Option<String> {
    match PARTITION_STYLE(layout.PartitionStyle as i32) {
        PARTITION_STYLE_MBR => {
            // SAFETY: an MBR layout's union holds its MBR fields.
            let signature = unsafe { layout.Anonymous.Mbr.Signature };
            (signature != 0).then(|| format!("mbr:{signature:08x}"))
        }
        PARTITION_STYLE_GPT => {
            // SAFETY: a GPT layout's union holds its GPT fields.
            let id = unsafe { layout.Anonymous.Gpt.DiskId }.to_u128();
            (id != 0).then(|| format!("gpt:{id:032x}"))
        }
        _ => None,
    }
}

fn descriptor(disk: &Device) -> Option<STORAGE_DEVICE_DESCRIPTOR> {
    let query = STORAGE_PROPERTY_QUERY {
        PropertyId: StorageDeviceProperty,
        QueryType: PropertyStandardQuery,
        AdditionalParameters: [0],
    };
    // SAFETY: a plain structure of integers, read as the bytes the control code takes.
    let input = unsafe {
        std::slice::from_raw_parts(
            (&query as *const STORAGE_PROPERTY_QUERY).cast::<u8>(),
            std::mem::size_of::<STORAGE_PROPERTY_QUERY>(),
        )
    };
    let bytes = disk
        .exchange(IOCTL_STORAGE_QUERY_PROPERTY, input, 1024)
        .ok()?;
    (bytes.len() >= std::mem::size_of::<STORAGE_DEVICE_DESCRIPTOR>()).then(|| {
        // SAFETY: the system wrote at least a whole descriptor.
        unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<STORAGE_DEVICE_DESCRIPTOR>()) }
    })
}

/// The disk holding the Windows folder.
fn system_disk() -> Option<u32> {
    use windows::Win32::System::SystemInformation::GetSystemWindowsDirectoryW;
    let mut directory = [0u16; 260];
    // SAFETY: the buffer's length bounds the copy.
    let length = unsafe { GetSystemWindowsDirectoryW(Some(&mut directory)) } as usize;
    let letter = char::from_u32(u32::from(*directory.get(..length)?.first()?))?;
    let volume = Device::open(&VolumeName::letter(letter).device(), 0).ok()?;
    super::probe::disk_number(&volume)
}

/// The volumes with an extent on disk `number`.
fn volumes_on(number: u32) -> Vec<VolumeName> {
    all_volumes()
        .into_iter()
        .filter(|name| {
            extents(name).is_some_and(|extents| extents.iter().any(|(disk, _, _)| *disk == number))
        })
        .collect()
}

pub(super) fn all_volumes() -> Vec<VolumeName> {
    let mut names = Vec::new();
    let mut buffer = [0u16; 260];
    // SAFETY: the buffer's length bounds each copy; the search is closed below.
    let Ok(search) = (unsafe { FindFirstVolumeW(&mut buffer) }) else {
        return names;
    };
    loop {
        let end = buffer
            .iter()
            .position(|unit| *unit == 0)
            .unwrap_or(buffer.len());
        names.extend(VolumeName::guid(&String::from_utf16_lossy(&buffer[..end])));
        // SAFETY: as above.
        if unsafe { FindNextVolumeW(search, &mut buffer) }.is_err() {
            break;
        }
    }
    // SAFETY: opened above, closed once.
    let _ = unsafe { FindVolumeClose(search) };
    names
}

/// Disk, offset and length of each extent of volume `name`.
pub(super) fn extents(name: &VolumeName) -> Option<Vec<(u32, u64, u64)>> {
    let volume = Device::open(&name.device(), 0).ok()?;
    let bytes = volume
        .query_bytes(IOCTL_VOLUME_GET_VOLUME_DISK_EXTENTS, 4096)
        .ok()?;
    if bytes.len() < std::mem::size_of::<VOLUME_DISK_EXTENTS>() {
        return None;
    }
    // SAFETY: the system wrote the count, then that many extents after it.
    let header = unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<VOLUME_DISK_EXTENTS>()) };
    let first = std::mem::offset_of!(VOLUME_DISK_EXTENTS, Extents);
    let size = std::mem::size_of::<windows::Win32::System::Ioctl::DISK_EXTENT>();
    let count = (header.NumberOfDiskExtents as usize).min((bytes.len() - first) / size);
    Some(
        (0..count)
            .map(|index| {
                // SAFETY: within the bytes written, as counted above.
                let extent = unsafe {
                    std::ptr::read_unaligned(
                        bytes
                            .as_ptr()
                            .add(first + index * size)
                            .cast::<windows::Win32::System::Ioctl::DISK_EXTENT>(),
                    )
                };
                (
                    extent.DiskNumber,
                    extent.StartingOffset.max(0) as u64,
                    extent.ExtentLength.max(0) as u64,
                )
            })
            .collect(),
    )
}

/// Zeroes the first and last MiB: both partition tables, and what an ISO image or a
/// boot loader keeps there.
fn wipe(disk: &Device, disk_bytes: u64, sector_bytes: u32) -> Result<(), FormatFailure> {
    let sector = u64::from(sector_bytes);
    let zeros = vec![0u8; MIB as usize];
    let mut writer = Unbuffered::new(disk, sector_bytes as usize);
    let end = disk_bytes / sector * sector;
    for offset in [0, end.saturating_sub(MIB) / sector * sector] {
        let length = MIB.min(end - offset) as usize;
        if let Err(error) = writer.write_at(offset, &zeros[..length]) {
            return Err(writer
                .error
                .as_ref()
                .map_or(FormatFailure::Other(error.to_string()), |error| {
                    failure(error, FormatFailure::Other(error.message()))
                }));
        }
    }
    Ok(())
}

/// A new table holding one partition from `offset`, `length` long.
fn write_table(
    disk: &Device,
    scheme: PartitionScheme,
    file_system: FileSystem,
    offset: u64,
    length: u64,
    sector_bytes: u32,
) -> Result<(), FormatFailure> {
    let failed = |error: windows::core::Error| {
        log::warn!("Cannot write the partition table: {error}");
        failure(&error, FormatFailure::Other(error.message()))
    };
    let guid = || {
        // SAFETY: no arguments.
        unsafe { windows::Win32::System::Com::CoCreateGuid() }
    };
    let create = match scheme {
        PartitionScheme::Mbr => CREATE_DISK {
            PartitionStyle: PARTITION_STYLE_MBR,
            Anonymous: CREATE_DISK_0 {
                Mbr: CREATE_DISK_MBR {
                    Signature: guid().map_err(failed)?.data1,
                },
            },
        },
        PartitionScheme::Gpt => CREATE_DISK {
            PartitionStyle: PARTITION_STYLE_GPT,
            Anonymous: CREATE_DISK_0 {
                Gpt: CREATE_DISK_GPT {
                    DiskId: guid().map_err(failed)?,
                    MaxPartitionCount: 128,
                },
            },
        },
    };
    disk.send(IOCTL_DISK_CREATE_DISK, as_bytes(&create))
        .map_err(failed)?;
    // The new table as the driver made it: GPT's usable area, which the partition must
    // lie within.
    let made = layout_header(disk).map_err(failed)?;
    if scheme == PartitionScheme::Gpt {
        // SAFETY: a GPT layout's union holds its GPT fields.
        let usable = unsafe { made.Anonymous.Gpt };
        let start = usable.StartingUsableOffset.max(0) as u64;
        if offset < start || offset + length > start + usable.UsableLength.max(0) as u64 {
            return Err(FormatFailure::Size);
        }
    }
    // MBR layouts are read four entries at a time: the others stay empty.
    let entries = match scheme {
        PartitionScheme::Mbr => 4,
        PartitionScheme::Gpt => 1,
    };
    let header = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let entry_size = std::mem::size_of::<PARTITION_INFORMATION_EX>();
    let mut buffer = vec![0u64; (header + entries * entry_size).div_ceil(8)];
    let layout = buffer.as_mut_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>();
    let partition = match scheme {
        PartitionScheme::Mbr => PARTITION_INFORMATION_EX {
            PartitionStyle: PARTITION_STYLE_MBR,
            StartingOffset: offset as i64,
            PartitionLength: length as i64,
            PartitionNumber: 1,
            RewritePartition: true,
            IsServicePartition: false,
            Anonymous: PARTITION_INFORMATION_EX_0 {
                Mbr: PARTITION_INFORMATION_MBR {
                    PartitionType: if file_system == FileSystem::Fat32 {
                        MBR_FAT32
                    } else {
                        MBR_IFS
                    },
                    BootIndicator: false,
                    RecognizedPartition: true,
                    HiddenSectors: (offset / u64::from(sector_bytes)) as u32,
                    PartitionId: Default::default(),
                },
            },
        },
        PartitionScheme::Gpt => PARTITION_INFORMATION_EX {
            PartitionStyle: PARTITION_STYLE_GPT,
            StartingOffset: offset as i64,
            PartitionLength: length as i64,
            PartitionNumber: 1,
            RewritePartition: true,
            IsServicePartition: false,
            Anonymous: PARTITION_INFORMATION_EX_0 {
                Gpt: PARTITION_INFORMATION_GPT {
                    PartitionType: PARTITION_BASIC_DATA_GUID,
                    PartitionId: guid().map_err(failed)?,
                    Attributes: Default::default(),
                    Name: name36("Basic data partition"),
                },
            },
        },
    };
    // SAFETY: the buffer holds the header and `entries` entries, zeroed, and is aligned
    // for them; the first entry is the partition, the others stay empty.
    unsafe {
        (*layout).PartitionStyle = partition.PartitionStyle.0 as u32;
        (*layout).PartitionCount = entries as u32;
        (*layout).Anonymous = made.Anonymous;
        let first = buffer.as_mut_ptr().cast::<u8>().add(header);
        std::ptr::write_unaligned(first.cast::<PARTITION_INFORMATION_EX>(), partition);
    }
    // SAFETY: the buffer is plain bytes of the length computed above.
    let bytes = unsafe {
        std::slice::from_raw_parts(buffer.as_ptr().cast::<u8>(), header + entries * entry_size)
    };
    disk.send(IOCTL_DISK_SET_DRIVE_LAYOUT_EX, bytes)
        .map_err(failed)?;
    if let Err(error) = disk.control(IOCTL_DISK_UPDATE_PROPERTIES) {
        log::debug!("Disk properties not updated: {error}");
    }
    Ok(())
}

/// The disk's layout without its entries, which a new table does not have yet.
fn layout_header(disk: &Device) -> windows::core::Result<DRIVE_LAYOUT_INFORMATION_EX> {
    let header = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    let mut bytes = disk.query_bytes(IOCTL_DISK_GET_DRIVE_LAYOUT_EX, 64 * 1024)?;
    if bytes.len() < header {
        return Err(windows::core::Error::from_hresult(
            windows::Win32::Foundation::E_UNEXPECTED,
        ));
    }
    bytes.resize(
        bytes
            .len()
            .max(std::mem::size_of::<DRIVE_LAYOUT_INFORMATION_EX>()),
        0,
    );
    // SAFETY: the header was written by the system; the rest is zeroed padding.
    Ok(unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>()) })
}

fn as_bytes<T>(value: &T) -> &[u8] {
    // SAFETY: a plain structure, read as its own bytes for as long as it is borrowed.
    unsafe {
        std::slice::from_raw_parts((value as *const T).cast::<u8>(), std::mem::size_of::<T>())
    }
}

fn name36(text: &str) -> [u16; 36] {
    let mut name = [0u16; 36];
    for (slot, unit) in name.iter_mut().zip(text.encode_utf16()) {
        *slot = unit;
    }
    name
}

/// The volume Windows makes of the new partition.
fn wait_volume(
    number: u32,
    offset: u64,
    length: u64,
    progress: &dyn FormatProgress,
) -> Result<VolumeName, FormatFailure> {
    let started = Instant::now();
    loop {
        let found = all_volumes().into_iter().find(|name| {
            extents(name).is_some_and(|extents| extents == [(number, offset, length)])
        });
        if let Some(name) = found {
            return Ok(name);
        }
        if progress.cancelled() {
            return Err(FormatFailure::Cancelled);
        }
        if started.elapsed() > NEW_VOLUME_WAIT {
            return Err(FormatFailure::Other(format!(
                "Windows made no volume of the new partition on disk {number}"
            )));
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

#[cfg(test)]
#[path = "tests/disk.rs"]
mod tests;
