//! The disk's layout as the Format window draws it: its partitions in disk order, with
//! the free space between them that is worth showing.
use super::MIB;

/// A partition of the disk holding the volume to format.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DiskPartition {
    pub offset: u64,
    pub bytes: u64,
    /// « F: » for a lettered volume.
    pub letter: Option<String>,
    pub label: String,
    pub file_system: Option<String>,
    /// The GPT entry's name (« EFI system partition »); empty on MBR.
    pub name: String,
    /// The volume the window formats.
    pub current: bool,
}

/// One piece of the drawn disk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Slot<'a> {
    Partition(&'a DiskPartition),
    Free(u64),
}

impl Slot<'_> {
    pub fn bytes(&self) -> u64 {
        match self {
            Slot::Partition(partition) => partition.bytes,
            Slot::Free(bytes) => *bytes,
        }
    }
}

/// Free space smaller than this is alignment, not room: tables keep the first mebibyte,
/// GPT its last ones.
fn shown_free(disk_bytes: u64) -> u64 {
    (disk_bytes / 100).max(16 * MIB)
}

/// The partitions in disk order with the free space worth showing between them.
pub fn slots(disk_bytes: u64, partitions: &[DiskPartition]) -> Vec<Slot<'_>> {
    let mut ordered: Vec<&DiskPartition> = partitions.iter().filter(|p| p.bytes > 0).collect();
    ordered.sort_by_key(|partition| partition.offset);
    let threshold = shown_free(disk_bytes);
    let mut slots = Vec::new();
    let mut position = 0u64;
    for partition in ordered {
        let gap = partition.offset.saturating_sub(position);
        if gap >= threshold {
            slots.push(Slot::Free(gap));
        }
        slots.push(Slot::Partition(partition));
        position = position.max(partition.offset.saturating_add(partition.bytes));
    }
    let tail = disk_bytes.saturating_sub(position);
    if tail >= threshold {
        slots.push(Slot::Free(tail));
    }
    slots
}

#[cfg(test)]
#[path = "tests/layout.rs"]
mod tests;
