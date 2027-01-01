use super::*;
use crate::platform::linux_volumes::udisks::Drive;

fn drive(object: &str, optical: bool, ejectable: bool, can_power_off: bool) -> Drive {
    Drive {
        object: object.into(),
        removable: true,
        optical,
        usb: !optical,
        ejectable,
        can_power_off,
        model: String::new(),
        rotation_rate: -1,
    }
}

fn block(object: &str, mounts: Option<&[&str]>, drive: Option<Drive>) -> Block {
    Block {
        object: object.into(),
        device: String::new(),
        label: String::new(),
        uuid: String::new(),
        id_type: String::new(),
        id_version: String::new(),
        id_usage: "filesystem".into(),
        size: 0,
        partitioned: false,
        fstab: None,
        hint_ignore: false,
        mount_points: mounts.map(|points| points.iter().map(|point| point.to_string()).collect()),
        loop_backing: None,
        number: 0,
        encrypted: false,
        unlocked_from: None,
        disks_below: Vec::new(),
        partition_of: None,
        drive,
    }
}

#[test]
fn ejecting_a_key_unmounts_all_its_partitions_then_powers_it_off() {
    let key = drive("/drives/key", false, true, true);
    let blocks = vec![
        block(
            "/block/sdb1",
            Some(&["/run/media/user/KEY"]),
            Some(key.clone()),
        ),
        block(
            "/block/sdb2",
            Some(&["/run/media/user/DATA"]),
            Some(key.clone()),
        ),
        block("/block/sdb3", Some(&[]), Some(key.clone())),
        block("/block/sdb", None, Some(key)),
        block(
            "/block/nvme0n1p3",
            Some(&["/"]),
            Some(drive("/drives/nvme", false, false, false)),
        ),
    ];
    assert_eq!(
        release(&blocks, "/run/media/user/DATA").unwrap(),
        Release {
            unmount: vec!["/block/sdb1".into(), "/block/sdb2".into()],
            lock: Vec::new(),
            drive: Some(("/drives/key".into(), "PowerOff")),
        }
    );
}

#[test]
fn ejecting_a_key_locks_its_unlocked_volumes_even_unmounted_ones() {
    let key = drive("/drives/key", false, true, true);
    let encrypted = |object: &str| Block {
        encrypted: true,
        ..block(object, None, Some(key.clone()))
    };
    let unlocked = |object: &str, from: &str, mounts: &[&str]| Block {
        unlocked_from: Some(from.into()),
        ..block(object, Some(mounts), Some(key.clone()))
    };
    let mut blocks = vec![
        encrypted("/block/sdb1"),
        unlocked("/block/dm_2d0", "/block/sdb1", &["/run/media/user/Vault"]),
        encrypted("/block/sdb2"),
        unlocked("/block/dm_2d1", "/block/sdb2", &[]),
        // Still locked: nothing to do.
        encrypted("/block/sdb3"),
    ];
    assert_eq!(
        release(&blocks, "/run/media/user/Vault").unwrap(),
        Release {
            unmount: vec!["/block/dm_2d0".into()],
            lock: vec!["/block/sdb1".into(), "/block/sdb2".into()],
            drive: Some(("/drives/key".into(), "PowerOff")),
        }
    );
    // In an image attached as a disk, only the volume itself is released.
    blocks.iter_mut().for_each(|block| block.drive = None);
    assert_eq!(
        release(&blocks, "/run/media/user/Vault").unwrap(),
        Release {
            unmount: vec!["/block/dm_2d0".into()],
            lock: vec!["/block/sdb1".into()],
            drive: None,
        }
    );
}

#[test]
fn an_unlocked_volume_opens_its_filesystem_or_its_largest_lvm_volume() {
    let unlocked = |id_type: &str, id_usage: &str, mounts: Option<&[&str]>| Block {
        id_type: id_type.into(),
        id_usage: id_usage.into(),
        unlocked_from: Some("/block/sdb1".into()),
        ..block("/block/dm_2d0", mounts, None)
    };
    let logical = |object: &str, size: u64, mounts: Option<&[&str]>| Block {
        size,
        ..block(object, mounts, None)
    };
    let opened = |before: &[Block], blocks: &[Block]| match content("/block/dm_2d0", before, blocks)
    {
        Content::Filesystem(block) => block.object.clone(),
        Content::Awaited => "Awaited".into(),
        Content::Nothing => "Nothing".into(),
    };
    assert_eq!(opened(&[], &[]), "Awaited");
    assert_eq!(opened(&[], &[unlocked("", "", None)]), "Awaited");
    assert_eq!(
        opened(&[], &[unlocked("ext4", "filesystem", Some(&[]))]),
        "/block/dm_2d0"
    );
    assert_eq!(opened(&[], &[unlocked("swap", "other", None)]), "Nothing");
    let lvm = || unlocked("LVM2_member", "raid", None);
    assert_eq!(opened(&[], &[lvm()]), "Awaited");
    // Another LVM volume, there before, is none of its own; nor is a swap one of use.
    let running = || logical("/block/dm_2d9", 900, Some(&["/"]));
    let swap = || logical("/block/dm_2d1", 500, None);
    assert_eq!(opened(&[running()], &[lvm(), running(), swap()]), "Awaited");
    assert_eq!(
        opened(
            &[running()],
            &[
                lvm(),
                running(),
                swap(),
                logical("/block/dm_2d2", 100, Some(&[])),
                logical("/block/dm_2d3", 300, Some(&[])),
            ]
        ),
        "/block/dm_2d3"
    );
}

#[test]
fn a_refused_password_is_told_from_another_failure() {
    let refused = |detail: &str, bitlocker| {
        refused_password(&format!("Error unlocking /dev/sdb1: {detail}"), bitlocker)
    };
    for detail in [
        "Failed to activate device: Incorrect passphrase.",
        "Failed to activate device: Operation not permitted",
    ] {
        assert!(refused(detail, false));
    }
    assert!(refused("Failed to activate device: Invalid argument", true));
    assert!(!refused(
        "Failed to activate device: Invalid argument",
        false
    ));
    for bitlocker in [true, false] {
        assert!(!refused(
            "Failed to load device's parameters: Invalid argument",
            bitlocker
        ));
    }
    assert!(matches!(
        unlock(
            "/org/freedesktop/UDisks2/drives/key",
            "password",
            Default::default()
        ),
        Err(VolumeError::Other(_))
    ));
}

#[test]
fn optical_media_are_ejected_and_unknown_paths_rejected() {
    let blocks = vec![block(
        "/block/sr0",
        Some(&["/run/media/user/DVD"]),
        Some(drive("/drives/dvd", true, true, false)),
    )];
    assert_eq!(
        release(&blocks, "/run/media/user/DVD").unwrap().drive,
        Some(("/drives/dvd".into(), "Eject"))
    );
    assert!(matches!(
        release(&blocks, "/run/media/user/Other"),
        Err(VolumeError::Other(_))
    ));
}

#[test]
fn dismissed_authentication_and_busy_volumes_are_recognised() {
    let error = |name: &str| {
        let message = zbus::Message::method_call("/", "Unmount")
            .unwrap()
            .build(&())
            .unwrap();
        let name = zbus::names::OwnedErrorName::try_from(name.to_string()).unwrap();
        volume_error(zbus::Error::MethodError(
            name,
            Some("detail".into()),
            message,
        ))
    };
    assert_eq!(
        error("org.freedesktop.UDisks2.Error.NotAuthorizedDismissed"),
        VolumeError::Cancelled
    );
    assert_eq!(
        error("org.freedesktop.UDisks2.Error.DeviceBusy"),
        VolumeError::Busy(Vec::new())
    );
    assert_eq!(
        error("org.freedesktop.UDisks2.Error.NotAuthorizedCanObtain"),
        VolumeError::NotAuthorized
    );
    assert_eq!(
        error("org.freedesktop.UDisks2.Error.Failed"),
        VolumeError::Other("detail".into())
    );
}

#[test]
fn a_hibernated_windows_volume_is_recognised() {
    assert!(hibernated(
        "Error mounting /dev/nvme1n1p3: Windows is hibernated, refused to mount."
    ));
    assert!(hibernated("The NTFS partition is in an unsafe state. Please resume and shutdown Windows fully (no hibernation or fast restarting.)"));
    assert!(!hibernated("wrong fs type, bad option, bad superblock"));
    assert!(matches!(
        mount("/org/freedesktop/UDisks2/drives/key"),
        Err(VolumeError::Other(_))
    ));
}

/// As when the desktop mounts a drive before it is clicked: `sudo` with UDisks2 running,
/// `mkfs.vfat` installed.
#[test]
#[ignore = "needs UDisks2, mkfs.vfat and the right to set up loop devices"]
fn a_volume_already_mounted_opens_where_it_is() {
    use super::super::images;
    let root = tempfile::tempdir().unwrap();
    let image = root.path().join("card.img");
    let file = std::fs::File::create(&image).unwrap();
    file.set_len(8 << 20).unwrap();
    let made = std::process::Command::new("mkfs.vfat")
        .arg(&image)
        .output()
        .unwrap();
    assert!(made.status.success());
    let points = images::mount(&image).unwrap();
    let blocks = udisks::blocks().unwrap();
    let object = mounted_at(&blocks, &points[0]).map(|block| block.object.clone());
    let opened = object.map(|object| [mount(&object), mount_block(&object)]);
    images::unmount(&image).unwrap();
    for opened in opened.unwrap() {
        assert_eq!(opened.unwrap(), points[0]);
    }
}
