//! Taking a volume for oneself: the lock Windows grants once no handle is left open, and
//! the dismount that closes the others' when the user formats anyway.
use super::device::Device;
use super::holders;
use super::volume::VolumeName;
use crate::commands::volume_format::{FormatFailure, FormatProgress, VolumeUsers};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_LOCK_VIOLATION, ERROR_NOT_READY, ERROR_NO_MEDIA_IN_DRIVE,
    ERROR_SHARING_VIOLATION, ERROR_WRITE_PROTECT, GENERIC_READ, GENERIC_WRITE,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::System::Ioctl::{FSCTL_DISMOUNT_VOLUME, FSCTL_LOCK_VOLUME};

/// Explorer and the indexer let go of a volume within moments of a lock request.
const LOCK_TRIES: u32 = 10;
const LOCK_DELAY: std::time::Duration = std::time::Duration::from_millis(200);

/// The volume `name`, opened for writing with `flags` and locked. Held by other
/// programs, it is refused as busy unless `force`; held by Oxyde's watches alone, it is
/// dismounted: they follow the drive again once it is back.
pub(super) fn claim(
    name: &VolumeName,
    flags: FILE_FLAGS_AND_ATTRIBUTES,
    force: bool,
    progress: &dyn FormatProgress,
) -> Result<Device, FormatFailure> {
    let volume = open(name, flags)?;
    if lock(&volume, progress)? {
        return Ok(volume);
    }
    let users = holders::users(name);
    if users.busy() && !force {
        log::info!("{name} is in use by {:?}", users.programs);
        return Err(FormatFailure::Busy(users.programs));
    }
    log::info!("Dismounting {name} held by {:?}", users.programs);
    // An unlocked dismount invalidates every handle to the volume, which stays on the
    // file system dismounted. A new handle mounts it again, without them, and locks it.
    volume
        .control(FSCTL_DISMOUNT_VOLUME)
        .map_err(|error| failure(&error, FormatFailure::Busy(users.programs.clone())))?;
    drop(volume);
    let volume = open(name, flags)?;
    if lock(&volume, progress)? {
        Ok(volume)
    } else {
        Err(FormatFailure::Busy(users.programs))
    }
}

/// Who would keep the format from starting now; nobody when the volume can be locked.
pub(super) fn users(name: &VolumeName, progress: &dyn FormatProgress) -> VolumeUsers {
    let locked =
        open(name, FILE_FLAGS_AND_ATTRIBUTES(0)).and_then(|volume| lock(&volume, progress));
    match locked {
        // Closing the handle unlocks it.
        Ok(true) => VolumeUsers::default(),
        Ok(false) => holders::users(name),
        Err(error) => {
            log::warn!("Cannot try locking {name}: {error:?}");
            VolumeUsers::default()
        }
    }
}

fn open(name: &VolumeName, flags: FILE_FLAGS_AND_ATTRIBUTES) -> Result<Device, FormatFailure> {
    Device::open_with(&name.device(), (GENERIC_READ | GENERIC_WRITE).0, flags)
        .map_err(|error| failure(&error, FormatFailure::AccessDenied))
}

/// Whether the lock was granted within the tries.
pub(super) fn lock(volume: &Device, progress: &dyn FormatProgress) -> Result<bool, FormatFailure> {
    for attempt in 0..LOCK_TRIES {
        if attempt > 0 {
            if progress.cancelled() {
                return Err(FormatFailure::Cancelled);
            }
            std::thread::sleep(LOCK_DELAY);
        }
        match volume.control(FSCTL_LOCK_VOLUME) {
            Ok(()) => return Ok(true),
            Err(error) if is_held(&error) => {}
            Err(error) => return Err(failure(&error, FormatFailure::Other(error.message()))),
        }
    }
    Ok(false)
}

/// The lock is refused because handles are open.
fn is_held(error: &windows::core::Error) -> bool {
    let code = error.code();
    code == ERROR_ACCESS_DENIED.to_hresult()
        || code == ERROR_SHARING_VIOLATION.to_hresult()
        || code == ERROR_LOCK_VIOLATION.to_hresult()
}

/// Maps a system error to what the window explains, `otherwise` for the rest.
pub(super) fn failure(error: &windows::core::Error, otherwise: FormatFailure) -> FormatFailure {
    let code = error.code();
    if code == ERROR_WRITE_PROTECT.to_hresult() {
        FormatFailure::WriteProtected
    } else if code == ERROR_NOT_READY.to_hresult() || code == ERROR_NO_MEDIA_IN_DRIVE.to_hresult() {
        FormatFailure::NoMedia
    } else if matches!(otherwise, FormatFailure::Busy(_)) && is_held(error) {
        otherwise
    } else if code == ERROR_SHARING_VIOLATION.to_hresult()
        || code == ERROR_LOCK_VIOLATION.to_hresult()
    {
        FormatFailure::Busy(Vec::new())
    } else if code == ERROR_ACCESS_DENIED.to_hresult() {
        FormatFailure::AccessDenied
    } else {
        otherwise
    }
}
