//! Drives locked by BitLocker: how Windows reports them, and its own window that unlocks them.
//! Oxyde asks no password itself: unlocking through the API needs administrator rights, which
//! Windows' window does without.
use super::VolumeError;
use std::time::Duration;

const UNLOCK_CHECK: Duration = Duration::from_millis(300);

/// `FVE_E_LOCKED_VOLUME`, for every access to the files of a locked drive.
pub(super) const LOCKED_VOLUME: i32 = 0x8031_0000_u32 as i32;

pub(super) fn is_locked(error: &windows::core::Error) -> bool {
    error.code().0 == LOCKED_VOLUME
}

fn drive_is_locked(root: &str) -> bool {
    use windows::core::HSTRING;
    use windows::Win32::Storage::FileSystem::GetVolumeInformationW;
    // SAFETY: a terminated path, and no buffer to fill.
    unsafe { GetVolumeInformationW(&HSTRING::from(root), None, None, None, None, None) }
        .is_err_and(|error| is_locked(&error))
}

/// Opens the window Explorer opens for the locked drive `root`, and waits until it closes or
/// the drive opens, there or elsewhere.
pub(super) fn open_unlock_window(root: &str) -> Result<(), VolumeError> {
    let letter = super::windows_format::root_letter(root)
        .ok_or_else(|| VolumeError::Other(root.to_owned()))?;
    let root = format!(r"{letter}:\");
    let failed = |error: std::io::Error| VolumeError::Other(error.to_string());
    let program = super::windows_executables::system_tool("bdeunlock.exe").map_err(failed)?;
    let mut window = std::process::Command::new(program)
        .arg(&root)
        .spawn()
        .map_err(failed)?;
    while window.try_wait().map_err(failed)?.is_none() && drive_is_locked(&root) {
        std::thread::sleep(UNLOCK_CHECK);
    }
    Ok(())
}

#[cfg(test)]
#[path = "windows_bitlocker/tests/locked.rs"]
mod tests;
