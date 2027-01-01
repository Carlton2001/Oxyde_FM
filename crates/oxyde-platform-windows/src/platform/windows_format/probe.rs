//! What a lettered volume is, read through control codes Windows answers without
//! elevation: its disk, its partition and the other volumes of that disk.
use super::device::Device;
use super::volume::VolumeName;
use crate::commands::volume_format::{FormatTarget, PartitionScheme};
use crate::models::DriveInfo;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives, FILE_DEVICE_DISK};
use windows::Win32::System::Ioctl::{
    DISK_GEOMETRY_EX, IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_DISK_GET_PARTITION_INFO_EX,
    IOCTL_DISK_IS_WRITABLE, IOCTL_STORAGE_GET_DEVICE_NUMBER, PARTITION_INFORMATION_EX,
    PARTITION_STYLE_GPT, PARTITION_STYLE_MBR, STORAGE_DEVICE_NUMBER,
};

/// `RemovableMedia` in `MEDIA_TYPE`, which `FormatEx` takes for a stick or a card.
pub(super) const REMOVABLE_MEDIA: i32 = 11;

/// What the format needs to know again just before writing.
pub(super) struct Identity {
    pub disk_number: Option<u32>,
    pub volume_bytes: u64,
    pub media: i32,
    pub write_protected: bool,
}

impl Identity {
    /// What the partition table of its disk identifies that disk by, when it has one.
    pub fn disk_id(&self) -> Option<String> {
        let disk = Device::open(&format!(r"\\.\PhysicalDrive{}", self.disk_number?), 0).ok()?;
        super::disk::disk_id(&disk)
    }
}

pub(super) fn volume_path(letter: char) -> String {
    VolumeName::letter(letter).device()
}

pub(super) fn identify(name: &VolumeName) -> Result<Identity, windows::core::Error> {
    let volume = Device::open(&name.device(), 0)?;
    let disk_number = disk_number(&volume);
    let partition = volume
        .query::<PARTITION_INFORMATION_EX>(IOCTL_DISK_GET_PARTITION_INFO_EX)
        .ok();
    let geometry = volume
        .query::<DISK_GEOMETRY_EX>(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX)
        .ok();
    // The medium refuses writes: a locked SD card or a write-protected stick.
    let write_protected = volume.control(IOCTL_DISK_IS_WRITABLE).is_err();
    Ok(Identity {
        disk_number,
        volume_bytes: partition.map_or(0, |partition| partition.PartitionLength.max(0) as u64),
        media: geometry.map_or(REMOVABLE_MEDIA, |geometry| geometry.Geometry.MediaType.0),
        write_protected,
    })
}

pub(super) fn disk_number(device: &Device) -> Option<u32> {
    device
        .query::<STORAGE_DEVICE_NUMBER>(IOCTL_STORAGE_GET_DEVICE_NUMBER)
        .ok()
        // Numbers count per device type: CD-ROM 0 is not disk 0.
        .filter(|number| number.DeviceType == FILE_DEVICE_DISK.0)
        .map(|number| number.DeviceNumber)
}

pub(super) fn target(
    drive: &DriveInfo,
    letter: char,
) -> Result<FormatTarget, windows::core::Error> {
    let volume = Device::open(&volume_path(letter), 0)?;
    let disk_number = disk_number(&volume);
    let partition = volume
        .query::<PARTITION_INFORMATION_EX>(IOCTL_DISK_GET_PARTITION_INFO_EX)
        .ok();
    let disk =
        disk_number.and_then(|number| Device::open(&format!(r"\\.\PhysicalDrive{number}"), 0).ok());
    let geometry = disk.as_ref().and_then(|disk| {
        disk.query::<DISK_GEOMETRY_EX>(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX)
            .ok()
    });
    let partitions = disk
        .as_ref()
        .zip(disk_number)
        .map(|(disk, number)| {
            let current = partition.map(|partition| partition.StartingOffset.max(0) as u64);
            super::partitions::read(disk, number, current)
        })
        .unwrap_or_default();
    let scheme = partition.and_then(|partition| match partition.PartitionStyle {
        PARTITION_STYLE_MBR => Some(PartitionScheme::Mbr),
        PARTITION_STYLE_GPT => Some(PartitionScheme::Gpt),
        _ => None,
    });
    let volume_bytes = partition
        .map(|partition| partition.PartitionLength.max(0) as u64)
        .filter(|bytes| *bytes > 0)
        .unwrap_or(drive.total_bytes);
    let (label, volume_serial) = volume_information(letter);
    Ok(FormatTarget {
        root: format!("{letter}:\\"),
        // The list shows « Local Disk » for a volume without a name: the field starts empty.
        label,
        file_system: drive.file_system.clone(),
        volume_bytes,
        disk_number,
        disk_bytes: geometry.map_or(0, |geometry| geometry.DiskSize.max(0) as u64),
        sector_bytes: geometry.map_or(512, |geometry| geometry.Geometry.BytesPerSector),
        volume_serial,
        disk_id: disk.as_ref().and_then(super::disk::disk_id),
        disk_model: drive.disk_model.clone(),
        usb: drive.is_usb(),
        scheme,
        other_volumes: disk_number
            .map(|number| other_volumes(letter, number))
            .unwrap_or_default(),
        write_protected: volume.control(IOCTL_DISK_IS_WRITABLE).is_err(),
        partitions,
    })
}

/// The name and the serial number of the volume at `letter`, the latter when it has one.
pub(super) fn volume_information(letter: char) -> (String, Option<u32>) {
    use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
    let root: Vec<u16> = format!("{letter}:\\").encode_utf16().chain([0]).collect();
    let mut name = [0u16; 261];
    let mut serial = 0u32;
    // SAFETY: a terminated root and a buffer whose length bounds the copy.
    let read = unsafe {
        GetVolumeInformationW(
            windows::core::PCWSTR(root.as_ptr()),
            Some(&mut name),
            Some(&mut serial),
            None,
            None,
            None,
        )
    };
    if read.is_err() {
        return (String::new(), None);
    }
    let end = name
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(name.len());
    (
        String::from_utf16_lossy(&name[..end]),
        (serial != 0).then_some(serial),
    )
}

/// The other local lettered volumes on disk `number`.
fn other_volumes(letter: char, number: u32) -> Vec<String> {
    // SAFETY: no arguments.
    let letters = unsafe { GetLogicalDrives() };
    (0..26u8)
        .filter(|index| letters & (1 << index) != 0)
        .map(|index| char::from(b'A' + index))
        .filter(|other| *other != letter)
        .filter(|other| {
            let root: Vec<u16> = format!("{other}:\\").encode_utf16().chain([0]).collect();
            // Removable and fixed drives only: asking a network or disc drive may wait.
            // SAFETY: a terminated root path.
            let kind = unsafe { GetDriveTypeW(windows::core::PCWSTR(root.as_ptr())) };
            matches!(kind, 2 | 3)
                && Device::open(&volume_path(*other), 0)
                    .ok()
                    .and_then(|device| disk_number(&device))
                    == Some(number)
        })
        .map(|other| format!("{other}:"))
        .collect()
}
