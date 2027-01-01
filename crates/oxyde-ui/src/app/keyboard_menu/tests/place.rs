use super::file_place;
use crate::date_groups::DisplayRow;
use crate::scale::set_reference;
use crate::style::{row_height, CardLayout, GridSize};
use crate::workspace::{TabState, ViewMode};

#[test]
fn finds_the_row_and_column_of_a_file() {
    set_reference(16);
    let rows = [
        DisplayRow::Files(vec![0, 1, 2]),
        DisplayRow::Files(vec![3, 4, 5]),
    ];
    let mut tab = TabState::new("test".into(), "C:/folder".into());
    tab.view_mode = ViewMode::Grid;
    let medium = CardLayout::Grid(GridSize::Medium);
    assert_eq!(
        file_place(&tab, &rows, 4),
        Some((medium.row_height(), medium.row_height(), 1))
    );
    tab.view_mode = ViewMode::Details;
    assert_eq!(file_place(&tab, &rows, 0), Some((0.0, row_height(), 0)));
    assert_eq!(file_place(&tab, &rows, 9), None);
}
