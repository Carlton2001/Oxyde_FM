use super::nearest_shown;
use std::collections::HashSet;

#[test]
fn an_arrow_from_a_folded_group_reaches_the_nearest_file_shown() {
    // Display order 0..6; files 2 and 3 are in a folded group.
    let order = [0, 1, 2, 3, 4, 5];
    let shown: HashSet<usize> = [0, 1, 4, 5].into_iter().collect();
    assert_eq!(nearest_shown(&order, &shown, 3, true), Some(4));
    assert_eq!(nearest_shown(&order, &shown, 2, false), Some(1));
    assert_eq!(
        nearest_shown(&order, &[0].into_iter().collect(), 3, true),
        None
    );
    assert_eq!(nearest_shown(&order, &shown, 9, true), None);
}

#[test]
fn home_end_and_pages_jump_within_the_rows_shown() {
    use super::jump_target;
    let rows: Vec<&[usize]> = vec![&[0, 1, 2], &[3, 4, 5], &[6, 7, 8], &[9]];
    assert_eq!(jump_target(&rows, Some(4), "home", 2), Some(0));
    assert_eq!(jump_target(&rows, Some(4), "end", 2), Some(9));
    assert_eq!(jump_target(&rows, Some(1), "pagedown", 2), Some(7));
    // The last row is shorter: the column clamps to it.
    assert_eq!(jump_target(&rows, Some(5), "pagedown", 5), Some(9));
    assert_eq!(jump_target(&rows, Some(8), "pageup", 2), Some(2));
    assert_eq!(jump_target(&rows, None, "pagedown", 1), Some(3));
    assert_eq!(jump_target(&[], None, "end", 1), None);
}
