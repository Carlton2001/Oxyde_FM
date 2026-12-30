use super::*;

#[test]
fn passwords_are_remembered_per_archive() {
    let archive = Path::new("/tmp/oxyde-password-test.zip");
    assert!(for_archive(archive).is_none());
    remember(archive, ArchiveSecret::new("one".into()).unwrap());
    assert_eq!(for_archive(archive).unwrap().expose(), "one");
    assert!(for_archive(Path::new("/tmp/other.zip")).is_none());
    forget(archive);
    assert!(for_archive(archive).is_none());
}

#[cfg(target_os = "windows")]
#[test]
fn canonical_windows_paths_find_the_displayed_archive() {
    let archive = Path::new(r"C:\Users\Test\oxyde-canonical.7z");
    remember(archive, ArchiveSecret::new("two".into()).unwrap());
    assert_eq!(
        for_archive(Path::new(r"\\?\C:\Users\Test\oxyde-canonical.7z"))
            .unwrap()
            .expose(),
        "two"
    );
    assert_eq!(
        for_archive(Path::new("c:/users/test/OXYDE-canonical.7z"))
            .unwrap()
            .expose(),
        "two"
    );
    forget(Path::new(r"\\?\C:\Users\Test\oxyde-canonical.7z"));
    assert!(for_archive(archive).is_none());
    // As once resolved: looking for this server could take minutes.
    let shared = Path::new(r"\\server\share\a.zip");
    let secret = ArchiveSecret::new("three".into()).unwrap();
    remember_as(shared, None, secret);
    assert_eq!(
        for_archive(Path::new(r"\\?\UNC\server\share\a.zip"))
            .unwrap()
            .expose(),
        "three"
    );
    forget(shared);
}

#[test]
fn a_linked_folder_finds_the_password_remembered_for_its_real_path() {
    let root = tempfile::tempdir().unwrap();
    let real = root.path().join("real");
    std::fs::create_dir(&real).unwrap();
    std::fs::write(real.join("locked.zip"), b"zip").unwrap();
    // Stands for a mapped drive, a SUBST drive or a moved profile.
    let link = root.path().join("link");
    #[cfg(target_os = "windows")]
    crate::platform::windows_reparse_tests::junction(&link, &real);
    #[cfg(not(target_os = "windows"))]
    std::os::unix::fs::symlink(&real, &link).unwrap();
    let displayed = link.join("locked.zip");
    remember(&displayed, ArchiveSecret::new("four".into()).unwrap());
    let opened = std::fs::canonicalize(&displayed).unwrap();
    assert_eq!(for_archive(&opened).unwrap().expose(), "four");
    assert_eq!(for_archive(&displayed).unwrap().expose(), "four");
    // A wrong password found under the real path is forgotten everywhere.
    forget(&opened);
    assert!(for_archive(&displayed).is_none());
    assert!(for_archive(&opened).is_none());
    #[cfg(target_os = "windows")]
    std::fs::remove_dir(&link).unwrap();
}
