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
fn what_a_cancelled_operation_made_is_still_taken_back() {
    let Some(gio) = gio() else {
        return;
    };
    let side = Gvfs {
        gio,
        cancel: Default::default(),
    };
    // Cancelled during the change, it is given up.
    let during = side.taking_back();
    side.cancel.store(true, Ordering::Release);
    assert!(during.cancel.load(Ordering::Acquire));
    // Asked for after that, it goes on.
    assert!(!side.taking_back().cancel.load(Ordering::Acquire));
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

/// GVfs reaches both folders alike: only what the system needs is refused.
#[test]
fn a_folder_the_system_needs_is_out_of_reach_not_what_it_holds() {
    if rustix::process::geteuid().is_root() || !supported() {
        return;
    }
    let removed = |item| {
        reach(ProtectedChange::Remove {
            item: Path::new(item),
        })
    };
    assert!(!removed("/usr") && !removed("/etc"));
    assert!(removed("/etc/hostname") && removed("/usr/share"));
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

fn tracked(path: &Path) -> File {
    use rustix::fs::{Mode, OFlags};
    rustix::fs::open(path, OFlags::PATH | OFlags::NOFOLLOW, Mode::empty())
        .unwrap()
        .into()
}

/// As `gvfs_creates_renames_and_removes_as_root`.
#[test]
#[ignore]
fn gvfs_copies_replaces_links_and_removes_as_root() {
    use std::os::unix::fs::PermissionsExt;
    let folder = PathBuf::from(std::env::var_os("OXYDE_ADMIN_TEST_FOLDER").unwrap()).join("batch");
    let side = ask(folder.parent().unwrap(), &Default::default()).unwrap();
    side.create_folder(&folder).unwrap();
    let mine = tempfile::tempdir().unwrap();
    let copy = |name: &str, mode: u32| {
        let source = mine.path().join(name);
        std::fs::write(&source, name).unwrap();
        std::fs::set_permissions(&source, std::fs::Permissions::from_mode(mode)).unwrap();
        ProtectedCopy {
            private: false,
            mode: None,
            file: Arc::new(File::open(&source).unwrap()),
            source,
            path: folder.join(name),
        }
    };
    let begun = Arc::new(std::sync::Mutex::new(Vec::new()));
    let told = begun.clone();
    let control = Arc::new(BatchControl {
        begun: Some(Box::new(move |path| {
            told.lock().unwrap().push(path.to_path_buf());
        })),
        ..Default::default()
    });
    let modes = [
        ("plain", 0o644, 0o644),
        ("shared", 0o664, 0o644),
        ("secret", 0o600, 0o600),
        ("program", 0o6755, 0o755),
        // Out of a folder others may not enter.
        ("kept", 0o644, 0o600),
        // Out of an archive that closes it to everybody, and of one that shares it.
        ("closed", 0o600, 0),
        ("given", 0o600, 0o444),
    ];
    let mut files: Vec<_> = modes.iter().map(|it| copy(it.0, it.1)).collect();
    files[4].private = true;
    files[5].mode = Some(0);
    files[6].mode = Some(0o4464);
    let outcomes = side.copy_files(files.clone(), &control);
    for ((name, _, mode), (outcome, copy)) in modes.iter().zip(outcomes.iter().zip(&files)) {
        assert!(matches!(outcome, BatchOutcome::Done(_)), "{outcome:?}");
        let made = std::fs::metadata(folder.join(name)).unwrap();
        assert_eq!(made.mode() & 0o7777, *mode, "{name}");
        assert_eq!(made.uid(), 0);
        let source = copy.file.metadata().unwrap();
        assert_eq!(made.mtime(), source.mtime(), "{name}");
        assert_eq!(
            made.mtime_nsec() / 1000,
            source.mtime_nsec() / 1000,
            "{name}"
        );
    }
    assert_eq!(begun.lock().unwrap().len(), 7);
    for name in ["secret", "closed"] {
        let secret = folder.join(name);
        File::open(&secret).unwrap_err();
        let mut read = Vec::new();
        side.read(&secret, &mut |block| {
            read.extend_from_slice(block);
            Ok(())
        })
        .unwrap();
        assert_eq!(read, name.as_bytes());
    }
    // Taken: the next ones wait, and nothing is replaced.
    let outcomes = side.copy_files(vec![copy("plain", 0o644), copy("late", 0o644)], &control);
    assert!(matches!(outcomes[0], BatchOutcome::Failed(_)));
    assert!(matches!(outcomes[1], BatchOutcome::NotReached));
    side.replace_file(&folder.join("shared"), &folder.join("plain"))
        .unwrap();
    assert_eq!(std::fs::read(folder.join("plain")).unwrap(), b"shared");
    let link = folder.join("link");
    let target = LinkTarget::new(b"plain".to_vec(), 0);
    side.create_link(&link, &target).unwrap();
    assert_eq!(std::fs::read_link(&link).unwrap(), Path::new("plain"));
    let removal = |name: &str, proof: &str| ProtectedRemoval {
        path: folder.join(name),
        file: Arc::new(tracked(&folder.join(proof))),
        checked: None,
    };
    let outcomes = side.remove_files(vec![removal("plain", "program")], &control);
    assert!(matches!(outcomes[0], BatchOutcome::Failed(_)));
    let mut written = removal("program", "program");
    written.checked = Some((1, std::time::SystemTime::UNIX_EPOCH));
    let outcomes = side.remove_files(vec![written], &control);
    assert!(matches!(outcomes[0], BatchOutcome::Failed(_)));
    let all = [
        "link", "plain", "secret", "program", "kept", "closed", "given",
    ];
    let all = all.map(|name| removal(name, name));
    for outcome in side.remove_files(all.into(), &control) {
        assert!(matches!(outcome, BatchOutcome::Done(_)), "{outcome:?}");
    }
    // Given up in the middle of a file, and told so.
    let big = mine.path().join("big");
    File::create(&big).unwrap().set_len(4 << 30).unwrap();
    let copy = ProtectedCopy {
        private: false,
        mode: None,
        file: Arc::new(File::open(&big).unwrap()),
        source: big,
        path: folder.join("big"),
    };
    let control = Arc::new(BatchControl::default());
    let cancelled = control.clone();
    let canceller = std::thread::spawn(move || {
        while cancelled.bytes.load(Ordering::Relaxed) == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        cancelled.cancel.store(true, Ordering::Relaxed);
    });
    let outcomes = side.copy_files(vec![copy], &control);
    canceller.join().unwrap();
    assert!(!matches!(outcomes[0], BatchOutcome::Done(_)));
    assert!(control.bytes.load(Ordering::Relaxed) < 4 << 30);
    // Not even the backup GIO can make of a file replaced.
    side.remove_empty_folder(&folder).unwrap();
}
