use oxyde_platform_api::utils::get_file_attributes;
use std::fs;
use tempfile::tempdir;

#[test]
fn test_get_file_attributes_basic() {
    let dir = tempdir().unwrap();
    let file_path = dir.path().join("test.txt");
    fs::write(&file_path, "hello").unwrap();

    let metadata = fs::metadata(&file_path).unwrap();
    let (hidden, system, _) = get_file_attributes(&metadata, "test.txt");

    // On Windows, a new file is usually not hidden or system by default
    assert!(!hidden);
    assert!(!system);
}

#[cfg(not(target_os = "windows"))]
#[test]
fn linux_hides_dot_backup_and_listed_names_like_nautilus() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["plain.txt", ".dot", "notes.txt~", "listed"] {
        std::fs::write(dir.path().join(name), "").unwrap();
    }
    std::fs::write(dir.path().join(".hidden"), "listed\n").unwrap();
    let attributes = oxyde_platform_api::utils::visibility::DirectoryAttributes::load(dir.path());
    let hidden = |name: &str| {
        attributes
            .of(&std::fs::metadata(dir.path().join(name)).unwrap(), name)
            .0
    };
    assert!(!hidden("plain.txt"));
    assert!(hidden(".dot") && hidden("notes.txt~") && hidden("listed"));
}
