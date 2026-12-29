use std::fs::File;
use std::io::{Error, ErrorKind, Result};
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use windows::Win32::Foundation::{GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    FileBasicInfo, FileDispositionInfo, FileDispositionInfoEx, GetFileInformationByHandle,
    SetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, DELETE, FILE_BASIC_INFO,
    FILE_DISPOSITION_FLAG_DELETE, FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE,
    FILE_DISPOSITION_FLAG_POSIX_SEMANTICS, FILE_DISPOSITION_INFO, FILE_DISPOSITION_INFO_EX,
    FILE_DISPOSITION_INFO_EX_FLAGS, FILE_READ_ATTRIBUTES, FILE_RENAME_INFO, FILE_SHARE_DELETE,
    FILE_SHARE_READ, FILE_SHARE_WRITE, FILE_WRITE_ATTRIBUTES,
};

#[repr(C)]
struct IoStatusBlock {
    status: usize,
    information: usize,
}
#[link(name = "ntdll")]
unsafe extern "system" {
    fn NtSetInformationFile(
        file: *mut std::ffi::c_void,
        status: *mut IoStatusBlock,
        information: *const std::ffi::c_void,
        length: u32,
        class: u32,
    ) -> i32;
    fn RtlNtStatusToDosError(status: i32) -> u32;
}

fn io_error(error: windows::core::Error) -> Error {
    // These APIs report HRESULT_FROM_WIN32(GetLastError()).
    Error::from_raw_os_error((error.code().0 as u32 & 0xffff) as i32)
}

pub(super) fn open(path: &Path) -> Result<File> {
    crate::systems::path_parents::HeldParents::new(path)?.open_file(path)
}

pub(super) fn hold_parent(path: &Path) -> Result<File> {
    super::windows_no_reparse::open(
        path,
        true,
        super::windows_source_selection::READ_CONTENTS,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0,
        1,
    )
}

pub(super) fn ensure_directory(parent: &File, path: &Path) -> Result<(File, bool)> {
    let metadata = parent.metadata()?;
    if !metadata.is_dir() || super::platform().file_attributes(&metadata, "").2 {
        return Err(Error::other("Operation directory changed during creation"));
    }
    let leaf = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Directory has no file name"))?;
    super::windows_no_reparse::ensure_directory_relative(parent, leaf)
}

pub(super) fn track_directory(parent: &File, path: &Path) -> Result<File> {
    let leaf = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Directory has no file name"))?;
    // Metadata-only access permits the later DELETE open and ordinary file workers.
    // Keep this handle alive to prevent reuse of its identity, not to freeze its name.
    super::windows_no_reparse::open_relative(
        parent,
        leaf,
        true,
        FILE_READ_ATTRIBUTES.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0,
        1,
    )
}

pub(super) fn create_journal_directory(parent: &File, path: &Path, hidden: bool) -> Result<File> {
    let metadata = parent.metadata()?;
    if !metadata.is_dir() || super::platform().file_attributes(&metadata, "").2 {
        return Err(Error::other(
            "Journal parent is no longer an ordinary directory",
        ));
    }
    let leaf = path
        .file_name()
        .ok_or_else(|| Error::other("Directory has no file name"))?;
    super::windows_no_reparse::create_relative(
        parent,
        leaf,
        true,
        FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0,
        if hidden { 2 } else { 0x80 },
    )
}

pub(super) fn restore_journal_directory(
    directory: &File,
    permissions: std::fs::Permissions,
    hidden: bool,
) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    let metadata = directory.metadata()?;
    if !metadata.is_dir() || metadata.file_attributes() & 0x400 != 0 {
        return Err(Error::other("Journal directory became a reparse object"));
    }
    // Zero timestamps leave them unchanged. Only restore the two attributes the
    // journal recorded, on the exact object returned by exclusive creation.
    let mut attributes = metadata.file_attributes() & !(1 | 2 | 0x80);
    if permissions.readonly() {
        attributes |= 1;
    }
    if hidden {
        attributes |= 2;
    }
    set_attributes(directory, attributes)
}

const READONLY: u32 = 0x1;

/// Whether the object itself is read-only: a link never tells for its target.
fn is_readonly(file: &File) -> Result<bool> {
    use std::os::windows::fs::MetadataExt;
    Ok(file.metadata()?.file_attributes() & READONLY != 0)
}

/// Adds or clears the read-only attribute of an open object. Written as attributes, with
/// NORMAL when nothing else is set: zero means "unchanged" to the system, and
/// `Permissions::set_readonly(false)` then silently leaves a read-only-only file as it is.
pub(super) fn set_readonly(file: &File, readonly: bool) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    let others = file.metadata()?.file_attributes() & (0x2 | 0x4 | 0x20 | 0x100 | 0x1000 | 0x2000);
    let attributes = others | if readonly { READONLY } else { 0 };
    set_attributes(file, if attributes == 0 { 0x80 } else { attributes })
}

/// Gives a folder made by a copy what Explorer keeps of its source: read-only, which shows
/// its own icon, hidden, system, archive and not indexed.
pub(super) fn restore_directory(directory: &File, source: &std::fs::Metadata) -> Result<()> {
    use std::os::windows::fs::MetadataExt;
    const KEPT: u32 = READONLY | 0x2 | 0x4 | 0x20 | 0x2000;
    let current = directory.metadata()?.file_attributes();
    if (current ^ source.file_attributes()) & KEPT == 0 {
        return Ok(());
    }
    let attributes = source.file_attributes() & KEPT;
    let directory = super::windows_no_reparse::reopen(
        directory,
        FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0,
    )?;
    set_attributes(&directory, if attributes == 0 { 0x80 } else { attributes })
}

fn set_attributes(file: &File, attributes: u32) -> Result<()> {
    let info = FILE_BASIC_INFO {
        FileAttributes: attributes,
        ..Default::default()
    };
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileBasicInfo,
            (&info as *const FILE_BASIC_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
        .map_err(io_error)
    }
}

pub(super) fn remove_empty_directory(
    parent: &File,
    path: &Path,
    expected: super::FileIdentity,
) -> Result<()> {
    let leaf = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Directory has no file name"))?;
    let directory = super::windows_no_reparse::open_relative(
        parent,
        leaf,
        true,
        FILE_READ_ATTRIBUTES.0 | DELETE.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0,
        1,
    )?;
    if super::windows_archive_source::identity(&directory)? != expected {
        return Err(Error::other(
            "Source directory changed; its replacement was preserved",
        ));
    }
    // No enumeration, permission changes, or recursive removal: Windows rejects
    // nonempty directories, including children arriving just before this call.
    remove(&directory)
}

pub(super) fn open_relative(parent: &File, path: &Path, read_contents: bool) -> Result<File> {
    let leaf = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Operation path has no file name"))?;
    super::windows_no_reparse::open_relative(
        parent,
        leaf,
        false,
        (if read_contents {
            GENERIC_READ.0
        } else {
            FILE_READ_ATTRIBUTES.0
        }) | DELETE.0,
        FILE_SHARE_READ.0,
        1,
    )
}

pub(super) fn open_copied_relative(parent: &File, path: &Path) -> Result<File> {
    let leaf = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Copy has no file name"))?;
    super::windows_no_reparse::open_relative(
        parent,
        leaf,
        false,
        GENERIC_READ.0 | DELETE.0 | FILE_WRITE_ATTRIBUTES.0,
        FILE_SHARE_READ.0,
        1,
    )
}

/// A written output for verification: read access only, which a drop folder grants
/// its creator where it refuses deletion. Sharing reads only keeps writers out.
pub(super) fn open_output_relative(parent: &File, path: &Path) -> Result<File> {
    let leaf = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Copy has no file name"))?;
    super::windows_no_reparse::open_relative(
        parent,
        leaf,
        false,
        super::windows_source_selection::READ_CONTENTS,
        FILE_SHARE_READ.0,
        1,
    )
}

pub(super) fn open_rename_relative(parent: &File, path: &Path) -> Result<File> {
    let leaf = path
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Rename source has no file name"))?;
    // No content access or final reparse traversal. Renaming a junction changes
    // the junction entry itself, while read-only sharing pins the selected object.
    super::windows_no_reparse::open_entry(
        parent,
        leaf,
        FILE_READ_ATTRIBUTES.0 | DELETE.0,
        FILE_SHARE_READ.0,
    )
}

pub(super) fn rename(file: &File, destination: &Path) -> Result<()> {
    rename_with(file, destination, false)
}
pub(super) fn replace(file: &File, destination: &Path) -> Result<()> {
    rename_with(file, destination, true)
}
fn rename_with(file: &File, destination: &Path, replace: bool) -> Result<()> {
    if !destination.is_absolute() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            "Move destination must be absolute",
        ));
    }
    let parents = crate::systems::path_parents::HeldParents::new(destination)?;
    rename_relative(file, parents.directory(), destination, replace)
}

/// `replace` allows an ordinary file under the destination name, read-only or not.
pub(super) fn rename_relative(
    file: &File,
    parent: &File,
    destination: &Path,
    replace: bool,
) -> Result<()> {
    match set_name(file, parent, destination, FILE_RENAME, replace as u32) {
        // exFAT answers that a read-only file already exists.
        Err(error)
            if replace
                && matches!(
                    error.kind(),
                    ErrorKind::PermissionDenied | ErrorKind::AlreadyExists
                ) =>
        {
            replace_readonly(file, parent, destination).unwrap_or(Err(error))
        }
        result => result,
    }
}

/// Takes the place of a file or a link of any kind, never of a folder.
pub(super) fn replace_relative(file: &File, parent: &File, destination: &Path) -> Result<()> {
    match set_name(file, parent, destination, FILE_RENAME_EX, OVER_ALL) {
        Err(error) if unknown_request(&error) => rename_relative(file, parent, destination, true),
        result => result,
    }
}

/// Windows renames over no read-only file without being told to, as Explorer tells it once
/// the user agreed. None when the destination is not one.
fn replace_readonly(file: &File, parent: &File, destination: &Path) -> Option<Result<()>> {
    let open = |access| {
        super::windows_no_reparse::open_entry(
            parent,
            destination.file_name()?,
            access,
            FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0,
        )
        .ok()
    };
    let ordinary = |file: &File| {
        file.metadata()
            .is_ok_and(|it| it.is_file() && !super::platform().file_attributes(&it, "").2)
    };
    let target = open(FILE_READ_ATTRIBUTES.0)?;
    if !ordinary(&target) || !is_readonly(&target).ok()? {
        return None;
    }
    drop(target);
    match set_name(file, parent, destination, FILE_RENAME_EX, OVER_ALL) {
        Err(error) if unknown_request(&error) => {}
        result => return Some(result),
    }
    // FAT, a server or an older Windows: the attribute goes first, unless other names share it.
    let access = FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0;
    let target = open(access)?;
    if !ordinary(&target) || name_count(&target).ok()? > 1 {
        return None;
    }
    set_readonly(&target, false).ok()?;
    // Kept open, it would refuse the rename.
    drop(target);
    let renamed = set_name(file, parent, destination, FILE_RENAME, 1);
    if renamed.is_err() {
        if let Some(target) = open(access) {
            if let Err(error) = set_readonly(&target, true) {
                log::warn!("{} is no longer read-only: {error}", destination.display());
            }
        }
    }
    Some(renamed)
}

/// FileRenameInformation, whose only flag replaces the destination.
const FILE_RENAME: u32 = 10;
/// FileRenameInformationEx, since Windows 10 1709.
const FILE_RENAME_EX: u32 = 65;
/// Replaces the destination, even read-only or held open by a reader that shares deletion.
const OVER_ALL: u32 = 0x1 | 0x2 | 0x40;

/// FileLinkInformation, which takes the same request as a rename.
const FILE_LINK: u32 = 11;

/// Gives the file one more name in `parent`, never in place of another item.
pub(super) fn add_name(file: &File, parent: &File, path: &Path) -> Result<()> {
    let file = super::windows_no_reparse::reopen(
        file,
        FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0,
    )?;
    set_name(&file, parent, path, FILE_LINK, 0).map_err(|error| {
        // ERROR_TOO_MANY_LINKS: NTFS gives a file 1,024 names.
        if unknown_request(&error) || error.raw_os_error() == Some(1142) {
            ErrorKind::Unsupported.into()
        } else {
            error
        }
    })
}

/// Older systems and other file systems (FAT, exFAT, network shares) only know the first
/// form of a request.
fn unknown_request(error: &Error) -> bool {
    matches!(error.raw_os_error(), Some(1 | 50 | 87))
}

fn set_name(file: &File, parent: &File, destination: &Path, class: u32, flags: u32) -> Result<()> {
    let leaf = destination
        .file_name()
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Move destination has no file name"))?;
    let name = super::windows_no_reparse::leaf_name(leaf)?;
    let name_bytes = name
        .len()
        .checked_mul(2)
        .and_then(|size| u32::try_from(size).ok())
        .ok_or_else(|| Error::new(ErrorKind::InvalidInput, "Move destination is too long"))?;
    let offset = std::mem::offset_of!(FILE_RENAME_INFO, FileName);
    let size = std::mem::size_of::<FILE_RENAME_INFO>() + name_bytes as usize;
    let size_u32 = u32::try_from(size)
        .map_err(|_| Error::new(ErrorKind::InvalidInput, "Move destination is too long"))?;
    // Pointer-sized storage provides FILE_RENAME_INFO alignment, including its
    // variable-length UTF-16 tail. The extra terminator remains zero-filled.
    let mut storage = vec![0usize; size.div_ceil(std::mem::size_of::<usize>())];
    unsafe {
        let info = storage.as_mut_ptr().cast::<FILE_RENAME_INFO>();
        (*info).Anonymous.Flags = flags;
        (*info).RootDirectory = HANDLE(parent.as_raw_handle());
        (*info).FileNameLength = name_bytes;
        std::ptr::copy_nonoverlapping(
            name.as_ptr(),
            storage.as_mut_ptr().cast::<u8>().add(offset).cast::<u16>(),
            name.len(),
        );
        // Native FileRenameInformation accepts a retained RootDirectory. The
        // Win32 wrapper rejected that relative form on the tested Windows host.
        // FILE_RENAME_INFO has the same C layout as FILE_RENAME_INFORMATION.
        let mut status = IoStatusBlock {
            status: 0,
            information: 0,
        };
        let result = NtSetInformationFile(
            file.as_raw_handle(),
            &mut status,
            info.cast(),
            size_u32,
            class,
        );
        if result < 0 {
            Err(Error::from_raw_os_error(
                RtlNtStatusToDosError(result) as i32
            ))
        } else {
            Ok(())
        }
    }
}

/// Removes an object by its handle, read-only or not, as Explorer does once the user agreed.
pub(super) fn remove(file: &File) -> Result<()> {
    // POSIX semantics take the name away at once, even while Defender, the
    // indexer or a thumbnailer still holds the object, so its parent can be
    // emptied (NTFS since Windows 10 1607).
    let posix = FILE_DISPOSITION_FLAG_DELETE.0 | FILE_DISPOSITION_FLAG_POSIX_SEMANTICS.0;
    // The names a file has elsewhere keep the attribute they share (Windows 10 1809).
    match dispose(
        file,
        posix | FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE.0,
    ) {
        Err(error) if unknown_request(&error) => {}
        result => return result,
    }
    let plain = || match dispose(file, posix) {
        Err(error) if unknown_request(&error) => dispose_legacy(file),
        result => result,
    };
    match plain() {
        Err(error) if error.kind() == ErrorKind::PermissionDenied => {
            without_readonly(file, &plain).unwrap_or(Err(error))
        }
        result => result,
    }
}

/// Runs `remove` with the read-only attribute of `file` cleared, then puts it back on what
/// stays: the file itself when refused, its other names otherwise. None for a file without
/// that attribute, or whose attributes cannot be written.
fn without_readonly(file: &File, remove: &dyn Fn() -> Result<()>) -> Option<Result<()>> {
    if !is_readonly(file).ok()? {
        return None;
    }
    // The handle that deletes may not write attributes.
    let writer = super::windows_no_reparse::reopen(
        file,
        FILE_READ_ATTRIBUTES.0 | FILE_WRITE_ATTRIBUTES.0,
        FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0 | FILE_SHARE_DELETE.0,
    )
    .ok()?;
    let shared = name_count(&writer).ok()? > 1;
    set_readonly(&writer, false).ok()?;
    let removed = remove();
    if shared || removed.is_err() {
        if let Err(error) = set_readonly(&writer, true) {
            log::warn!("A file that stays is no longer read-only: {error}");
        }
    }
    Some(removed)
}

/// How many names the object has in its volume.
fn name_count(file: &File) -> Result<u32> {
    let mut information = BY_HANDLE_FILE_INFORMATION::default();
    unsafe { GetFileInformationByHandle(HANDLE(file.as_raw_handle()), &mut information) }
        .map_err(io_error)?;
    Ok(information.nNumberOfLinks)
}

fn dispose(file: &File, flags: u32) -> Result<()> {
    let info = FILE_DISPOSITION_INFO_EX {
        Flags: FILE_DISPOSITION_INFO_EX_FLAGS(flags),
    };
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfoEx,
            (&info as *const FILE_DISPOSITION_INFO_EX).cast(),
            std::mem::size_of_val(&info) as u32,
        )
        .map_err(io_error)
    }
}

fn dispose_legacy(file: &File) -> Result<()> {
    let info = FILE_DISPOSITION_INFO { DeleteFile: true };
    unsafe {
        SetFileInformationByHandle(
            HANDLE(file.as_raw_handle()),
            FileDispositionInfo,
            (&info as *const FILE_DISPOSITION_INFO).cast(),
            std::mem::size_of_val(&info) as u32,
        )
        .map_err(io_error)
    }
}

#[cfg(test)]
#[path = "windows_file_moves/tests/disposition.rs"]
mod tests;
