use super::step;

/// The drives, then the folders and « Add a folder… ».
const DRIVES: usize = 3;

#[test]
fn up_and_down_stop_at_the_ends() {
    assert_eq!(step(0, 4, DRIVES, "up"), Some(0));
    assert_eq!(step(0, 4, DRIVES, "down"), Some(1));
    assert_eq!(step(3, 4, DRIVES, "down"), Some(3));
}

#[test]
fn home_and_end_reach_the_first_and_last_entries() {
    assert_eq!(step(2, 4, DRIVES, "home"), Some(0));
    assert_eq!(step(1, 4, DRIVES, "end"), Some(3));
}

#[test]
fn a_cursor_past_a_removed_entry_comes_back_inside() {
    assert_eq!(step(9, 3, DRIVES, "up"), Some(1));
    assert_eq!(step(9, 3, DRIVES, "down"), Some(2));
}

#[test]
fn left_and_right_go_to_the_other_column() {
    // Three drives beside a folder and the entry that adds one.
    assert_eq!(step(0, 5, DRIVES, "right"), Some(3));
    assert_eq!(step(2, 5, DRIVES, "right"), Some(4));
    assert_eq!(step(4, 5, DRIVES, "right"), Some(4));
    assert_eq!(step(4, 5, DRIVES, "left"), Some(1));
    assert_eq!(step(1, 5, DRIVES, "left"), Some(1));
    // More folders than drives.
    assert_eq!(step(5, 6, 1, "left"), Some(0));
    // No drive listed.
    assert_eq!(step(1, 3, 0, "left"), Some(1));
    assert_eq!(step(1, 3, 0, "right"), Some(1));
}

#[test]
fn other_keys_and_an_empty_list_take_nothing() {
    assert_eq!(step(0, 4, DRIVES, "a"), None);
    assert_eq!(step(0, 0, DRIVES, "down"), None);
}
