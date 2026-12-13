use super::table_hover;

#[test]
fn moving_between_touching_rows_keeps_the_table_hovered_both_ways() {
    // Downwards: the row entered hears it before the row left.
    let entered = table_hover(Some((4, 4)), 4, 5, true);
    assert_eq!(table_hover(entered, 4, 4, false), Some((4, 5)));
    // Upwards: the row left hears it first.
    let left = table_hover(Some((4, 6)), 4, 6, false);
    assert_eq!(table_hover(left, 4, 5, true), Some((4, 5)));
}

#[test]
fn leaving_the_table_clears_it() {
    assert_eq!(table_hover(Some((4, 6)), 4, 6, false), None);
    // Another table entered first stays hovered.
    let entered = table_hover(Some((4, 6)), 8, 8, true);
    assert_eq!(table_hover(entered, 4, 6, false), Some((8, 8)));
}
