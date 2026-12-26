//! Ejecting a disc, which takes the volume as a format does: nobody may be reading it.
use super::device::Device;
use super::volume::VolumeName;
use super::{holders, lock};
use crate::commands::volume_format::{FormatFailure, FormatProgress};
use crate::platform::VolumeError;
use windows::Win32::Foundation::GENERIC_READ;
use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, IOCTL_STORAGE_EJECT_MEDIA};

/// Opens the tray of the drive `name`; an empty drive opens too.
pub(super) fn disc(name: &VolumeName, progress: &dyn FormatProgress) -> Result<(), VolumeError> {
    let other = |error: windows::core::Error| VolumeError::Other(error.message());
    let volume = Device::open(&name.device(), GENERIC_READ.0).map_err(other)?;
    match lock::lock(&volume, progress) {
        Ok(true) => volume.control(FSCTL_DISMOUNT_VOLUME).map_err(other)?,
        Ok(false) => return Err(VolumeError::Busy(holders::users(name).programs)),
        // Nothing to take: the drive is empty.
        Err(FormatFailure::NoMedia) => {}
        Err(FormatFailure::Other(detail)) => return Err(VolumeError::Other(detail)),
        Err(error) => return Err(VolumeError::Other(format!("{error:?}"))),
    }
    volume.control(IOCTL_STORAGE_EJECT_MEDIA).map_err(other)
}

#[cfg(test)]
#[path = "tests/eject.rs"]
mod tests;
