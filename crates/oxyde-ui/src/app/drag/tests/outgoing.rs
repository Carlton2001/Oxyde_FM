use super::*;

fn offered(paths: &[&str]) -> Option<Vec<PathBuf>> {
    offered_paths(
        &paths
            .iter()
            .map(|path| path.to_string())
            .collect::<Vec<_>>(),
        super::super::export::named_as_member,
    )
}

#[test]
fn real_paths_are_offered_in_order() {
    assert_eq!(
        offered(&["/a/b.txt", "/a/Été 2026", "/a/c.zip"]),
        Some(vec![
            "/a/b.txt".into(),
            "/a/Été 2026".into(),
            "/a/c.zip".into()
        ])
    );
}

#[test]
fn one_path_that_cannot_be_offered_refuses_the_whole_drag() {
    assert_eq!(offered(&["/a/b.txt", "/a/c.zip/member.txt"]), None);
    assert_eq!(offered(&["/a/b.txt", "smb://server/share"]), None);
    assert_eq!(offered(&["/a/b.txt", "relative.txt"]), None);
    assert_eq!(offered(&["/a/b.txt", ""]), None);
    use std::os::unix::ffi::OsStrExt;
    let encoded =
        oxyde_core::utils::path_text::encode(Path::new(std::ffi::OsStr::from_bytes(b"/a/\xe9")));
    assert_eq!(offered(&[&encoded]), None);
}

/// Real files in a real folder named like an archive are dragged as they are, with their
/// list, their move and their link.
#[test]
fn the_listing_tells_members_from_files_in_a_folder_named_like_an_archive() {
    let entry = |path: &str, archive: Option<&str>| FileEntry {
        path: path.into(),
        archive_path: archive.map(|archive| std::sync::Arc::new(PathBuf::from(archive))),
        ..Default::default()
    };
    let listed = [
        entry("/a/backup.zip/note.txt", None),
        entry("/a/packed.zip/note.txt", Some("/a/packed.zip")),
    ];
    let dragged: Vec<String> = [
        "/a/backup.zip/note.txt",
        "/a/packed.zip/note.txt",
        "/a/gone.zip/unlisted.txt",
        "/a/plain.txt",
    ]
    .map(String::from)
    .to_vec();
    let found = members(&dragged, false, listed.iter());
    let mut found: Vec<&str> = found.iter().map(String::as_str).collect();
    found.sort();
    assert_eq!(
        found,
        ["/a/gone.zip/unlisted.txt", "/a/packed.zip/note.txt"]
    );
    let real = dragged[..1].to_vec();
    assert_eq!(
        offered_paths(&real, |path| members(&real, false, listed.iter())
            .contains(path)),
        Some(vec![PathBuf::from("/a/backup.zip/note.txt")])
    );
    // A folder of the sidebar is on the disk, whatever its name.
    assert!(members(&dragged, true, [].iter()).is_empty());
}

/// The portal would give a receiver what a link leads to, and a move would take that.
#[test]
fn a_link_or_a_path_not_listed_keeps_the_portal_out() {
    let entry = |path: &str, is_symlink: bool| FileEntry {
        path: path.into(),
        is_symlink,
        ..Default::default()
    };
    let listed = [entry("/a/note.txt", false), entry("/a/link", true)];
    let members = HashSet::from(["/a/packed.zip/note.txt".to_string()]);
    let links = |dragged: &[&str]| {
        let dragged: Vec<String> = dragged.iter().map(|path| path.to_string()).collect();
        may_hold_links(&dragged, &members, listed.iter())
    };
    assert!(!links(&["/a/note.txt"]));
    assert!(!links(&["/a/note.txt", "/a/packed.zip/note.txt"]));
    assert!(links(&["/a/note.txt", "/a/link"]));
    assert!(links(&["/a/unlisted.txt"]));
}
