use super::*;

const TABLE: &str = "\
22 1 0:21 / / rw,relatime shared:1 - btrfs /dev/nvme0n1p3 rw
23 22 0:21 /home /home rw,relatime shared:2 - btrfs /dev/nvme0n1p3 rw
61 23 8:17 / /run/media/user/My\\040Key rw,nosuid - exfat /dev/sdb1 rw
62 22 0:21 /home /home rw,relatime shared:2 - btrfs /dev/nvme0n1p3 rw
63 22 0:5 / net:[4026531840] rw - nsfs nsfs rw
64 22 0:60 / /mnt/share rw master:9 - cifs //server/My\\040Share rw
";

#[test]
fn mount_points_are_unescaped_sorted_and_unique() {
    assert_eq!(
        points(&entries(TABLE)),
        ["/", "/home", "/mnt/share", "/run/media/user/My Key"]
    );
}

#[test]
fn entries_keep_the_filesystem_type_and_source_after_optional_fields() {
    let entries = entries(TABLE);
    let share = entries
        .iter()
        .find(|entry| entry.point == "/mnt/share")
        .unwrap();
    assert_eq!(
        (share.fs_type.as_str(), share.source.as_str()),
        ("cifs", "//server/My Share")
    );
    assert!(entries
        .iter()
        .all(|entry| entry.point != "net:[4026531840]"));
}

#[test]
fn malformed_escapes_are_kept_verbatim() {
    assert_eq!(unescape("/a\\9b"), "/a\\9b");
    assert_eq!(unescape("/end\\04"), "/end\\04");
    assert_eq!(unescape("/tab\\011x"), "/tab\tx");
}

#[test]
fn read_only_comes_from_the_mount_or_its_filesystem() {
    let table = "\
22 1 0:21 / / ro,relatime shared:1 - overlay composefs ro,lowerdir=/x
23 22 0:22 /var /var rw,relatime shared:2 - btrfs /dev/vda3 rw,compress=zstd
24 22 0:23 / /mnt/disc rw,nosuid - iso9660 /dev/sr0 ro
25 22 0:24 / /mnt/rows rw,nosuid - ext4 /dev/sdb1 rw,errors=remount-ro
";
    let flags: Vec<_> = entries(table)
        .into_iter()
        .map(|entry| (entry.point, entry.read_only))
        .collect();
    assert_eq!(
        flags,
        [
            ("/".to_string(), true),
            ("/var".to_string(), false),
            ("/mnt/disc".to_string(), true),
            ("/mnt/rows".to_string(), false),
        ]
    );
}

#[test]
fn a_real_time_device_is_read_from_the_options_of_xfs() {
    let table = "\
30 1 259:2 / / rw,relatime shared:1 - xfs /dev/nvme0n1p2 rw,attr2,inode64,noquota
31 1 259:3 / /data rw,relatime - xfs /dev/nvme0n1p3 rw,attr2,rtdev=/dev/sda1,noquota
";
    let found: Vec<_> = entries(table)
        .into_iter()
        .map(|entry| (entry.point, entry.real_time_device))
        .collect();
    assert_eq!(found, [("/".into(), false), ("/data".into(), true)]);
}

#[test]
fn a_filesystem_has_one_number_and_says_when_it_compresses() {
    let table = "\
22 1 0:35 /@ / rw,relatime shared:1 - btrfs /dev/nvme0n1p3 rw,compress=zstd:1,ssd,subvol=/@
23 22 0:35 /@home /home rw,relatime shared:2 - btrfs /dev/nvme0n1p3 rw,compress=zstd:1,ssd,subvol=/@home
24 22 8:17 / /mnt/key rw,relatime - ext4 /dev/sdb1 rw
";
    let found: Vec<_> = entries(table)
        .into_iter()
        .map(|entry| (entry.device, entry.compresses))
        .collect();
    let number = rustix::fs::makedev;
    assert_eq!(
        found,
        [
            (number(0, 35), true),
            (number(0, 35), true),
            (number(8, 17), false)
        ]
    );
}
