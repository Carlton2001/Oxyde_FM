//! Opened archive identities and sharing policies, kept behind Platform.
use super::{ChangeProof, FileChange, FileIdentity};
use std::fs::{File, OpenOptions};
use std::io;
use std::os::windows::{
    fs::{FileExt, MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::Path;
use std::time::{Duration, SystemTime};
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FileBasicInfo, FileIdInfo, GetFileInformationByHandle, GetFileInformationByHandleEx,
    GetVolumeInformationByHandleW, BY_HANDLE_FILE_INFORMATION, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_BASIC_INFO, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_REPARSE_POINT, FILE_ID_INFO,
    FILE_READ_ATTRIBUTES, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
    GETFINALPATHNAMEBYHANDLE_FLAGS,
};
use windows::Win32::System::{
    Ioctl::{FSCTL_READ_FILE_USN_DATA, READ_FILE_USN_DATA},
    IO::DeviceIoControl,
};

fn io_error(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error((error.code().0 as u32 & 0xffff) as i32)
}

pub(super) fn open(path: &Path, allow_changes: bool) -> io::Result<File> {
    let share = if allow_changes {
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0
    } else {
        FILE_SHARE_READ.0
    };
    let open = |flags| {
        let mut options = OpenOptions::new();
        options.read(true).share_mode(share).custom_flags(flags);
        options.open(path)
    };
    let refused = || io::Error::other("Archive source is not an ordinary file");
    let file = open(FILE_FLAG_OPEN_REPARSE_POINT.0)?;
    let metadata = file.metadata()?;
    if !super::platform().is_ordinary_file(&file, &metadata) {
        return Err(refused());
    }
    if metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
        return Ok(file);
    }
    // Its driver gives the content, which the object itself does not hold.
    let served = open(0)?;
    if identity(&served)? != identity(&file)? {
        return Err(refused());
    }
    Ok(served)
}

/// FAT32 and exFAT give their root directory the ID 0. A volume's root cannot
/// be renamed or replaced, so the volume itself identifies it.
fn root_identity(file: &File, volume: u64) -> io::Result<FileIdentity> {
    if super::windows_final_path::is_volume_root(file)? {
        return Ok(FileIdentity::from_native(volume, [0; 16], 3));
    }
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        crate::models::error::FILE_IDENTITY_UNAVAILABLE,
    ))
}

/// An object without a file ID. A network volume with neither IDs nor a serial (the WebDAV
/// redirector, through which SharePoint is mapped) is identified by its path, as Explorer
/// does: a file replaced under the same name is no longer told apart. Other volumes keep
/// refusing, except at their root.
fn zero_identity(file: &File, volume: u64) -> io::Result<FileIdentity> {
    if volume == 0 {
        use std::os::windows::ffi::OsStrExt;
        let path = super::windows_final_path::final_name(file, GETFINALPATHNAMEBYHANDLE_FLAGS(0));
        if let Some(identity) = path
            .ok()
            .and_then(|path| path_identity(&path.encode_wide().collect::<Vec<_>>()))
        {
            return Ok(identity);
        }
    }
    root_identity(file, volume)
}

/// Kind 4: `volume` from the `\\?\UNC\server\share` prefix, `value` from the whole path in
/// its exact case (a WebDAV server may tell `a` and `A` apart). None outside a UNC path.
pub(super) fn path_identity(final_path: &[u16]) -> Option<FileIdentity> {
    let text = String::from_utf16(final_path).ok()?;
    let head = text.get(..8)?;
    if !head.eq_ignore_ascii_case(r"\\?\UNC\") {
        return None;
    }
    let mut parts = text[8..].splitn(3, '\\');
    let (server, share) = (parts.next()?, parts.next()?);
    if server.is_empty() || share.is_empty() {
        return None;
    }
    let share_root = format!(r"{server}\{share}").to_lowercase();
    let volume = blake3::hash(share_root.as_bytes());
    let value = blake3::hash(text.trim_end_matches('\\').as_bytes());
    Some(FileIdentity::from_native(
        u64::from_le_bytes(volume.as_bytes()[..8].try_into().unwrap()),
        value.as_bytes()[..16].try_into().unwrap(),
        4,
    ))
}

pub(super) fn identity(file: &File) -> io::Result<FileIdentity> {
    let handle = HANDLE(file.as_raw_handle());
    let mut extended = FILE_ID_INFO::default();
    let result = unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileIdInfo,
            (&mut extended as *mut FILE_ID_INFO).cast(),
            std::mem::size_of_val(&extended) as u32,
        )
    };
    // Kind 5: the creation date proves nothing there.
    let kind = |kind| match super::windows_copy_flush::on_wsl(file) {
        true => 5,
        false => kind,
    };
    match result.map_err(io_error) {
        Ok(()) if extended.FileId.Identifier == [0; 16] => {
            zero_identity(file, extended.VolumeSerialNumber)
        }
        Ok(()) => Ok(FileIdentity::from_native(
            extended.VolumeSerialNumber,
            extended.FileId.Identifier,
            kind(1),
        )),
        // Older filesystem drivers may provide only the legacy 64-bit identity.
        Err(error) if matches!(error.raw_os_error(), Some(1 | 50 | 87)) => {
            let mut basic = BY_HANDLE_FILE_INFORMATION::default();
            unsafe { GetFileInformationByHandle(handle, &mut basic) }.map_err(io_error)?;
            let id = (u64::from(basic.nFileIndexHigh) << 32) | u64::from(basic.nFileIndexLow);
            if id == 0 {
                return zero_identity(file, u64::from(basic.dwVolumeSerialNumber));
            }
            let mut value = [0u8; 16];
            value[..8].copy_from_slice(&id.to_le_bytes());
            Ok(FileIdentity::from_native(
                u64::from(basic.dwVolumeSerialNumber),
                value,
                kind(2),
            ))
        }
        Err(error) => Err(error),
    }
}

/// Whether `path` still leads to the held `file`. Nothing is asked of a local volume: the
/// handle, which shares no deletion, fixes the name, but that of a link, which shares it. The
/// programs of a server may not respect it, as inside a WSL distribution. What cannot be told
/// apart is taken for the same file: WSL finds what a handle holds by its name, so that a
/// replacement goes unnoticed there.
pub(super) fn leads_to(path: &Path, file: &File) -> bool {
    let link = file
        .metadata()
        .is_ok_and(|it| it.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0);
    (!link && !super::windows_copy_flush::on_network(file)) || names(path, file)
}

/// Refuses when an object just removed stays under its name: the server of WSL only removes it
/// once its handles are closed, and does not tell when the distribution refuses (a folder
/// without the right to write). Other servers do tell.
pub(super) fn confirm_removal(parent: &File, path: &Path, removed: FileIdentity) -> io::Result<()> {
    if !super::windows_copy_flush::on_wsl(parent) {
        return Ok(());
    }
    let named = super::windows_source_selection::track(parent, path);
    match named.and_then(|named| identity(&named)) {
        Ok(named) if named == removed => Err(io_error(ERROR_ACCESS_DENIED.into())),
        // Another program took the name since.
        Ok(_) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        // Another program still holds it: it goes with the last handle.
        Err(_) if super::windows_no_reparse::awaits_removal(parent, path) => Ok(()),
        // The distribution or its folder no longer answers.
        Err(error) => Err(error),
    }
}

fn names(path: &Path, file: &File) -> bool {
    let named = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT.0 | FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path);
    let named = match named {
        Ok(named) => named,
        Err(error) => return error.kind() != io::ErrorKind::NotFound,
    };
    match (identity(&named), identity(file)) {
        (Ok(named), Ok(held)) if named != held => {}
        _ => return true,
    }
    // A server may number a file again: its length and dates then tell.
    let state = |file: &File| -> io::Result<_> {
        let it = file.metadata()?;
        Ok((it.len(), it.last_write_time(), it.creation_time()))
    };
    matches!((state(&named), state(file)), (Ok(named), Ok(held)) if named == held)
}

/// The last change of a local NTFS or ReFS file. FAT and exFAT have no change time, and a
/// server answers with its own rules. Any program may set that time back
/// (`FILE_BASIC_INFO`): the volume's journal or the content completes it.
pub(super) fn changed(file: &File) -> io::Result<Option<FileChange>> {
    /// 1601 to 1970, in the 100 ns steps of a Windows date.
    const UNIX_EPOCH: u64 = 116_444_736_000_000_000;
    let handle = HANDLE(file.as_raw_handle());
    let mut name = [0u16; 32];
    unsafe { GetVolumeInformationByHandleW(handle, None, None, None, None, Some(&mut name)) }
        .map_err(io_error)?;
    let length = name.iter().position(|unit| *unit == 0).unwrap_or(0);
    let name = String::from_utf16_lossy(&name[..length]);
    let path = super::windows_final_path::final_name(file, GETFINALPATHNAMEBYHANDLE_FLAGS(0))?;
    if !matches!(name.as_str(), "NTFS" | "ReFS")
        || super::platform().is_network_path(Path::new(&path))
    {
        return Ok(None);
    }
    let mut info = FILE_BASIC_INFO::default();
    unsafe {
        GetFileInformationByHandleEx(
            handle,
            FileBasicInfo,
            (&mut info as *mut FILE_BASIC_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
    }
    .map_err(io_error)?;
    let Some(time) = u64::try_from(info.ChangeTime)
        .ok()
        .and_then(|time| time.checked_sub(UNIX_EPOCH))
    else {
        return Ok(None);
    };
    Ok(Some(FileChange {
        time: SystemTime::UNIX_EPOCH
            + Duration::new(time / 10_000_000, (time % 10_000_000) as u32 * 100),
        proof: change_proof(journal_number(file), file)?,
    }))
}

/// Zero for a file its volume's journal has not recorded: it proves nothing by itself, since
/// a journal can be stopped and started again.
fn change_proof(journal: Option<i64>, file: &File) -> io::Result<ChangeProof> {
    match journal {
        Some(number) if number != 0 => Ok(ChangeProof::Journal(number)),
        _ => content_ends(file).map(ChangeProof::Ends),
    }
}

/// The number of the file's last record in the volume's change journal. None where there is
/// no journal, as on many data disks. Asks for no privilege.
fn journal_number(file: &File) -> Option<i64> {
    let request = READ_FILE_USN_DATA {
        MinMajorVersion: 2,
        MaxMajorVersion: 3,
    };
    // A record and the longest name it can hold.
    let mut record = [0u64; 80];
    let mut length = 0;
    unsafe {
        DeviceIoControl(
            HANDLE(file.as_raw_handle()),
            FSCTL_READ_FILE_USN_DATA,
            Some((&raw const request).cast()),
            std::mem::size_of_val(&request) as u32,
            Some((&raw mut record).cast()),
            std::mem::size_of_val(&record) as u32,
            Some(&mut length),
            None,
        )
    }
    .ok()?;
    // USN_RECORD_V2 holds 64-bit file numbers, USN_RECORD_V3 128-bit ones: the file's and
    // its parent's stand before the record's own number.
    let number = match (record[0] >> 32) as u16 {
        2 => 3,
        3 => 5,
        _ => return None,
    };
    ((number + 1) * 8 <= length as usize).then_some(record[number] as i64)
}

/// A hash of the size and of the first and last 64 KiB, read through the open handle.
fn content_ends(file: &File) -> io::Result<[u8; 32]> {
    const END: u64 = 64 * 1024;
    let size = file.metadata()?.len();
    let mut hasher = blake3::Hasher::new();
    hasher.update(&size.to_le_bytes());
    let mut buffer = vec![0; END as usize];
    for (mut at, end) in [
        (0, size.min(END)),
        (size.saturating_sub(END).max(size.min(END)), size),
    ] {
        while at < end {
            let length = (end - at).min(END) as usize;
            let read = file.seek_read(&mut buffer[..length], at)?;
            if read == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            hasher.update(&buffer[..read]);
            at += read as u64;
        }
    }
    Ok(hasher.finalize().into())
}

#[cfg(test)]
#[path = "windows_archive_source/tests/change_time.rs"]
mod change_time_tests;
#[cfg(test)]
#[path = "windows_archive_source/tests/held_name.rs"]
mod held_name_tests;
#[cfg(test)]
#[path = "windows_archive_source/tests/path_identity.rs"]
mod path_identity_tests;
#[cfg(test)]
#[path = "windows_archive_source/tests/roots.rs"]
mod root_tests;
#[cfg(test)]
#[path = "windows_archive_source/tests/retention.rs"]
mod tests;
