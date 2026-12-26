use super::*;
use std::os::unix::ffi::OsStrExt;

fn key(rules: FileNameRules, name: &str) -> OsString {
    rules.key(OsStr::new(name))
}

#[test]
fn an_ordinary_folder_keeps_names_apart() {
    let root = tempfile::tempdir().unwrap();
    let rules = rules(&File::open(root.path()).unwrap()).unwrap();
    assert_ne!(key(rules, "Notes"), key(rules, "notes"));
    assert_ne!(key(rules, "é"), key(rules, "e\u{301}"));
}

#[test]
fn caseless_systems_upcase_one_character_for_one() {
    let rules = FileNameRules::new(upcase);
    assert_eq!(key(rules, "abc.txt"), key(rules, "ABC.txt"));
    assert_eq!(key(rules, "été.txt"), key(rules, "ÉTÉ.txt"));
    // « ß » has no one-character capital: it stays itself, as FAT and NTFS keep it.
    assert_ne!(key(rules, "straße"), key(rules, "STRASSE"));
    let invalid = OsStr::from_bytes(b"a\xff");
    assert_eq!(rules.key(invalid), invalid);
}

#[test]
fn casefold_ignores_case_and_normalization() {
    let rules = FileNameRules::new(casefold_key);
    assert_eq!(key(rules, "Été"), key(rules, "e\u{301}te\u{301}"));
    assert_eq!(key(rules, "straße"), key(rules, "STRASSE"));
    assert_ne!(key(rules, "a"), key(rules, "b"));
}

#[test]
fn an_item_takes_on_a_phone_a_name_android_accepts() {
    let root = Path::new("/run/user/1000/gvfs");
    let on = |mount: &str, name: &str| on_phone(&root.join(mount), OsStr::new(name), root);
    let phone = "mtp:host=Google_Pixel_7_X/Internal/Download";
    assert_eq!(on(phone, "10:30 ?.txt").unwrap(), "10_30 _.txt");
    assert_eq!(on(phone, "<a>|\"b\"\\*\n").unwrap(), "_a___b____");
    assert_eq!(on(phone, "été [1] 100%.txt"), None);
    assert_eq!(on("smb-share:server=nas,share=data", "10:30.txt"), None);
    assert_eq!(on("afc:host=0123", "10:30.txt"), None);
    let home = Path::new("/home/user");
    assert_eq!(on_phone(home, OsStr::new("10:30.txt"), root), None);
}

/// Mounted vfat and exFAT images: `OXYDE_TEST_CASELESS=<mount>[:<mount>…]`.
#[test]
fn removable_media_ignore_case() {
    let Some(mounts) = std::env::var_os("OXYDE_TEST_CASELESS") else {
        return;
    };
    for mount in std::env::split_paths(&mounts) {
        let rules = rules(&File::open(&mount).unwrap()).unwrap();
        assert_eq!(
            key(rules, "Été.txt"),
            key(rules, "été.TXT"),
            "{}",
            mount.display()
        );
    }
}

/// An ext4 image made with `-O casefold`: `OXYDE_TEST_CASEFOLD=<folder with +F>:<folder without>`.
#[test]
fn only_a_casefold_folder_folds_on_ext4() {
    let Some(folders) = std::env::var_os("OXYDE_TEST_CASEFOLD") else {
        return;
    };
    let folders: Vec<_> = std::env::split_paths(&folders).collect();
    let folded = rules(&File::open(&folders[0]).unwrap()).unwrap();
    assert_eq!(key(folded, "Été.txt"), key(folded, "e\u{301}te\u{301}.TXT"));
    let exact = rules(&File::open(&folders[1]).unwrap()).unwrap();
    assert_ne!(key(exact, "Été.txt"), key(exact, "été.txt"));
    // A held parent may be O_PATH: the flag is still read.
    let held =
        rustix::fs::open(&folders[0], OFlags::PATH | OFlags::DIRECTORY, Mode::empty()).unwrap();
    let folded = rules(&File::from(held)).unwrap();
    assert_eq!(key(folded, "A"), key(folded, "a"));
}

#[test]
fn fuse_servers_of_windows_file_systems_ignore_case() {
    let table =
        "36 25 0:32 / /run/user/1000/gvfs rw - fuse.gvfsd-fuse gvfsd-fuse rw,user_id=1000\n\
        40 25 8:17 / /run/media/me/KEY rw - fuseblk /dev/sdb1 rw,user_id=1000\n\
        41 25 0:50 / /home/me/remote rw - fuse.sshfs me@host: rw\n";
    assert_eq!(mount_type(table, 36).as_deref(), Some("fuse.gvfsd-fuse"));
    assert_eq!(mount_type(table, 4), None);
    let caseless: Vec<bool> = [36, 40, 41]
        .iter()
        .map(|id| caseless_fuse(&mount_type(table, *id).unwrap()))
        .collect();
    assert_eq!(caseless, [true, true, false]);
    assert!(
        caseless_fuse("fuse.exfat")
            && caseless_fuse("fuse.ntfs-3g")
            && !caseless_fuse("fuse.rclone")
    );
}
