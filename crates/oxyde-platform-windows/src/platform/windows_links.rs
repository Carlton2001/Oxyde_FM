//! Links transferred as links, as robocopy `/SJ /SL` does: their reparse data is read and
//! written as it is, always relative to a held parent, and their target is never opened.
use super::LinkTarget;
use crate::models::error::{LINKS_NOT_HELD, LINK_RIGHT_MISSING};
use std::{
    ffi::OsStr,
    fs::{File, Metadata},
    io,
    os::windows::{fs::MetadataExt, io::AsRawHandle},
    path::Path,
};
use windows::Win32::Foundation::HANDLE;
use windows::Win32::Storage::FileSystem::{
    FileAttributeTagInfo, GetFileInformationByHandleEx, DELETE, FILE_ATTRIBUTE_ARCHIVE,
    FILE_ATTRIBUTE_DIRECTORY, FILE_ATTRIBUTE_HIDDEN, FILE_ATTRIBUTE_NORMAL,
    FILE_ATTRIBUTE_NOT_CONTENT_INDEXED, FILE_ATTRIBUTE_READONLY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_ATTRIBUTE_SYSTEM, FILE_ATTRIBUTE_TAG_INFO, FILE_READ_ATTRIBUTES, FILE_SHARE_READ,
    FILE_WRITE_ATTRIBUTES,
};
use windows::Win32::System::{
    Ioctl::{FSCTL_GET_REPARSE_POINT, FSCTL_SET_REPARSE_POINT},
    IO::DeviceIoControl,
};

/// The reparse points that lead elsewhere and mean the same once copied: symbolic links,
/// junctions and folders where a volume is mounted, symbolic links of WSL, and commands
/// installed by the Store. The others belong to a driver ([`is_served`]) or hold nothing
/// ([`SPECIAL`]).
const LINKS: [u32; 4] = [0xA000_000C, 0xA000_0003, 0xA000_001D, 0x8000_001B];

/// Reparse points of files that hold no content, though they lead nowhere: the special files
/// of an NFS server, then sockets, pipes and devices of WSL.
const SPECIAL: [u32; 5] = [
    0x8000_0014,
    0x8000_0023,
    0x8000_0024,
    0x8000_0025,
    0x8000_0026,
];

/// The system sets it in the tags that stand for another object.
const NAME_SURROGATE: u32 = 0x2000_0000;

/// MAXIMUM_REPARSE_DATA_BUFFER_SIZE.
const LARGEST: usize = 16 * 1024;

fn io_error(error: windows::core::Error) -> io::Error {
    io::Error::from_raw_os_error((error.code().0 as u32 & 0xffff) as i32)
}

fn leaf(path: &Path) -> io::Result<&OsStr> {
    path.file_name()
        .ok_or_else(|| io::Error::other("Link has no file name"))
}

/// The data of a symbolic link relative to its folder.
pub(super) fn relative(target: &str, directory: bool) -> LinkTarget {
    const SYMBOLIC: u32 = 0xA000_000C;
    const RELATIVE: u32 = 1;
    let name: Vec<u8> = target
        .replace('/', "\\")
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let length = name.len() as u16;
    // The name Windows follows, then the one it shows: both are here the same bytes.
    let mut data = SYMBOLIC.to_le_bytes().to_vec();
    data.extend((12 + 2 * length).to_le_bytes());
    data.extend([0; 2]);
    for number in [0, length, length, length] {
        data.extend(number.to_le_bytes());
    }
    data.extend(RELATIVE.to_le_bytes());
    data.extend(&name);
    data.extend(&name);
    let attributes = if directory {
        FILE_ATTRIBUTE_DIRECTORY.0
    } else {
        0
    };
    LinkTarget::new(data, attributes)
}

/// Reads the captured object itself, whatever its name leads to since.
pub(super) fn target(link: &File, metadata: &Metadata) -> Option<io::Result<LinkTarget>> {
    let attributes = metadata.file_attributes();
    if attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
        return None;
    }
    let mut data = vec![0u8; LARGEST];
    let mut length = 0;
    let read = unsafe {
        DeviceIoControl(
            HANDLE(link.as_raw_handle()),
            FSCTL_GET_REPARSE_POINT,
            None,
            0,
            Some(data.as_mut_ptr().cast()),
            data.len() as u32,
            Some(&mut length),
            None,
        )
    };
    match read.map_err(io_error) {
        Ok(()) => {
            data.truncate(length as usize);
            let tag = data.first_chunk().map(|tag| u32::from_le_bytes(*tag));
            LINKS.contains(&tag?).then(|| {
                let target = LinkTarget::new(data, attributes).dated(metadata.modified().ok());
                if !target.is_compatibility() {
                    return Ok(target);
                }
                let rights = super::windows_inherited_rights::closing_entries(link)
                    .inspect_err(|error| log::debug!("Rights of a link not read: {error}"));
                Ok(target.with_rights(rights.unwrap_or_default()))
            })
        }
        // A server that does not tell what it is.
        Err(error) if matches!(error.raw_os_error(), Some(1 | 50 | 87)) => None,
        Err(error) => Some(Err(error)),
    }
}

/// Whether a volume is mounted at this folder, rather than another folder shown there.
pub(super) fn is_volume(folder: &File) -> io::Result<bool> {
    // The tag, two lengths and the places of two names come before the first one.
    const NAME: usize = 16;
    let Some(target) = target(folder, &folder.metadata()?).transpose()? else {
        return Ok(false);
    };
    let volume: Vec<u8> = r"\??\Volume{"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let name = target.data().get(NAME..).unwrap_or_default();
    Ok(name.starts_with(&volume))
}

/// Whether a reparse point is an ordinary file whose content a driver or its server gives:
/// deduplicated, kept elsewhere.
pub(super) fn is_served(file: &File) -> bool {
    let mut found = FILE_ATTRIBUTE_TAG_INFO::default();
    let read = unsafe {
        GetFileInformationByHandleEx(
            HANDLE(file.as_raw_handle()),
            FileAttributeTagInfo,
            (&mut found as *mut FILE_ATTRIBUTE_TAG_INFO).cast(),
            std::mem::size_of_val(&found) as u32,
        )
    };
    let tag = found.ReparseTag;
    read.is_ok()
        && found.FileAttributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0
        && found.FileAttributes & FILE_ATTRIBUTE_DIRECTORY.0 == 0
        && tag & NAME_SURROGATE == 0
        && !LINKS.contains(&tag)
        && !SPECIAL.contains(&tag)
}

/// Opens the link itself in its held parent, never its target.
fn open(parent: &File, path: &Path) -> io::Result<File> {
    super::windows_source_selection::track(parent, path)
}

/// Creates the link exclusively, or swaps it in over an existing file or link in one
/// rename. Returns the created link itself.
pub(super) fn create(
    parent: &File,
    path: &Path,
    target: &LinkTarget,
    replace: bool,
) -> io::Result<File> {
    if !replace {
        write(parent, leaf(path)?, target)?;
        return open(parent, path);
    }
    let staged = path.with_file_name(format!(".oxyde-link-{}", uuid::Uuid::new_v4()));
    let link = write(parent, leaf(&staged)?, target)?;
    if let Err(error) = super::windows_file_moves::replace_relative(&link, parent, path) {
        if let Err(kept) = super::windows_file_moves::remove(&link) {
            log::warn!("Staged link kept at {}: {kept}", staged.display());
        }
        return Err(error);
    }
    drop(link);
    open(parent, path)
}

/// Nothing stays under `name` when the link cannot be written.
fn write(parent: &File, name: &OsStr, target: &LinkTarget) -> io::Result<File> {
    let kept = FILE_ATTRIBUTE_HIDDEN
        | FILE_ATTRIBUTE_SYSTEM
        | FILE_ATTRIBUTE_READONLY
        | FILE_ATTRIBUTE_ARCHIVE
        | FILE_ATTRIBUTE_NOT_CONTENT_INDEXED;
    let link = super::windows_no_reparse::create_relative(
        parent,
        name,
        target.is_directory(),
        FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0 | DELETE.0,
        FILE_SHARE_READ.0,
        match target.attributes() & kept.0 {
            0 => FILE_ATTRIBUTE_NORMAL.0,
            attributes => attributes,
        },
    )?;
    let mut returned = 0;
    let written = unsafe {
        DeviceIoControl(
            HANDLE(link.as_raw_handle()),
            FSCTL_SET_REPARSE_POINT,
            Some(target.data().as_ptr().cast()),
            target.data().len() as u32,
            None,
            0,
            Some(&mut returned),
            None,
        )
    };
    let Err(error) = written.map_err(io_error) else {
        if let Some(modified) = target.modified() {
            // The link leads where it should all the same.
            let times = std::fs::FileTimes::new().set_modified(modified);
            if let Err(error) = link.set_times(times) {
                log::debug!("Date of the link {} not kept: {error}", name.display());
            }
        }
        if let Some(entries) = target.rights() {
            if let Err(error) = super::windows_inherited_rights::add_entries(&link, entries) {
                log::warn!("Rights of the link {} not kept: {error}", name.display());
            }
        }
        return Ok(link);
    };
    // The server of a Windows share lets only the administrators of its computer create one,
    // and denies it on a file this account just made.
    let denied = error.kind() == io::ErrorKind::PermissionDenied;
    let held = super::windows_copy_flush::holds_links(&link)
        && !(denied && super::windows_copy_flush::on_network(&link));
    if let Err(kept) = super::windows_file_moves::remove(&link) {
        log::warn!("Unfinished link kept: {kept}");
    }
    Err(match error.raw_os_error() {
        // WSL denies the symbolic links of Windows rather than say that it knows none.
        Some(code) if !held || matches!(code, 1 | 50 | 87) => {
            io::Error::new(io::ErrorKind::Unsupported, LINKS_NOT_HELD)
        }
        // ERROR_PRIVILEGE_NOT_HELD.
        Some(1314) => io::Error::new(io::ErrorKind::Unsupported, LINK_RIGHT_MISSING),
        _ => error,
    })
}

/// Moves the link itself between held parents of one volume and returns it. `replace` swaps
/// it in over an existing file or link; another volume fails with `CrossesDevices`.
pub(super) fn rename(
    source_parent: &File,
    source: &Path,
    parent: &File,
    destination: &Path,
    replace: bool,
) -> io::Result<File> {
    let link = super::windows_file_moves::open_rename_relative(source_parent, source)?;
    if replace {
        super::windows_file_moves::replace_relative(&link, parent, destination)?;
    } else {
        super::windows_file_moves::rename_relative(&link, parent, destination, false)?;
    }
    drop(link);
    open(parent, destination)
}

/// Removes a link only after `verify` accepts it: the handle that removes it has kept it
/// under its name since before.
pub(super) fn remove(
    parent: &File,
    path: &Path,
    verify: &mut dyn FnMut(&File) -> io::Result<()>,
) -> io::Result<()> {
    let link = super::windows_file_moves::open_rename_relative(parent, path)?;
    if link.metadata()?.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 == 0 {
        return Err(io::Error::other(format!("Not a link: {}", path.display())));
    }
    verify(&link)?;
    super::windows_file_moves::remove(&link)
}

#[cfg(test)]
#[path = "windows_links/tests/links.rs"]
mod tests;
