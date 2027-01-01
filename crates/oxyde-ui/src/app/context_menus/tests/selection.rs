use super::action_paths;
use crate::workspace::TabState;
use oxyde_platform_api::models::FileEntry;
use std::sync::Arc;

/// A tab listing `shown` in that order, with `selected` selected.
fn tab(shown: &[&str], selected: &[&str]) -> TabState {
    let mut tab = TabState::new("test".into(), "C:/folder".into());
    tab.files = Arc::new(
        shown
            .iter()
            .map(|path| FileEntry {
                path: (*path).into(),
                name: path.rsplit('/').next().unwrap().into(),
                ..Default::default()
            })
            .collect(),
    );
    tab.update_cache();
    tab.selected_paths = selected.iter().map(|path| (*path).to_owned()).collect();
    tab
}

const A: &str = "C:/a.txt";
const B: &str = "C:/b.txt";
const C: &str = "D:/c.txt";

#[test]
fn clicking_a_selected_item_targets_the_whole_selection_in_stable_order() {
    let tab = tab(&[C, B, A], &[B, A, C]);
    assert_eq!(action_paths(B, Some(&tab)), [A, B, C]);
}

#[test]
fn clicking_outside_the_selection_targets_only_the_clicked_item() {
    let tab = tab(&[A, B, C], &[A, B]);
    assert_eq!(action_paths(C, Some(&tab)), [C]);
}

#[test]
fn empty_or_missing_selection_keeps_the_clicked_item() {
    assert_eq!(action_paths(A, Some(&tab(&[A], &[]))), [A]);
    assert_eq!(action_paths(A, None), [A]);
}

#[test]
fn a_selected_entry_hidden_by_a_filter_is_left_out() {
    let mut tab = tab(&[A, B, C], &[A, B, C]);
    tab.filter_name = "a.txt".into();
    tab.update_cache();
    assert_eq!(action_paths(A, Some(&tab)), [A]);
    // A hidden item given as the target never brings the shown selection along.
    assert_eq!(action_paths(B, Some(&tab)), [B]);
}
