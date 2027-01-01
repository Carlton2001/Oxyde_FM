use super::*;
use std::{fs::Permissions, os::unix::fs::PermissionsExt};

fn with_mode(path: &std::path::Path, mode: u32) -> File {
    std::fs::write(path, b"data").unwrap();
    std::fs::set_permissions(path, Permissions::from_mode(mode)).unwrap();
    File::open(path).unwrap()
}

#[test]
fn a_rewritten_file_has_the_permissions_of_the_one_it_replaces() {
    let root = tempfile::tempdir().unwrap();
    for mode in [0o600, 0o640, 0o664, 0o755] {
        let original = with_mode(&root.path().join("original"), mode);
        let rewritten = with_mode(&root.path().join("rewritten"), 0o644);
        keep(&original, &rewritten).unwrap();
        assert_eq!(rewritten.metadata().unwrap().mode() & 0o777, mode);
    }
}

#[test]
fn a_rewritten_file_keeps_user_attributes_and_drops_the_access_list_of_its_folder() {
    let root = tempfile::tempdir().unwrap();
    let original = with_mode(&root.path().join("original"), 0o640);
    let none = rustix::fs::XattrFlags::empty();
    rustix::fs::fsetxattr(&original, "user.comment", b"mine", none).unwrap();
    let rewritten = with_mode(&root.path().join("rewritten"), 0o644);
    // Owner, one named account (65534), group, mask, others.
    let mut list = 2_u32.to_le_bytes().to_vec();
    let entries: [(u16, u16, u32); 5] = [
        (0x01, 6, u32::MAX),
        (0x02, 6, 65534),
        (0x04, 4, u32::MAX),
        (0x10, 6, u32::MAX),
        (0x20, 4, u32::MAX),
    ];
    for (tag, permissions, id) in entries {
        list.extend(tag.to_le_bytes());
        list.extend(permissions.to_le_bytes());
        list.extend(id.to_le_bytes());
    }
    match rustix::fs::fsetxattr(&rewritten, ACCESS_LIST, &list, none) {
        Ok(()) | Err(Errno::OPNOTSUPP) => {}
        Err(error) => panic!("{error}"),
    }
    keep(&original, &rewritten).unwrap();
    let kept = super::super::linux_extended_attributes::read(&rewritten).unwrap();
    assert_eq!(kept.0, [("user.comment".into(), b"mine".to_vec())]);
    assert_eq!(rewritten.metadata().unwrap().mode() & 0o777, 0o640);
}
