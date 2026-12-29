use super::*;
use rustix::fs::StatVfsMountFlags;

fn mount(fs_type: &str) -> MountEntry {
    MountEntry {
        point: "/target".into(),
        fs_type: fs_type.into(),
        source: "/dev/sdb1".into(),
        read_only: false,
        real_time_device: false,
        device: 7,
        compresses: false,
    }
}

/// Blocks of 4 KiB: all of them, the free ones, and those left to the user.
fn status(all: u64, free: u64, left: u64) -> StatVfs {
    StatVfs {
        f_bsize: 1 << 20,
        f_frsize: 4096,
        f_blocks: all,
        f_bfree: free,
        f_bavail: left,
        f_files: 0,
        f_ffree: 0,
        f_favail: 0,
        f_fsid: 0,
        f_flag: StatVfsMountFlags::empty(),
        f_namemax: 255,
    }
}

fn of(fs_type: &str, status: StatVfs) -> Option<VolumeSpace> {
    told(&mount(fs_type), &status, false, false)
}

#[test]
fn the_room_is_what_is_left_to_the_user() {
    let space = of("ext4", status(1000, 100, 50)).unwrap();
    assert_eq!((space.free, space.volume), (50 * 4096, 7));
    assert!(space.keeps_holes && !space.shares_blocks && !space.compresses);
    let full = of("ext4", status(1000, 50, 0)).unwrap();
    assert_eq!(full.free, 0);
    // The administrator also writes in what ext4 sets aside.
    let privileged = told(&mount("ext4"), &status(1000, 100, 50), false, true);
    assert_eq!(privileged.unwrap().free, 100 * 4096);
}

#[test]
fn filesystems_differ_in_what_a_copy_takes() {
    let space = |fs_type| of(fs_type, status(1000, 100, 100)).unwrap();
    assert!(space("btrfs").shares_blocks && space("btrfs").keeps_holes);
    assert!(!space("vfat").shares_blocks && !space("vfat").keeps_holes);
    // The server may copy by itself.
    assert!(space("cifs").shares_blocks && !space("cifs").keeps_holes);
    let mut compressing = mount("btrfs");
    compressing.compresses = true;
    let status = status(1000, 100, 100);
    assert!(
        told(&compressing, &status, false, false)
            .unwrap()
            .compresses
    );
    assert!(
        told(&mount("ntfs3"), &status, true, false)
            .unwrap()
            .compresses
    );
}

#[test]
fn a_folder_that_ntfs_3g_compresses_is_told_by_its_attributes() {
    // A folder, then the same one marked compressed.
    assert!(!compressing(0x3000_0000_u32.to_ne_bytes()));
    assert!(compressing(0x3000_0800_u32.to_ne_bytes()));
    assert!(!marked(Path::new("/")));
}

#[test]
fn numbers_that_cannot_be_relied_on_are_not_told() {
    assert_eq!(of("ext4", status(0, 0, 0)), None);
    assert_eq!(of("ext4", status(1000, 2000, 2000)), None);
    assert_eq!(of("nfs4", status(1000, 1000, 0)), None);
    assert_eq!(of("fuse.gvfsd-fuse", status(0, 0, 0)), None);
    // Its metadata is full, not its data.
    assert_eq!(of("btrfs", status(1000, 100, 0)), None);
    assert!(of("btrfs", status(1000, 0, 0)).is_some());
}

#[test]
fn only_known_filesystems_are_asked() {
    for fs_type in ["ext4", "btrfs", "exfat", "tmpfs", "cifs", "fuse.sshfs"] {
        assert!(known(fs_type), "{fs_type}");
    }
    for fs_type in ["zfs", "bcachefs", "overlay", "fuse.rclone", "davfs", "proc"] {
        assert!(!known(fs_type), "{fs_type}");
    }
    assert_eq!(space(Path::new("/proc/self")), None);
}

#[test]
fn a_real_folder_tells_its_room_and_a_sparse_file_what_it_takes() {
    let memory = Path::new("/dev/shm");
    if !memory.is_dir() {
        return;
    }
    let found = space(memory).unwrap();
    assert!(found.free > 0 && found.keeps_holes);
    let folder = tempfile::tempdir_in(memory).unwrap();
    let file = folder.path().join("sparse");
    std::fs::File::create(&file)
        .unwrap()
        .set_len(1 << 30)
        .unwrap();
    assert_eq!(occupied(&file), Some(0));
    assert_eq!(space(folder.path()).unwrap().volume, found.volume);
}
