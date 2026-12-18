//! The Shell's Format dialog, which Explorer opens from a drive's menu.
use super::VolumeError;
use crate::models::DriveInfo;

/// The drive letter Explorer offers to format: a local fixed or removable drive with a
/// letter of its own, not a share, a disc or a folder mount point.
pub(super) fn letter(drive: &DriveInfo) -> Option<char> {
    if !matches!(drive.drive_type.as_str(), "fixed" | "removable") {
        return None;
    }
    let bytes = drive.path.as_bytes();
    (bytes.len() <= 3
        && bytes.get(1) == Some(&b':')
        && bytes[0].is_ascii_alphabetic()
        && bytes.get(2).is_none_or(|separator| *separator == b'\\'))
    .then(|| bytes[0].to_ascii_uppercase() as char)
}

/// Shows the dialog over `owner` and returns once it closes. Windows itself refuses the
/// system volume or one in use, in the dialog.
pub(super) fn format(drive: &DriveInfo, owner: Option<u64>) -> Result<(), VolumeError> {
    use windows::Win32::Foundation::HWND;
    use windows::Win32::UI::Shell::{
        SHFormatDrive, SHFMT_ERROR, SHFMT_ID_DEFAULT, SHFMT_NOFORMAT, SHFMT_OPT_NONE,
    };
    let letter = letter(drive).ok_or_else(|| VolumeError::Other(drive.path.clone()))?;
    // A SUBST letter names a folder of another volume: formatting it would erase that one.
    if super::windows_final_path::dos_device(letter)
        .is_some_and(|device| device.starts_with(r"\??\"))
    {
        return Err(VolumeError::Other(format!("{letter}: is a SUBST drive")));
    }
    // The dialog needs a parent: the Shell would refuse a null one.
    let owner = HWND(owner.unwrap_or_default() as *mut std::ffi::c_void);
    let _apartment = super::windows_com::ComApartment::sta_or_existing();
    // SAFETY: a drive number from A: = 0, and the owner window, which the dialog disables
    // while it shows; the call runs its own message loop on this thread.
    let result = unsafe {
        SHFormatDrive(
            owner,
            u32::from(letter as u8 - b'A'),
            SHFMT_ID_DEFAULT,
            SHFMT_OPT_NONE,
        )
    };
    // Cancelling, or a failure the dialog showed, needs no other message.
    if result == SHFMT_NOFORMAT.0 {
        return Err(VolumeError::Other(format!("{letter}: cannot be formatted")));
    }
    if result == SHFMT_ERROR.0 {
        log::info!("Formatting {letter}: did not complete");
    }
    Ok(())
}

#[cfg(test)]
#[path = "windows_format/tests/letters.rs"]
mod tests;
