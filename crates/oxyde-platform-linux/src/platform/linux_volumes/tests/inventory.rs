use super::*;

fn drive(removable: bool, optical: bool, usb: bool) -> Drive {
    Drive {
        object: String::new(),
        removable,
        optical,
        usb,
        ejectable: removable,
        can_power_off: usb,
        model: String::new(),
        rotation_rate: if usb { -1 } else { 0 },
    }
}

fn internal() -> Drive {
    drive(false, false, false)
}

fn usb_key() -> Drive {
    drive(true, false, true)
}

fn block(
    device: &str,
    label: &str,
    hint_ignore: bool,
    mounts: Option<&[&str]>,
    drive: Drive,
) -> Block {
    Block {
        object: format!(
            "/org/freedesktop/UDisks2/block_devices/{}",
            device.trim_start_matches("/dev/")
        ),
        device: device.into(),
        label: label.into(),
        uuid: String::new(),
        id_type: String::new(),
        id_version: String::new(),
        id_usage: "filesystem".into(),
        size: 0,
        partitioned: false,
        fstab: None,
        hint_ignore,
        mount_points: mounts.map(|points| points.iter().map(|point| point.to_string()).collect()),
        loop_backing: None,
        number: 0,
        encrypted: false,
        unlocked_from: None,
        disks_below: Vec::new(),
        partition_of: None,
        drive: Some(drive),
    }
}

fn session() -> Session {
    Session {
        home: "/home/user".into(),
        user: "user".into(),
    }
}

/// A Fedora machine with a Windows disk and a live USB key, as UDisks2 reports it.
fn machine() -> Vec<Block> {
    vec![
        block("/dev/nvme0n1p1", "BigSpace", false, Some(&[]), internal()),
        block("/dev/nvme1n1p1", "", true, Some(&["/boot/efi"]), internal()),
        block("/dev/nvme1n1p4", "", true, Some(&[]), internal()),
        block(
            "/dev/nvme1n1p5",
            "Data",
            false,
            Some(&["/run/media/user/Data"]),
            internal(),
        ),
        block(
            "/dev/nvme1n1p6",
            "boot",
            false,
            Some(&["/boot"]),
            internal(),
        ),
        block("/dev/nvme1n1p7", "fedora", false, Some(&["/"]), internal()),
        block("/dev/sda", "Fedora-Live", false, None, usb_key()),
        block(
            "/dev/sda1",
            "Fedora-Live",
            false,
            Some(&["/run/media/user/Fedora-Live"]),
            usb_key(),
        ),
        block("/dev/sda2", "BOOT", true, Some(&[]), usb_key()),
    ]
}

#[test]
fn mounted_volumes_follow_nautilus() {
    let drives = mounted(&machine(), &session());
    let shown: Vec<_> = drives
        .iter()
        .map(|drive| {
            (
                drive.path.as_str(),
                drive.label.as_str(),
                drive.drive_type.as_str(),
            )
        })
        .collect();
    assert_eq!(
        shown,
        [
            ("/", "Root", "fixed"),
            ("/run/media/user/Data", "Data", "fixed"),
            ("/run/media/user/Fedora-Live", "Fedora-Live", "removable"),
        ]
    );
    assert!(drives[2].is_usb());
}

#[test]
fn only_mounts_the_user_owns_are_shown() {
    let session = session();
    for point in [
        "/",
        "/media/disk",
        "/run/media/user/Key",
        "/home/user/mnt/sshfs",
    ] {
        assert!(session.shows(point), "{point}");
    }
    for point in [
        "/boot",
        "/mnt/data",
        "/run/media/other/Key",
        "/run/media/user/",
        "/home/user/.cache/mount",
        "/home/username/disk",
        "/media/.hidden",
    ] {
        assert!(!session.shows(point), "{point}");
    }
}

#[test]
fn root_stays_first_even_when_udisks2_does_not_know_it() {
    let blocks = vec![block(
        "/dev/sdb1",
        "",
        false,
        Some(&["/run/media/user/4A2B"]),
        usb_key(),
    )];
    let drives = mounted(&blocks, &session());
    assert_eq!(drives[0].path, "/");
    assert_eq!(drives[0].label, "Root");
    // Unlabeled: the interface names it by its size.
    assert_eq!(drives[1].label, "");
}

#[test]
fn optical_media_are_cd_drives() {
    let disc = drive(true, true, false);
    let blocks = vec![block(
        "/dev/sr0",
        "DVD",
        false,
        Some(&["/run/media/user/DVD"]),
        disc,
    )];
    assert_eq!(mounted(&blocks, &session())[1].drive_type, "cdrom");
}

#[test]
fn volumes_name_their_file_system_as_file_managers_do() {
    let mut data = block(
        "/dev/nvme1n1p5",
        "Data",
        false,
        Some(&["/run/media/user/Data"]),
        internal(),
    );
    data.id_type = "ntfs".into();
    assert_eq!(
        mounted(&[data], &session())[1].file_system.as_deref(),
        Some("NTFS")
    );
    for (kind, version, name) in [
        ("vfat", "FAT32", Some("FAT32")),
        ("vfat", "", Some("FAT")),
        ("exfat", "1.0", Some("exFAT")),
        ("ext4", "1.0", Some("ext4")),
        ("btrfs", "1", Some("Btrfs")),
        ("iso9660", "Joliet Extension", Some("ISO 9660")),
        ("fuseblk", "", None),
        ("fuse.sshfs", "", None),
        ("", "", None),
    ] {
        assert_eq!(file_system(kind, version).as_deref(), name, "{kind}");
    }
}

#[test]
fn unmounted_filesystems_follow_the_gvfs_volume_monitor() {
    let mut blocks = machine();
    // The live key's whole disk carries a hybrid ISO filesystem beside its partitions.
    blocks[6].mount_points = Some(Vec::new());
    blocks[6].partitioned = true;
    let mut windows = block("/dev/nvme1n1p3", "", false, Some(&[]), internal());
    windows.id_type = "ntfs".into();
    windows.size = 523_170_217_984;
    let mut swap = block("/dev/nvme1n1p8", "", false, None, internal());
    swap.id_usage = "other".into();
    let mut hidden = block("/dev/nvme1n1p9", "srv", false, Some(&[]), internal());
    hidden.fstab = Some(("/srv".into(), "defaults".into()));
    let mut shown = block("/dev/nvme1n1p10", "Archive", false, Some(&[]), usb_key());
    shown.fstab = Some(("/srv/archive".into(), "noauto,x-gvfs-show".into()));
    blocks.extend([windows, swap, hidden, shown]);
    let volumes = unmounted(&blocks, &session());
    let listed: Vec<_> = volumes
        .iter()
        .map(|volume| (volume.label.as_str(), volume.removable))
        .collect();
    assert_eq!(
        listed,
        [("BigSpace", false), ("", false), ("Archive", true)]
    );
    assert_eq!(
        volumes[1].id,
        "/org/freedesktop/UDisks2/block_devices/nvme1n1p3"
    );
    assert_eq!(
        (volumes[1].size, volumes[1].file_system.as_deref()),
        (523_170_217_984, Some("NTFS"))
    );
}

#[test]
fn drives_list_internal_then_removable_volumes_by_name() {
    let blocks = vec![
        block(
            "/dev/sda1",
            "Key",
            false,
            Some(&["/run/media/user/Key"]),
            usb_key(),
        ),
        block(
            "/dev/nvme1n1p5",
            "Data",
            false,
            Some(&["/run/media/user/Data"]),
            internal(),
        ),
        block("/dev/nvme1n1p7", "fedora", false, Some(&["/"]), internal()),
        block(
            "/dev/nvme0n1p1",
            "BigSpace",
            false,
            Some(&["/run/media/user/BigSpace"]),
            internal(),
        ),
        block(
            "/dev/sdb1",
            "Archive",
            false,
            Some(&["/run/media/user/Archive"]),
            usb_key(),
        ),
    ];
    let labels: Vec<_> = mounted(&blocks, &session())
        .into_iter()
        .map(|drive| drive.label)
        .collect();
    assert_eq!(labels, ["Root", "BigSpace", "Data", "Archive", "Key"]);
}

#[test]
fn unlabeled_volumes_keep_no_name_and_follow_named_ones() {
    let mut windows = block(
        "/dev/nvme1n1p3",
        "",
        false,
        Some(&["/run/media/user/4E723CC1723CAF97"]),
        internal(),
    );
    windows.size = 523_170_217_984;
    let blocks = vec![
        windows,
        block(
            "/dev/nvme1n1p5",
            "Data",
            false,
            Some(&["/run/media/user/Data"]),
            internal(),
        ),
    ];
    let drives = mounted(&blocks, &session());
    let named: Vec<_> = drives
        .iter()
        .map(|drive| (drive.label.as_str(), drive.volume_bytes))
        .collect();
    assert_eq!(named, [("Root", 0), ("Data", 0), ("", 523_170_217_984)]);
}

#[test]
fn fstab_mounts_outside_the_user_places_follow_their_gvfs_options() {
    let mut shown = block(
        "/dev/sdb1",
        "Games",
        false,
        Some(&["/mnt/games"]),
        internal(),
    );
    shown.fstab = Some((
        "/mnt/games/".into(),
        "nofail,x-gvfs-show,x-gvfs-name=Jeux".into(),
    ));
    let mut plain = block(
        "/dev/sdb2",
        "Backup",
        false,
        Some(&["/mnt/backup"]),
        internal(),
    );
    plain.fstab = Some(("/mnt/backup".into(), "defaults".into()));
    let mut hidden = block(
        "/dev/sdb3",
        "Media",
        false,
        Some(&["/media/library"]),
        internal(),
    );
    hidden.fstab = Some(("/media/library".into(), "x-gvfs-hide".into()));
    // Mounted elsewhere than its fstab entry, the filesystem follows its mount point.
    let mut moved = block(
        "/dev/sdb4",
        "Moved",
        false,
        Some(&["/mnt/moved"]),
        internal(),
    );
    moved.fstab = Some(("/mnt/elsewhere".into(), "x-gvfs-show".into()));
    let mut both = block("/dev/sdb5", "Both", false, Some(&["/srv/both"]), internal());
    both.fstab = Some(("/srv/both".into(), "x-gvfs-hide,x-gvfs-show".into()));
    let paths: Vec<_> = mounted(&[shown, plain, hidden, moved, both], &session())
        .into_iter()
        .map(|drive| drive.path)
        .collect();
    assert_eq!(paths, ["/", "/srv/both", "/mnt/games"]);
}

#[test]
fn volumes_carry_their_filesystem_uuid_mounted_or_not() {
    let mut windows = block(
        "/dev/nvme1n1p3",
        "",
        false,
        Some(&["/run/media/user/4E723CC1723CAF97"]),
        internal(),
    );
    windows.uuid = "4E723CC1723CAF97".into();
    let mut games = block("/dev/nvme0n1p1", "Games", false, Some(&[]), internal());
    games.uuid = "BAA0D10BA0D0CECF".into();
    let blank = block("/dev/sda1", "Key", false, Some(&[]), usb_key());
    let blocks = vec![windows, games, blank];

    let mounted = mounted(&blocks, &session());
    let windows = mounted.iter().find(|drive| drive.label.is_empty()).unwrap();
    assert_eq!(windows.volume_id.as_deref(), Some("4E723CC1723CAF97"));
    let ids: Vec<_> = unmounted(&blocks, &session())
        .into_iter()
        .map(|volume| (volume.label, volume.volume_id))
        .collect();
    assert_eq!(
        ids,
        [
            ("Games".to_string(), Some("BAA0D10BA0D0CECF".to_string())),
            ("Key".to_string(), None),
        ]
    );
}

#[test]
fn volumes_name_their_disk_device_and_media_as_windows_does() {
    let mut disk = block("/dev/nvme1n1", "", false, None, internal());
    disk.partitioned = true;
    disk.drive.as_mut().unwrap().model = "Corsair MP600 CORE XT".into();
    let mut windows = block(
        "/dev/nvme1n1p3",
        "Windows",
        false,
        Some(&["/run/media/user/Windows"]),
        disk.drive.clone().unwrap(),
    );
    windows.partition_of = Some(disk.object.clone());
    let key = block(
        "/dev/sda",
        "Key",
        false,
        Some(&["/run/media/user/Key"]),
        usb_key(),
    );
    let mut spinning = internal();
    spinning.rotation_rate = 7200;
    // A filesystem filling its disk is its own disk.
    let old = block(
        "/dev/sdb1",
        "Old",
        false,
        Some(&["/run/media/user/Old"]),
        spinning,
    );
    let blocks = vec![disk, windows, key, old];

    let drives = mounted(&blocks, &session());
    let described: Vec<_> = drives[1..]
        .iter()
        .map(|drive| {
            (
                drive.label.as_str(),
                drive.device.as_deref(),
                drive.physical_id.as_deref(),
                drive.media_type.as_deref(),
                drive.disk_model.as_deref(),
            )
        })
        .collect();
    assert_eq!(
        described,
        [
            (
                "Old",
                Some("/dev/sdb1"),
                Some("/dev/sdb1"),
                Some("HDD"),
                None
            ),
            (
                "Windows",
                Some("/dev/nvme1n1p3"),
                Some("/dev/nvme1n1"),
                Some("SSD"),
                Some("Corsair MP600 CORE XT")
            ),
            ("Key", Some("/dev/sda"), Some("/dev/sda"), Some("USB"), None),
        ]
    );
}

#[test]
fn unmounted_volumes_describe_their_device_and_disk_for_their_properties() {
    let mut disk = block("/dev/nvme1n1", "", false, None, internal());
    disk.partitioned = true;
    disk.drive.as_mut().unwrap().model = "Corsair MP600 CORE XT".into();
    let mut data = block(
        "/dev/nvme1n1p4",
        "Data",
        false,
        Some(&[]),
        disk.drive.clone().unwrap(),
    );
    data.partition_of = Some(disk.object.clone());
    data.size = 500_000_000_000;
    data.id_type = "ext4".into();
    let key = block("/dev/sda1", "Key", false, Some(&[]), usb_key());
    let blocks = vec![disk, data, key];

    let volumes = unmounted(&blocks, &session());
    let data = volumes[0].as_drive();
    assert_eq!(
        (
            data.path.as_str(),
            data.drive_type.as_str(),
            data.device.as_deref(),
            data.physical_id.as_deref(),
            data.disk_model.as_deref(),
            data.media_type.as_deref(),
            data.file_system.as_deref(),
            data.volume_bytes,
        ),
        (
            "",
            "fixed",
            Some("/dev/nvme1n1p4"),
            Some("/dev/nvme1n1"),
            Some("Corsair MP600 CORE XT"),
            Some("SSD"),
            Some("ext4"),
            500_000_000_000,
        )
    );
    let key = volumes[1].as_drive();
    assert_eq!(
        (key.drive_type.as_str(), key.media_type.as_deref()),
        ("removable", Some("USB"))
    );
}

/// A USB disk with an encrypted partition, and an internal hard disk with an LVM volume in
/// another; `unlocked` once their passwords are given.
fn encrypted_machine(unlocked: bool, mounts: &[&str]) -> Vec<Block> {
    let mut hard_disk = internal();
    hard_disk.rotation_rate = 7200;
    hard_disk.model = "WDC WD40EFRX".into();
    let mut key = usb_key();
    key.model = "Kingston DataTraveler".into();
    let mut blocks = vec![
        block("/dev/sda", "", false, None, hard_disk),
        block("/dev/sdb", "", false, None, key),
    ];
    for (index, disk) in [(0, "sda"), (1, "sdb")] {
        blocks[index].partitioned = true;
        let mut partition = block(
            &format!("/dev/{disk}1"),
            "",
            false,
            None,
            blocks[index].drive.clone().unwrap(),
        );
        partition.encrypted = true;
        partition.id_usage = "crypto".into();
        partition.id_type = "crypto_LUKS".into();
        partition.uuid = format!("{disk}-header");
        partition.partition_of = Some(blocks[index].object.clone());
        blocks.push(partition);
    }
    if unlocked {
        let mut physical = block("/dev/mapper/luks-sda1", "", false, None, internal());
        physical.id_usage = "raid".into();
        physical.unlocked_from = Some(blocks[2].object.clone());
        let mut films = block(
            "/dev/mapper/films",
            "Films",
            false,
            Some(mounts),
            internal(),
        );
        films.drive = None;
        films.disks_below = vec![blocks[0].object.clone()];
        let mut vault = block(
            "/dev/mapper/luks-sdb1",
            "Vault",
            false,
            Some(&[]),
            usb_key(),
        );
        vault.drive = blocks[1].drive.clone();
        vault.unlocked_from = Some(blocks[3].object.clone());
        vault.id_type = "ext4".into();
        blocks.extend([physical, films, vault]);
    }
    blocks
}

#[test]
fn an_unlocked_volume_takes_the_place_of_its_encrypted_block() {
    let listed = |blocks: &[Block]| -> Vec<_> {
        unmounted(blocks, &session())
            .into_iter()
            .map(|volume| (volume.label, volume.locked, volume.file_system))
            .collect()
    };
    let luks = || (String::new(), true, Some("LUKS".to_string()));
    let locked = encrypted_machine(false, &[]);
    assert_eq!(listed(&locked), [luks(), luks()]);
    let drive = unmounted(&locked, &session())[1].as_drive();
    assert!(drive.locked && drive.is_usb());
    // The unlocked partition of the hard disk only holds the LVM volume.
    assert_eq!(
        listed(&encrypted_machine(true, &[])),
        [
            ("Films".into(), false, None),
            ("Vault".into(), false, Some("ext4".into())),
        ]
    );
    let mut hidden = encrypted_machine(false, &[]);
    hidden[2].hint_ignore = true;
    assert_eq!(listed(&hidden), [luks()]);
}

#[test]
fn encrypted_and_lvm_volumes_tell_the_disk_under_them() {
    let blocks = encrypted_machine(true, &["/run/media/user/Films"]);
    let films = &mounted(&blocks, &session())[1];
    assert_eq!(
        (
            films.media_type.as_deref(),
            films.physical_id.as_deref(),
            films.disk_model.as_deref(),
            films.drive_type.as_str(),
        ),
        (Some("HDD"), Some("/dev/sda"), Some("WDC WD40EFRX"), "fixed")
    );
    let vault = &unmounted(&blocks, &session())[0];
    assert_eq!(
        (
            vault.media_type.as_deref(),
            vault.physical_id.as_deref(),
            vault.disk_model.as_deref(),
            vault.removable,
        ),
        (
            Some("USB"),
            Some("/dev/sdb"),
            Some("Kingston DataTraveler"),
            true
        )
    );
    // Over two disks, the kind they share is told, and no disk is named.
    let mut raid = encrypted_machine(true, &["/run/media/user/Films"]);
    let (first, second) = (raid[0].object.clone(), raid[1].object.clone());
    raid[5].disks_below = vec![first.clone(), second];
    assert_eq!(mounted(&raid, &session())[1].media_type, None);
    raid[5].disks_below = vec![first.clone(), first];
    let films = &mounted(&raid, &session())[1];
    assert_eq!(
        (films.media_type.as_deref(), films.physical_id.as_deref()),
        (Some("HDD"), None)
    );
}
