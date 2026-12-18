//! A FAT32 file system written by Oxyde, for volumes above the 32 GiB Windows' formatter
//! stops at. The layout follows Microsoft's FAT specification (fatgen103): two FATs, the
//! root folder in cluster 2, FSInfo in sector 1 and a backup boot record in sector 6.
//! The data region starts on a 1 MiB boundary of the disk, as flash memory prefers.
use super::{FormatFailure, FormatProgress, FormatStage};

const FAT_COUNT: u64 = 2;
const MIN_RESERVED: u64 = 32;
const BACKUP_BOOT: u64 = 6;
const FS_INFO: u64 = 1;
const ROOT_CLUSTER: u32 = 2;
const MIN_CLUSTERS: u64 = 65_525;
const MAX_CLUSTERS: u64 = 0x0FFF_FFF5;
/// Where the data region of a flash medium is best aligned, from the disk's start.
const ALIGNMENT: u64 = 1024 * 1024;
/// Writes go in pieces of this size, between which a cancellation is seen.
const CHUNK: usize = 4 * 1024 * 1024;

/// Where the file system's structures sit, in sectors of the volume.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Layout {
    pub sector_bytes: u32,
    pub sectors_per_cluster: u32,
    pub reserved_sectors: u32,
    pub fat_sectors: u32,
    pub total_sectors: u32,
    /// Sectors before the volume on its disk, which the boot record states.
    pub hidden_sectors: u32,
    pub clusters: u32,
}

impl Layout {
    /// The layout of a FAT32 volume of `volume_bytes`, starting `offset` bytes into its disk.
    pub fn new(
        volume_bytes: u64,
        sector_bytes: u32,
        cluster_bytes: u32,
        offset: u64,
    ) -> Result<Self, FormatFailure> {
        let sector = u64::from(sector_bytes);
        if !sector_bytes.is_power_of_two()
            || !(512..=4096).contains(&sector_bytes)
            || cluster_bytes < sector_bytes
            || !cluster_bytes.is_power_of_two()
            || u64::from(cluster_bytes) / sector > 128
        {
            return Err(FormatFailure::Size);
        }
        let per_cluster = u64::from(cluster_bytes) / sector;
        let total = volume_bytes / sector;
        if total > u64::from(u32::MAX) {
            return Err(FormatFailure::Size);
        }
        let hidden = offset / sector;
        let align = (ALIGNMENT / sector).max(per_cluster);
        // The FATs are sized for the smallest reserved area; growing it to align the data
        // only leaves them a little room to spare.
        let fat = fat_sectors(total, MIN_RESERVED, per_cluster, sector);
        let unaligned = hidden + MIN_RESERVED + FAT_COUNT * fat;
        let reserved = MIN_RESERVED + (align - unaligned % align) % align;
        let data_start = reserved + FAT_COUNT * fat;
        let clusters = total.saturating_sub(data_start) / per_cluster;
        if !(MIN_CLUSTERS..MAX_CLUSTERS).contains(&clusters)
            || (clusters + 2) * 4 > fat * sector
            || reserved > u64::from(u16::MAX)
        {
            return Err(FormatFailure::Size);
        }
        Ok(Self {
            sector_bytes,
            sectors_per_cluster: per_cluster as u32,
            reserved_sectors: reserved as u32,
            fat_sectors: fat as u32,
            total_sectors: total as u32,
            hidden_sectors: hidden.min(u64::from(u32::MAX)) as u32,
            clusters: clusters as u32,
        })
    }

    fn sector(&self) -> u64 {
        u64::from(self.sector_bytes)
    }

    pub fn fat_offset(&self, copy: u64) -> u64 {
        (u64::from(self.reserved_sectors) + copy * u64::from(self.fat_sectors)) * self.sector()
    }

    pub fn data_offset(&self) -> u64 {
        self.fat_offset(FAT_COUNT)
    }

    fn cluster_bytes(&self) -> u64 {
        u64::from(self.sectors_per_cluster) * self.sector()
    }

    pub fn volume_bytes(&self) -> u64 {
        u64::from(self.total_sectors) * self.sector()
    }
}

/// Sectors of one FAT for these sizes: four bytes per cluster, rounded up (fatgen103).
fn fat_sectors(total: u64, reserved: u64, per_cluster: u64, sector: u64) -> u64 {
    let numerator = 4 * total.saturating_sub(reserved);
    let denominator = per_cluster * sector + 4 * FAT_COUNT;
    numerator / denominator + 1
}

/// The boot sector: jump, BPB, extended BPB with name and serial, and the signature.
pub fn boot_sector(layout: &Layout, label: &[u8; 11], serial: u32) -> Vec<u8> {
    let mut sector = vec![0u8; layout.sector_bytes as usize];
    sector[0..3].copy_from_slice(&[0xEB, 0x58, 0x90]);
    sector[3..11].copy_from_slice(b"MSWIN4.1");
    put16(&mut sector, 11, layout.sector_bytes as u16);
    sector[13] = layout.sectors_per_cluster as u8;
    put16(&mut sector, 14, layout.reserved_sectors as u16);
    sector[16] = FAT_COUNT as u8;
    // Root entries and 16-bit counts stay 0 on FAT32.
    sector[21] = 0xF8;
    put16(&mut sector, 24, 63);
    put16(&mut sector, 26, 255);
    put32(&mut sector, 28, layout.hidden_sectors);
    put32(&mut sector, 32, layout.total_sectors);
    put32(&mut sector, 36, layout.fat_sectors);
    put32(&mut sector, 44, ROOT_CLUSTER);
    put16(&mut sector, 48, FS_INFO as u16);
    put16(&mut sector, 50, BACKUP_BOOT as u16);
    sector[64] = 0x80;
    sector[66] = 0x29;
    put32(&mut sector, 67, serial);
    // A volume without a name says so here, as fatgen103 asks; the root holds no entry.
    if label.iter().all(|byte| *byte == b' ') {
        sector[71..82].copy_from_slice(b"NO NAME    ");
    } else {
        sector[71..82].copy_from_slice(label);
    }
    sector[82..90].copy_from_slice(b"FAT32   ");
    // A medium started from: tell it holds no system, as Windows' formatter does.
    let code = [0xCD, 0x18, 0xEB, 0xFE];
    sector[90..90 + code.len()].copy_from_slice(&code);
    sign(&mut sector);
    sector
}

/// FSInfo: the free clusters count and where to look for one.
pub fn fs_info(layout: &Layout) -> Vec<u8> {
    let mut sector = vec![0u8; layout.sector_bytes as usize];
    put32(&mut sector, 0, 0x4161_5252);
    put32(&mut sector, 484, 0x6141_7272);
    // The root folder takes the first cluster.
    put32(&mut sector, 488, layout.clusters - 1);
    put32(&mut sector, 492, ROOT_CLUSTER + 1);
    put32(&mut sector, 508, 0xAA55_0000);
    sector
}

/// The third sector of the boot record, empty but signed.
fn boot_tail(layout: &Layout) -> Vec<u8> {
    let mut sector = vec![0u8; layout.sector_bytes as usize];
    sign(&mut sector);
    sector
}

fn sign(sector: &mut [u8]) {
    sector[510] = 0x55;
    sector[511] = 0xAA;
    let end = sector.len();
    if end > 512 {
        sector[end - 2] = 0x55;
        sector[end - 1] = 0xAA;
    }
}

fn put16(buffer: &mut [u8], offset: usize, value: u16) {
    buffer[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put32(buffer: &mut [u8], offset: usize, value: u32) {
    buffer[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

/// The first FAT sector: media, end-of-chain marks, and the root folder's single cluster.
fn fat_start(layout: &Layout) -> Vec<u8> {
    let mut sector = vec![0u8; layout.sector_bytes as usize];
    put32(&mut sector, 0, 0x0FFF_FFF8);
    put32(&mut sector, 4, 0x0FFF_FFFF);
    put32(&mut sector, 8, 0x0FFF_FFFF);
    sector
}

/// The root folder's first sector: the volume name entry, when there is a name.
fn root_start(layout: &Layout, label: &[u8; 11]) -> Vec<u8> {
    let mut sector = vec![0u8; layout.sector_bytes as usize];
    if label.iter().any(|byte| *byte != b' ') {
        sector[0..11].copy_from_slice(label);
        sector[11] = 0x08;
    }
    sector
}

/// Where the file system is written: the volume, opened for raw writes, or an image.
pub trait Sectors {
    /// Writes whole sectors at a sector-aligned `offset` of the volume.
    fn write_at(&mut self, offset: u64, data: &[u8]) -> std::io::Result<()>;
}

/// Writes the file system. `full` zeroes the data region too, as a full format does;
/// otherwise only the structures are written. `label` is already in the OEM code page.
pub fn write(
    target: &mut dyn Sectors,
    layout: &Layout,
    label: &[u8; 11],
    serial: u32,
    full: bool,
    progress: &dyn FormatProgress,
) -> Result<(), FormatFailure> {
    let failed = |error: std::io::Error| FormatFailure::Other(error.to_string());
    let sector = layout.sector();
    // The structures, the reserved area and FATs zeroed first, then the data if asked.
    let structures = layout.data_offset() + layout.cluster_bytes();
    let total = if full {
        layout.volume_bytes()
    } else {
        structures
    };
    let zeros = vec![0u8; CHUNK];
    let mut written = 0u64;
    let mut zero = |target: &mut dyn Sectors, from: u64, to: u64| -> Result<(), FormatFailure> {
        let mut offset = from;
        while offset < to {
            if progress.cancelled() {
                return Err(FormatFailure::Cancelled);
            }
            let length = (to - offset).min(CHUNK as u64) as usize;
            target.write_at(offset, &zeros[..length]).map_err(failed)?;
            offset += length as u64;
            written += length as u64;
            progress.report(FormatStage::Formatting, written, total);
        }
        Ok(())
    };
    zero(target, 0, structures)?;
    if full {
        // Down to whole sectors: a remainder past the last sector belongs to no one.
        let end = layout.volume_bytes() / sector * sector;
        zero(target, structures, end)?;
    }
    // The structures go last: a format cut short leaves no half-valid file system.
    for copy in 0..FAT_COUNT {
        target
            .write_at(layout.fat_offset(copy), &fat_start(layout))
            .map_err(failed)?;
    }
    target
        .write_at(layout.data_offset(), &root_start(layout, label))
        .map_err(failed)?;
    let boot = boot_sector(layout, label, serial);
    let info = fs_info(layout);
    let tail = boot_tail(layout);
    for base in [0, BACKUP_BOOT] {
        target.write_at(base * sector, &boot).map_err(failed)?;
        target
            .write_at((base + FS_INFO) * sector, &info)
            .map_err(failed)?;
        target
            .write_at((base + 2) * sector, &tail)
            .map_err(failed)?;
    }
    progress.report(FormatStage::Formatting, total, total);
    Ok(())
}

/// A volume serial number from the time, as Windows derives one.
pub fn serial_now() -> u32 {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default();
    let seconds = now.as_secs() as u32;
    let nanos = now.subsec_nanos();
    seconds.rotate_left(16) ^ nanos ^ (nanos >> 7)
}

#[cfg(test)]
#[path = "tests/fat32.rs"]
mod tests;
