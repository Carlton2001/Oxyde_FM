//! Whether Windows can recycle on a volume, known before asking the user.
//! The Shell still checks each item: this only chooses the question.
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};
use windows::core::PCWSTR;
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, GetVolumePathNameW};

const DRIVE_UNKNOWN: u32 = 0;
const DRIVE_NO_ROOT_DIR: u32 = 1;
const DRIVE_FIXED: u32 = 3;
const DRIVE_REMOTE: u32 = 4;

pub(super) fn available(path: &Path) -> bool {
    // Before GetVolumePathNameW, which waits for the server: one gone without notice held
    // the list of the drives, asked for each of them, for the network's timeout.
    if on_share(path) {
        return false;
    }
    // A SUBST drive reports the type of the drive it maps, but has no Recycle Bin.
    // Read from the path's own letter: GetVolumePathNameW fails on a SUBST of a
    // folder of an optical or disk image volume.
    if path_letter(path)
        .and_then(super::windows_final_path::dos_device)
        .is_some_and(|device| device.starts_with(r"\??\"))
    {
        return false;
    }
    let Some(root) = volume_root(path) else {
        return true;
    };
    if let Some(letter) = drive_letter(&root) {
        if super::windows_final_path::dos_device(letter)
            .is_some_and(|device| device.starts_with(r"\??\"))
        {
            return false;
        }
    }
    let wide: Vec<u16> = root.as_os_str().encode_wide().chain(Some(0)).collect();
    recycles(unsafe { GetDriveTypeW(PCWSTR(wide.as_ptr())) })
}

/// Shares, removable, optical and RAM drives have no Recycle Bin. An unknown
/// type leaves the decision to the Shell.
fn recycles(drive_type: u32) -> bool {
    matches!(drive_type, DRIVE_FIXED | DRIVE_UNKNOWN | DRIVE_NO_ROOT_DIR)
}

/// Whether `path` is on a share, named by its server or by the letter of a mapped drive. Told
/// without asking the server.
fn on_share(path: &Path) -> bool {
    use std::path::{Component, Prefix};
    let Some(Component::Prefix(prefix)) = path.components().next() else {
        return false;
    };
    match prefix.kind() {
        Prefix::UNC(..) | Prefix::VerbatimUNC(..) => true,
        Prefix::Disk(letter) | Prefix::VerbatimDisk(letter) => {
            let root = [u16::from(letter), u16::from(b':'), u16::from(b'\\'), 0];
            (unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) }) == DRIVE_REMOTE
        }
        _ => false,
    }
}

/// `C:\` or a mount folder, as Windows resolves it.
fn volume_root(path: &Path) -> Option<PathBuf> {
    let wide = crate::utils::path_text::wide(path).ok()?;
    let mut buffer = vec![0u16; wide.len() + 2];
    unsafe { GetVolumePathNameW(PCWSTR(wide.as_ptr()), &mut buffer) }.ok()?;
    let length = buffer.iter().position(|c| *c == 0)?;
    Some(std::ffi::OsString::from_wide(&buffer[..length]).into())
}

/// The letter a path is written with: `Y` for `Y:\data` or `\\?\Y:\data`.
fn path_letter(path: &Path) -> Option<char> {
    let std::path::Component::Prefix(prefix) = path.components().next()? else {
        return None;
    };
    match prefix.kind() {
        std::path::Prefix::Disk(letter) | std::path::Prefix::VerbatimDisk(letter) => {
            Some(letter as char)
        }
        _ => None,
    }
}

fn drive_letter(root: &Path) -> Option<char> {
    let text = root.to_str()?;
    let text = text.strip_prefix(r"\\?\").unwrap_or(text);
    let bytes = text.as_bytes();
    (bytes.len() <= 3 && bytes.get(1) == Some(&b':') && bytes[0].is_ascii_alphabetic())
        .then(|| bytes[0] as char)
}

#[cfg(test)]
#[path = "windows_recycle_bin/tests/volumes.rs"]
mod tests;
