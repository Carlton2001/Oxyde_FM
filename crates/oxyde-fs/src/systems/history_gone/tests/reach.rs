use super::*;
use std::fs;

#[test]
fn an_item_is_gone_only_where_its_volume_answers() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("folder");
    fs::create_dir_all(folder.join("inner")).unwrap();
    let path = folder.join("inner/item");
    fs::write(&path, b"item").unwrap();
    let created = HistoryFileIdentity::from_file(&fs::File::open(&path).unwrap()).unwrap();
    assert!(!gone(&path, Some(created)));
    fs::remove_file(&path).unwrap();
    assert!(gone(&path, Some(created)));
    assert!(!gone(&path, None));
    // Its folder answers, on a share too.
    assert!(gone_from(&path, created.volume(), &|_| true));
    // Another volume answers in its place: that of a mount point left empty.
    assert!(!gone_from(&path, created.volume() ^ 1, &|_| false));
    // Deleted with its folders.
    fs::remove_dir_all(&folder).unwrap();
    assert!(gone(&path, Some(created)));
    assert!(!gone_from(&path, created.volume() ^ 1, &|_| false));
    // Or with the share or the phone that GVfs showed there, in the same volume.
    assert!(!gone_from(&path, created.volume(), &|_| true));
    // Something else has the name of its folder.
    fs::write(&folder, b"file").unwrap();
    assert!(!gone_from(&path, created.volume() ^ 1, &|_| false));
}

/// No volume at all answers for a drive that is not there.
#[cfg(windows)]
#[test]
fn an_item_of_an_absent_drive_is_out_of_reach() {
    let root = tempfile::tempdir().unwrap();
    let here = HistoryFileIdentity::from_file(&{
        let path = root.path().join("item");
        fs::write(&path, b"item").unwrap();
        fs::File::open(&path).unwrap()
    })
    .unwrap();
    let absent = ('A'..='Z')
        .map(|letter| format!(r"{letter}:\"))
        .find(|drive| !Path::new(drive).exists())
        .expect("a free drive letter");
    let item = Path::new(&absent).join(r"folder\item");
    assert!(!gone(&item, Some(here)));
    let share = Path::new(r"\\localhost\oxyde no such share\folder\item");
    assert!(!gone(share, Some(here)));
}
