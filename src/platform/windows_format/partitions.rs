//! The disk's partitions for the window's drawing, read without elevation: the table,
//! which `IOCTL_DISK_GET_DRIVE_LAYOUT_EX` gives a handle opened for no access, then the
//! letter, label and file system of each partition that is a volume.
use super::device::Device;
use super::disk::{all_volumes, extents};
use crate::commands::volume_format::layout::DiskPartition;
use windows::core::{GUID, PCWSTR};
use windows::Win32::Storage::FileSystem::{
    GetVolumeInformationW, GetVolumePathNamesForVolumeNameW,
};
use windows::Win32::System::Ioctl::{
    DRIVE_LAYOUT_INFORMATION_EX, IOCTL_DISK_GET_DRIVE_LAYOUT_EX, PARTITION_INFORMATION_EX,
    PARTITION_STYLE_GPT, PARTITION_STYLE_MBR,
};

/// MBR entries holding only logical partitions, which the table lists after them.
const MBR_CONTAINERS: [u8; 3] = [0x05, 0x0F, 0x85];

/// A volume of the disk, found at its partition's offset.
struct Mounted {
    offset: u64,
    letter: Option<String>,
    label: String,
    file_system: Option<String>,
}

/// The partitions of disk `number`, the one at `current` marked; empty when unread.
pub(super) fn read(disk: &Device, number: u32, current: Option<u64>) -> Vec<DiskPartition> {
    let Ok(mut bytes) = disk.query_bytes(IOCTL_DISK_GET_DRIVE_LAYOUT_EX, 64 * 1024) else {
        return Vec::new();
    };
    let first = std::mem::offset_of!(DRIVE_LAYOUT_INFORMATION_EX, PartitionEntry);
    if bytes.len() < first {
        return Vec::new();
    }
    let written = bytes.len();
    bytes.resize(
        written.max(std::mem::size_of::<DRIVE_LAYOUT_INFORMATION_EX>()),
        0,
    );
    // SAFETY: the system wrote the header; what follows is its entries or zeroed padding.
    let header =
        unsafe { std::ptr::read_unaligned(bytes.as_ptr().cast::<DRIVE_LAYOUT_INFORMATION_EX>()) };
    let size = std::mem::size_of::<PARTITION_INFORMATION_EX>();
    let count = (header.PartitionCount as usize).min((written - first) / size);
    let volumes = mounted(number);
    (0..count)
        .filter_map(|index| {
            // SAFETY: within the bytes written, as counted above.
            let entry = unsafe {
                std::ptr::read_unaligned(
                    bytes
                        .as_ptr()
                        .add(first + index * size)
                        .cast::<PARTITION_INFORMATION_EX>(),
                )
            };
            let bytes = entry.PartitionLength.max(0) as u64;
            let name = match entry.PartitionStyle {
                PARTITION_STYLE_MBR => {
                    // SAFETY: an MBR entry's union holds its MBR fields.
                    let kind = unsafe { entry.Anonymous.Mbr.PartitionType };
                    if kind == 0 || MBR_CONTAINERS.contains(&kind) {
                        return None;
                    }
                    String::new()
                }
                PARTITION_STYLE_GPT => {
                    // SAFETY: a GPT entry's union holds its GPT fields.
                    let gpt = unsafe { entry.Anonymous.Gpt };
                    if gpt.PartitionType == GUID::zeroed() {
                        return None;
                    }
                    utf16(&gpt.Name)
                }
                _ => String::new(),
            };
            if bytes == 0 {
                return None;
            }
            let offset = entry.StartingOffset.max(0) as u64;
            let volume = volumes.iter().find(|volume| volume.offset == offset);
            Some(DiskPartition {
                offset,
                bytes,
                letter: volume.and_then(|volume| volume.letter.clone()),
                label: volume
                    .map(|volume| volume.label.clone())
                    .unwrap_or_default(),
                file_system: volume.and_then(|volume| volume.file_system.clone()),
                name,
                current: current == Some(offset),
            })
        })
        .collect()
}

/// The volumes lying on disk `number`, each in a single extent.
fn mounted(number: u32) -> Vec<Mounted> {
    all_volumes()
        .into_iter()
        .filter_map(|name| {
            let [(disk, offset, _)] = extents(&name)?[..] else {
                return None;
            };
            (disk == number).then(|| {
                let path = format!(r"{}\", name.root());
                let (label, file_system) = information(&path);
                Mounted {
                    offset,
                    letter: letter(&path),
                    label,
                    file_system,
                }
            })
        })
        .collect()
}

/// The first drive letter mounting the volume at `path` (`\\?\Volume{…}\`).
fn letter(path: &str) -> Option<String> {
    let path = wide(path);
    let mut names = [0u16; 512];
    let mut length = 0u32;
    // SAFETY: a terminated path and a buffer whose length bounds the copy.
    unsafe {
        GetVolumePathNamesForVolumeNameW(PCWSTR(path.as_ptr()), Some(&mut names), &mut length)
    }
    .ok()?;
    names
        .split(|unit| *unit == 0)
        .map(String::from_utf16_lossy)
        .find(|name| name.len() == 3 && name.ends_with(":\\"))
        .map(|name| name[..2].to_string())
}

/// The label and file system of the volume at `path`; none for a volume without one.
fn information(path: &str) -> (String, Option<String>) {
    let path = wide(path);
    let mut label = [0u16; 261];
    let mut system = [0u16; 261];
    // SAFETY: a terminated path and buffers whose lengths bound the copies.
    let read = unsafe {
        GetVolumeInformationW(
            PCWSTR(path.as_ptr()),
            Some(&mut label),
            None,
            None,
            None,
            Some(&mut system),
        )
    };
    if read.is_err() {
        return (String::new(), None);
    }
    let system = utf16(&system);
    (utf16(&label), (!system.is_empty()).then_some(system))
}

fn utf16(units: &[u16]) -> String {
    let end = units
        .iter()
        .position(|unit| *unit == 0)
        .unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}
