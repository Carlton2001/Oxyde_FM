use super::*;

/// A folder on the home trash's file system, so that tests use the home trash.
fn folder() -> tempfile::TempDir {
    let data = dirs::data_dir().unwrap();
    std::fs::create_dir_all(&data).unwrap();
    tempfile::tempdir_in(data).unwrap()
}

/// Removes an entry a test created, content and record.
fn discard(content: &Path) {
    let trash = content.parent().unwrap().parent().unwrap();
    let mut record = content.file_name().unwrap().to_os_string();
    record.push(".trashinfo");
    let _ = std::fs::remove_dir_all(content).or_else(|_| std::fs::remove_file(content));
    std::fs::remove_file(trash.join("info").join(record)).unwrap();
}

fn record_of(content: &Path) -> String {
    let mut record = content.file_name().unwrap().to_os_string();
    record.push(".trashinfo");
    std::fs::read_to_string(
        content
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("info")
            .join(record),
    )
    .unwrap()
}

#[test]
fn an_item_goes_to_a_new_entry_with_its_record() {
    let root = folder();
    let first = root.path().join("même nom.txt");
    std::fs::write(&first, b"first").unwrap();
    let sent = send(&first, None).unwrap();
    assert!(!first.exists());
    assert_eq!(std::fs::read(&sent.content).unwrap(), b"first");
    let record = record_of(&sent.content);
    assert!(record.starts_with("[Trash Info]\nPath=/"), "{record}");
    assert!(
        record.contains("m%C3%AAme%20nom.txt\nDeletionDate="),
        "{record}"
    );
    // The same name again takes the next free entry.
    std::fs::write(&first, b"second").unwrap();
    let again = send(&first, None).unwrap();
    assert_ne!(again.content, sent.content);
    assert_eq!(std::fs::read(&again.content).unwrap(), b"second");
    let listed = super::super::listing::list().unwrap();
    for content in [&sent.content, &again.content] {
        assert!(
            listed
                .iter()
                .any(
                    |item| super::super::content_path(item).as_deref() == Some(content.as_path())
                        && item.original_path() == first
                ),
            "{content:?}"
        );
        discard(content);
    }
}

#[test]
fn another_object_in_the_expected_place_stays() {
    let root = folder();
    let path = root.path().join("doc.txt");
    std::fs::write(&path, b"deleted").unwrap();
    let expected = HistoryFileIdentity::from_file(&File::open(&path).unwrap()).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::write(root.path().join("other"), b"keeps the inode busy").unwrap();
    std::fs::write(&path, b"replacement").unwrap();
    assert!(matches!(
        send(&path, Some(expected)),
        Err(SendError::Changed)
    ));
    assert_eq!(std::fs::read(&path).unwrap(), b"replacement");
    let current = HistoryFileIdentity::from_file(&File::open(&path).unwrap()).unwrap();
    let sent = send(&path, Some(current)).unwrap();
    discard(&sent.content);
}

#[test]
fn folders_and_links_go_whole_and_unfollowed() {
    let root = folder();
    let tree = root.path().join("tree");
    std::fs::create_dir_all(tree.join("sub")).unwrap();
    std::fs::write(tree.join("sub/file"), b"inside").unwrap();
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&tree, &link).unwrap();
    let link_sent = send(&link, None).unwrap();
    assert!(tree.join("sub/file").exists());
    assert!(std::fs::symlink_metadata(&link_sent.content)
        .unwrap()
        .file_type()
        .is_symlink());
    let tree_sent = send(&tree, None).unwrap();
    assert_eq!(
        std::fs::read(tree_sent.content.join("sub/file")).unwrap(),
        b"inside"
    );
    discard(&link_sent.content);
    discard(&tree_sent.content);
}

#[test]
fn an_item_in_the_trash_is_refused() {
    let root = folder();
    let path = root.path().join("once");
    std::fs::write(&path, b"x").unwrap();
    let sent = send(&path, None).unwrap();
    assert!(send(&sent.content, None).is_err());
    discard(&sent.content);
}

/// A mount that goes with this.
struct Mounted(std::ffi::CString);

impl Mounted {
    /// Only an administrator of a mount namespace can mount: `unshare --map-root-user
    /// --mount` runs these tests as one.
    fn new(source: &std::ffi::CStr, target: &Path, flags: libc::c_ulong) -> Option<Self> {
        let target = std::ffi::CString::new(target.as_os_str().as_bytes()).unwrap();
        // SAFETY: strings that live for the call.
        let mounted = unsafe {
            libc::mount(
                source.as_ptr(),
                target.as_ptr(),
                c"tmpfs".as_ptr(),
                flags,
                std::ptr::null(),
            )
        };
        (mounted == 0).then_some(Self(target))
    }
}

impl Drop for Mounted {
    fn drop(&mut self) {
        // SAFETY: the path mounted by `new`.
        unsafe { libc::umount2(self.0.as_ptr(), libc::MNT_DETACH) };
    }
}

/// Another file system has its own trash at its root, whose records follow the drive to the
/// other places it is mounted at.
#[test]
fn another_file_system_uses_its_own_trash() {
    let root = tempfile::tempdir().unwrap();
    let (first, second) = (root.path().join("first"), root.path().join("second"));
    std::fs::create_dir(&first).unwrap();
    std::fs::create_dir(&second).unwrap();
    let Some(drive) = Mounted::new(c"tmpfs", &first, 0) else {
        return;
    };
    let deep = first.join("a/b");
    std::fs::create_dir_all(&deep).unwrap();
    std::fs::write(deep.join("file é"), b"x").unwrap();
    let sent = send(&deep.join("file é"), None).unwrap();
    let uid = rustix::process::getuid().as_raw();
    assert_eq!(
        sent.content,
        first.join(format!(".Trash-{uid}/files/file é"))
    );
    assert!(
        record_of(&sent.content).contains("\nPath=a/b/file%20%C3%A9\n"),
        "{}",
        record_of(&sent.content)
    );
    let source = std::ffi::CString::new(first.as_os_str().as_bytes()).unwrap();
    let _elsewhere = Mounted::new(&source, &second, libc::MS_BIND).unwrap();
    drop(drive);
    let content = second.join(format!(".Trash-{uid}/files/file é"));
    let listed = super::super::listing::list().unwrap();
    let item = listed
        .iter()
        .find(|item| super::super::content_path(item).as_deref() == Some(content.as_path()))
        .unwrap();
    assert_eq!(item.original_path(), second.join("a/b/file é"));
    super::super::restore(item).unwrap();
    assert_eq!(std::fs::read(second.join("a/b/file é")).unwrap(), b"x");
}

/// One with a name that is not UTF-8 leaves the others, and the next listings, as they are.
#[test]
fn a_mount_named_in_another_encoding_has_a_trash_like_the_others() {
    let root = folder();
    let place = root.path().join(OsStr::from_bytes(b"caf\xE9"));
    std::fs::create_dir(&place).unwrap();
    let Some(drive) = Mounted::new(c"tmpfs", &place, 0) else {
        return;
    };
    let home = root.path().join("home");
    std::fs::write(&home, b"home").unwrap();
    std::fs::write(place.join("there"), b"there").unwrap();
    let home_sent = send(&home, None).unwrap();
    let sent = send(&place.join("there"), None).unwrap();
    let original = |content: &Path| {
        super::super::listing::list()
            .unwrap()
            .iter()
            .find(|item| super::super::content_path(item).as_deref() == Some(content))
            .map(|item| item.original_path())
    };
    for _ in 0..2 {
        assert_eq!(original(&home_sent.content), Some(home.clone()));
        assert_eq!(original(&sent.content), Some(place.join("there")));
    }
    drop(drive);
    assert_eq!(original(&home_sent.content), Some(home));
    discard(&home_sent.content);
}

#[test]
fn a_name_too_long_for_its_record_is_shortened_in_the_trash_alone() {
    let root = folder();
    let path = root.path().join("名".repeat(85));
    let mut contents = Vec::new();
    for content in [b"first", b"again"] {
        std::fs::write(&path, content).unwrap();
        contents.push(send(&path, None).unwrap().content);
    }
    let listed = super::super::listing::list().unwrap();
    for content in &contents {
        assert!(content.file_name().unwrap().to_str().is_some());
        assert!(listed
            .iter()
            .any(
                |item| super::super::content_path(item).as_deref() == Some(content.as_path())
                    && item.original_path() == path
            ));
    }
    discard(&contents[1]);
    let first = listed
        .iter()
        .find(|item| super::super::content_path(item).as_deref() == Some(contents[0].as_path()))
        .unwrap();
    super::super::restore(first).unwrap();
    assert_eq!(std::fs::read(&path).unwrap(), b"first");
}

#[test]
fn names_keep_room_for_their_number_and_record() {
    let bytes = |name: &str, index| candidate(OsStr::new(name), index).as_bytes().len();
    assert_eq!(candidate(OsStr::new("a.txt"), 1), "a.txt");
    assert_eq!(candidate(OsStr::new("a.txt"), 12), "a.txt.12");
    assert_eq!(bytes(&"a".repeat(245), 1), 245);
    for index in [1, 2, NAMES] {
        for name in ["a".repeat(255), "é".repeat(127), "名".repeat(85)] {
            let length = bytes(&name, index);
            assert!((240..=245).contains(&length), "{length}");
            assert!(candidate(OsStr::new(&name), index).to_str().is_some());
        }
    }
}

#[test]
fn an_item_reached_past_a_link_that_lies_in_the_trash_is_trashed_from_its_own_folder() {
    let root = folder();
    let ordinary = root.path().join("ordinary");
    std::fs::create_dir(&ordinary).unwrap();
    std::fs::write(ordinary.join("item"), b"x").unwrap();
    let link = root.path().join("link");
    std::os::unix::fs::symlink(&ordinary, &link).unwrap();
    let link = send(&link, None).unwrap();
    let sent = send(&link.content.join("item"), None).unwrap();
    assert!(!ordinary.join("item").exists());
    let original = std::fs::canonicalize(&ordinary).unwrap().join("item");
    let record = record_of(&sent.content);
    assert!(
        record.contains(&format!("Path={}\n", original.display())),
        "{record}"
    );
    discard(&sent.content);
    // The link itself, and an item of the trash, stay where they are.
    assert!(send(&link.content, None).is_err());
    discard(&link.content);
}

#[test]
fn an_item_reached_past_a_link_to_the_home_trash_is_refused() {
    let root = folder();
    let path = root.path().join("once");
    std::fs::write(&path, b"x").unwrap();
    let sent = send(&path, None).unwrap();
    let link = root.path().join("link");
    std::os::unix::fs::symlink(sent.content.parent().unwrap(), &link).unwrap();
    assert!(send(&link.join(sent.content.file_name().unwrap()), None).is_err());
    assert!(sent.content.exists());
    let resolved = std::fs::canonicalize(sent.content.parent().unwrap()).unwrap();
    assert!(in_home_trash(&resolved));
    assert!(!in_home_trash(resolved.parent().unwrap()));
    discard(&sent.content);
}
