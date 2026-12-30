use super::*;
use crate::platform::windows_reparse_tests::junction;
use std::fs;

const DIRECTORY: u32 = 0x10;

/// The reparse data of a tag whose content nobody reads here.
fn data(tag: u32, content: &[u8]) -> Vec<u8> {
    let mut data = tag.to_le_bytes().to_vec();
    data.extend((content.len() as u32).to_le_bytes());
    data.extend(content);
    data
}

/// A symbolic link as `mklink` writes a relative one.
fn symlink(target: &str, attributes: u32) -> LinkTarget {
    let name: Vec<u8> = target.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let length = name.len() as u16;
    let mut content = Vec::new();
    for field in [0, length, length, length] {
        content.extend(field.to_le_bytes());
    }
    // SYMLINK_FLAG_RELATIVE.
    content.extend(1u32.to_le_bytes());
    content.extend(&name);
    content.extend(&name);
    LinkTarget::new(data(LINKS[0], &content), attributes)
}

fn hold(folder: &Path) -> File {
    super::super::windows_file_moves::hold_parent(folder).unwrap()
}

fn read(parent: &File, path: &Path) -> LinkTarget {
    let link = open(parent, path).unwrap();
    let metadata = link.metadata().unwrap();
    target(&link, &metadata).unwrap().unwrap()
}

/// Whether this account may create symbolic links, as administrators and the developer mode do.
fn creates_symlinks(root: &Path) -> bool {
    let created = create(&hold(root), &root.join("probe"), &symlink("x", 0), false);
    match created {
        Ok(_) => fs::remove_file(root.join("probe")).is_ok(),
        Err(error) => {
            assert_eq!(error.to_string(), LINK_RIGHT_MISSING);
            assert!(root.join("probe").symlink_metadata().is_err());
            false
        }
    }
}

#[test]
fn each_kind_of_link_is_written_as_it_was_read() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("witness"), b"outside").unwrap();
    junction(&root.path().join("junction"), &outside);
    let parent = hold(root.path());
    let mut kinds = vec![read(&parent, &root.path().join("junction"))];
    // A command of the Store, then a link of WSL.
    kinds.push(LinkTarget::new(data(LINKS[3], &[3, 0, 0, 0, 0, 0]), 0));
    kinds.push(LinkTarget::new(data(LINKS[2], b"\x02\0\0\0/etc"), 0));
    if creates_symlinks(root.path()) {
        kinds.push(symlink("outside", DIRECTORY));
        kinds.push(symlink(r"outside\witness", 0));
        kinds.push(symlink("missing", 0));
    }
    for (index, kind) in kinds.iter().enumerate() {
        let path = root.path().join(format!("copy-{index}"));
        let created = create(&parent, &path, kind, false).unwrap();
        let metadata = created.metadata().unwrap();
        assert_eq!(target(&created, &metadata).unwrap().unwrap(), *kind);
        let copied = read(&parent, &path);
        assert_eq!(copied, *kind);
        assert_eq!(copied.data(), kind.data());
        drop(created);
        let taken = create(&parent, &path, kind, false).unwrap_err();
        assert_eq!(taken.kind(), io::ErrorKind::AlreadyExists);
        remove(&parent, &path, &mut |_| Ok(())).unwrap();
        assert!(path.symlink_metadata().is_err());
    }
    assert_eq!(fs::read(outside.join("witness")).unwrap(), b"outside");
}

#[test]
fn a_file_link_and_a_folder_link_to_one_place_differ() {
    let file = symlink("place", 0x20);
    assert_eq!(file, symlink("place", 0x80));
    assert_ne!(file, symlink("place", DIRECTORY));
    assert_ne!(file, symlink("elsewhere", 0x20));
}

#[test]
fn what_belongs_to_a_driver_is_no_link() {
    let root = tempfile::tempdir().unwrap();
    let parent = hold(root.path());
    // A socket, which WSL and Windows programs create.
    let socket = LinkTarget::new(data(0x8000_0023, &[]), 0);
    let created = create(&parent, &root.path().join("socket"), &socket, false).unwrap();
    assert!(target(&created, &created.metadata().unwrap()).is_none());
    fs::write(root.path().join("file"), b"ordinary").unwrap();
    let file = open(&parent, &root.path().join("file")).unwrap();
    assert!(target(&file, &file.metadata().unwrap()).is_none());
}

#[test]
fn a_new_link_keeps_its_date_and_the_attributes_that_hide_it() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    junction(&root.path().join("junction"), &outside);
    let parent = hold(root.path());
    let plain = read(&parent, &root.path().join("junction"));
    assert!(!plain.is_compatibility());
    let date = std::time::UNIX_EPOCH + std::time::Duration::new(1_000_000_000, 700);
    let hidden = LinkTarget::new(plain.data().to_vec(), DIRECTORY | 0x2 | 0x4);
    let hidden = hidden.dated(Some(date));
    create(&parent, &root.path().join("hidden"), &hidden, false).unwrap();
    let copied = read(&parent, &root.path().join("hidden"));
    assert!(copied.is_compatibility());
    assert_eq!(copied.attributes() & 0x416, 0x416);
    assert_eq!(copied.modified(), Some(date));
    let created = root.path().join("hidden").symlink_metadata().unwrap();
    assert_eq!(created.modified().unwrap(), date);
    assert_eq!(copied, plain);
}

/// Those of Windows are closed to listing, as some lead back to the folder that holds them.
#[test]
fn a_link_kept_for_old_programs_stays_closed_to_listing() {
    let root = tempfile::tempdir().unwrap();
    let parent = hold(root.path());
    junction(&root.path().join("junction"), root.path());
    let plain = read(&parent, &root.path().join("junction"));
    let link = root.path().join("link");
    let hidden = LinkTarget::new(plain.data().to_vec(), DIRECTORY | 0x2 | 0x4);
    create(&parent, &link, &hidden, false).unwrap();
    assert_eq!(read(&parent, &link).rights(), None);
    let rights = |path: &Path| {
        let mut icacls = std::process::Command::new("icacls");
        let shown = icacls.arg(path).arg("/L").output().unwrap().stdout;
        let shown = String::from_utf8_lossy(&shown).into_owned();
        shown.replace(&path.to_string_lossy().into_owned(), "")
    };
    let open = rights(&link);
    let mut icacls = std::process::Command::new("icacls");
    icacls.arg(&link).args(["/deny", "*S-1-1-0:(RD)", "/L"]);
    assert!(icacls.output().unwrap().status.success());
    let closed = read(&parent, &link);
    assert!(closed.rights().is_some());
    let copy = root.path().join("copy");
    create(&parent, &copy, &closed, false).unwrap();
    assert_eq!(read(&parent, &copy).rights(), closed.rights());
    assert_eq!(rights(&copy), rights(&link));
    assert_ne!(rights(&copy), open);
    let refused = fs::read_dir(&copy).unwrap_err();
    assert_eq!(refused.kind(), io::ErrorKind::PermissionDenied);
    // It does not keep Oxyde from removing it, only `TempDir`.
    remove(&parent, &copy, &mut |_| Ok(())).unwrap();
    remove(&parent, &link, &mut |_| Ok(())).unwrap();
}

#[test]
fn a_link_takes_the_place_of_a_file_or_a_link_and_never_of_a_folder() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("witness"), b"outside").unwrap();
    let source = root.path().join("source");
    junction(&source, &outside);
    let parent = hold(root.path());
    let link = read(&parent, &source);
    let place = root.path().join("place");
    let set: [&dyn Fn(); 3] = [
        &|| fs::write(&place, b"replaced").unwrap(),
        &|| {
            fs::write(&place, b"replaced").unwrap();
            let mut permissions = fs::metadata(&place).unwrap().permissions();
            permissions.set_readonly(true);
            fs::set_permissions(&place, permissions).unwrap();
        },
        &|| junction(&place, root.path()),
    ];
    for prepare in set {
        prepare();
        create(&parent, &place, &link, true).unwrap();
        assert_eq!(read(&parent, &place), link);
        remove(&parent, &place, &mut |_| Ok(())).unwrap();

        prepare();
        let moved = rename(&parent, &source, &parent, &place, true).unwrap();
        assert_eq!(read(&parent, &place), link);
        drop(moved);
        rename(&parent, &place, &parent, &source, false).unwrap();
    }
    fs::create_dir(&place).unwrap();
    create(&parent, &place, &link, true).unwrap_err();
    rename(&parent, &source, &parent, &place, true).unwrap_err();
    assert!(!fs::symlink_metadata(&place).unwrap().is_symlink());
    assert_eq!(read(&parent, &source), link);
    // Nothing staged stays.
    let mut names: Vec<_> = fs::read_dir(root.path())
        .unwrap()
        .map(|entry| entry.unwrap().file_name())
        .collect();
    names.sort();
    assert_eq!(names, ["outside", "place", "source"]);
    assert_eq!(fs::read(outside.join("witness")).unwrap(), b"outside");
}

#[test]
fn only_the_link_accepted_is_removed() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("witness"), b"outside").unwrap();
    let link = root.path().join("link");
    junction(&link, &outside);
    let parent = hold(root.path());
    let refused = remove(&parent, &link, &mut |_| {
        Err(io::Error::other("another one"))
    });
    assert_eq!(refused.unwrap_err().to_string(), "another one");
    assert!(link.symlink_metadata().unwrap().is_symlink());
    // Its name cannot go to another object while it is checked.
    remove(&parent, &link, &mut |_| {
        assert!(fs::rename(&link, root.path().join("away")).is_err());
        Ok(())
    })
    .unwrap();
    remove(&parent, &outside, &mut |_| Ok(())).unwrap_err();
    assert_eq!(fs::read(outside.join("witness")).unwrap(), b"outside");
}

#[test]
#[ignore = "requires OXYDE_TEST_WSL, the name of a WSL distribution"]
fn native_wsl_holds_no_link_and_nothing_is_left_of_one() {
    let distribution = std::env::var("OXYDE_TEST_WSL").expect("set OXYDE_TEST_WSL");
    let folder = format!(r"\\wsl.localhost\{distribution}\var\tmp");
    let root = tempfile::tempdir_in(folder).unwrap();
    let parent = hold(root.path());
    let linux = |attributes| LinkTarget::new(data(LINKS[2], b"\x02\0\0\0/etc"), attributes);
    for target in [
        symlink("x", 0),
        symlink("x", DIRECTORY),
        linux(0),
        linux(DIRECTORY),
    ] {
        let error = create(&parent, &root.path().join("link"), &target, false).unwrap_err();
        assert_eq!(error.to_string(), LINKS_NOT_HELD);
        assert_eq!(fs::read_dir(root.path()).unwrap().count(), 0);
    }
}

/// Only the administrators of a computer create links through its shares.
#[test]
fn a_share_that_refuses_a_link_is_told_as_a_volume_without_any() {
    let root = tempfile::tempdir().unwrap();
    let outside = root.path().join("outside");
    fs::create_dir(&outside).unwrap();
    junction(&root.path().join("junction"), &outside);
    let link = read(&hold(root.path()), &root.path().join("junction"));
    let local = root.path().to_str().unwrap().replacen(":\\", "$\\", 1);
    let share = std::path::PathBuf::from(format!(r"\\localhost\{local}"));
    if share.read_dir().is_err() {
        return;
    }
    let parent = hold(&share);
    for target in [link, symlink("x", 0)] {
        match create(&parent, &share.join("new"), &target, false) {
            Ok(created) => {
                drop(created);
                remove(&parent, &share.join("new"), &mut |_| Ok(())).unwrap();
            }
            Err(error) => assert_eq!(error.to_string(), LINKS_NOT_HELD),
        }
        assert!(root.path().join("new").symlink_metadata().is_err());
    }
}

#[test]
fn a_link_made_from_a_text_is_the_one_mklink_writes() {
    for (text, attributes) in [("../là/file", 0), ("sub/folder", DIRECTORY)] {
        let written = symlink(&text.replace('/', "\\"), attributes);
        let made = relative(text, attributes == DIRECTORY);
        assert_eq!(made, written);
        assert_eq!(made.data(), written.data());
    }
}
