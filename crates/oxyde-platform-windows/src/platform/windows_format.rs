//! Formatting on Windows. Oxyde formats removable volumes in its own window
//! (`format_volume`); other local drives open Disk Management.
mod device;
mod disk;
mod eject;
mod elevated;
mod fmifs;
mod holders;
mod lock;
mod partitions;
mod probe;
mod raw;
mod sectors;
mod volume;

use super::VolumeError;
use crate::commands::volume_format::{
    check_label, FormatFailure, FormatProgress, FormatRequest, FormatStage, FormatTarget,
    VolumeUsers,
};
use crate::models::DriveInfo;
use volume::VolumeName;

/// The drive letter Explorer offers to format: a local fixed or removable drive with a
/// letter of its own, not a share, a disc or a folder mount point.
pub(super) fn letter(drive: &DriveInfo) -> Option<char> {
    if !matches!(drive.drive_type.as_str(), "fixed" | "removable") {
        return None;
    }
    root_letter(&drive.path)
}

/// The letter of a drive given by its root, `X:` or `X:\`.
pub(super) fn root_letter(path: &str) -> Option<char> {
    let bytes = path.as_bytes();
    (bytes.len() <= 3
        && bytes.get(1) == Some(&b':')
        && bytes[0].is_ascii_alphabetic()
        && bytes.get(2).is_none_or(|separator| *separator == b'\\'))
    .then(|| bytes[0].to_ascii_uppercase() as char)
}

/// Oxyde's window formats removable volumes, which Windows lets the user lock and write
/// without elevation; fixed disks need an administrator and go to Disk Management.
pub(super) fn own(drive: &DriveInfo) -> bool {
    drive.drive_type == "removable" && letter(drive).is_some()
}

/// A SUBST letter names a folder of another volume: formatting it would erase that one.
fn refuse_subst(letter: char) -> Result<(), VolumeError> {
    if super::windows_final_path::dos_device(letter)
        .is_some_and(|device| device.starts_with(r"\??\"))
    {
        return Err(VolumeError::Other(format!("{letter}: is a SUBST drive")));
    }
    Ok(())
}

/// Opens Disk Management, where Windows asks for elevation, over `owner`.
pub(super) fn open_disk_management(
    drive: &DriveInfo,
    owner: Option<u64>,
) -> Result<(), VolumeError> {
    use windows::core::{HSTRING, PCWSTR};
    use windows::Win32::Foundation::{ERROR_CANCELLED, HWND};
    use windows::Win32::System::SystemInformation::GetSystemDirectoryW;
    use windows::Win32::UI::Shell::{ShellExecuteExW, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW};
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;
    let letter = letter(drive).ok_or_else(|| VolumeError::Other(drive.path.clone()))?;
    refuse_subst(letter)?;
    let mut directory = [0u16; 260];
    // SAFETY: the buffer's length bounds the copy.
    let length = unsafe { GetSystemDirectoryW(Some(&mut directory)) } as usize;
    if length == 0 || length >= directory.len() {
        return Err(VolumeError::Other("No system directory".into()));
    }
    // The full path: a bare name would be looked up in the current folder first.
    let console = HSTRING::from(format!(
        r"{}\diskmgmt.msc",
        String::from_utf16_lossy(&directory[..length])
    ));
    let _apartment = super::windows_com::ComApartment::sta_or_existing();
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOASYNC,
        hwnd: HWND(owner.unwrap_or_default() as *mut std::ffi::c_void),
        lpFile: PCWSTR(console.as_ptr()),
        nShow: SW_SHOWNORMAL.0,
        ..Default::default()
    };
    // SAFETY: the strings outlive the call.
    match unsafe { ShellExecuteExW(&mut info) } {
        Ok(()) => Ok(()),
        // The elevation prompt was declined.
        Err(error) if error.code() == ERROR_CANCELLED.to_hresult() => Err(VolumeError::Cancelled),
        Err(error) => Err(VolumeError::Other(error.message())),
    }
}

/// What Oxyde's window shows of a removable volume.
pub(super) fn target(drive: &DriveInfo) -> Result<FormatTarget, VolumeError> {
    if !own(drive) {
        return Err(VolumeError::Other(drive.path.clone()));
    }
    let letter = letter(drive).ok_or_else(|| VolumeError::Other(drive.path.clone()))?;
    refuse_subst(letter)?;
    probe::target(drive, letter).map_err(|error| VolumeError::Other(error.message()))
}

/// Formats the volume of `request`, once checked to be still the one the window showed.
/// A disk reset runs in an elevated Oxyde (`elevated`), which formats the new volume.
pub(super) fn format_volume(
    request: &FormatRequest,
    progress: &dyn FormatProgress,
) -> Result<(), FormatFailure> {
    progress.report(FormatStage::Preparing, 0, 1);
    let letter = root_letter(&request.root).ok_or(FormatFailure::Replaced)?;
    refuse_subst(letter).map_err(|_| FormatFailure::Replaced)?;
    let name = VolumeName::letter(letter);
    let identity = shown(&name, request)?;
    if !request.same_volume(probe::volume_information(letter).1) {
        return Err(FormatFailure::Replaced);
    }
    if identity.write_protected {
        return Err(FormatFailure::WriteProtected);
    }
    check_label(request.file_system, &request.label).map_err(|_| FormatFailure::Label)?;
    if progress.cancelled() {
        return Err(FormatFailure::Cancelled);
    }
    if request.disk.is_some() {
        return elevated::reset_disk(request, progress);
    }
    format_named(&name, identity.media, request, progress)
}

/// What the volume `name` is, still on the disk the window showed and of its size.
fn shown(name: &VolumeName, request: &FormatRequest) -> Result<probe::Identity, FormatFailure> {
    let identity = probe::identify(name).map_err(|error| {
        log::warn!("Cannot read {name} before formatting: {error}");
        FormatFailure::NoMedia
    })?;
    if identity.disk_number != request.disk_number
        || (request.disk.is_none() && identity.volume_bytes != request.volume_bytes)
        || !request.same_disk(identity.disk_id().as_deref())
    {
        return Err(FormatFailure::Replaced);
    }
    Ok(identity)
}

/// Formats the volume `name` as `request` asks, checking its capacity first if asked.
fn format_named(
    name: &VolumeName,
    media: i32,
    request: &FormatRequest,
    progress: &dyn FormatProgress,
) -> Result<(), FormatFailure> {
    let label =
        check_label(request.file_system, &request.label).map_err(|_| FormatFailure::Label)?;
    log::info!(
        "Formatting {name} as {} (quick {}, unit {:?}, check {})",
        request.file_system.name(),
        request.quick,
        request.cluster_bytes,
        request.verify
    );
    // FormatEx takes its own lock: the volume is only freed for it.
    let raw = raw::Raw::take(name.clone(), request.volume_bytes, request.force, progress)?;
    if request.verify {
        raw.verify(progress)?;
    }
    if request.writes_fat32_itself() {
        raw.write_fat32(request.cluster_bytes, &label, !request.quick, progress)?;
    } else {
        raw.release();
        // FormatEx opens it again by name. A reset disk has another identifier by now.
        if request.disk.is_none() {
            shown(name, request)?;
        }
        fmifs::format(
            &name.root(),
            media,
            request.file_system.name(),
            &label,
            request.quick,
            request.cluster_bytes.unwrap_or(0),
            progress,
        )?;
    }
    progress.report(FormatStage::Finishing, 1, 1);
    Ok(())
}

/// Runs the disk reset when this process is the elevated Oxyde started for it.
pub(super) fn run_helper_if_requested() -> bool {
    elevated::run_if_requested()
}

/// The programs that would keep the volume of `root` from being formatted now.
pub(super) fn format_users(root: &str) -> VolumeUsers {
    match root_letter(root) {
        Some(letter) if refuse_subst(letter).is_ok() => {
            lock::users(&VolumeName::letter(letter), &Waiting)
        }
        _ => VolumeUsers::default(),
    }
}

/// Ejects the disc of the CD or DVD drive at `root`.
pub(super) fn eject_disc(root: &str) -> Result<(), VolumeError> {
    let letter = root_letter(root).ok_or_else(|| VolumeError::Other("Invalid drive".into()))?;
    refuse_subst(letter)?;
    eject::disc(&VolumeName::letter(letter), &Waiting)
}

/// Waits for a lock without anything to report.
struct Waiting;

impl FormatProgress for Waiting {
    fn report(&self, _: FormatStage, _: u64, _: u64) {}
    fn cancelled(&self) -> bool {
        false
    }
}

#[cfg(test)]
#[path = "windows_format/tests/letters.rs"]
mod tests;
