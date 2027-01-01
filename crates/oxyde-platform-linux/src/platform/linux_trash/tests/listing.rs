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
fn drives_mounted_on_demand_are_looked_into_while_they_are_not_mounted() {
    let table = b"22 1 0:21 / / rw,relatime shared:1 - btrfs /dev/sda3 rw
24 22 0:23 / /net rw shared:2 - autofs /etc/auto.net rw,fd=5,pgrp=9,timeout=300,indirect
25 22 0:24 / /mnt/My\\040Disk rw shared:3 - autofs systemd-1 rw,fd=6,timeout=0,direct,pipe_ino=7
26 22 0:25 / /mnt/there rw shared:4 - autofs systemd-1 rw,fd=7,timeout=0,direct
27 26 8:17 / /mnt/there rw shared:5 - ext4 /dev/sdb1 rw
28 22 0:26 / /proc/sys/fs/binfmt_misc rw - autofs systemd-1 rw,fd=8,timeout=0,direct
29 22 0:27 / /boot rw - autofs systemd-1 rw,fd=9,timeout=120,direct
";
    assert_eq!(on_demand(table), [PathBuf::from("/mnt/My Disk")]);
    assert_eq!(
        mount_points(table),
        [PathBuf::from("/"), "/mnt/there".into()]
    );
}

#[test]
fn a_drive_that_does_not_answer_holds_the_first_listing_alone_and_not_for_long() {
    let tops = ["/test/dead", "/test/quick"].map(PathBuf::from);
    let (answer, silence) = std::sync::mpsc::channel::<()>();
    let silence = std::sync::Arc::new(Mutex::new(silence));
    let looks = std::sync::Arc::new(Mutex::new(Vec::new()));
    let look = {
        let looks = looks.clone();
        move |top: &Path| {
            looks.lock().unwrap().push(top.to_path_buf());
            if top.ends_with("dead") {
                let _ = silence.lock().unwrap().recv();
            }
        }
    };
    let patience = Duration::from_millis(300);
    let timed = |tops: &[PathBuf]| {
        let started = Instant::now();
        look_into(tops, patience, look.clone());
        started.elapsed()
    };
    assert!(timed(&tops[1..]) < patience);
    assert!(timed(&tops) >= patience);
    // Still silent, it is neither waited for nor asked again.
    assert!(timed(&tops) < patience);
    let asked = |name| {
        looks
            .lock()
            .unwrap()
            .iter()
            .filter(|top| top.ends_with(name))
            .count()
    };
    assert_eq!((asked("dead"), asked("quick")), (1, 3));
    drop(answer);
}

/// Needs `OXYDE_TEST_AUTOMOUNT`, the folder of a drive of the user mounted on demand, that
/// is not mounted and holds an item in its trash: run by hand.
#[test]
#[ignore]
fn a_drive_mounted_on_demand_shows_its_trash() {
    let top = PathBuf::from(std::env::var_os("OXYDE_TEST_AUTOMOUNT").unwrap());
    let mounts = std::fs::read("/proc/self/mountinfo").unwrap();
    assert!(on_demand(&mounts).contains(&top) && !mount_points(&mounts).contains(&top));
    let listed = list().unwrap();
    assert!(listed
        .iter()
        .any(|item| item.original_parent.starts_with(&top)));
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
    assert_eq!(mount_trashes(root.path(), "7"), std::slice::from_ref(&own));
    mode(0o1777);
    assert_eq!(
        mount_trashes(root.path(), "7"),
        [shared.join("7"), own.clone()]
    );
    std::fs::rename(&shared, root.path().join("elsewhere")).unwrap();
    std::os::unix::fs::symlink("elsewhere", &shared).unwrap();
    assert_eq!(mount_trashes(root.path(), "7"), [own]);
}
