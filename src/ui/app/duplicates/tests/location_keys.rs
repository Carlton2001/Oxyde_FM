use super::step;

#[test]
fn up_and_down_stop_at_the_ends() {
    assert_eq!(step(0, 4, "up"), Some(0));
    assert_eq!(step(0, 4, "down"), Some(1));
    assert_eq!(step(3, 4, "down"), Some(3));
}

#[test]
fn home_and_end_reach_the_first_and_last_entries() {
    assert_eq!(step(2, 4, "home"), Some(0));
    assert_eq!(step(1, 4, "end"), Some(3));
}

#[test]
fn a_cursor_past_a_removed_entry_comes_back_inside() {
    assert_eq!(step(9, 3, "up"), Some(1));
    assert_eq!(step(9, 3, "down"), Some(2));
}

#[test]
fn other_keys_and_an_empty_list_take_nothing() {
    assert_eq!(step(0, 4, "left"), None);
    assert_eq!(step(0, 0, "down"), None);
}
