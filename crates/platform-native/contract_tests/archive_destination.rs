use oxyde_platform_api::utils::archive_security::ExtractionRoot;
use std::fs;

#[test]
fn rejects_a_parent_that_is_not_a_directory() {
    let dir = tempfile::tempdir().unwrap();
    fs::write(dir.path().join("parent"), b"file").unwrap();
    let root = ExtractionRoot::new(dir.path()).unwrap();
    assert!(root.destination("parent/file", false).is_err());
}

#[cfg(target_os = "windows")]
#[test]
fn held_parents_cannot_be_renamed_during_extraction() {
    let dir = tempfile::tempdir().unwrap();
    let root = ExtractionRoot::new(dir.path()).unwrap();
    let destination = root.destination("parent/file", false).unwrap();
    assert!(fs::rename(dir.path().join("parent"), dir.path().join("replaced")).is_err());
    drop(destination);
    drop(root);
    fs::rename(dir.path().join("parent"), dir.path().join("replaced")).unwrap();
}
