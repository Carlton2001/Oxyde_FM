use super::{named_as_member, Export};
use std::path::PathBuf;

fn text(path: PathBuf) -> String {
    path.to_str().unwrap().to_owned()
}

#[test]
fn only_a_drag_holding_members_is_written_at_the_drop() {
    let root = tempfile::tempdir().unwrap();
    let packed = root.path().join("packed.zip");
    let real = text(root.path().join("real.txt"));
    assert!(Export::of(std::slice::from_ref(&real), named_as_member).is_none());
    // The archive itself is a file of the disk.
    assert!(Export::of(&[text(packed.clone())], named_as_member).is_none());
    assert!(Export::of(&["note.txt".into()], named_as_member).is_none());

    let members = [
        text(packed.join("first").join("note.txt")),
        real.clone(),
        text(packed.join("second").join("note.txt")),
        text(packed.join("folder")),
    ];
    let export = Export::of(&members, named_as_member).unwrap();
    let given = export.paths();
    // Two of one name are received apart, under their names; a real file stays where it is.
    assert_eq!(given[0], export.staging.join("0").join("note.txt"));
    assert_eq!(given[1], PathBuf::from(&real));
    assert_eq!(given[2], export.staging.join("1").join("note.txt"));
    assert_eq!(given[3], export.staging.join("0").join("folder"));
    assert_eq!(
        export.staging.parent().unwrap().file_name().unwrap(),
        "oxyde-drops"
    );
    assert!(!export.staging.exists(), "nothing is written by a drag");
}

#[test]
fn the_receiver_gets_what_was_written_and_the_real_files() {
    let root = tempfile::tempdir().unwrap();
    let packed = root.path().join("packed.zip");
    std::fs::write(&packed, b"PK\x05\x06\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0\0").unwrap();
    // A real folder named like an archive.
    let folder = root.path().join("ordinary.zip");
    std::fs::create_dir(&folder).unwrap();
    let real = folder.join("real.txt");
    std::fs::write(&real, b"kept").unwrap();

    let dragged = [
        text(packed.join("written.txt")),
        text(packed.join("left.txt")),
        text(real.clone()),
    ];
    let mut export = Export::of(&dragged, named_as_member).unwrap();
    export.staging = root.path().join("oxyde-drops").join("drag");
    export.items[0].given = export.staging.join("0").join("written.txt");
    export.items[1].given = export.staging.join("0").join("left.txt");
    let super::Prepared {
        members, folders, ..
    } = export.prepare().unwrap();
    assert_eq!(
        members,
        [packed.join("written.txt"), packed.join("left.txt")]
    );
    assert_eq!(folders.len(), 2);
    assert_eq!(folders[&members[0]], PathBuf::from("0"));
    assert_eq!(export.paths()[2], real);

    std::fs::write(&export.items[0].given, b"written").unwrap();
    assert_eq!(export.written(), [export.items[0].given.clone(), real]);

    // A second try, once the archive is unlocked, starts over.
    export.prepare().unwrap();
    assert!(!export.items[0].given.exists());
    assert!(export.staging.join("0").is_dir());
}

/// A staging written two days ago, with the files `receiver` left in it.
fn old_staging(receiver: impl FnOnce(&std::path::Path)) -> (tempfile::TempDir, PathBuf) {
    let root = tempfile::tempdir().unwrap();
    let staging = root.path().join("drag");
    std::fs::create_dir_all(staging.join("0").join("docs")).unwrap();
    let mut record = crate::platform::StagingRecord::begin(&staging).unwrap();
    std::fs::write(
        staging.join("0").join("docs").join("report.docx"),
        b"written",
    )
    .unwrap();
    record.note().unwrap();
    drop(record);
    age(root.path(), "drag.record");
    age(root.path(), "drag");
    receiver(&staging);
    (root, staging)
}

/// Dates `name` of `parent`, a file or a folder, from two days ago.
fn age(parent: &std::path::Path, name: &str) {
    let then = std::time::SystemTime::now() - std::time::Duration::from_secs(48 * 60 * 60);
    let mut options = std::fs::File::options();
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::fs::OpenOptionsExt;
        // To write the attributes of a folder.
        options.access_mode(0x100).custom_flags(0x0200_0000);
    }
    #[cfg(not(target_os = "windows"))]
    options.read(true);
    options
        .open(parent.join(name))
        .unwrap()
        .set_modified(then)
        .unwrap();
}

fn swept(receiver: impl FnOnce(&std::path::Path)) -> bool {
    let (root, staging) = old_staging(receiver);
    crate::platform::file_drag::remove_stale_staging(root.path());
    assert_eq!(staging.exists(), root.path().join("drag.record").exists());
    !staging.exists()
}

#[test]
fn an_old_staging_is_removed_only_as_it_was_written() {
    let document = |staging: &std::path::Path| staging.join("0").join("docs").join("report.docx");
    assert!(swept(|_| {}));
    // Moved away by the receiver: nothing left there is its own.
    assert!(swept(
        |staging| std::fs::remove_file(document(staging)).unwrap()
    ));
    // Saved in place.
    assert!(!swept(|staging| std::fs::write(
        document(staging),
        b"the user's work"
    )
    .unwrap()));
    // Saved beside, as an editor's copy or lock file.
    assert!(!swept(|staging| {
        std::fs::write(staging.join("0").join("docs").join("~$report.docx"), b"").unwrap()
    }));
    assert!(!swept(|staging| std::fs::create_dir(
        staging.join("0").join("new")
    )
    .unwrap()));
}

#[test]
fn a_staging_with_a_file_open_elsewhere_is_kept_whole() {
    let (root, staging) = old_staging(|_| {});
    let document = staging.join("0").join("docs").join("report.docx");
    let open = std::fs::File::open(&document).unwrap();
    crate::platform::file_drag::remove_stale_staging(root.path());
    assert_eq!(std::fs::read(&document).unwrap(), b"written");
    drop(open);
    crate::platform::file_drag::remove_stale_staging(root.path());
    assert!(!staging.exists());
}

#[test]
fn a_staging_is_kept_while_recent_or_unrecorded_and_dropped_if_never_given() {
    let root = tempfile::tempdir().unwrap();
    let [recent, unrecorded, never_given] =
        ["recent", "unrecorded", "never-given"].map(|name| root.path().join(name));
    for staging in [&recent, &unrecorded, &never_given] {
        std::fs::create_dir(staging).unwrap();
        std::fs::write(staging.join("note.txt"), b"note").unwrap();
    }
    crate::platform::StagingRecord::begin(&recent)
        .unwrap()
        .note()
        .unwrap();
    // Cut while writing: the empty record of what was never given.
    drop(crate::platform::StagingRecord::begin(&never_given).unwrap());
    age(root.path(), "never-given.record");
    crate::platform::file_drag::remove_stale_staging(root.path());
    assert!(recent.exists() && unrecorded.exists());
    assert!(!never_given.exists());
    assert!(!root.path().join("never-given.record").exists());
}

/// A receiver must not move the real files dragged along with members.
#[cfg(unix)]
#[test]
fn members_dragged_with_real_files_are_told_apart() {
    let members = vec![String::from("/a/packed.zip/note.txt")];
    assert!(!Export::of(&members, named_as_member).unwrap().mixed());
    let mixed = [members[0].clone(), String::from("/a/plain.txt")];
    assert!(Export::of(&mixed, named_as_member).unwrap().mixed());
}

/// A browser hovered waits for a second, and every window on the way may ask.
#[cfg(not(target_os = "windows"))]
#[test]
fn only_a_few_small_files_are_written_for_an_application_hovered() {
    use oxyde_core::models::file_entry::ArchiveMember;
    use oxyde_platform_api::models::FileEntry;
    let entry = |name: &str, size: u64| FileEntry {
        path: format!("/a/packed.zip/{name}"),
        size,
        ..Default::default()
    };
    let limit = super::WRITTEN_ON_HOVER;
    let mut folder = entry("folder", 0);
    folder.is_dir = true;
    let mut link = entry("link", 1);
    link.archive_member = Some(Box::new(ArchiveMember::SymbolicLink(None)));
    let mut listed = vec![entry("small", 1), entry("large", limit), folder, link];
    listed.extend((0..=super::COUNT_ON_HOVER).map(|index| entry(&index.to_string(), 1)));
    let quickly = |names: &[&str]| {
        let members = names.iter().map(|name| format!("/a/packed.zip/{name}"));
        super::quickly_written(&members.collect(), listed.iter())
    };
    assert!(quickly(&["small"]));
    assert!(quickly(&["large"]));
    assert!(!quickly(&["small", "large"]));
    assert!(!quickly(&["folder"]));
    assert!(!quickly(&["link"]));
    assert!(!quickly(&["small", "unlisted"]));
    let many: Vec<String> = (0..=super::COUNT_ON_HOVER).map(|i| i.to_string()).collect();
    let many: Vec<&str> = many.iter().map(String::as_str).collect();
    assert!(quickly(&many[1..]));
    assert!(!quickly(&many));
}
