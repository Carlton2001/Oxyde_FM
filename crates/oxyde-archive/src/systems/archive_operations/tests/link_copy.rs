use super::*;
use std::os::unix::{ffi::OsStrExt, fs::symlink};
fn linked_folder(root: &Path) -> (PathBuf, PathBuf) {
    let source = root.join("source");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::write(source.join("data.txt"), b"data").unwrap();
    symlink(
        std::ffi::OsStr::from_bytes(b"caf\xe9"),
        source.join("not-text"),
    )
    .unwrap();
    let target = root.join("target");
    std::fs::create_dir(&target).unwrap();
    (source, target)
}

#[::core::prelude::v1::test]
fn a_target_that_is_no_text_is_refused_before_any_archive_exists() {
    let root = tempfile::tempdir().unwrap();
    let (source, target) = linked_folder(root.path());
    let archive = target.join("source.zip");
    let op = Arc::new(Mutex::new(FileOperation::new(
        FileOpType::Compress,
        vec![source.clone()],
        Some(archive.clone()),
        None,
    )));
    let error =
        FileOperationManager::perform_compress(&op, vec![source], Some(archive)).unwrap_err();
    assert!(
        crate::models::error::ArchiveLinkRefusal::from_message(&error).is_some(),
        "{error}"
    );
    assert_eq!(std::fs::read_dir(&target).unwrap().count(), 0);
}
