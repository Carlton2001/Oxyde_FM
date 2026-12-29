use super::*;

#[test]
fn a_path_keeps_its_bytes_in_the_uri() {
    use std::ffi::OsStr;
    let path = Path::new(OsStr::from_bytes(b"/opt/a b/\xC3\xA9%\xFF#?.txt"));
    assert_eq!(admin_uri(path), "admin:///opt/a%20b/%C3%A9%25%FF%23%3F.txt");
}

#[test]
fn a_refusal_before_the_change_is_not_one_of_root() {
    let failure = |code| Failure {
        code: Some(code),
        message: String::new(),
    };
    assert!(matches!(
        asked(failure(PERMISSION_DENIED)),
        AdministratorError::Unavailable(_)
    ));
    assert!(matches!(
        asked(failure(CANCELLED)),
        AdministratorError::Declined
    ));
    assert!(matches!(
        changed(failure(PERMISSION_DENIED)),
        AdministratorError::Refused(_)
    ));
    // Given up during the change, root may have made it.
    for code in [NOT_MOUNTED, CANCELLED] {
        assert!(matches!(
            changed(failure(code)),
            AdministratorError::Lost(_)
        ));
    }
    match changed(failure(EXISTS)) {
        AdministratorError::Failed(error) => {
            assert_eq!(error.kind(), io::ErrorKind::AlreadyExists)
        }
        error => panic!("{error:?}"),
    }
}

#[test]
fn a_place_of_the_user_is_out_of_reach() {
    let home = tempfile::tempdir().unwrap();
    assert!(!reach(ProtectedChange::AddFile {
        folder: home.path()
    }));
    assert!(!reach(ProtectedChange::AddFile {
        folder: Path::new("/proc")
    }));
}

/// Needs a session bus, GVfs and a polkit rule agreeing without a password, and changes
/// `OXYDE_ADMIN_TEST_FOLDER`, an empty folder of root's: run by hand.
#[test]
#[ignore]
fn gvfs_creates_renames_and_removes_as_root() {
    let folder = PathBuf::from(std::env::var_os("OXYDE_ADMIN_TEST_FOLDER").unwrap());
    let change = ProtectedChange::AddFile { folder: &folder };
    assert!(reach(change));
    let side = ask(&folder, &Default::default()).unwrap();
    let contents = tempfile::NamedTempFile::new().unwrap();
    let bytes = vec![7u8; BLOCK + 5];
    std::fs::write(contents.path(), &bytes).unwrap();
    let file = folder.join("é %.txt");
    side.create_file(&file, Some(contents.path())).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    let taken = |error| match error {
        AdministratorError::Failed(error) => error.kind(),
        error => panic!("{error:?}"),
    };
    assert_eq!(
        taken(side.create_file(&file, None).unwrap_err()),
        io::ErrorKind::AlreadyExists
    );
    let made = folder.join("folder");
    side.create_folder(&made).unwrap();
    let error = side.rename(&made, &file, false).unwrap_err();
    assert_eq!(taken(error), io::ErrorKind::AlreadyExists);
    let renamed = folder.join("renamed");
    side.rename(&made, &renamed, false).unwrap();
    side.rename(&file, &folder.join("other"), false).unwrap();
    assert!(renamed.is_dir() && !made.exists() && !file.exists());
    let inside = renamed.join("inside");
    side.create_file(&inside, None).unwrap();
    assert_eq!(
        taken(side.remove_empty_folder(&renamed).unwrap_err()),
        io::ErrorKind::DirectoryNotEmpty
    );
    // Only folders are removed: `inside`, `renamed` and `other` are left to whoever runs this.
    let other = folder.join("other");
    assert_eq!(
        taken(side.remove_empty_folder(&other).unwrap_err()),
        io::ErrorKind::NotADirectory
    );
    assert!(other.is_file());
    let bare = folder.join("bare");
    side.create_folder(&bare).unwrap();
    side.remove_empty_folder(&bare).unwrap();
    assert!(!bare.exists());
}
