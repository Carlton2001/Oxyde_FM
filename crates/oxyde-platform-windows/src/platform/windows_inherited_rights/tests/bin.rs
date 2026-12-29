use super::super::windows_administrator::unelevated_side;
use super::super::windows_reparse_tests::junction;
use super::super::{BatchControl, BatchOutcome, ProtectedRemoval};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use windows::Win32::Foundation::{LocalFree, HLOCAL};
use windows::Win32::Security::Authorization::{
    ConvertSecurityDescriptorToStringSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::DACL_SECURITY_INFORMATION;

fn entry(path: &Path) -> fs::File {
    use std::os::windows::fs::OpenOptionsExt;
    fs::OpenOptions::new()
        .access_mode(0x0002_0080)
        .share_mode(7)
        .custom_flags(0x0220_0000)
        .open(path)
        .unwrap()
}

fn rights(path: &Path) -> String {
    let descriptor = super::Descriptor::of(&entry(path)).unwrap();
    let mut text = windows::core::PWSTR::null();
    unsafe {
        ConvertSecurityDescriptorToStringSecurityDescriptorW(
            descriptor.raw(),
            SDDL_REVISION_1,
            DACL_SECURITY_INFORMATION,
            &mut text,
            None,
        )
        .unwrap();
        let read = text.to_string().unwrap();
        LocalFree(Some(HLOCAL(text.0.cast())));
        read
    }
}

fn icacls(path: &Path, arguments: &[&str]) {
    let done = std::process::Command::new("icacls")
        .arg(path)
        .args(arguments)
        .output()
        .unwrap();
    assert!(done.status.success(), "{done:?}");
}

/// Of `root` and of all below it, links not entered.
fn tree(root: &Path) -> Vec<(PathBuf, String)> {
    let mut found = vec![(root.to_path_buf(), rights(root))];
    let mut next = 0;
    while let Some((path, _)) = found.get(next).cloned() {
        next += 1;
        if fs::symlink_metadata(&path).unwrap().is_dir() {
            let mut inside: Vec<_> = fs::read_dir(&path)
                .unwrap()
                .map(|entry| entry.unwrap().path())
                .collect();
            inside.sort();
            found.extend(inside.into_iter().map(|path| {
                let rights = rights(&path);
                (path, rights)
            }));
        }
    }
    found
}

fn recycle(item: &Path) -> trash::TrashItem {
    let removal = ProtectedRemoval {
        file: Arc::new(entry(item)),
        checked: None,
        path: item.to_path_buf(),
    };
    let control = Arc::new(BatchControl::default());
    let mut outcomes = unelevated_side().recycle(vec![removal], &control);
    let Some(BatchOutcome::Done(place)) = outcomes.pop() else {
        panic!("not recycled");
    };
    trash::TrashItem {
        id: place.into_os_string(),
        name: item.file_name().unwrap().to_owned(),
        original_parent: item.parent().unwrap().to_path_buf(),
        time_deleted: 0,
    }
}

const NOBODY: &str = "*S-1-5-7:R";

/// A folder whose rights are not those of the bin.
fn vendor(root: &Path) -> PathBuf {
    let vendor = root.join("vendor");
    fs::create_dir(&vendor).unwrap();
    let me = super::super::windows_worker_sandbox::parent_user_sid().unwrap();
    let grants = [
        format!("*{me}:(OI)(CI)F"),
        "*S-1-5-32-545:(OI)(CI)RX".into(),
        "*S-1-3-0:(OI)(CI)(IO)M".into(),
    ];
    let mut arguments = vec!["/inheritance:r", "/grant"];
    arguments.extend(grants.iter().map(String::as_str));
    icacls(&vendor, &arguments);
    vendor
}

#[test]
fn what_comes_back_from_the_bin_has_the_rights_of_its_folder_again() {
    let root = tempfile::tempdir().unwrap();
    let vendor = vendor(root.path());
    let item = vendor.join("item");
    fs::create_dir_all(item.join("below/deep")).unwrap();
    for name in [
        "a.txt",
        "below/b.txt",
        "below/deep/c.txt",
        "below/given.txt",
    ] {
        fs::write(item.join(name), name).unwrap();
    }
    fs::create_dir_all(item.join("alone")).unwrap();
    fs::write(item.join("alone/d.txt"), b"d").unwrap();
    icacls(&item.join("below/given.txt"), &["/grant", NOBODY]);
    icacls(&item.join("alone"), &["/inheritance:d", "/grant", NOBODY]);
    let target = root.path().join("target");
    fs::create_dir(&target).unwrap();
    fs::write(target.join("kept.txt"), b"kept").unwrap();
    icacls(&target, &["/grant", "*S-1-5-7:(OI)(CI)R"]);
    junction(&item.join("below/link"), &target);
    let (before, elsewhere) = (tree(&item), tree(&target));

    let recycled = recycle(&item);
    let there = PathBuf::from(&recycled.id);
    assert_ne!(
        rights(&there.join("below/deep/c.txt")),
        before.last().unwrap().1
    );
    super::super::windows_trash_restore::restore(vec![recycled]).unwrap();
    assert_eq!(tree(&item), before);
    assert_eq!(tree(&target), elsewhere);
}

#[test]
fn a_restored_file_has_the_rights_of_its_folder_again() {
    let root = tempfile::tempdir().unwrap();
    let item = vendor(root.path()).join("file.txt");
    fs::write(&item, b"file").unwrap();
    let before = rights(&item);
    let recycled = recycle(&item);
    assert_ne!(rights(Path::new(&recycled.id)), before);
    super::super::windows_trash_restore::restore(vec![recycled]).unwrap();
    assert_eq!(rights(&item), before);
}

/// As a private folder of an administrator.
#[test]
fn what_inherits_nothing_and_is_closed_to_the_user_is_no_failure() {
    let root = tempfile::tempdir().unwrap();
    let item = vendor(root.path()).join("item");
    let closed = [("read", "*S-1-3-4:(R,D)"), ("hidden", "*S-1-3-4:(RA,S,D)")];
    for (name, _) in closed {
        fs::create_dir_all(item.join(name)).unwrap();
    }
    let before = rights(&item);
    let recycled = recycle(&item);
    // An administrator alone could have recycled them so.
    let there = PathBuf::from(&recycled.id);
    for (name, owner) in closed {
        let system = "*S-1-5-18:(OI)(CI)F";
        icacls(
            &there.join(name),
            &["/inheritance:r", "/grant", owner, system],
        );
    }
    let kept = rights(&there.join("read"));
    super::super::windows_trash_restore::restore(vec![recycled]).unwrap();
    assert_eq!((rights(&item), rights(&item.join("read"))), (before, kept));
    for (name, _) in closed {
        fs::remove_dir(item.join(name)).unwrap();
    }
}

#[test]
fn an_item_whose_rights_could_not_be_given_again_is_told_and_the_others_have_theirs() {
    use crate::models::error::{TrashRestoreFailure, TrashRestoreIssue};
    use crate::models::transaction::{HistoryDeletedItem, HistoryFileIdentity};
    let root = tempfile::tempdir().unwrap();
    let vendor = vendor(root.path());
    let item = vendor.join("item");
    fs::create_dir(&item).unwrap();
    for name in ["a.txt", "locked.txt", "z.txt"] {
        fs::write(item.join(name), name).unwrap();
    }
    // Once in the bin, not even its owner may change its rights.
    let recycled = || {
        let recycled = recycle(&item);
        let me = super::super::windows_worker_sandbox::parent_user_sid().unwrap();
        let locked = Path::new(&recycled.id).join("locked.txt");
        icacls(&locked, &["/grant", "*S-1-3-4:(R,D)"]);
        icacls(&locked, &["/deny", &format!("*{me}:(WDAC,WO)")]);
        recycled
    };
    let others = |tree: Vec<(PathBuf, String)>| -> Vec<_> {
        let other = |(path, _): &(PathBuf, String)| !path.ends_with("locked.txt");
        tree.into_iter().filter(other).collect()
    };
    let before = others(tree(&item));

    let error = super::super::windows_trash_restore::restore(vec![recycled()]).unwrap_err();
    let issue = TrashRestoreFailure::from_message(&error);
    assert_eq!(issue, Some(TrashRestoreIssue::Rights), "{error}");
    assert_eq!(others(tree(&item)), before);

    fs::remove_file(item.join("locked.txt")).unwrap();
    fs::write(item.join("locked.txt"), b"again").unwrap();
    let recycled = recycled();
    let identity = HistoryFileIdentity::from_file(&entry(Path::new(&recycled.id))).unwrap();
    let journal = [HistoryDeletedItem::new(
        item.to_string_lossy().into_owned(),
        Some(identity),
    )];
    super::super::windows_trash_restore::restore_history(vec![recycled], &journal, None).unwrap();
    assert!(journal[0].is_restored());
    assert_eq!(journal[0].rights_left(), [item.to_string_lossy()]);
    assert_eq!(others(tree(&item)), before);
}
