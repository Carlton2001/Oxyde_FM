use super::*;
use crate::systems::file_ops::portable::fake::{Phone, STORAGE};

fn numbered(base: &str) -> impl Iterator<Item = String> + '_ {
    (0..).map(move |number| match number {
        0 => base.to_owned(),
        number => format!("{base} ({number})"),
    })
}

#[test]
fn a_new_item_takes_the_first_free_name() {
    let phone = Phone::plug();
    phone.folder("New folder");
    phone.file("New file", b"kept");
    let path = |name| portable_path::child(STORAGE, name);

    let folder = create(STORAGE, true, numbered("New folder")).unwrap();
    let file = create(STORAGE, false, numbered("New file")).unwrap();
    assert_eq!(folder, path("New folder (1)"));
    assert_eq!(file, path("New file (1)"));
    assert_eq!(phone.content("New file (1)"), Some(Vec::new()));
    assert_eq!(phone.content("New file").unwrap(), b"kept");
    assert_eq!(
        phone.tree(),
        ["New file", "New file (1)", "New folder (1)/", "New folder/"]
    );
}

#[test]
fn an_item_is_renamed_in_its_folder_only() {
    let phone = Phone::plug();
    phone.folder("DCIM");
    let photo = phone.file("DCIM/a.jpg", b"a");
    phone.file("DCIM/taken.jpg", b"b");
    let named = |name: &str| format!("{STORAGE}/DCIM/{name}");

    assert!(matches!(
        rename(&photo, &named("taken.jpg")),
        Err(CommandError::IoError(message)) if message.contains("already exists")
    ));
    assert!(matches!(
        rename(&photo, &format!("{STORAGE}/a.jpg")),
        Err(CommandError::PathError(_))
    ));
    rename(&photo, &named("b.jpg")).unwrap();
    assert_eq!(phone.content("DCIM/b.jpg").unwrap(), b"a");
    assert!(phone.content("DCIM/a.jpg").is_none());
    assert!(matches!(
        rename(&photo, &named("c.jpg")),
        Err(CommandError::PathNotFound(_))
    ));
}

#[test]
fn a_file_opened_again_uses_its_copy_until_it_changes() {
    let phone = Phone::plug();
    let base = tempfile::tempdir().unwrap();
    let path = phone.file("notes.txt", b"first");

    let first = prepare_opening_in(base.path(), &path).unwrap();
    assert!(!first.complete);
    std::fs::write(&first.path, b"fir").unwrap();
    // A copy cut short is not one.
    let again = prepare_opening_in(base.path(), &path).unwrap();
    assert_eq!((again.complete, again.path.exists()), (false, false));
    std::fs::write(&again.path, b"first").unwrap();
    finish_opening(&again).unwrap();
    assert!(prepare_opening_in(base.path(), &path).unwrap().complete);

    phone.replace("notes.txt", b"second");
    let changed = prepare_opening_in(base.path(), &path).unwrap();
    assert!(!changed.complete);
    assert_ne!(changed.path, first.path);
    assert_eq!(std::fs::read(&first.path).unwrap(), b"first");
    set_read_only(&first.path, false).unwrap();
}

#[test]
fn the_copies_too_old_go_then_the_oldest_when_room_is_needed() {
    let now = SystemTime::now();
    let day = Duration::from_secs(24 * 60 * 60);
    let copies = || {
        [("recent", 1), ("old", 8), ("older", 2)]
            .map(|(name, days)| (now - days * day, 5, PathBuf::from(name)))
            .to_vec()
    };
    let dropped = |incoming| outdated(copies(), now, incoming, &OPENED);

    assert_eq!(dropped(0), [PathBuf::from("old")]);
    let names = ["old", "older"].map(PathBuf::from);
    assert_eq!(dropped(OPENED.bytes - 5), names);
    assert_eq!(dropped(OPENED.bytes).len(), 3);
}

#[test]
fn only_the_folders_of_copies_are_removed() {
    let base = tempfile::tempdir().unwrap();
    let copy = |name: &str| {
        let folder = base.path().join(name);
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("photo.jpg"), b"photo").unwrap();
        set_read_only(&folder.join("photo.jpg"), true).unwrap();
        folder
    };
    let copied = copy("00000000000000aa");
    let current = copy("00000000000000bb");
    let foreign = copy("something else");

    clean(base.path(), &current, OPENED.bytes + 1, &OPENED).unwrap();
    assert!(!copied.exists());
    assert!(current.exists() && foreign.exists());
    discard(&current).unwrap();
    discard(&foreign).unwrap();
}

#[test]
fn a_picture_looked_at_again_is_not_read_again_until_it_changes() {
    let base = tempfile::tempdir().unwrap();
    let photo = |modified| FileEntry {
        name: "photo.jpg".into(),
        path: portable_path::child(STORAGE, "photo.jpg"),
        size: 9,
        modified,
        ..Default::default()
    };
    let refused = |copy: &mut std::fs::File| {
        copy.write_all(b"half")?;
        Err(io::ErrorKind::NotConnected.into())
    };

    let copy = preview_copy_in(base.path(), &photo(1), |copy| {
        copy.write_all(b"converted by the phone")
    });
    let copy = copy.unwrap();
    assert_eq!(std::fs::read(&copy).unwrap(), b"converted by the phone");
    assert_eq!(
        preview_copy_in(base.path(), &photo(1), refused).unwrap(),
        copy
    );
    assert!(preview_copy_in(base.path(), &photo(2), refused).is_err());
    let left = std::fs::read_dir(base.path()).unwrap().count();
    assert_eq!(left, 1, "a transfer given up leaves nothing");
    set_read_only(&copy, false).unwrap();
}
