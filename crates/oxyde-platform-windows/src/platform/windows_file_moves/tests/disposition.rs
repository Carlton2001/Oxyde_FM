use super::*;
use std::fs::OpenOptions;
use std::os::windows::fs::OpenOptionsExt;

fn open_for_delete(path: &Path) -> File {
    OpenOptions::new()
        .access_mode(DELETE.0 | FILE_READ_ATTRIBUTES.0)
        .share_mode(7)
        // FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT
        .custom_flags(0x02000000 | 0x00200000)
        .open(path)
        .unwrap()
}

// Defender, the indexer or a thumbnailer keeps a child open with delete
// sharing: its parent must still be removable once the child is deleted.
#[test]
fn a_child_held_by_another_process_leaves_its_parent_removable() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    let child = folder.join("held.txt");
    std::fs::write(&child, b"x").unwrap();
    let holder = OpenOptions::new()
        .read(true)
        .share_mode(7)
        .open(&child)
        .unwrap();
    remove(&open_for_delete(&child)).unwrap();
    remove(&open_for_delete(&folder)).unwrap();
    drop(holder);
    assert!(!folder.exists());
}

fn read_only(path: &Path) -> bool {
    std::fs::metadata(path).unwrap().permissions().readonly()
}

fn protect(path: &Path) {
    let mut permissions = std::fs::metadata(path).unwrap().permissions();
    permissions.set_readonly(true);
    std::fs::set_permissions(path, permissions).unwrap();
}

/// The attribute belongs to the file, not to the name that goes.
#[test]
fn a_read_only_file_goes_and_its_other_names_stay_read_only() {
    type Remove = fn(&File) -> Result<()>;
    // The second is for the volumes and the systems that do not know the first.
    let ways: [Remove; 2] = [remove, |file| {
        without_readonly(file, &|| dispose_legacy(file)).unwrap()
    }];
    for way in ways {
        let root = tempfile::tempdir().unwrap();
        let (file, other) = (root.path().join("file"), root.path().join("other"));
        std::fs::write(&file, b"kept").unwrap();
        std::fs::hard_link(&file, &other).unwrap();
        protect(&file);
        way(&open_for_delete(&file)).unwrap();
        assert!(!file.exists());
        assert!(read_only(&other));
        assert_eq!(std::fs::read(&other).unwrap(), b"kept");
        // The last name of a file, then a folder, which Windows also refuses otherwise.
        way(&open_for_delete(&other)).unwrap();
        assert!(!other.exists());
        let folder = root.path().join("folder");
        std::fs::create_dir(&folder).unwrap();
        protect(&folder);
        way(&open_for_delete(&folder)).unwrap();
        assert!(!folder.exists());
    }
}

#[test]
fn a_file_that_cannot_go_stays_read_only() {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("file");
    std::fs::write(&path, b"kept").unwrap();
    protect(&path);
    // Without DELETE, Windows refuses whatever the attributes.
    let file = OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES.0)
        .share_mode(7)
        .open(&path)
        .unwrap();
    let error = remove(&file).unwrap_err();
    assert_eq!(error.kind(), ErrorKind::PermissionDenied);
    let error = without_readonly(&file, &|| dispose_legacy(&file)).unwrap();
    assert_eq!(error.unwrap_err().kind(), ErrorKind::PermissionDenied);
    assert!(read_only(&path));
    let folder = root.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("child"), b"kept").unwrap();
    protect(&folder);
    remove(&open_for_delete(&folder)).unwrap_err();
    assert!(read_only(&folder));
    assert_eq!(std::fs::read(folder.join("child")).unwrap(), b"kept");
}

#[test]
fn a_read_only_file_is_replaced_and_its_other_names_keep_it() {
    let root = tempfile::tempdir().unwrap();
    let parent = hold_parent(root.path()).unwrap();
    let (new, target, other) = (
        root.path().join("new"),
        root.path().join("target"),
        root.path().join("other"),
    );
    std::fs::write(&new, b"new").unwrap();
    std::fs::write(&target, b"old").unwrap();
    std::fs::hard_link(&target, &other).unwrap();
    protect(&target);
    let file = open_for_delete(&new);
    let refused = rename_relative(&file, &parent, &target, false).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::AlreadyExists);
    rename_relative(&file, &parent, &target, true).unwrap();
    drop(file);
    assert_eq!(std::fs::read(&target).unwrap(), b"new");
    assert!(!read_only(&target));
    assert_eq!(std::fs::read(&other).unwrap(), b"old");
    assert!(read_only(&other));
    // A folder never gives its place.
    let folder = root.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    protect(&folder);
    rename_relative(&open_for_delete(&target), &parent, &folder, true).unwrap_err();
    assert!(target.exists() && read_only(&folder));
}

/// They only know the first form of each request, and exFAT says that a read-only file it
/// refuses to replace already exists.
#[test]
#[ignore = "requires OXYDE_TEST_EXFAT, a folder on an exFAT or FAT32 volume"]
fn native_fat_volumes_give_up_read_only_files_too() {
    let volume = std::env::var_os("OXYDE_TEST_EXFAT").expect("set OXYDE_TEST_EXFAT");
    let root = tempfile::tempdir_in(volume).unwrap();
    let parent = hold_parent(root.path()).unwrap();
    let (new, target) = (root.path().join("new"), root.path().join("target"));
    std::fs::write(&new, b"new").unwrap();
    std::fs::write(&target, b"old").unwrap();
    protect(&target);
    let file = open_for_delete(&new);
    let refused = rename_relative(&file, &parent, &target, false).unwrap_err();
    assert_eq!(refused.kind(), ErrorKind::AlreadyExists);
    assert!(read_only(&target));
    // Another program that shares no deletion keeps it: refused, still read-only.
    let reader = OpenOptions::new().read(true).share_mode(3).open(&target);
    rename_relative(&file, &parent, &target, true).unwrap_err();
    drop(reader.unwrap());
    assert_eq!(std::fs::read(&target).unwrap(), b"old");
    assert!(read_only(&target));
    rename_relative(&file, &parent, &target, true).unwrap();
    drop(file);
    assert_eq!(std::fs::read(&target).unwrap(), b"new");
    assert!(!new.exists() && !read_only(&target));
    protect(&target);
    remove(&open_for_delete(&target)).unwrap();
    assert!(!target.exists());
    let folder = root.path().join("folder");
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(folder.join("child"), b"kept").unwrap();
    protect(&folder);
    remove(&open_for_delete(&folder)).unwrap_err();
    assert!(read_only(&folder));
    std::fs::remove_file(folder.join("child")).unwrap();
    remove(&open_for_delete(&folder)).unwrap();
    assert!(!folder.exists());
}

#[test]
fn a_file_gets_one_more_name_and_never_takes_one() {
    let root = tempfile::tempdir().unwrap();
    let source = root.path().join("source");
    std::fs::write(&source, b"content").unwrap();
    std::fs::write(root.path().join("taken"), b"kept").unwrap();
    let parent = hold_parent(root.path()).unwrap();
    // As the extraction holds it, readable and shared.
    let file = File::open(&source).unwrap();
    let second = root.path().join("second");
    add_name(&file, &parent, &second).unwrap();
    add_name(&file, &parent, &root.path().join("taken")).unwrap_err();
    std::fs::write(&second, b"through the second").unwrap();
    assert_eq!(std::fs::read(&source).unwrap(), b"through the second");
    assert_eq!(std::fs::read(root.path().join("taken")).unwrap(), b"kept");
}
