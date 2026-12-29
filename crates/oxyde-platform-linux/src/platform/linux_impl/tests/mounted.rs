use super::*;
use std::fs::File;

#[test]
fn only_what_shows_another_volume_is_mounted() {
    let platform = LinuxPlatform;
    let root = File::open("/").unwrap();
    let mounted = |parent: &File, item: &str| {
        platform
            .is_mounted(parent, &File::open(item).unwrap())
            .unwrap()
    };
    assert!(mounted(&root, "/proc"));
    let temp = tempfile::tempdir().unwrap();
    let (folder, file) = (temp.path().join("folder"), temp.path().join("file"));
    std::fs::create_dir(&folder).unwrap();
    std::fs::write(&file, b"file").unwrap();
    let parent = File::open(temp.path()).unwrap();
    assert!(!mounted(&parent, folder.to_str().unwrap()));
    assert!(!mounted(&parent, file.to_str().unwrap()));
}
