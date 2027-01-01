use super::{display_rows, rem_pixels, Place, TabState};
use crate::date_groups::{row_height, DisplayRow};
use crate::workspace::ViewMode;
use gpui::{point, px, rems, size};
use oxyde_platform_api::models::FileEntry;

fn fixture(mode: ViewMode) -> TabState {
    crate::scale::set_reference(16);
    let mut tab = TabState::new("test".into(), "folder".into());
    tab.view_mode = mode;
    tab.files = std::sync::Arc::new(
        (0..100)
            .map(|index| FileEntry {
                name: format!("file-{index:03}"),
                path: format!("folder/file-{index:03}"),
                modified: 0,
                ..Default::default()
            })
            .collect(),
    );
    tab.update_cache();
    tab.keyboard_cursor = Some("folder/file-090".into());
    tab
}

#[test]
fn shrinking_details_pane_keeps_focused_row_above_status_bar() {
    let tab = fixture(ViewMode::Details);
    tab.keep_cursor_visible(size(800.0, 300.0));
    let bottom = 91.0 * crate::style::row_height();
    let visible_height = 300.0
        - rem_pixels(crate::style::TAB_BAR_HEIGHT).as_f32()
        - rem_pixels(crate::style::NAV_BAR_HEIGHT).as_f32()
        - rem_pixels(rems(2.0)).as_f32()
        - crate::style::column_header_height()
        - crate::components::scrollbar::track_width();
    let visible_top = -tab.list_scroll.0.borrow().base_handle.offset().y.as_f32();
    assert!((visible_top + visible_height - bottom).abs() < 0.1);
}

#[test]
fn resizing_without_focus_preserves_scroll_position() {
    let mut tab = fixture(ViewMode::Grid);
    tab.keyboard_cursor = None;
    tab.list_scroll
        .0
        .borrow()
        .base_handle
        .set_offset(point(px(0.0), px(-150.0)));
    tab.keep_cursor_visible(size(800.0, 300.0));
    assert_eq!(
        tab.list_scroll.0.borrow().base_handle.offset().y,
        px(-150.0)
    );
}

#[test]
fn shrinking_grouped_grid_reveals_focus_with_variable_row_heights() {
    let mut tab = fixture(ViewMode::Grid);
    tab.group_mode = crate::date_groups::GroupMode::Date;
    tab.keep_cursor_visible(size(800.0, 300.0));
    let columns = crate::style::GridGeometry::for_viewport(
        crate::style::CardLayout::grid(),
        800.0,
        crate::components::scrollbar::track_width(),
    )
    .columns;
    let rows = display_rows(
        tab.filtered_files(),
        tab.grouping(),
        &tab.collapsed_groups,
        columns,
    );
    let row = rows
        .iter()
        .position(|row| matches!(row, DisplayRow::Files(indices) if indices.contains(&90)))
        .unwrap();
    let top = crate::date_groups::content_height(&rows[..row], ViewMode::Grid.cards());
    let bottom = top + row_height(&rows[row], ViewMode::Grid.cards());
    let viewport = 300.0
        - rem_pixels(crate::style::TAB_BAR_HEIGHT).as_f32()
        - rem_pixels(crate::style::NAV_BAR_HEIGHT).as_f32()
        - rem_pixels(rems(2.0)).as_f32();
    let visible_top = -tab.list_scroll.0.borrow().base_handle.offset().y.as_f32();
    assert!(top >= visible_top - 0.1 && bottom <= visible_top + viewport + 0.1);
}

#[test]
fn a_list_zoomed_keeps_what_it_shows_at_its_top() {
    for mode in [ViewMode::Details, ViewMode::Tiles, ViewMode::Grid] {
        let tab = fixture(mode);
        assert_eq!(tab.place_shown(800.0), None, "the top stays the top");
        tab.show_at_top(40, 800.0);
        let place = match mode {
            ViewMode::Details => Place::Row(40.5),
            _ => tab.place_shown(800.0).unwrap(),
        };
        tab.show_place(place, 800.0);
        assert_eq!(tab.place_shown(800.0), Some(place));
        // Larger, in a pane that leaves more to the sidebar.
        crate::scale::set_reference(24);
        tab.show_place(place, 700.0);
        let Some(shown) = tab.place_shown(700.0) else {
            panic!("back at the top")
        };
        match (place, shown) {
            (Place::Row(before), Place::Row(after)) => assert!((before - after).abs() < 0.01),
            (Place::Entry(before), Place::Entry(after)) => {
                assert!(after <= before && before < after + tab.card_columns(700.0));
            }
            _ => panic!("{place:?} became {shown:?}"),
        }
    }
    crate::scale::set_reference(16);
}
