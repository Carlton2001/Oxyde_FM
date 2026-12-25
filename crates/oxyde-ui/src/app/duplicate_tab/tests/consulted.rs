use super::super::result_tests::{entry, filter, tab};
use super::*;
use crate::workspace::TabState;
use Loss::{Changed, Gone};

/// `x` in three folders, `y` and `z` in two, from the smallest to the largest; `y` is
/// selected, on the second row.
fn three_groups() -> TabState {
    let mut tab = tab(everything(), Default::default());
    view(&mut tab).step("down");
    assert_eq!(selected(&tab), Some("y"));
    tab
}

fn everything() -> Vec<oxyde_platform_api::models::FileEntry> {
    [
        ("a/x", 0),
        ("b/x", 0),
        ("c/x", 0),
        ("a/y", 1),
        ("b/y", 1),
        ("a/z", 2),
        ("c/z", 2),
    ]
    .map(|(path, group)| entry(path, group))
    .into()
}

fn view(tab: &mut TabState) -> &mut GroupsView {
    tab.duplicate_groups_mut().unwrap()
}

fn selected(tab: &TabState) -> Option<&str> {
    Some(
        tab.duplicate_groups()?
            .selected_group()?
            .name
            .as_str()
            .rsplit('/')
            .next()
            .unwrap(),
    )
}

/// Reads everything again once `lost` are, of which Oxyde took `ours`.
fn read(tab: &mut TabState, lost: &[(&str, Loss)], ours: &[&str]) {
    let gone = |path: &str| lost.iter().any(|(lost, _)| *lost == path);
    let mut left = everything();
    left.retain(|file| !gone(&file.path));
    let copies = |group: Option<_>| left.iter().filter(|file| file.duplicate == group).count();
    let kept: Vec<_> = left
        .iter()
        .filter(|file| copies(file.duplicate) > 1)
        .cloned()
        .collect();
    let lost = lost
        .iter()
        .map(|(path, loss)| (path.to_string(), *loss))
        .collect();
    let ours: Vec<String> = ours.iter().map(ToString::to_string).collect();
    view(tab).take_listing(Listing::new(kept, &[]), &lost, |path| {
        ours.iter().any(|ours| ours == path)
    });
    filter(tab);
}

fn told(lost: Option<&LostFiles>) -> Vec<(&str, Loss)> {
    lost.into_iter()
        .flat_map(|lost| &lost.files)
        .map(|(path, loss)| (path.as_str(), *loss))
        .collect()
}

#[test]
fn a_group_losing_one_of_its_copies_says_which() {
    let mut tab = three_groups();
    view(&mut tab).step("down");
    assert_eq!(selected(&tab), Some("x"));
    read(&mut tab, &[("b/x", Gone)], &[]);
    assert_eq!(selected(&tab), Some("x"));
    assert_eq!(told(view(&mut tab).lost_copies()), [("b/x", Gone)]);
    // Read again, it still says so, and no longer once the file is back.
    read(&mut tab, &[("b/x", Changed)], &[]);
    assert_eq!(told(view(&mut tab).lost_copies()), [("b/x", Changed)]);
    read(&mut tab, &[], &[]);
    assert!(view(&mut tab).lost.is_none());
}

#[test]
fn a_group_left_without_copies_does_not_give_way_to_another() {
    let mut tab = three_groups();
    read(&mut tab, &[("b/y", Gone)], &[]);
    assert_eq!(selected(&tab), None);
    let lost = view(&mut tab).lost_group().unwrap();
    assert_eq!((lost.name.as_str(), lost.row), ("y", 1));
    assert_eq!(told(Some(lost)), [("b/y", Gone)]);
    // Another reading changes nothing to it.
    read(&mut tab, &[("b/y", Gone), ("a/x", Gone)], &[]);
    assert_eq!(told(view(&mut tab).lost_group()), [("b/y", Gone)]);
    // The keys go on from where it was.
    view(&mut tab).step("down");
    assert_eq!(selected(&tab), Some("x"));
    assert!(view(&mut tab).lost.is_none());
}

#[test]
fn a_lost_group_comes_back_with_its_file() {
    let mut tab = three_groups();
    read(&mut tab, &[("b/y", Gone)], &[]);
    read(&mut tab, &[], &[]);
    assert_eq!(selected(&tab), Some("y"));
    assert!(view(&mut tab).lost.is_none());
}

#[test]
fn what_oxyde_took_is_not_told() {
    let mut tab = three_groups();
    read(&mut tab, &[("b/y", Gone)], &["b/y"]);
    assert_eq!(selected(&tab), Some("x"));
    assert!(view(&mut tab).lost.is_none());
    // A copy lost to another program, then the last but one deleted here: the next group
    // follows, as after any deletion.
    read(&mut tab, &[("b/y", Gone), ("a/x", Gone)], &[]);
    assert_eq!(told(view(&mut tab).lost_copies()), [("a/x", Gone)]);
    read(
        &mut tab,
        &[("b/y", Gone), ("a/x", Gone), ("b/x", Gone)],
        &["b/x"],
    );
    assert_eq!(selected(&tab), Some("z"));
    assert!(view(&mut tab).lost.is_none());
}

#[test]
fn losses_of_the_other_groups_are_not_told() {
    let mut tab = three_groups();
    read(&mut tab, &[("a/z", Gone)], &[]);
    assert_eq!(selected(&tab), Some("y"));
    assert!(view(&mut tab).lost.is_none());
}

#[test]
fn filtering_or_sorting_goes_on_from_a_lost_group() {
    let mut tab = three_groups();
    read(&mut tab, &[("b/y", Gone)], &[]);
    tab.search_text = "x".into();
    filter(&mut tab);
    assert_eq!(selected(&tab), Some("x"));
    assert!(view(&mut tab).lost.is_none());
}

#[test]
fn the_last_group_stays_to_say_what_became_of_it() {
    let mut tab = tab(vec![entry("a/x", 0), entry("b/x", 0)], Default::default());
    let lost = HashMap::from([("a/x".to_owned(), Gone)]);
    view(&mut tab).take_listing(Listing::new(Vec::new(), &[]), &lost, |_| false);
    filter(&mut tab);
    assert!(tab
        .duplicate_groups()
        .is_some_and(|view| view.lost_group().is_some()));
}

#[test]
fn only_the_folders_of_the_group_listed_are_watched() {
    let mut tab = three_groups();
    let folders = |tab: &TabState| tab.consulted_folders().into_iter().collect::<Vec<_>>();
    assert_eq!(folders(&tab), ["a", "b"]);
    view(&mut tab).step("down");
    assert_eq!(folders(&tab), ["a", "b", "c"]);
    // Elsewhere, the tab lists a folder of its own.
    tab.path = "folder".into();
    assert!(folders(&tab).is_empty());
}

#[test]
fn a_file_in_thousands_of_folders_has_some_of_them_watched() {
    let files = (0..1000).map(|index| entry(&format!("{index}/x"), 0));
    let tab = tab(files.collect(), Default::default());
    assert_eq!(tab.consulted_folders().len(), MOST_FOLDERS);
}
