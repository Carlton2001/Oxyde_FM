//! Folders whose permissions refuse the user's writes, as Nautilus greys its write
//! actions: Windows checks the process token, so an Oxyde run without elevation is refused
//! what an administrator's filtered token cannot do (System Volume Information, Windows,
//! Program Files), ACLs and write-protected media included.
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;
use windows::Win32::Foundation::{ERROR_ACCESS_DENIED, ERROR_WRITE_PROTECT};
use windows::Win32::Storage::FileSystem::{
    FILE_ACCESS_RIGHTS, FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY, FILE_ATTRIBUTE_REPARSE_POINT,
    FILE_FLAG_BACKUP_SEMANTICS, FILE_SHARE_DELETE, FILE_SHARE_READ, FILE_SHARE_WRITE,
};

/// Nothing can be added, neither a file nor a folder: `C:\`, where users may only create
/// folders, stays writable. A path Windows cannot judge (shell folder, vanished folder,
/// empty drive) is left writable.
pub(super) fn denies_writes(path: &Path) -> bool {
    path.is_absolute()
        && [FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY]
            .into_iter()
            .all(|access| refused(path, access))
}

/// Whether a file or a folder can be added: any failure, an unanswered share's
/// included, refuses.
fn accepts_writes(path: &Path) -> bool {
    [FILE_ADD_FILE, FILE_ADD_SUBDIRECTORY]
        .into_iter()
        .any(|access| open_for(path, access).is_ok())
}

/// Opening the folder for `access` alone asks Windows' access check, and keeps no handle.
fn refused(path: &Path, access: FILE_ACCESS_RIGHTS) -> bool {
    open_for(path, access).is_err_and(|error| {
        error.raw_os_error().is_some_and(|code| {
            [ERROR_ACCESS_DENIED.0, ERROR_WRITE_PROTECT.0].contains(&(code as u32))
        })
    })
}

fn open_for(path: &Path, access: FILE_ACCESS_RIGHTS) -> std::io::Result<std::fs::File> {
    std::fs::OpenOptions::new()
        .access_mode(access.0)
        .share_mode((FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE).0)
        .custom_flags(FILE_FLAG_BACKUP_SEMANTICS.0)
        .open(path)
}

/// The listed subfolders that refuse writes. A share's folders are not asked: each
/// question would cost a round trip, and one that no longer answers would hold the
/// others. Nor is a link to a share, which the question would follow. A server's shares
/// are, as nothing else tells whether one takes a paste; one that does not answer is
/// refused.
pub(super) fn denied_subfolders(folder: &Path, subfolders: Vec<String>) -> Vec<String> {
    if crate::commands::io::is_network_server(&folder.to_string_lossy()) {
        return subfolders
            .into_iter()
            .filter(|share| !accepts_writes(Path::new(share)))
            .collect();
    }
    if super::hardware::is_network_path(folder) {
        return Vec::new();
    }
    subfolders
        .into_iter()
        .filter(|path| {
            let path = Path::new(path);
            !links_to_share(path) && denies_writes(path)
        })
        .collect()
}

/// A junction or symbolic link whose target lies on another computer or a mapped drive.
fn links_to_share(path: &Path) -> bool {
    std::fs::symlink_metadata(path)
        .is_ok_and(|metadata| metadata.file_attributes() & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0)
        && std::fs::read_link(path).is_ok_and(|target| super::hardware::is_network_path(&target))
}

#[cfg(test)]
#[path = "windows_write_access/tests/access.rs"]
mod tests;
