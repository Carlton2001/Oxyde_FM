//! Rename without replacing anything, including on FUSE file systems such as
//! ntfs-3g that refuse `RENAME_NOREPLACE`.
use rustix::{
    fd::BorrowedFd,
    fs::{AtFlags, RenameFlags},
    io::Errno,
};
use std::{fs::File, io, path::Path};

/// Paths are relative to their parent descriptors, or absolute with `CWD`.
pub(super) fn exclusive(
    from_parent: BorrowedFd<'_>,
    from: &Path,
    parent: BorrowedFd<'_>,
    to: &Path,
) -> io::Result<()> {
    match rustix::fs::renameat_with(from_parent, from, parent, to, RenameFlags::NOREPLACE) {
        Err(Errno::INVAL) => {}
        result => return result.map_err(io::Error::from),
    }
    // The flag is refused: check the name is free, then rename. A name created in
    // between would be replaced, a window this file system gives no way to close.
    match rustix::fs::statat(parent, to, AtFlags::SYMLINK_NOFOLLOW) {
        Err(Errno::NOENT) => {}
        Ok(_) => return Err(io::ErrorKind::AlreadyExists.into()),
        Err(error) => return Err(error.into()),
    }
    rustix::fs::renameat(from_parent, from, parent, to).map_err(io::Error::from)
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
