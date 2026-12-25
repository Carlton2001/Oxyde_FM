use super::super::result_tests::{entry, filter, tab};
use super::*;
use crate::workspace::TabState;

/// Three groups, `x`, `y` and `z`, from the smallest to the largest.
fn three() -> TabState {
    tab(
        vec![
            entry("a/x", 0),
            entry("b/x", 0),
            entry("a/y", 1),
            entry("b/y", 1),
            entry("a/z", 2),
            entry("c/z", 2),
        ],
        Default::default(),
    )
}

fn view(tab: &mut TabState) -> &mut GroupsView {
    tab.duplicate_groups_mut().unwrap()
}

fn selected(tab: &TabState) -> Option<&str> {
    let view = tab.duplicate_groups()?;
    Some(view.selected_group()?.name.as_str())
}

#[test]
fn the_largest_group_opens_first_and_the_keys_move_from_it() {
    let mut tab = three();
    assert_eq!(selected(&tab), Some("z"));
    for (key, name) in [
        ("up", "z"),
        ("down", "y"),
        ("end", "x"),
        ("down", "x"),
        ("home", "z"),
        ("pagedown", "y"),
    ] {
        assert!(view(&mut tab).step(key), "{key}");
        assert_eq!(selected(&tab), Some(name), "{key}");
    }
    assert!(!view(&mut tab).step("a"));
}

#[test]
fn the_selected_group_stays_while_it_is_shown() {
    let mut tab = three();
    view(&mut tab).step("down");
    view(&mut tab).sort(GroupColumn::Name);
    filter(&mut tab);
    assert_eq!(selected(&tab), Some("y"));
    // Hidden, it leaves its place to the first one shown.
    tab.search_text = "c/".into();
    filter(&mut tab);
    assert_eq!(selected(&tab), Some("z"));
    tab.search_text = "nothing".into();
    filter(&mut tab);
    assert_eq!(selected(&tab), None);
}

#[test]
fn a_group_that_is_gone_leaves_its_place_to_the_next_one() {
    let mut tab = three();
    view(&mut tab).step("down");
    assert_eq!(selected(&tab), Some("y"));
    let left = vec![
        entry("a/x", 0),
        entry("b/x", 0),
        entry("a/z", 2),
        entry("c/z", 2),
    ];
    view(&mut tab).listing = Arc::new(Listing::new(left, &[]));
    filter(&mut tab);
    assert_eq!(selected(&tab), Some("x"));
}

#[test]
fn a_column_sorts_its_own_way_first_then_the_other() {
    let mut view = GroupsView::default();
    assert_eq!(
        (view.column(), view.direction()),
        (GroupColumn::Size, SortDirection::Descending)
    );
    view.sort(GroupColumn::Name);
    assert_eq!(view.direction(), SortDirection::Ascending);
    view.sort(GroupColumn::Name);
    assert_eq!(view.direction(), SortDirection::Descending);
    view.sort(GroupColumn::Copies);
    assert_eq!(view.direction(), SortDirection::Descending);
}

#[test]
fn leaving_a_folder_out_covers_those_it_holds() {
    let mut view = GroupsView::default();
    let ignored = |view: &GroupsView| view.ignored().iter().cloned().collect::<Vec<_>>();
    view.toggle_ignored("target/debug");
    view.toggle_ignored("doc");
    view.toggle_ignored("target");
    assert_eq!(ignored(&view), ["doc", "target"]);
    // It only comes back with the one it was left out with.
    view.toggle_ignored("target/debug");
    assert_eq!(ignored(&view), ["doc", "target"]);
    view.toggle_ignored("target");
    assert_eq!(ignored(&view), ["doc"]);
}

#[test]
fn the_separator_leaves_room_on_both_sides() {
    let mut view = GroupsView::default();
    view.area.set((100.0, 400.0));
    assert_eq!(view.edge(), 300.0);
    view.resize(200.0);
    assert_eq!(view.share, 0.25);
    view.resize(0.0);
    assert_eq!(view.share, LEAST_SHARE);
    view.resize(900.0);
    assert_eq!(view.share, 1.0 - LEAST_SHARE);
}
