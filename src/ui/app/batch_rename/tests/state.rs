use super::moved;

#[test]
fn rows_move_before_a_row_above_and_after_a_row_below() {
    assert_eq!(moved(5, &[3], 1), Some(vec![0, 3, 1, 2, 4]));
    assert_eq!(moved(5, &[1], 3), Some(vec![0, 2, 3, 1, 4]));
    assert_eq!(moved(5, &[4, 1], 2), Some(vec![0, 1, 4, 2, 3]));
    assert_eq!(moved(5, &[0, 1], 4), Some(vec![2, 3, 4, 0, 1]));
}

#[test]
fn nothing_moves_onto_itself_or_out_of_the_list() {
    assert_eq!(moved(5, &[2], 2), None);
    assert_eq!(moved(5, &[], 2), None);
    assert_eq!(moved(5, &[2], 7), None);
    assert_eq!(moved(5, &[1, 2], 1), None);
}
