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

/// An access list: a tag, permissions and an account each.
fn list(entries: &[(u16, u16, u32)]) -> Vec<u8> {
    let mut list = 2_u32.to_le_bytes().to_vec();
    for (tag, permissions, account) in entries {
        list.extend(tag.to_le_bytes());
        list.extend(permissions.to_le_bytes());
        list.extend(account.to_le_bytes());
    }
    list
}

const NONE: u32 = u32::MAX;

#[test]
fn a_file_of_another_group_keeps_the_accounts_of_the_access_list() {
    let root = tempfile::tempdir().unwrap();
    // The owner, an account, the group, another one, the mask, the others.
    let shared = |group: u16, others: u16| {
        list(&[
            (0x01, 6, NONE),
            (0x02, 6, 65534),
            (0x04, group, NONE),
            (0x08, 0, 65533),
            (0x10, 6, NONE),
            (0x20, others, NONE),
        ])
    };
    for (stranger, others, kept) in [(65532, 0, 0), (65532, 4, 4), (65533, 4, 0)] {
        let wanted = shared(6, others);
        assert_eq!(
            for_group(wanted.clone(), stranger),
            Some(shared(kept, others))
        );
        let rewritten = with_mode(&root.path().join("rewritten"), 0o600);
        let mode = 0o660 | u32::from(others);
        give_rights(&rewritten, Some(wanted), mode, Some(stranger)).unwrap();
        let given = super::super::linux_extended_attributes::read(&rewritten).unwrap();
        let now = rewritten.metadata().unwrap().mode() & 0o777;
        match given.0.first() {
            Some((_, given)) => {
                assert_eq!(*given, shared(kept, others));
                assert_eq!(now, mode);
            }
            // No access lists here: nobody more than everybody.
            None => assert_eq!(now, without_group(mode)),
        }
    }
    let rewritten = with_mode(&root.path().join("rewritten"), 0o600);
    for unknown in [vec![1, 0, 0, 0], vec![2, 0, 0, 0, 4], vec![2, 0, 0, 0]] {
        assert_eq!(for_group(unknown.clone(), 1), None);
        give_rights(&rewritten, Some(unknown), 0o664, Some(1)).unwrap();
        assert_eq!(rewritten.metadata().unwrap().mode() & 0o777, 0o644);
    }
    give_rights(&rewritten, None, 0o660, Some(1)).unwrap();
    assert_eq!(rewritten.metadata().unwrap().mode() & 0o777, 0o600);
}

#[test]
fn a_rewritten_file_keeps_user_attributes_and_drops_the_access_list_of_its_folder() {
    let root = tempfile::tempdir().unwrap();
    let original = with_mode(&root.path().join("original"), 0o640);
    let none = rustix::fs::XattrFlags::empty();
    rustix::fs::fsetxattr(&original, "user.comment", b"mine", none).unwrap();
    let rewritten = with_mode(&root.path().join("rewritten"), 0o644);
    // Owner, one named account (65534), group, mask, others.
    let list = list(&[
        (0x01, 6, NONE),
        (0x02, 6, 65534),
        (0x04, 4, NONE),
        (0x10, 6, NONE),
        (0x20, 4, NONE),
    ]);
    match rustix::fs::fsetxattr(&rewritten, ACCESS_LIST, &list, none) {
        Ok(()) | Err(Errno::OPNOTSUPP) => {}
        Err(error) => panic!("{error}"),
    }
    keep(&original, &rewritten).unwrap();
    let kept = super::super::linux_extended_attributes::read(&rewritten).unwrap();
    assert_eq!(kept.0, [("user.comment".into(), b"mine".to_vec())]);
    assert_eq!(rewritten.metadata().unwrap().mode() & 0o777, 0o640);
}
