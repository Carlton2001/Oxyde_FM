//! A volume taken for raw access: locked, dismounted and opened unbuffered. Oxyde checks
//! its real capacity there, and writes its own FAT32 for volumes above the 32 GiB
//! `FormatEx` refuses.
use super::device::Device;
use super::lock::{claim, failure};
use super::sectors::Unbuffered;
use super::volume::VolumeName;
use crate::commands::volume_format::capacity;
use crate::commands::volume_format::fat32::{self, Layout};
use crate::commands::volume_format::{default_cluster, FileSystem, FormatFailure, FormatProgress};
use windows::Win32::Storage::FileSystem::{FILE_FLAG_NO_BUFFERING, FILE_FLAG_WRITE_THROUGH};
use windows::Win32::System::Ioctl::{
    DISK_GEOMETRY_EX, FSCTL_ALLOW_EXTENDED_DASD_IO, FSCTL_DISMOUNT_VOLUME,
    IOCTL_DISK_GET_DRIVE_GEOMETRY_EX, IOCTL_DISK_GET_PARTITION_INFO_EX,
    IOCTL_DISK_SET_PARTITION_INFO, IOCTL_DISK_UPDATE_PROPERTIES, PARTITION_INFORMATION_EX,
    PARTITION_STYLE_MBR,
};

/// FAT32 with LBA in an MBR, the type cameras and players look for.
const FAT32_LBA: u8 = 0x0C;
const FAT32_CHS: u8 = 0x0B;

pub(super) struct Raw {
    name: VolumeName,
    volume: Device,
    volume_bytes: u64,
    partition: PARTITION_INFORMATION_EX,
    sector_bytes: u32,
}

impl Raw {
    /// Takes the volume `name`, still `volume_bytes` long; see `claim` for `force`.
    pub(super) fn take(
        name: VolumeName,
        volume_bytes: u64,
        force: bool,
        progress: &dyn FormatProgress,
    ) -> Result<Self, FormatFailure> {
        let volume = claim(
            &name,
            FILE_FLAG_NO_BUFFERING | FILE_FLAG_WRITE_THROUGH,
            force,
            progress,
        )?;
        // Dismounted, the file system lets go of the volume; locked, it cannot come back.
        volume
            .control(FSCTL_DISMOUNT_VOLUME)
            .map_err(|error| failure(&error, FormatFailure::Busy(Vec::new())))?;
        // Transfers past the end the old file system knew of.
        if let Err(error) = volume.control(FSCTL_ALLOW_EXTENDED_DASD_IO) {
            log::debug!("Extended volume access refused on {name}: {error}");
        }
        let partition = volume
            .query::<PARTITION_INFORMATION_EX>(IOCTL_DISK_GET_PARTITION_INFO_EX)
            .map_err(|error| failure(&error, FormatFailure::NoMedia))?;
        if partition.PartitionLength.max(0) as u64 != volume_bytes {
            return Err(FormatFailure::Replaced);
        }
        let sector_bytes = volume
            .query::<DISK_GEOMETRY_EX>(IOCTL_DISK_GET_DRIVE_GEOMETRY_EX)
            .map_err(|error| failure(&error, FormatFailure::NoMedia))?
            .Geometry
            .BytesPerSector;
        Ok(Self {
            name,
            volume,
            volume_bytes,
            partition,
            sector_bytes,
        })
    }

    /// Checks the medium keeps what is written over the whole volume.
    pub(super) fn verify(&self, progress: &dyn FormatProgress) -> Result<(), FormatFailure> {
        let mut medium = Unbuffered::new(&self.volume, self.sector_bytes as usize);
        let started = std::time::Instant::now();
        let result = capacity::verify(&mut medium, self.volume_bytes, capacity::nonce(), progress);
        log::info!(
            "Capacity of {}: checked in {:?}: {result:?}",
            self.name,
            started.elapsed()
        );
        // A medium pulled out or locked meanwhile is not a smaller one.
        if let (Err(FormatFailure::Capacity { .. }), Some(error)) = (&result, &medium.error) {
            let cause = failure(error, FormatFailure::Other(String::new()));
            if matches!(
                cause,
                FormatFailure::NoMedia | FormatFailure::WriteProtected
            ) {
                return Err(cause);
            }
        }
        result
    }

    /// Writes Oxyde's FAT32; `full` zeroes the data region too.
    pub(super) fn write_fat32(
        self,
        cluster_bytes: Option<u32>,
        label: &str,
        full: bool,
        progress: &dyn FormatProgress,
    ) -> Result<(), FormatFailure> {
        let name = oem_label(label)?;
        let cluster =
            cluster_bytes.unwrap_or_else(|| default_cluster(FileSystem::Fat32, self.volume_bytes));
        let layout = Layout::new(
            self.volume_bytes,
            self.sector_bytes,
            cluster,
            self.partition.StartingOffset.max(0) as u64,
        )?;
        log::info!(
            "Writing FAT32 on {}: {} clusters of {cluster} bytes, {} sectors per FAT",
            self.name,
            layout.clusters,
            layout.fat_sectors
        );
        let mut writer = Unbuffered::new(&self.volume, self.sector_bytes as usize);
        match fat32::write(
            &mut writer,
            &layout,
            &name,
            fat32::serial_now(),
            full,
            progress,
        ) {
            Err(FormatFailure::Other(detail)) => {
                return Err(writer
                    .error
                    .as_ref()
                    .map_or(FormatFailure::Other(detail), |error| {
                        failure(error, FormatFailure::Other(error.message()))
                    }));
            }
            result => result?,
        }
        if self.partition.PartitionStyle == PARTITION_STYLE_MBR {
            // SAFETY: an MBR partition's union holds its MBR fields.
            let kind = unsafe { self.partition.Anonymous.Mbr.PartitionType };
            if kind != FAT32_LBA && kind != FAT32_CHS {
                set_type(&self.volume, &self.name, FAT32_LBA);
            }
        }
        self.release();
        Ok(())
    }

    /// Closing the handle unlocks the volume; Windows mounts what it holds then.
    pub(super) fn release(self) {
        let _ = self.volume.control(FSCTL_DISMOUNT_VOLUME);
    }
}

/// A partition type others than Windows read; Windows itself mounts FAT32 under any.
fn set_type(volume: &Device, name: &VolumeName, kind: u8) {
    match volume.send(IOCTL_DISK_SET_PARTITION_INFO, &[kind]) {
        Ok(()) => {
            let _ = volume.control(IOCTL_DISK_UPDATE_PROPERTIES);
        }
        Err(error) => log::warn!("Cannot mark the partition of {name} as FAT32: {error}"),
    }
}

/// The name in the OEM code page, as FAT stores it, padded with spaces.
fn oem_label(label: &str) -> Result<[u8; 11], FormatFailure> {
    use windows::core::{BOOL, PCSTR};
    use windows::Win32::Globalization::{WideCharToMultiByte, CP_OEMCP, WC_NO_BEST_FIT_CHARS};
    let mut name = [b' '; 11];
    if label.is_empty() {
        return Ok(name);
    }
    let wide: Vec<u16> = label.encode_utf16().collect();
    let mut bytes = [0u8; 32];
    let mut replaced = BOOL(0);
    // SAFETY: both buffers bound their lengths; the flag outlives the call.
    let length = unsafe {
        WideCharToMultiByte(
            CP_OEMCP,
            WC_NO_BEST_FIT_CHARS,
            &wide,
            Some(&mut bytes),
            PCSTR::null(),
            Some(&mut replaced),
        )
    };
    // A character the code page lacks would come out as « ? ».
    if length <= 0 || length as usize > name.len() || replaced.as_bool() {
        return Err(FormatFailure::Label);
    }
    name[..length as usize].copy_from_slice(&bytes[..length as usize]);
    Ok(name)
}
