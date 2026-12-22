use super::*;

fn entry(path: &str, is_dir: bool, size: u64) -> FileEntry {
    FileEntry {
        name: Path::new(path)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned(),
        path: path.to_owned(),
        is_dir,
        size,
        ..FileEntry::default()
    }
}

fn sort() -> (SortColumn, SortDirection) {
    (SortColumn::Name, SortDirection::Ascending)
}

fn contents(entries: bool, subfolders: bool) -> Contents {
    Contents {
        entries,
        subfolders,
    }
}

fn ready(tree: &mut Tree, path: &str, entries: Vec<FileEntry>) {
    tree.levels.insert(
        path.to_owned(),
        Level::Ready(Folder::new(entries, true, sort())),
    );
}

fn names(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .map(|row| match row {
            Row::Entry { file, depth, .. } => format!("{depth}:{}", file.name),
            Row::Loading { depth } => format!("{depth}:loading"),
            Row::Failed { depth } => format!("{depth}:failed"),
            Row::Empty { depth } => format!("{depth}:empty"),
            Row::More { count, depth, .. } => format!("{depth}:+{count}"),
        })
        .collect()
}

#[test]
fn complete_levels_are_sorted_folders_first_and_counted_before_cutting() {
    let mut entries: Vec<_> = (0..SHOWN_PER_FOLDER + 5)
        .map(|index| entry(&format!("/r/f{index:04}"), false, 2))
        .collect();
    entries.push(entry("/r/zdir", true, 0));
    let folder = Folder::new(entries, true, sort());
    assert_eq!(folder.entries[0].name, "zdir");
    assert_eq!(
        (folder.folders, folder.files, folder.file_bytes),
        (1, SHOWN_PER_FOLDER + 5, 2 * (SHOWN_PER_FOLDER as u64 + 5))
    );
    assert_eq!(folder.shown().len(), SHOWN_PER_FOLDER);
    assert_eq!(folder.hidden(), 6);
}

#[test]
fn truncated_levels_keep_reading_order() {
    let folder = Folder::new(
        vec![entry("/r/b", false, 0), entry("/r/a", false, 0)],
        false,
        sort(),
    );
    assert_eq!(folder.entries[0].name, "b");
}

#[test]
fn only_folders_with_entries_open_and_their_level_loads_once() {
    let mut tree = Tree::new("/r".into(), Listing::default());
    ready(
        &mut tree,
        "/r",
        vec![
            entry("/r/a", true, 0),
            entry("/r/b", true, 0),
            entry("/r/c.txt", false, 1),
        ],
    );
    tree.contents.insert("/r/a".into(), contents(true, false));
    tree.contents.insert("/r/b".into(), contents(false, false));
    assert_eq!(tree.toggle("/r/b"), Toggle::Refused);
    assert_eq!(tree.toggle("/r/c.txt"), Toggle::Refused);
    assert_eq!(tree.toggle("/r/a"), Toggle::Load);
    assert_eq!(
        names(&tree.flatten()),
        ["0:a", "1:loading", "0:b", "0:c.txt"]
    );
    ready(&mut tree, "/r/a", vec![entry("/r/a/x", false, 1)]);
    assert_eq!(names(&tree.flatten()), ["0:a", "1:x", "0:b", "0:c.txt"]);
    assert_eq!(tree.toggle("/r/a"), Toggle::Changed);
    assert_eq!(names(&tree.flatten()), ["0:a", "0:b", "0:c.txt"]);
    // Reopening reuses the level already read.
    assert_eq!(tree.toggle("/r/a"), Toggle::Changed);
    assert!(matches!(
        tree.flatten()[0],
        Row::Entry {
            chevron: Chevron::Expanded,
            subfolders: false,
            ..
        }
    ));
    assert!(matches!(
        tree.flatten()[2],
        Row::Entry {
            chevron: Chevron::None,
            ..
        }
    ));
    tree.contents.insert("/r/b".into(), contents(true, true));
    assert!(matches!(
        tree.flatten()[2],
        Row::Entry {
            chevron: Chevron::Collapsed,
            subfolders: true,
            ..
        }
    ));
    // A level that failed is read again on the next opening.
    tree.levels
        .insert("/r/b".into(), Level::Failed(Failure::Unreadable));
    assert_eq!(tree.toggle("/r/b"), Toggle::Load);
}

#[test]
fn sizes_saturate_instead_of_overflowing() {
    let folder = Folder::new(
        vec![entry("/r/a", false, u64::MAX), entry("/r/b", false, 2)],
        true,
        sort(),
    );
    assert_eq!(folder.file_bytes, u64::MAX);
}

#[test]
fn hidden_entries_and_empty_levels_get_their_own_rows() {
    let mut tree = Tree::new("/r".into(), Listing::default());
    let mut entries = vec![entry("/r/a", true, 0)];
    entries.extend((0..SHOWN_PER_FOLDER).map(|index| entry(&format!("/r/f{index:04}"), false, 0)));
    ready(&mut tree, "/r", entries);
    tree.contents.insert("/r/a".into(), contents(true, false));
    ready(&mut tree, "/r/a", Vec::new());
    tree.toggle("/r/a");
    let rows = tree.flatten();
    assert_eq!(names(&rows[..2]), ["0:a", "1:empty"]);
    assert!(
        matches!(rows.last(), Some(Row::More { count: 1, exact: true, depth: 0, folder }) if folder == "/r")
    );

    let mut empty = Tree::new("/e".into(), Listing::default());
    ready(&mut empty, "/e", Vec::new());
    assert_eq!(names(&empty.flatten()), ["0:empty"]);
}

#[test]
fn the_row_limit_disables_closed_folders() {
    let mut tree = Tree::new("/r".into(), Listing::default());
    let mut root = Vec::new();
    for folder in 0..=MAX_ROWS / SHOWN_PER_FOLDER {
        let path = format!("/r/d{folder:03}");
        root.push(entry(&path, true, 0));
        tree.contents.insert(path.clone(), contents(true, false));
        ready(
            &mut tree,
            &path,
            (0..SHOWN_PER_FOLDER)
                .map(|index| entry(&format!("{path}/f{index:04}"), false, 0))
                .collect(),
        );
    }
    ready(&mut tree, "/r", root);
    let folders = MAX_ROWS / SHOWN_PER_FOLDER;
    for folder in 0..folders {
        assert_ne!(tree.toggle(&format!("/r/d{folder:03}")), Toggle::Refused);
        tree.rows = Arc::new(tree.flatten());
    }
    assert!(tree.rows.len() >= MAX_ROWS);
    let last = format!("/r/d{folders:03}");
    assert_eq!(tree.toggle(&last), Toggle::Refused);
    assert!(tree.rows.iter().any(|row| matches!(row, Row::Entry { file, chevron: Chevron::Disabled, .. } if file.path == last)));
    // Closing stays possible.
    assert_eq!(tree.toggle("/r/d000"), Toggle::Changed);
}

#[test]
fn archive_levels_include_folders_known_only_from_member_paths() {
    let archive = Path::new("/x/a.zip");
    let levels = archive_levels(
        archive,
        vec![
            entry("/x/a.zip/docs/guide/intro.md", false, 10),
            entry("/x/a.zip/docs", true, 0),
            entry("/x/a.zip/readme", false, 3),
        ],
    );
    let levels = slash_keys(levels);
    let mut root: Vec<_> = levels["/x/a.zip"]
        .iter()
        .map(|entry| (entry.name.clone(), entry.is_dir))
        .collect();
    root.sort();
    assert_eq!(
        root,
        [("docs".to_owned(), true), ("readme".to_owned(), false)]
    );
    let guide = &levels["/x/a.zip/docs"];
    assert_eq!(
        (guide.len(), guide[0].name.as_str(), guide[0].is_dir),
        (1, "guide", true)
    );
    assert_eq!(levels["/x/a.zip/docs/guide"][0].size, 10);
    assert!(
        levels["/x/a.zip/docs/guide"][0].archive_path.as_deref() == Some(&archive.to_path_buf())
    );
    assert!(!levels.contains_key("/x/a.zip/readme"));
}

#[test]
fn a_new_sort_reorders_every_read_entry_of_complete_levels_only() {
    let entries = || {
        (0..SHOWN_PER_FOLDER + 1)
            .map(|index| entry(&format!("/r/f{index:04}"), false, index as u64))
            .collect::<Vec<_>>()
    };
    let folder = Folder::new(entries(), true, sort())
        .resorted((SortColumn::Name, SortDirection::Descending));
    // The last entry by name was past the shown ones before.
    assert_eq!(folder.shown()[0].name, format!("f{:04}", SHOWN_PER_FOLDER));
    assert_eq!(folder.hidden(), 1);
    let partial = Folder::new(entries(), false, sort())
        .resorted((SortColumn::Name, SortDirection::Descending));
    assert_eq!(partial.shown()[0].name, "f0000");
}

#[test]
fn archive_ratio_needs_both_sizes() {
    let info = |packed, extracted| ArchiveInfo {
        extracted,
        packed,
        password: false,
    };
    assert_eq!(info(Some(25), 100).percent(), Some(25));
    assert_eq!(info(Some(1), 3).percent(), Some(33));
    assert_eq!(info(None, 100).percent(), None);
    assert_eq!(info(Some(10), 0).percent(), None);
}

#[test]
fn archive_subtree_totals_count_each_folder_once_below_the_root() {
    let levels = archive_levels(
        Path::new("/x/a.zip"),
        vec![
            entry("/x/a.zip/docs/guide/intro.md", false, 10),
            entry("/x/a.zip/docs/notes.txt", false, 5),
            entry("/x/a.zip/docsextra.txt", false, 7),
        ],
    );
    let levels: HashMap<String, Folder> = slash_keys(levels)
        .into_iter()
        .map(|(path, entries)| (path, Folder::new(entries, true, sort())))
        .collect();
    let whole = subtree_totals("/x/a.zip", levels.iter());
    assert_eq!((whole.folders, whole.files, whole.bytes), (2, 3, 22));
    // A sibling sharing the name's start is outside the subtree.
    let docs = subtree_totals("/x/a.zip/docs", levels.iter());
    assert_eq!((docs.folders, docs.files, docs.bytes), (1, 2, 15));
}

/// Levels are keyed by native paths; the fixtures are written with `/`.
fn slash_keys(levels: HashMap<String, Vec<FileEntry>>) -> HashMap<String, Vec<FileEntry>> {
    levels
        .into_iter()
        .map(|(path, entries)| (path.replace('\\', "/"), entries))
        .collect()
}
