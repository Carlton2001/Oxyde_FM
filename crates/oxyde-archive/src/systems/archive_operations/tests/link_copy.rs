use super::*;
use std::os::unix::fs::symlink;
fn linked_folder(root: &Path) -> (PathBuf, PathBuf) {
    let source = root.join("source");
    let outside = root.join("outside");
    std::fs::create_dir_all(&source).unwrap();
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(source.join("data.txt"), b"data").unwrap();
    std::fs::write(outside.join("witness"), b"outside").unwrap();
    symlink("data.txt", source.join("to-file")).unwrap();
    symlink(&outside, source.join("to-folder")).unwrap();
    symlink("missing", source.join("broken")).unwrap();
    let target = root.join("target");
    std::fs::create_dir(&target).unwrap();
    (source, target)
}

#[::core::prelude::v1::test]
fn compressing_links_is_refused_before_any_archive_exists() {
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
