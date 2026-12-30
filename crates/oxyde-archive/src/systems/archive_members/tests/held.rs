use super::*;

fn link(data: &str, directory: bool) -> HeldLink {
    HeldLink {
        kind: Special::SymbolicLink,
        data: data.into(),
        directory,
    }
}

#[test]
fn a_file_stands_for_its_link_and_no_other_file_does() {
    let root = tempfile::tempdir().unwrap();
    let links = HeldLinks::default();
    let file = |content: &[u8]| {
        let path = root.path().join("file");
        std::fs::write(&path, content).unwrap();
        File::open(path).unwrap()
    };
    let first = links.hold(link("../a", false));
    let second = links.hold(link("b/", true));
    assert_eq!(first.len() as u64, links.size());
    assert_eq!(
        *links.find(&file(&second)).unwrap().unwrap(),
        link("b/", true)
    );
    assert_eq!(
        *links.find(&file(&first)).unwrap().unwrap(),
        link("../a", false)
    );
    // The placeholder of another operation, a file of that size, and one a byte longer.
    let foreign = HeldLinks::default().hold(link("c", false));
    assert!(links.find(&file(&foreign)).unwrap().is_none());
    assert!(links.find(&file(&[0; SIZE])).unwrap().is_none());
    assert!(links
        .find(&file(&[&first[..], b"x"].concat()))
        .unwrap()
        .is_none());
    // One whose link is lost is an error rather than a file.
    let mut lost = first;
    lost[TOKEN..].copy_from_slice(&9u64.to_le_bytes());
    assert!(links.find(&file(&lost)).is_err());
}

#[test]
fn a_link_leaves_only_inside_the_destination() {
    let root = tempfile::tempdir().unwrap();
    let links = HeldLinks::default();
    let leaving = |target: &str, place: &str| {
        let path = root.path().join("file");
        std::fs::write(&path, links.hold(link(target, false))).unwrap();
        links
            .leaving(&File::open(&path).unwrap(), Path::new(place))
            .unwrap()
            .unwrap()
    };
    for (target, place) in [("a", "link"), ("../lib/run.js", ".bin/run")] {
        let Leaving::Link(made) = leaving(target, place) else {
            panic!("{target} stays");
        };
        assert_eq!(
            storable(Path::new(place), &made).unwrap(),
            target.as_bytes()
        );
    }
    for (target, place) in [
        ("../lib/run.js", "run"),
        ("/etc/passwd", "a/link"),
        ("a/../../../x", "b/link"),
    ] {
        assert!(matches!(
            leaving(target, place),
            Leaving::Left(MemberLeft::Outside)
        ));
    }
}

#[test]
fn a_path_goes_through_the_links_to_folders_and_never_out() {
    let view = tempfile::tempdir().unwrap();
    let root = view.path();
    let links = HeldLinks::default();
    std::fs::create_dir_all(root.join("a/b")).unwrap();
    for (name, target) in [
        ("one", "a/b"),
        ("a/two", "../one/"),
        ("loop", "loop"),
        ("out", "../a"),
        ("root", "/a"),
    ] {
        std::fs::write(root.join(name), links.hold(link(target, true))).unwrap();
    }
    let follow = |path: &str, through| links.follow(root, Path::new(path), through);
    for (path, through, place) in [
        ("one/new", false, "a/b/new"),
        ("a/two/new", false, "a/b/new"),
        ("one", false, "one"),
        ("one", true, "a/b"),
        ("a/two", true, "a/b"),
        ("a/b", true, "a/b"),
        ("missing/new", false, "missing/new"),
        ("loop", false, "loop"),
    ] {
        assert_eq!(follow(path, through).unwrap(), root.join(place), "{path}");
    }
    for path in ["loop/new", "out/new", "root/new"] {
        let error = follow(path, false).unwrap_err().to_string();
        let issue = ArchiveLinkIssue::from_message(&error);
        assert_eq!(issue, Some(ArchiveLinkIssue::Broken), "{path}");
    }
}

/// The data of a Windows link: its tag, and its target as the system reads it.
fn reparse(tag: u32, target: &str) -> Vec<u8> {
    let name: Vec<u8> = target.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let flags = if tag == 0xA000_000C { 4 } else { 0 };
    let mut data = tag.to_le_bytes().to_vec();
    data.extend(((8 + flags + 2 * name.len()) as u16).to_le_bytes());
    data.extend([0, 0]);
    let length = (name.len() as u16).to_le_bytes();
    for bytes in [[0, 0], length, length, length] {
        data.extend(bytes);
    }
    data.extend(&[0; 4][..flags]);
    data.extend(&name);
    data.extend(&name);
    data
}

#[test]
fn a_windows_target_is_written_as_the_others_write_it() {
    const SYMBOLIC: u32 = 0xA000_000C;
    const MOUNT: u32 = 0xA000_0003;
    for (tag, target, text) in [
        (SYMBOLIC, r"..\lib\run.js", Some("../lib/run.js")),
        (SYMBOLIC, r"\??\C:\data", Some("C:/data")),
        (SYMBOLIC, r"\??\UNC\server\share", Some("//server/share")),
        (MOUNT, r"\??\C:\data", Some("C:/data")),
        (MOUNT, r"\??\Volume{0123}\", None),
    ] {
        let data = reparse(tag, target);
        assert_eq!(windows_text(&data).as_deref(), text, "{target}");
    }
    // The command of an application of the Store.
    assert_eq!(windows_text(&reparse(0x8000_001B, "x")), None);
}

#[test]
fn the_records_follow_what_the_view_becomes() {
    let kept = |mode| Kept {
        mode: Some(mode),
        ..Kept::default()
    };
    let path = Path::new;
    let members = [
        ("dir", 0o750),
        ("dir/a", 0o755),
        ("dir/b", 0o600),
        ("dirt", 0o644),
    ];
    let members = members.map(|(name, mode)| (PathBuf::from(name), kept(mode)));
    let mut records = Records::new(members.into_iter(), Vec::new());
    records.same_file(path("dir/a"), path("dir/b"));
    let group = records.get(path("dir/a")).unwrap().group;
    assert!(group.is_some());
    assert_eq!(records.get(path("dir/b")).unwrap().group, group);
    records.renamed(path("dir"), path("other"));
    assert_eq!(records.get(path("other")), Some(&kept(0o750)));
    assert_eq!(records.get(path("other/a")).unwrap().mode, Some(0o755));
    assert_eq!(records.get(path("dirt")), Some(&kept(0o644)));
    assert_eq!(records.get(path("dir/a")), None);
    // A file from the disk takes the place of a member: it has none of its permissions.
    records.received(path("dirt"), None);
    assert_eq!(records.get(path("dirt")), None);
}
