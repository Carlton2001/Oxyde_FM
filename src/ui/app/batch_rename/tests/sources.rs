use super::*;

/// `a/{b 2.txt, b 10.txt, sub/{c.txt}}`
fn tree() -> tempfile::TempDir {
    let root = tempfile::tempdir().unwrap();
    let sub = root.path().join("a").join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    for name in ["b 10.txt", "b 2.txt"] {
        std::fs::write(root.path().join("a").join(name), "").unwrap();
    }
    std::fs::write(sub.join("c.txt"), "").unwrap();
    root
}

fn names(found: &Found, root: &Path) -> Vec<String> {
    let relative = |path: &PathBuf| {
        let path = path.strip_prefix(root).unwrap();
        path.to_string_lossy().replace('\\', "/")
    };
    found.paths.iter().map(relative).collect()
}

fn find_in(root: &Path, depth: Depth, listed: &[PathBuf]) -> Found {
    find(vec![root.join("a")], depth, listed, &Progress::default()).unwrap()
}

#[test]
fn a_folder_joins_alone_unless_its_content_is_asked_for() {
    let root = tree();
    let found = find_in(root.path(), Depth::Itself, &[]);
    assert_eq!(names(&found, root.path()), ["a"]);
    let found = find_in(root.path(), Depth::Files, &[]);
    assert_eq!(names(&found, root.path()), ["a/b 2.txt", "a/b 10.txt"]);
    let found = find_in(root.path(), Depth::Everything, &[]);
    assert_eq!(
        names(&found, root.path()),
        ["a", "a/b 2.txt", "a/b 10.txt", "a/sub", "a/sub/c.txt"]
    );
}

#[test]
fn the_content_of_listed_folders_joins_once() {
    let root = tree();
    let a = root.path().join("a");
    let content = ["a/b 2.txt", "a/b 10.txt", "a/sub", "a/sub/c.txt"];
    let found = find_in(root.path(), Depth::Content, std::slice::from_ref(&a));
    assert_eq!(
        (names(&found, root.path()), found.known),
        (content.map(String::from).to_vec(), 0)
    );
    // A folder and one it holds, both selected, in either order.
    let (sub, listed) = (a.join("sub"), [a.clone(), a.join("sub")]);
    for given in [vec![a.clone(), sub.clone()], vec![sub, a]] {
        let found = find(given, Depth::Content, &listed, &Progress::default()).unwrap();
        assert_eq!((found.paths.len(), found.known), (3, 1));
    }
}

#[test]
fn entries_already_listed_are_counted_and_missing_ones_reported() {
    let root = tree();
    let listed = [root.path().join("a").join("b 2.txt")];
    let found = find_in(root.path(), Depth::Files, &listed);
    assert_eq!((found.paths.len(), found.known), (1, 1));
    let missing = root.path().join("absent");
    let given = vec![missing.clone(), root.path().join("a")];
    let found = find(given, Depth::Itself, &[], &Progress::default()).unwrap();
    assert_eq!(found.paths.len(), 1);
    assert_eq!(found.refused[0].0, missing);
}

#[test]
fn a_stopped_search_gives_nothing() {
    let root = tree();
    let progress = Progress::default();
    progress.cancel();
    let given = vec![root.path().join("a")];
    assert!(find(given, Depth::Everything, &[], &progress).is_none());
}

#[cfg(unix)]
#[test]
fn links_to_folders_are_entries_and_are_not_followed() {
    let root = tree();
    let link = root.path().join("a").join("loop");
    std::os::unix::fs::symlink(root.path().join("a"), &link).unwrap();
    let found = find_in(root.path(), Depth::Everything, &[]);
    assert_eq!(found.paths.len(), 6);
    assert!(found.paths.contains(&link));
}
