use super::*;
use oxyde_platform_api::models::DuplicateMember;

/// A file of `group` at `path`, its size in kilobytes and the second it was modified.
fn file(path: &str, group: u32, size: u64, modified: u64) -> FileEntry {
    FileEntry {
        name: path.rsplit('/').next().unwrap().into(),
        path: format!("/root/{path}"),
        size: size * 1024,
        modified: modified * 1000,
        duplicate: Some(DuplicateMember {
            group,
            ..Default::default()
        }),
        ..Default::default()
    }
}

fn listing() -> Arc<Listing> {
    Arc::new(Listing::new(
        vec![
            file("src/b.txt", 0, 5, 30),
            file("doc/old/b.txt", 0, 5, 20),
            file("target/debug/a.bin", 1, 90, 10),
            file("target/release/a.bin", 1, 90, 10),
            file("target/lib/c.txt", 2, 1, 50),
            file("src/c.txt", 2, 7, 40),
            file("doc/c.txt", 2, 7, 40),
        ],
        &["/root".to_owned()],
    ))
}

fn criteria() -> Criteria {
    Criteria {
        filters: Default::default(),
        text: String::new(),
        ignored: BTreeSet::new(),
        column: GroupColumn::Name,
        direction: SortDirection::Ascending,
        folders: false,
    }
}

fn names(shown: &Shown) -> Vec<&str> {
    shown
        .groups
        .iter()
        .map(|index| shown.listing.groups[*index].name.as_str())
        .collect()
}

fn shown(listing: &Arc<Listing>, criteria: &Criteria) -> Shown {
    listing.shown(criteria, chrono::Local::now().date_naive())
}

#[test]
fn a_group_tells_what_its_files_share() {
    let listing = listing();
    let group = |rank| listing.group((rank, 0)).unwrap();
    assert_eq!(group(1).folder, "target");
    assert_eq!(group(0).folder, "");
    assert_eq!(group(2).sizes, (1024, 7 * 1024));
    assert_eq!(group(2).modified, 50_000);
    assert_eq!(group(2).copies(), 3);
    assert!(listing.several_sizes);
    assert_eq!(listing.most_copies, 3);
    assert!(listing.group((3, 0)).is_none());
}

#[test]
fn a_group_tells_every_type_its_files_have() {
    let listing = Arc::new(Listing::new(
        vec![
            file("b/photo.PNG", 0, 5, 30),
            file("a/photo.jpg", 0, 5, 20),
            file("c/photo.jpg", 0, 5, 20),
            file("a/notes", 1, 5, 20),
            file("b/notes", 1, 5, 20),
            file("a/all.ZIP", 2, 5, 20),
            file("b/all.ZIP", 2, 5, 20),
        ],
        &["/root".to_owned()],
    ));
    let types = |rank| listing.group((rank, 0)).unwrap().types.clone();
    assert_eq!(types(0), ["JPG", "PNG"]);
    assert_eq!(types(1), ["Fichier"]);
    let all: Vec<_> = listing.types.iter().map(String::as_str).collect();
    assert_eq!(all, ["Fichier", "JPG", "PNG", "ZIP"]);
    // Sorted by extension, whatever its case, those without one first.
    let criteria = Criteria {
        column: GroupColumn::Type,
        ..criteria()
    };
    assert_eq!(
        names(&shown(&listing, &criteria)),
        ["notes", "photo.jpg", "all.ZIP"]
    );
}

#[test]
fn groups_sort_by_every_column_both_ways() {
    let listing = listing();
    let sorted = |column, direction| {
        let criteria = Criteria {
            column,
            direction,
            ..criteria()
        };
        names(&shown(&listing, &criteria)).join(" ")
    };
    use SortDirection::{Ascending, Descending};
    for (column, ascending, descending) in [
        (GroupColumn::Name, "a.bin b.txt c.txt", "c.txt b.txt a.bin"),
        (GroupColumn::Size, "b.txt c.txt a.bin", "a.bin c.txt b.txt"),
        // Equal, they keep the order they were found in.
        (
            GroupColumn::Copies,
            "b.txt a.bin c.txt",
            "c.txt b.txt a.bin",
        ),
        (GroupColumn::Type, "a.bin b.txt c.txt", "c.txt b.txt a.bin"),
        (
            GroupColumn::Folder,
            "b.txt c.txt a.bin",
            "a.bin b.txt c.txt",
        ),
        (
            GroupColumn::Modified,
            "a.bin b.txt c.txt",
            "c.txt b.txt a.bin",
        ),
    ] {
        assert_eq!(sorted(column, Ascending), ascending, "{column:?}");
        assert_eq!(sorted(column, Descending), descending, "{column:?}");
    }
}

#[test]
fn the_text_is_found_in_names_and_in_paths_from_the_search() {
    let listing = listing();
    let found = |text: &str| {
        let criteria = Criteria {
            text: text.to_owned(),
            ..criteria()
        };
        names(&shown(&listing, &criteria)).join(" ")
    };
    assert_eq!(found("  "), "a.bin b.txt c.txt");
    assert_eq!(found("B.TXT"), "b.txt");
    assert_eq!(found("doc/"), "b.txt c.txt");
    assert_eq!(found("*.txt"), "b.txt c.txt");
    assert_eq!(found("?.bin"), "a.bin");
    // What holds the searched folder is the same for all: it tells nothing.
    assert_eq!(found("root"), "");
}

#[test]
fn an_ignored_folder_only_hides_the_groups_that_have_no_copy_elsewhere() {
    let listing = listing();
    let mut criteria = Criteria {
        ignored: BTreeSet::from(["target".to_owned()]),
        folders: true,
        ..criteria()
    };
    let without = shown(&listing, &criteria);
    assert_eq!(names(&without), ["b.txt", "c.txt"]);
    // A group shown is whole, its files in the ignored folder included.
    assert_eq!(without.files, 5);
    // The tree still counts it, to be taken back.
    let target = |shown: &Shown| {
        let folder = shown.folders.iter().find(|folder| folder.path == "target");
        folder.map(|folder| folder.count)
    };
    assert_eq!(target(&without), Some(2));
    // The text must be found in a copy that counts.
    criteria.text = "lib".into();
    assert!(shown(&listing, &criteria).groups.is_empty());
}

#[test]
fn a_filter_keeps_a_group_by_any_of_its_files() {
    let listing = listing();
    let mut tab = crate::workspace::TabState::new("tab".into(), "folder".into());
    tab.filter_size_range = Some(crate::workspace::SizeRange {
        min: None,
        max: Some(2 * 1024),
    });
    let criteria = Criteria {
        filters: FileFilters::from_tab(&tab),
        ..criteria()
    };
    let small = shown(&listing, &criteria);
    assert_eq!(names(&small), ["c.txt"]);
    assert_eq!(small.files, 3);
}
