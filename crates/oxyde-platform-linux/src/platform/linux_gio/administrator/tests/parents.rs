use super::*;

/// Tests run as root would find every folder open to them.
fn root() -> bool {
    rustix::process::geteuid().is_root()
}

#[test]
fn a_folder_of_the_system_is_reached_through_the_system_alone() {
    if root() {
        return;
    }
    // Not `/usr/share`, which GitHub opens to everyone on its machines.
    for folder in ["/etc", "/usr/lib"].map(Path::new) {
        assert_eq!(resolved(folder).unwrap(), folder);
    }
}

#[test]
fn a_folder_below_a_place_of_the_user_is_refused() {
    use std::os::unix::fs::PermissionsExt;
    if root() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let closed = home.path().join("closed");
    std::fs::create_dir(&closed).unwrap();
    std::fs::set_permissions(&closed, std::fs::Permissions::from_mode(0o555)).unwrap();
    // Its owner could open it again, and its parent can be renamed.
    assert!(resolved(&closed).is_err());
    assert!(resolved(&std::env::temp_dir()).is_err());
}

#[test]
fn a_link_of_the_user_leads_to_the_folder_itself() {
    if root() {
        return;
    }
    let home = tempfile::tempdir().unwrap();
    let link = home.path().join("link");
    std::os::unix::fs::symlink("/etc", &link).unwrap();
    // What is named to root is `/etc`, whatever the link becomes.
    assert_eq!(resolved(&link).unwrap(), Path::new("/etc"));
}

#[test]
fn a_volume_the_user_can_change_for_another_is_refused() {
    let mounts = "22 1 8:2 / / rw,relatime shared:1 - ext4 /dev/sda2 rw\n\
        40 22 8:17 / /srv/my\\040disk rw - ext4 /dev/sdb1 rw\n\
        41 22 0:50 / /srv/served rw - fuse.sshfs host: rw,user_id=1000,group_id=1000\n\
        42 22 8:33 / /srv/ntfs rw - fuseblk /dev/sdc1 rw,user_id=0,group_id=0\n";
    let configured = "# /dev/sdz1 /opt ext4 users 0 0\n\
        /dev/sda2 / ext4 defaults 0 1\n\
        /dev/sda3 none swap user 0 0\n\
        LABEL=x /srv/my\\040disk ext4 noauto,users 0 2\n";
    let refused =
        |folder| on_the_user_mount(Path::new(folder), mounts.as_bytes(), configured.as_bytes());
    for folder in [
        "/run/media/someone/key",
        "/media/key/folder",
        "/srv/my disk",
        "/srv/my disk/folder",
        "/srv/served/folder",
    ] {
        assert!(refused(folder), "{folder}");
    }
    for folder in [
        "/opt",
        "/srv",
        "/srv/ntfs/folder",
        "/srv/my",
        "/mediatheque",
    ] {
        assert!(!refused(folder), "{folder}");
    }
}

#[test]
fn a_mount_whose_name_is_not_unicode_hides_neither_itself_nor_the_others() {
    let mounts = b"40 22 8:17 / /srv/caf\xE9 rw - fuse.sshfs h\xE9: rw,user_id=1000\n\
        41 22 0:50 / /srv/served rw shared:2 - fuse.sshfs host: rw,user_id=1000\n";
    let configured = b"LABEL=\xE9 /srv/\xE9\\040disk ext4 noauto,users 0 2\n\
        LABEL=x /srv/plain ext4 users 0 2\n";
    let refused =
        |folder: &[u8]| on_the_user_mount(Path::new(OsStr::from_bytes(folder)), mounts, configured);
    for folder in [
        &b"/srv/caf\xE9/folder"[..],
        b"/srv/served",
        b"/srv/\xE9 disk/folder",
        b"/srv/plain",
    ] {
        assert!(refused(folder), "{folder:?}");
    }
    assert!(!refused(b"/srv/caf\xE8") && !refused("/srv/caf\u{FFFD}".as_bytes()));
    // A line that cannot be read refuses.
    assert!(on_the_user_mount(Path::new("/opt"), b"40 22 8:17", b""));
}
