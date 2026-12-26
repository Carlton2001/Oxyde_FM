//! Rename without replacing anything, including on FUSE file systems such as
//! ntfs-3g that refuse `RENAME_NOREPLACE`, and phones whose GVfs only moves files.
use super::linux_gio::{on_phone, phone_names, place};
use rustix::{
    fd::BorrowedFd,
    fs::{AtFlags, RenameFlags},
    io::Errno,
};
use std::{ffi::OsStr, fs::File, io, path::Path};

/// What bears the new name.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) enum Renamed {
    /// The object the caller holds.
    Held,
    /// The file of a phone, which the kernel now takes for another object.
    Another,
}

/// Paths are relative to their parent descriptors, or absolute with `CWD`.
pub(super) fn exclusive(
    from_parent: BorrowedFd<'_>,
    from: &Path,
    parent: BorrowedFd<'_>,
    to: &Path,
) -> io::Result<Renamed> {
    match rustix::fs::renameat_with(from_parent, from, parent, to, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL) => {}
        result => return named(from_parent, from, parent, to, result),
    }
    // The flag is refused: check the name is free, then rename. A name created in
    // between would be replaced, a window this file system gives no way to close.
    match rustix::fs::statat(parent, to, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => {}
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) => return Err(error.into()),
    }
    rustix::fs::renameat(from_parent, from, parent, to)?;
    Ok(Renamed::Held)
}

/// Renames over an existing file.
pub(super) fn replacing(
    from_parent: BorrowedFd<'_>,
    from: &Path,
    parent: BorrowedFd<'_>,
    to: &Path,
) -> io::Result<Renamed> {
    let result = rustix::fs::renameat(from_parent, from, parent, to);
    named(from_parent, from, parent, to, result)
}

/// Gives a phone's file the name its GVfs could not (see `phone_names`), after the `result`
/// of the rename itself. Nothing to do elsewhere.
pub(super) fn named(
    from_parent: BorrowedFd<'_>,
    from: &Path,
    parent: BorrowedFd<'_>,
    to: &Path,
    result: Result<(), Errno>,
) -> io::Result<Renamed> {
    let result = result.map(|()| Renamed::Held).map_err(io::Error::from);
    let unnamed = match &result {
        Ok(_) => true,
        Err(error) => [Errno::IO, Errno::OPNOTSUPP]
            .iter()
            .any(|refusal| error.raw_os_error() == Some(refusal.raw_os_error())),
    };
    let (Some(old), Some(new)) = (from.file_name(), to.file_name()) else {
        return result;
    };
    if !unnamed || old == new {
        return result;
    }
    let Some(folder) = place(parent).filter(|folder| on_phone(folder)) else {
        return result;
    };
    let same_folder = place(from_parent).is_some_and(|other| other == folder);
    // Done in one folder, or refused between two.
    if same_folder == result.is_ok() {
        return result;
    }
    if phone_names::exists(&folder.join(new)) {
        return result;
    }
    if let Err(message) = phone_names::give(&folder.join(old), new) {
        log::warn!("{} not renamed: {message}", folder.join(old).display());
        if result.is_ok() {
            // Moved under its old name: back where the caller knows it.
            rustix::fs::renameat_with(parent, old, from_parent, from, RenameFlags::NOREPLACE)?;
        }
        return result.and(Err(io::Error::other(message)));
    }
    if !same_folder {
        return Ok(Renamed::Held);
    }
    ask_again(parent, old);
    ask_again(parent, new);
    Ok(Renamed::Another)
}

/// Has the kernel ask GVfs about `name`, for which it would otherwise serve for a second what
/// it knew before. Only the creation of a name does so: a link to another file system never
/// comes to exist.
pub(super) fn ask_again(parent: BorrowedFd<'_>, name: &OsStr) {
    let _ = rustix::fs::linkat(rustix::fs::CWD, "/", parent, name, AtFlags::empty());
}

/// `NFS_SUPER_MAGIC`: the client refuses every rename flag.
const NFS: i64 = 0x6969;

/// FUSE servers known to refuse `RENAME_NOREPLACE`: sshfs, and block devices (ntfs-3g,
/// exfat-fuse). Others are only known when a rename fails.
fn refusing_fuse(kind: &str) -> bool {
    kind == "fuseblk" || kind == "fuse.sshfs"
}

/// Whether `RENAME_NOREPLACE` can be expected to work in `directory`.
#[allow(
    clippy::unnecessary_cast,
    reason = "`f_type` is narrower on 32-bit targets"
)]
pub(super) fn exclusive_supported(directory: &File) -> bool {
    use super::linux_file_names::{fuse_type, FUSE};
    match rustix::fs::fstatfs(directory).map(|status| status.f_type as i64) {
        Ok(NFS) => false,
        Ok(FUSE) => !fuse_type(directory).is_some_and(|kind| refusing_fuse(&kind)),
        _ => true,
    }
}

/// Whether a rename between these folders stays on one mount of one file system,
/// so that the kernel accepts it instead of refusing it with `EXDEV`. Btrfs
/// subvolumes share a mount but not a device, bind mounts the reverse.
pub(super) fn same_mount(first: &File, second: &File) -> io::Result<bool> {
    let place = |file: &File| -> io::Result<Option<(u64, u32, u32)>> {
        let status = rustix::fs::statx(
            file,
            "",
            AtFlags::EMPTY_PATH,
            rustix::fs::StatxFlags::MNT_ID,
        )?;
        Ok(
            (status.stx_mask & rustix::fs::StatxFlags::MNT_ID.bits() != 0).then_some((
                status.stx_mnt_id,
                status.stx_dev_major,
                status.stx_dev_minor,
            )),
        )
    };
    Ok(match (place(first)?, place(second)?) {
        (Some(first), Some(second)) => first == second,
        _ => false,
    })
}

#[cfg(test)]
#[path = "linux_rename/tests/rename.rs"]
mod tests;
