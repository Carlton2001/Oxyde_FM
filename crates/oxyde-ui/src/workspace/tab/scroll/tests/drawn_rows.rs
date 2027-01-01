use crate::date_groups::DisplayRow;
use crate::workspace::{TabState, ViewMode};

#[test]
fn details_rows_are_counted_at_the_height_they_are_drawn_at() {
    let mut tab = TabState::new("test".into(), "C:/folder".into());
    tab.view_mode = ViewMode::Details;
    // One step of zoom: a row of 29.75 px, drawn 30 px high at 100 %.
    crate::scale::set_reference(17);
    tab.drawn_scale.set(1.0);
    let rows: Vec<_> = (0..1000)
        .map(|index| DisplayRow::Files(vec![index]))
        .collect();
    let place = tab.extent(&rows, 400);
    crate::scale::set_reference(crate::scale::BASE_REM_SIZE);
    assert_eq!(place, Some((12000.0, 30.0)));
}
