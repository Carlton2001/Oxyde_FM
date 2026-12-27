use super::offers;

#[test]
fn an_archive_is_offered_as_any_local_file() {
    for path in [
        "C:/files/notes.txt",
        "C:/files/backup.zip",
        "C:/files/backup.7z",
        "C:/files/backup.part1.rar",
        "C:/files/backup.tar.gz",
        "C:/files/disk.iso",
    ] {
        assert!(offers(path, false), "{path}");
    }
}

#[test]
fn what_an_archive_holds_is_not_offered() {
    for path in [
        "C:/files/backup.zip/notes.txt",
        "C:/files/backup.zip/folder/inner.zip",
        "C:/files/backup.tar.gz/notes.txt",
    ] {
        assert!(!offers(path, false), "{path}");
    }
}

#[test]
fn folders_and_remote_files_are_not_offered() {
    assert!(!offers("C:/files/folder", true));
    assert!(!offers("C:/files/folder.zip", true));
    assert!(!offers("sftp://server/backup.zip", false));
}
