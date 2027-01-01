use super::*;

fn archive(folder: &Path, name: &str) -> PathBuf {
    let source = folder.join("source.txt");
    std::fs::write(&source, b"source").unwrap();
    let archive = folder.join(name);
    FileOperationManager::perform_compress(
        &mutation_operation("fast"),
        vec![source.clone()],
        Some(archive.clone()),
    )
    .unwrap();
    std::fs::remove_file(source).unwrap();
    archive
}

#[cfg(windows)]
#[test]
fn a_changed_archive_keeps_its_attributes_and_streams() {
    use std::os::windows::fs::{MetadataExt, OpenOptionsExt};
    const HIDDEN: u32 = 2;
    let directory = tempfile::tempdir().unwrap();
    let content = std::fs::read(archive(directory.path(), "plain.zip")).unwrap();
    let archive = directory.path().join("hidden.zip");
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .attributes(HIDDEN)
        .open(&archive)
        .unwrap();
    std::io::Write::write_all(&mut file, &content).unwrap();
    drop(file);
    let notes = format!("{}:notes", archive.display());
    std::fs::write(&notes, b"mine").unwrap();
    create_directory(&archive.join("folder"), "fast").unwrap();
    assert_ne!(std::fs::read(&archive).unwrap(), content);
    let attributes = std::fs::metadata(&archive).unwrap().file_attributes();
    assert_ne!(attributes & HIDDEN, 0);
    assert_eq!(std::fs::read(notes).unwrap(), b"mine");
}

#[cfg(unix)]
#[test]
fn a_changed_archive_keeps_its_permissions() {
    use std::os::unix::fs::PermissionsExt;
    let directory = tempfile::tempdir().unwrap();
    let archive = archive(directory.path(), "private.zip");
    for mode in [0o600, 0o664] {
        std::fs::set_permissions(&archive, std::fs::Permissions::from_mode(mode)).unwrap();
        create_directory(&archive.join(format!("{mode:o}")), "fast").unwrap();
        let now = std::fs::metadata(&archive).unwrap().permissions().mode();
        assert_eq!(now & 0o777, mode);
    }
}

#[cfg(unix)]
#[test]
fn an_archive_reached_through_a_link_is_changed_at_its_place() {
    let (data, desktop) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let real = archive(data.path(), "real.zip");
    let before = std::fs::read(&real).unwrap();
    let link = desktop.path().join("link.zip");
    std::os::unix::fs::symlink(&real, &link).unwrap();
    create_directory(&link.join("folder"), "fast").unwrap();
    assert_eq!(std::fs::read_link(&link).unwrap(), real);
    assert_ne!(std::fs::read(&real).unwrap(), before);
    let view = ArchiveWorkspace::open(link).unwrap();
    assert!(view.root().join("folder").is_dir());
    assert!(view.root().join("source.txt").is_file());
    for folder in [&data, &desktop] {
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }
}
