use super::readable;

#[test]
fn items_inside_an_archive_are_readable_but_missing_and_staged_paths_are_not() {
    let folder = tempfile::tempdir().unwrap();
    let archive = folder.path().join("photos.tar.xz");
    std::fs::write(&archive, b"content is not read").unwrap();
    // An ordinary folder with an archive's suffix holds only what is on the disk.
    let look_alike = folder.path().join("folder.zip");
    std::fs::create_dir(&look_alike).unwrap();
    let readable = |path: std::path::PathBuf| readable(path.to_str().unwrap());

    assert!(readable(archive.clone()));
    assert!(readable(archive.join("summer").join("beach.jpg")));
    assert!(!readable(look_alike.join("beach.jpg")));
    assert!(!readable(folder.path().join("gone.zip").join("beach.jpg")));
    assert!(!readable(folder.path().join("not staged yet")));
}
