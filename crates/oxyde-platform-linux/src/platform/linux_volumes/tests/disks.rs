use super::*;
use std::os::unix::fs::symlink;

fn entry(point: &str, fs_type: &str, source: &str) -> MountEntry {
    MountEntry {
        point: point.into(),
        fs_type: fs_type.into(),
        source: source.into(),
        read_only: false,
        real_time_device: false,
        device: 0,
        compresses: false,
    }
}

/// A fake sysfs: an NVMe SSD with two partitions, a rotating disk, and a LUKS volume on it.
fn sysfs() -> tempfile::TempDir {
    let sys = tempfile::tempdir().unwrap();
    let devices = sys.path().join("devices");
    let disk = |name: &str, dev: &str, rotational: &str| {
        let path = devices.join(name);
        std::fs::create_dir_all(path.join("queue")).unwrap();
        std::fs::write(path.join("dev"), format!("{dev}\n")).unwrap();
        std::fs::write(path.join("queue/rotational"), format!("{rotational}\n")).unwrap();
        path
    };
    let partition = |disk: &Path, name: &str| {
        let path = disk.join(name);
        std::fs::create_dir_all(path.join("slaves")).unwrap();
        std::fs::write(path.join("partition"), "1\n").unwrap();
        path
    };
    let nvme = disk("nvme1n1", "259:0", "0");
    let hdd = disk("sda", "8:0", "1");
    let luks = disk("dm-0", "253:0", "1");
    std::fs::create_dir_all(luks.join("slaves")).unwrap();
    let block = sys.path().join("dev/block");
    std::fs::create_dir_all(&block).unwrap();
    symlink(partition(&nvme, "nvme1n1p5"), block.join("259:5")).unwrap();
    symlink(partition(&nvme, "nvme1n1p7"), block.join("259:7")).unwrap();
    let sda1 = partition(&hdd, "sda1");
    symlink(&sda1, block.join("8:1")).unwrap();
    symlink(&sda1, luks.join("slaves/sda1")).unwrap();
    symlink(&luks, block.join("253:0")).unwrap();
    sys
}

fn device(source: &str) -> Option<(u32, u32)> {
    match source {
        "/dev/nvme1n1p7" => Some((259, 7)),
        "/dev/nvme1n1p5" => Some((259, 5)),
        "/dev/sda1" => Some((8, 1)),
        "/dev/mapper/luks" => Some((253, 0)),
        _ => None,
    }
}

#[test]
fn paths_resolve_to_their_whole_disk_through_partitions_and_device_mapper() {
    let sys = sysfs();
    let entries = [
        entry("/", "btrfs", "/dev/nvme1n1p7"),
        entry("/run/media/user/Data", "fuseblk", "/dev/nvme1n1p5"),
        entry("/run/media/user/Backup", "ext4", "/dev/sda1"),
        entry("/home/user/Vault", "ext4", "/dev/mapper/luks"),
        entry("/tmp", "tmpfs", "tmpfs"),
    ];
    let disk = |path: &str| resolve(Path::new(path), &entries, sys.path(), &device);
    let nvme = Disk {
        id: (259 << 20) + 1,
        ssd: true,
        // This tree does not say what the disk is plugged into.
        internal_ssd: false,
    };
    assert_eq!(disk("/home/user/file"), nvme);
    assert_eq!(disk("/run/media/user/Data/photo.jpg"), nvme);
    assert_eq!(
        disk("/run/media/user/Backup/a"),
        Disk {
            id: (8 << 20) + 1,
            ..Disk::default()
        }
    );
    assert_eq!(disk("/home/user/Vault/a"), disk("/run/media/user/Backup"));
    assert_eq!(disk("/tmp/file"), Disk::default());
    // Mount points match whole components only.
    assert_eq!(disk("/run/media/user/DataOld"), nvme);
}

#[test]
fn network_shares_are_paced_per_host() {
    let sys = sysfs();
    let entries = [
        entry("/", "btrfs", "/dev/nvme1n1p7"),
        entry("/mnt/music", "cifs", "//nas/music"),
        entry("/mnt/video", "nfs4", "nas:/export/video"),
        entry("/mnt/remote", "fuse.sshfs", "user@server:/home/user"),
    ];
    let disk = |path: &str| resolve(Path::new(path), &entries, sys.path(), &device);
    assert_eq!(disk("/mnt/music/a").id, disk("/mnt/video/b").id);
    assert_ne!(disk("/mnt/music/a").id, disk("/mnt/remote/c").id);
    assert!(disk("/mnt/remote/c").id & (1 << 63) != 0 && !disk("/mnt/music/a").ssd);
}

const NVME: &str = "pci0000:00/0000:00:1d.0/0000:03:00.0/nvme/nvme0/nvme0n1";
const SATA: &str = "pci0000:00/0000:00:17.0/ata1/host0/target0:0:0/0:0:0:0/block/sda";
const USB: &str = "pci0000:00/0000:00:14.0/usb2/2-1/2-1:1.0/host6/target6:0:0/6:0:0:0/block/sdb";

/// Fake devices, numbered in the order they are added.
struct Devices {
    sys: tempfile::TempDir,
    count: u32,
}

impl Devices {
    fn new() -> Self {
        let sys = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(sys.path().join("dev/block")).unwrap();
        Self { sys, count: 0 }
    }

    /// Adds a disk, or a volume over other devices, and returns its minor number.
    fn add(&mut self, path: &str, rotational: &str, below: &[u32]) -> u32 {
        let minor = self.count;
        self.count += 1;
        let device = self.path(path);
        std::fs::create_dir_all(device.join("queue")).unwrap();
        std::fs::create_dir_all(device.join("slaves")).unwrap();
        std::fs::write(device.join("dev"), format!("7:{minor}\n")).unwrap();
        std::fs::write(device.join("removable"), "0\n").unwrap();
        std::fs::write(device.join("queue/rotational"), format!("{rotational}\n")).unwrap();
        for below in below {
            symlink(self.number(*below), device.join(format!("slaves/{below}"))).unwrap();
        }
        symlink(&device, self.number(minor)).unwrap();
        minor
    }

    fn partition(&mut self, disk: &str, name: &str) -> u32 {
        let minor = self.count;
        self.count += 1;
        let device = self.path(disk).join(name);
        std::fs::create_dir_all(&device).unwrap();
        std::fs::write(device.join("partition"), "1\n").unwrap();
        symlink(&device, self.number(minor)).unwrap();
        minor
    }

    fn btrfs(&self, name: &str, members: &[u32]) {
        let devices = self.sys.path().join("fs/btrfs").join(name).join("devices");
        std::fs::create_dir_all(&devices).unwrap();
        for member in members {
            symlink(self.number(*member), devices.join(member.to_string())).unwrap();
        }
    }

    fn path(&self, path: &str) -> PathBuf {
        self.sys.path().join("devices").join(path)
    }

    fn number(&self, minor: u32) -> PathBuf {
        self.sys.path().join(format!("dev/block/7:{minor}"))
    }

    fn internal(&self, fs_type: &str, minor: u32) -> bool {
        self.internal_mount(entry("/", fs_type, "/dev/any"), minor)
    }

    fn internal_mount(&self, mount: MountEntry, minor: u32) -> bool {
        let entries = [mount];
        let sys = std::fs::canonicalize(self.sys.path()).unwrap();
        resolve(Path::new("/a"), &entries, &sys, &|_| Some((7, minor))).internal_ssd
    }
}

#[test]
fn only_known_internal_buses_make_an_internal_ssd() {
    let mut devices = Devices::new();
    let nvme = devices.add(NVME, "0", &[]);
    let nvme_partition = devices.partition(NVME, "nvme0n1p2");
    let sata = devices.add(SATA, "0", &[]);
    assert!(devices.internal("ext4", nvme));
    assert!(devices.internal("ext4", nvme_partition));
    assert!(devices.internal("ext4", sata));
    for path in [
        USB,
        "pci0000:00/0000:00:1a.0/mmc_host/mmc0/mmc0:0001/block/mmcblk0",
        "pci0000:00/0000:00:05.0/virtio1/block/vda",
        "platform/host3/session1/target3:0:0/3:0:0:0/block/sdc",
        "virtual/nvme-fabrics/ctl/nvme1/nvme1n1",
        "virtual/block/loop0",
    ] {
        let minor = devices.add(path, "0", &[]);
        assert!(!devices.internal("ext4", minor), "{path}");
    }
    let hard_disk = devices.add(&SATA.replace("ata1", "ata2"), "1", &[]);
    assert!(!devices.internal("ext4", hard_disk));
}

#[test]
fn removable_or_unreadable_disks_are_not_internal() {
    let mut devices = Devices::new();
    let thunderbolt = devices.add(NVME, "0", &[]);
    std::fs::write(
        devices.path("pci0000:00/0000:00:1d.0/0000:03:00.0/removable"),
        "removable\n",
    )
    .unwrap();
    assert!(!devices.internal("ext4", thunderbolt));
    let hot_plugged = devices.add(SATA, "0", &[]);
    std::fs::write(devices.path(SATA).join("removable"), "1\n").unwrap();
    assert!(!devices.internal("ext4", hot_plugged));
    std::fs::remove_file(devices.path(SATA).join("removable")).unwrap();
    assert!(!devices.internal("ext4", hot_plugged));
}

#[test]
fn a_volume_on_several_disks_is_internal_only_when_all_are() {
    let mut devices = Devices::new();
    let nvme = devices.add(NVME, "0", &[]);
    let nvme_partition = devices.partition(NVME, "nvme0n1p1");
    let sata = devices.add(SATA, "0", &[]);
    let usb = devices.add(USB, "0", &[]);
    let raid = devices.add("virtual/block/md0", "0", &[nvme, sata]);
    let luks = devices.add("virtual/block/dm-0", "0", &[raid]);
    let mixed = devices.add("virtual/block/dm-1", "0", &[nvme, usb]);
    assert!(devices.internal("ext4", raid));
    assert!(devices.internal("ext4", luks));
    assert!(!devices.internal("ext4", mixed));
    // The mount table names one device of a Btrfs filesystem.
    assert!(!devices.internal("btrfs", nvme));
    devices.btrfs("features", &[]);
    devices.btrfs("one", &[nvme_partition, sata]);
    devices.btrfs("two", &[nvme, usb]);
    assert!(devices.internal("btrfs", nvme_partition));
    assert!(!devices.internal("btrfs", nvme));
}

#[test]
fn a_filesystem_that_may_span_unnamed_devices_is_not_internal() {
    let mut devices = Devices::new();
    let nvme = devices.add(NVME, "0", &[]);
    assert!(devices.internal("xfs", nvme));
    for fs_type in ["f2fs", "bcachefs"] {
        assert!(!devices.internal(fs_type, nvme), "{fs_type}");
    }
    let real_time = MountEntry {
        real_time_device: true,
        ..entry("/", "xfs", "/dev/any")
    };
    assert!(!devices.internal_mount(real_time, nvme));
}

#[test]
fn a_volume_knows_the_numbers_of_the_disks_under_it() {
    let sys = sysfs();
    let number = rustix::fs::makedev;
    let below = |device| disks_below(sys.path(), device);
    assert_eq!(below(number(253, 0)), Some(vec![number(8, 0)]));
    assert_eq!(below(number(259, 7)), Some(vec![number(259, 0)]));
    assert_eq!(below(number(1, 1)), None);
}

#[test]
fn only_a_disk_the_kernel_no_longer_knows_is_unplugged() {
    let sys = tempfile::tempdir().unwrap();
    let there = |source: &str| {
        let entries = [entry("/", "btrfs", source)];
        listed(Path::new("/a"), (0, 40), sys.path(), &entries)
    };
    // Nothing tells which disks there are.
    assert!(there("/dev/oxyde-gone1"));
    std::fs::create_dir_all(sys.path().join("class/block/oxyde-hidden1")).unwrap();
    assert!(!there("/dev/oxyde-gone1"));
    // Known to the kernel, without a node in a container.
    assert!(there("/dev/oxyde-hidden1"));
    assert!(there("/dev/root"));
    assert!(there("/dev/mapper/oxyde-luks"));
    assert!(there("server:/export"));
}
