//! The room a transfer finds in a folder, on the filesystems where a file takes its size and
//! whose free space can be relied on. The others are not checked: ZFS and bcachefs compress or
//! keep several copies as each folder asks, and most FUSE servers invent their numbers.
use super::mounts::{self, MountEntry};
use super::{disks, VolumeSpace};
use rustix::fs::{AtFlags, StatVfs, StatxAttributes, StatxFlags};
use std::path::{Path, PathBuf};

/// Those that also keep the holes of a copied file (`linux_file_copy::keeps_holes`).
const HOLES: &[&str] = &["ext2", "ext3", "ext4", "f2fs", "tmpfs", "btrfs", "xfs"];
/// Those that write holes in full; `fuseblk` is NTFS or exFAT through FUSE.
const FULL: &[&str] = &[
    "vfat", "msdos", "exfat", "ntfs", "ntfs3", "fuseblk", "hfsplus", "jfs", "udf",
];
/// Those whose files can share their blocks.
const SHARING: &[&str] = &["btrfs", "xfs"];
/// Those a server answers for. It may copy by itself, and tell 0 when it does not know.
const SERVED: &[&str] = &[
    "nfs",
    "nfs4",
    "cifs",
    "smb3",
    "smbfs",
    "fuse.sshfs",
    "fuse.gvfsd-fuse",
];

pub(super) fn space(folder: &Path) -> Option<VolumeSpace> {
    // The mount table first: a server that is not checked is not asked anything.
    let folder = std::fs::canonicalize(folder).ok()?;
    let table = mounts::table();
    let mount = disks::deepest(&folder, &table)?;
    known(&mount.fs_type).then_some(())?;
    let status = rustix::fs::statvfs(&folder).ok()?;
    let compressed = rustix::fs::statx(
        rustix::fs::CWD,
        &folder,
        AtFlags::empty(),
        StatxFlags::empty(),
    )
    .is_ok_and(|status| status.stx_attributes.contains(StatxAttributes::COMPRESSED))
        || (mount.fs_type == "fuseblk" && marked(&folder));
    let privileged = rustix::process::geteuid().is_root();
    told(mount, &status, compressed, privileged)
}

/// Whether ntfs-3g compresses what this folder receives, which only its own attribute tells.
fn marked(folder: &Path) -> bool {
    let mut attributes = [0; 4];
    let read = rustix::fs::getxattr(folder, "system.ntfs_attrib", &mut attributes[..]);
    read == Ok(attributes.len()) && compressing(attributes)
}

/// `FILE_ATTRIBUTE_COMPRESSED`.
fn compressing(attributes: [u8; 4]) -> bool {
    u32::from_ne_bytes(attributes) & 0x800 != 0
}

fn known(fs_type: &str) -> bool {
    [HOLES, FULL, SERVED]
        .iter()
        .any(|known| known.contains(&fs_type))
}

fn told(
    mount: &MountEntry,
    status: &StatVfs,
    compressed: bool,
    privileged: bool,
) -> Option<VolumeSpace> {
    let fs_type = mount.fs_type.as_str();
    let served = SERVED.contains(&fs_type);
    // Btrfs tells 0 once it can no longer grow its metadata, with room left for data.
    let metadata_full = fs_type == "btrfs" && status.f_bavail == 0 && status.f_bfree > 0;
    let untold = status.f_blocks == 0
        || status.f_bfree > status.f_blocks
        || status.f_bavail > status.f_blocks
        || (served && status.f_bavail == 0);
    if untold || metadata_full {
        return None;
    }
    // What ext4 sets aside is for the administrator.
    let blocks = if privileged && !served {
        status.f_bavail.max(status.f_bfree)
    } else {
        status.f_bavail
    };
    Some(VolumeSpace {
        free: blocks.saturating_mul(status.f_frsize),
        volume: mount.device,
        compresses: mount.compresses || compressed,
        shares_blocks: served || SHARING.contains(&fs_type),
        keeps_holes: HOLES.contains(&fs_type),
    })
}

pub(super) fn mounted_at(folder: &Path) -> Option<PathBuf> {
    let folder = std::fs::canonicalize(folder).ok()?;
    let table = mounts::table();
    Some(PathBuf::from(&disks::deepest(&folder, &table)?.point))
}

/// `st_blocks` counts 512 bytes each, whatever the filesystem.
pub(super) fn occupied(path: &Path) -> Option<u64> {
    use std::os::unix::fs::MetadataExt;
    Some(path.symlink_metadata().ok()?.blocks().saturating_mul(512))
}

#[cfg(test)]
#[path = "tests/space.rs"]
mod tests;
