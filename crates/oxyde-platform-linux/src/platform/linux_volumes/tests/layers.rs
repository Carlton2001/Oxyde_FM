use super::*;
use crate::platform::linux_volumes::udisks::Drive;

fn block(object: &str, number: u64, drive: Option<&str>) -> Block {
    Block {
        object: object.into(),
        device: String::new(),
        number,
        label: String::new(),
        uuid: String::new(),
        id_type: String::new(),
        id_version: String::new(),
        id_usage: String::new(),
        size: 0,
        hint_ignore: false,
        partitioned: false,
        fstab: None,
        mount_points: None,
        drive: drive.map(|object| Drive {
            object: object.into(),
            removable: false,
            optical: false,
            usb: false,
            ejectable: false,
            can_power_off: false,
            model: String::new(),
            rotation_rate: 0,
        }),
        encrypted: false,
        unlocked_from: None,
        disks_below: Vec::new(),
        loop_backing: None,
        partition_of: None,
    }
}

fn mounted(block: Block) -> Block {
    Block {
        mount_points: Some(vec!["/run/media/user/Volume".into()]),
        ..block
    }
}

#[test]
fn an_unlocked_volume_has_the_drive_of_its_encrypted_block() {
    let mut blocks = vec![
        mounted(Block {
            unlocked_from: Some("/sda1".into()),
            ..block("/dm0", 10, None)
        }),
        Block {
            encrypted: true,
            ..block("/sda1", 2, Some("/drives/a"))
        },
        Block {
            encrypted: true,
            ..block("/sda2", 3, Some("/drives/a"))
        },
    ];
    resolve(&mut blocks, |_| unreachable!("its drive is known"));
    assert_eq!(blocks[0].drive.as_ref().unwrap().object, "/drives/a");
    assert!(!is_locked(&blocks[1], &blocks));
    assert!(is_locked(&blocks[2], &blocks));
    assert!(!is_locked(&blocks[0], &blocks));
}

#[test]
fn an_lvm_volume_only_tells_the_disks_under_it() {
    let mut blocks = vec![
        block("/sda", 1, Some("/drives/a")),
        block("/sdb", 2, Some("/drives/b")),
        block("/loop0", 3, None),
        mounted(block("/dm0", 10, None)),
        mounted(block("/dm1", 11, None)),
        mounted(block("/dm2", 12, None)),
        // Swap: nothing the drive list shows.
        block("/dm3", 10, None),
    ];
    resolve(&mut blocks, |number| match number {
        10 => vec![1],
        11 => vec![1, 2],
        // Also on a device UDisks2 gives no drive.
        12 => vec![1, 3],
        _ => unreachable!("not a volume"),
    });
    let below: Vec<_> = blocks
        .iter()
        .map(|block| block.disks_below.clone())
        .collect();
    assert_eq!(below[3], ["/sda"]);
    assert_eq!(below[4], ["/sda", "/sdb"]);
    assert!([0, 1, 2, 5, 6].iter().all(|index| below[*index].is_empty()));
    assert!(blocks[3].drive.is_none());
}
