use super::*;

fn roots(paths: &[&str]) -> Roots {
    Roots::new(
        &paths
            .iter()
            .map(|path| path.to_string())
            .collect::<Vec<_>>(),
    )
}

#[test]
fn a_location_goes_by_its_folder_and_a_volume_by_its_root() {
    let separator = MAIN_SEPARATOR;
    assert_eq!(
        location_name(&format!("root{separator}Photos{separator}")),
        "Photos"
    );
    assert_eq!(location_name("/"), "/");
    #[cfg(windows)]
    assert_eq!(location_name(r"C:\"), "C:");
}

#[test]
fn a_path_starts_at_the_search() {
    let one = roots(&["/home/me"]);
    assert_eq!(one.relative("/home/me/a/x"), "a/x");
    assert_eq!(one.folder("/home/me/a/b/x"), "a/b");
    assert_eq!(one.folder("/home/me/x"), "");
    // A neighbour whose name starts the same is not in it.
    assert_eq!(one.relative("/home/menu/x"), "/home/menu/x");
    let disk = roots(&["/"]);
    assert_eq!(disk.relative("/etc/x"), "etc/x");
}

#[test]
fn several_locations_each_name_their_files() {
    let several = roots(&["/data/music", "/home/me"]);
    assert_eq!(
        several.relative("/home/me/a/x"),
        format!("me{MAIN_SEPARATOR}a/x")
    );
    // Two of the same name are told apart by their paths.
    let same = roots(&["/data/music", "/home/music"]);
    assert_eq!(
        same.relative("/data/music/x"),
        format!("/data/music{MAIN_SEPARATOR}x")
    );
}

#[test]
fn the_shared_folder_is_whole() {
    assert_eq!(shared_folder("a/b/c", "a/b/d"), "a/b");
    assert_eq!(shared_folder("a/bc", "a/bd"), "a");
    assert_eq!(shared_folder("a/b", "a/b/c"), "a/b");
    assert_eq!(shared_folder("a", "b"), "");
    assert_eq!(shared_folder("a/b", "a/b"), "a/b");
}

#[test]
fn a_folder_is_ignored_with_all_it_holds() {
    let ignored = BTreeSet::from(["target".to_owned()]);
    assert!(is_ignored("target", &ignored));
    assert!(is_ignored("target/debug", &ignored));
    assert!(!is_ignored("targets", &ignored));
    assert!(!is_ignored("", &ignored));
}

/// The tree of `groups`, each given by the folders of its files.
fn tree(groups: &[&[&str]]) -> Vec<Folder> {
    let mut counts = FolderCounts::default();
    for folders in groups {
        counts.add(folders.iter().map(|folder| Cow::Borrowed(*folder)));
    }
    counts.tree()
}

fn paths(tree: &[Folder], rows: &[usize]) -> Vec<String> {
    rows.iter().map(|row| tree[*row].path.clone()).collect()
}

#[test]
fn a_folder_counts_each_group_once_and_the_busiest_come_first() {
    let tree = tree(&[&["b/x", "b/y"], &["b/x", "a"], &["c", ""]]);
    let seen: Vec<_> = tree
        .iter()
        .map(|folder| (folder.path.as_str(), folder.depth, folder.count))
        .collect();
    assert_eq!(
        seen,
        [
            ("b", 0, 2),
            ("b/x", 1, 2),
            ("b/y", 1, 1),
            ("a", 0, 1),
            ("c", 0, 1)
        ]
    );
    assert!(tree[0].has_folders && !tree[1].has_folders);
    assert_eq!(tree[1].name(), "x");
}

#[test]
fn only_unfolded_folders_show_what_they_hold() {
    let tree = tree(&[&["a/b/c", "a/d"], &["e"]]);
    assert_eq!(paths(&tree, &unfolded(&tree, &BTreeSet::new())), ["a", "e"]);
    let expanded = BTreeSet::from(["a".to_owned()]);
    assert_eq!(
        paths(&tree, &unfolded(&tree, &expanded)),
        ["a", "a/b", "a/d", "e"]
    );
    // Unfolded under a folded one, a folder still waits for it.
    let hidden = BTreeSet::from(["a/b".to_owned()]);
    assert_eq!(paths(&tree, &unfolded(&tree, &hidden)), ["a", "e"]);
}

#[test]
fn a_folder_goes_by_the_name_its_files_show() {
    let i18n = I18n::for_language(crate::i18n::Language::French);
    let folders = ResultFolders(Arc::new(roots(&["/home/me"])));
    assert_eq!(folders.name("/home/me/a/b", &i18n), "a/b");
    assert_eq!(
        folders.name("/home/me", &i18n),
        folders.of("/home/me/x", &i18n)
    );
    // The root of a volume ends with its separator.
    let disk = ResultFolders(Arc::new(roots(&["/"])));
    assert_eq!(disk.name("/etc", &i18n), "etc");
    assert_eq!(disk.name("/", &i18n), folders.name("/home/me", &i18n));
}
