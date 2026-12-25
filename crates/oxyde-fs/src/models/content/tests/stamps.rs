use super::*;
use std::fs::{File, FileTimes, Permissions};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;

/// None where the volume of the temporary folder proves nothing.
fn stamped(content: &[u8]) -> Option<(tempfile::TempDir, PathBuf, File, FileStamp)> {
    let root = tempfile::tempdir().unwrap();
    let path = root.path().join("file");
    std::fs::write(&path, content).unwrap();
    let file = File::open(&path).unwrap();
    let stamp = FileStamp::of(&file).unwrap()?;
    Some((root, path, file, stamp))
}

fn write_over(path: &std::path::Path, content: &[u8]) {
    let mut file = File::options().write(true).open(path).unwrap();
    file.write_all(content).unwrap();
}

#[test]
fn a_file_keeps_its_stamp_until_something_touches_it() {
    let Some((_root, path, file, stamp)) = stamped(b"content") else {
        return;
    };
    std::fs::read(&path).unwrap();
    assert_eq!(FileStamp::of(&file).unwrap(), Some(stamp));
    std::fs::set_permissions(&path, Permissions::from_mode(0o600)).unwrap();
    let touched = FileStamp::of(&file).unwrap().unwrap();
    assert_ne!(touched, stamp);
    assert!(touched.dated_as(&stamp));
}

#[test]
fn a_write_whose_date_is_put_back_still_changes_the_stamp() {
    let Some((_root, path, file, stamp)) = stamped(b"content") else {
        return;
    };
    let modified = file.metadata().unwrap().modified().unwrap();
    write_over(&path, b"CONTENT");
    File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_times(FileTimes::new().set_modified(modified))
        .unwrap();
    let written = FileStamp::of(&file).unwrap().unwrap();
    assert!(written.dated_as(&stamp));
    assert_ne!(written, stamp);
}

#[test]
fn a_rename_is_followed_but_not_a_write_nor_another_file() {
    let Some((root, path, file, stamp)) = stamped(b"content") else {
        return;
    };
    let moved = root.path().join("moved");
    std::fs::rename(&path, &moved).unwrap();
    let renamed = stamp.renamed(&file).unwrap().unwrap();
    assert_eq!(FileStamp::of(&file).unwrap(), Some(renamed));

    let twin = root.path().join("twin");
    std::fs::copy(&moved, &twin).unwrap();
    let modified = file.metadata().unwrap().modified().unwrap();
    let twin = File::options().write(true).open(&twin).unwrap();
    twin.set_times(FileTimes::new().set_modified(modified))
        .unwrap();
    assert_eq!(stamp.renamed(&twin).unwrap(), None);

    write_over(&moved, b"longer content");
    assert_eq!(stamp.renamed(&file).unwrap(), None);
}
