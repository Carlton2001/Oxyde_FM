use super::*;

fn original(record: &[u8]) -> Option<PathBuf> {
    read(record, Path::new("/media/key")).map(|(path, _)| path)
}

#[test]
fn a_record_gives_its_path_from_the_root_or_from_its_mount() {
    let old = b"[Trash Info]\nPath=/home/ann/a%20b=c%E9\nDeletionDate=2026-01-02T03:04:05\n";
    assert_eq!(
        original(old),
        Some(OsString::from_vec(b"/home/ann/a b=c\xE9".to_vec()).into())
    );
    assert_eq!(
        original(b"[Trash Info]\r\nOther=1\r\n Path = a/b \r\nPath=second\r\n"),
        Some("/media/key/a/b".into())
    );
    for refused in [
        &b"Path=/a\n"[..],
        b"",
        b"[Trash Info]\nDeletionDate=2026-01-02T03:04:05\n",
        b"[Trash Info]\nPath=\n",
        b"[Trash Info]\nPath=../a\n",
        b"[Trash Info]\nPath=a/%2E%2E/b\n",
        b"[Trash Info]\nPath=/a%00b\n",
        b"[Trash Info]\nPath=/a/..\n",
    ] {
        assert_eq!(original(refused), None, "{refused:?}");
    }
}

#[test]
fn an_item_without_a_readable_date_is_still_listed() {
    let root = tempfile::tempdir().unwrap();
    let info = root.path().join("info");
    std::fs::create_dir(&info).unwrap();
    for (name, date) in [
        ("none", ""),
        ("odd", "DeletionDate=yesterday\n"),
        ("dated", "DeletionDate=2026-01-02T03:04:05\n"),
        // In the hour that Paris skips: `TZ=Europe/Paris`.
        ("skipped", "DeletionDate=2026-03-29T02:30:00\n"),
    ] {
        let record = format!("[Trash Info]\nPath={name}\n{date}");
        std::fs::write(info.join(format!("{name}.trashinfo")), record).unwrap();
    }
    std::fs::write(info.join("other.trashinfo"), b"not a record").unwrap();
    std::fs::create_dir(info.join("folder.trashinfo")).unwrap();
    let mut listed: Vec<_> = items(root.path(), Path::new("/top"))
        .into_iter()
        .map(|item| (item.original_path(), item.time_deleted > 0))
        .collect();
    listed.sort();
    assert_eq!(
        listed,
        [
            ("/top/dated".into(), true),
            ("/top/none".into(), false),
            ("/top/odd".into(), false),
            ("/top/skipped".into(), true),
        ]
    );
}

#[test]
fn mounts_are_read_by_their_bytes_without_those_that_hold_no_file() {
    let table = b"22 1 0:21 / / rw,relatime shared:1 - btrfs /dev/sda3 rw
23 22 0:22 / /proc rw - proc proc rw
24 22 0:23 / /net rw shared:2 master:1 - autofs /etc/auto.net rw
25 22 8:17 / /run/media/ann/My\\040Key rw,nosuid - exfat /dev/sdb1 rw
26 22 8:18 / /mnt/caf\xE9 rw - ext4 /dev/sdb2 rw
27 22 0:5 / net:[4026531840] rw - nsfs nsfs rw
28 22 0:30 / /tmp rw - tmpfs tmpfs rw
29 22 0:31 / /tmp rw - tmpfs tmpfs rw
";
    let named = |bytes: &[u8]| PathBuf::from(OsString::from_vec(bytes.to_vec()));
    assert_eq!(
        mount_points(table),
        [
            named(b"/"),
            named(b"/mnt/caf\xE9"),
            named(b"/run/media/ann/My Key"),
            named(b"/tmp"),
        ]
    );
}

#[test]
fn a_shared_trash_counts_only_when_prepared_by_the_administrator() {
    use std::os::unix::fs::PermissionsExt;
    let root = tempfile::tempdir().unwrap();
    let shared = root.path().join(".Trash");
    let own = root.path().join(".Trash-7");
    std::fs::create_dir_all(shared.join("7")).unwrap();
    std::fs::create_dir(&own).unwrap();
    let mode = |mode| std::fs::set_permissions(&shared, PermissionsExt::from_mode(mode)).unwrap();
    mode(0o777);
    assert_eq!(mount_trashes(root.path(), "7"), [own.clone()]);
    mode(0o1777);
    assert_eq!(
        mount_trashes(root.path(), "7"),
        [shared.join("7"), own.clone()]
    );
    std::fs::rename(&shared, root.path().join("elsewhere")).unwrap();
    std::os::unix::fs::symlink("elsewhere", &shared).unwrap();
    assert_eq!(mount_trashes(root.path(), "7"), [own]);
}
