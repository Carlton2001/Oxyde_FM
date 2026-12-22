use super::*;
use oxyde_platform_api::models::FileEntry;

const A: &str = "C:/folder/a.txt";
const B: &str = "C:/folder/b.txt";
const C: &str = "C:/folder/c.log";

fn tab() -> TabState {
    let mut tab = TabState::new("test".into(), "C:/folder".into());
    tab.files = Arc::new(
        [A, B, C]
            .map(|path| FileEntry {
                path: path.into(),
                name: path.rsplit('/').next().unwrap().into(),
                ..Default::default()
            })
            .to_vec(),
    );
    tab.update_cache();
    tab
}

/// The three entries shown in reverse order, as a grouping may place them.
fn reversed() -> Vec<DisplayRow> {
    vec![DisplayRow::Files(vec![2, 1, 0])]
}

#[test]
fn the_selected_cursor_is_the_target() {
    let mut tab = tab();
    tab.selected_paths = [A, B, C].map(String::from).into();
    // A right click on a selected entry moves only the cursor.
    tab.keyboard_cursor = Some(B.into());
    assert_eq!(tab.action_target(&reversed()).as_deref(), Some(B));
}

#[test]
fn without_a_selected_cursor_the_first_entry_shown_is_the_target() {
    let mut tab = tab();
    tab.selected_paths = [A, B].map(String::from).into();
    // Ctrl+click took the cursor's entry out of the selection.
    tab.keyboard_cursor = Some(C.into());
    assert_eq!(tab.action_target(&reversed()).as_deref(), Some(B));
    tab.keyboard_cursor = None;
    assert_eq!(tab.action_target(&reversed()).as_deref(), Some(B));
}

#[test]
fn a_collapsed_group_falls_back_to_the_filtered_order() {
    let mut tab = tab();
    tab.selected_paths = [C, "C:/folder/gone.txt", B].map(String::from).into();
    // Only `a.txt` is in an expanded group.
    let rows = vec![DisplayRow::Files(vec![0])];
    assert_eq!(tab.action_target(&rows).as_deref(), Some(B));
    tab.filter_name = "a.txt".into();
    tab.update_cache();
    // An entry the filters hide is never renamed.
    assert_eq!(tab.action_target(&rows), None);
}

#[test]
fn the_displayed_target_follows_the_selection() {
    let mut tab = tab();
    let rows = Arc::new(reversed());
    tab.selected_paths = [A, B].map(String::from).into();
    assert_eq!(tab.displayed_action_target(&rows).as_deref(), Some(B));
    tab.selected_paths.remove(B);
    assert_eq!(tab.displayed_action_target(&rows).as_deref(), Some(A));
    tab.selected_paths.insert(C.to_owned());
    tab.keyboard_cursor = Some(A.into());
    assert_eq!(tab.displayed_action_target(&rows).as_deref(), Some(A));
}
