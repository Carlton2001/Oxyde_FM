use super::*;

fn given(name: &str) -> Option<String> {
    replaced(OsStr::new(name)).map(|name| name.into_string().unwrap())
}

#[test]
fn what_windows_refuses_becomes_an_underscore_and_spaces_at_the_end_go() {
    for (name, expected) in [
        ("a:b.txt", "a_b.txt"),
        ("<a>|\"b\"\\*\n?", "_a___b_____"),
        ("notes.", "notes_"),
        ("etc...", "etc.._"),
        ("notes  ", "notes"),
        ("notes. ", "notes_"),
    ] {
        assert_eq!(given(name).as_deref(), Some(expected), "{name:?}");
    }
    for name in ["été [1] 100%.txt", ".hidden", " a b", " "] {
        assert_eq!(given(name), None, "{name:?}");
    }
}

#[test]
fn a_volume_of_linux_keeps_its_names_and_is_not_tried() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("missing/below");
    for name in ["a:b", "notes.", "notes "] {
        assert_eq!(accepted(&folder, OsStr::new(name)), None);
    }
}

#[test]
fn a_trial_tells_what_a_folder_takes_and_leaves_nothing() {
    let root = tempfile::tempdir().unwrap();
    let folder = std::fs::File::open(root.path()).unwrap();
    let given = special(OsStr::new("a:b?:c. "));
    assert_eq!(tried(&folder, &given), Some(false));
    assert_eq!(tried(&folder, "/below"), Some(true));
    assert_eq!(std::fs::read_dir(root.path()).unwrap().count(), 0);
    // Neither a name too long nor a file in place of the folder says anything of the names.
    assert_eq!(tried(&folder, &"x".repeat(300)), None);
    let file = root.path().join("file");
    std::fs::write(&file, "").unwrap();
    assert_eq!(tried(&std::fs::File::open(file).unwrap(), &given), None);
}

#[test]
fn a_volume_is_tried_once_for_the_same_characters() {
    let volume = |name: &str| (u64::MAX, OsString::new(), special(OsStr::new(name)));
    // An answer that tells nothing is not kept.
    assert!(!known(volume("a:b?c"), |_| None));
    assert!(known(volume("a:b?c"), |_| Some(true)));
    assert!(known(volume("x?y:z:"), |_| unreachable!()));
    assert!(!known(volume("a:b."), |special| Some(special != ":.")));
}

#[test]
fn a_volume_under_trial_holds_up_no_other() {
    let volume = |number| (number, OsString::new(), special(OsStr::new("a|b")));
    let (told, done) = std::sync::mpsc::channel();
    let answer = known(volume(u64::MAX - 1), move |_| {
        std::thread::spawn(move || told.send(known(volume(u64::MAX - 2), |_| Some(true))));
        done.recv_timeout(Duration::from_secs(10)).ok()
    });
    assert!(answer);
}

/// Mounted images of FAT, exFAT and NTFS: `OXYDE_TEST_WINDOWS_NAMES=<mount>[:<mount>…]`.
#[test]
fn removable_media_get_names_they_take() {
    let Some(mounts) = std::env::var_os("OXYDE_TEST_WINDOWS_NAMES") else {
        return;
    };
    for mount in std::env::split_paths(&mounts) {
        let name = accepted(&mount.join("missing"), OsStr::new("a:b."));
        assert_eq!(name.as_deref(), Some(OsStr::new("a_b_")));
    }
}
