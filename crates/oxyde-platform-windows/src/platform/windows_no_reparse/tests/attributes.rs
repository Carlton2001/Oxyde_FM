use super::*;
use std::os::windows::fs::{MetadataExt, OpenOptionsExt};

/// Opened itself, for its attributes alone.
fn object(path: &Path) -> File {
    std::fs::OpenOptions::new()
        .access_mode(0x80)
        .custom_flags(0x0220_0000)
        .open(path)
        .unwrap()
}

#[test]
fn attributes_are_those_of_the_whole_description() {
    let folder = tempfile::tempdir().unwrap();
    let (file, directory) = (folder.path().join("file"), folder.path().join("directory"));
    std::fs::write(&file, b"x").unwrap();
    std::fs::create_dir(&directory).unwrap();
    let link = folder.path().join("link");
    let made = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .args([&link, &directory])
        .output()
        .unwrap();
    assert!(made.status.success());
    let mut read_only = std::fs::metadata(&file).unwrap().permissions();
    for readonly in [false, true] {
        read_only.set_readonly(readonly);
        std::fs::set_permissions(&file, read_only.clone()).unwrap();
        for path in [&file, &directory, &link] {
            let object = object(path);
            let expected = object.metadata().unwrap().file_attributes();
            assert_eq!(attributes(&object).unwrap(), expected, "{}", path.display());
        }
    }
    assert_eq!(attributes(&object(&link)).unwrap() & 0x410, 0x410);
    read_only.set_readonly(false);
    std::fs::set_permissions(&file, read_only).unwrap();
}
