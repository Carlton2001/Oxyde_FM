use super::*;
use crate::gallery::shapes;
use gpui::size;
use oxyde_platform_api::models::FileEntry;

fn fixture(folder: &str) -> TabState {
    crate::scale::set_reference(16);
    let mut tab = TabState::new("test".into(), folder.into());
    tab.gallery = true;
    tab.files = Arc::new(
        (0..90)
            .map(|index| FileEntry {
                name: format!("photo-{index:03}.jpg"),
                path: format!("{folder}/photo-{index:03}.jpg"),
                size: 1000 + index,
                ..Default::default()
            })
            .collect(),
    );
    tab.update_cache();
    tab
}

fn offset(tab: &TabState) -> f32 {
    -tab.list_scroll.0.borrow().base_handle.offset().y.as_f32()
}

fn scroll_to(tab: &TabState, offset: f32) {
    let scroll = &tab.list_scroll.0.borrow().base_handle;
    scroll.set_offset(point(px(0.0), px(-offset)));
}

#[test]
fn the_gallery_is_an_option_of_the_grid() {
    let mut tab = fixture("option");
    assert!(tab.shows_gallery());
    assert!(tab.gallery_layout(None).is_none(), "drawn nowhere yet");
    let layout = tab.gallery_layout(Some(800.0)).unwrap();
    assert!(Arc::ptr_eq(&layout, &tab.gallery_layout(None).unwrap()));
    assert_eq!(tab.card_columns(800.0), 1);
    for mode in [ViewMode::Details, ViewMode::Tiles] {
        tab.view_mode = mode;
        assert!(!tab.shows_gallery() && tab.gallery_layout(Some(800.0)).is_none());
    }
    tab.view_mode = ViewMode::Grid;
    assert!(tab.shows_gallery());
}

#[test]
fn what_is_in_view_stays_when_proportions_are_learned_or_the_pane_resized() {
    let tab = fixture("anchor");
    let before = tab.gallery_layout(Some(800.0)).unwrap();
    let anchor = before.places[40];
    // The line of this card starts 30 pixels below the top.
    scroll_to(&tab, anchor.top - 30.0);
    let first = before
        .places
        .iter()
        .find(|place| place.top >= anchor.top - 30.0)
        .unwrap();
    // Everything above becomes upright, thus higher.
    for file in &tab.filtered_files()[..20] {
        shapes::correct(shapes::Key::of(file), Some((300, 600)), shapes::shape(file));
    }
    let after = tab.gallery_layout(None).unwrap();
    let moved = after.place(first.index).unwrap();
    assert!(moved.top > first.top + 100.0);
    assert!((moved.top - offset(&tab) - 30.0).abs() < 0.1);
    let narrow = tab.gallery_layout(Some(500.0)).unwrap();
    assert_ne!(narrow.column_width, after.column_width);
    let in_view = narrow
        .between(offset(&tab), offset(&tab) + 60.0)
        .map(|place| place.index);
    assert!(in_view
        .into_iter()
        .any(|index| index.abs_diff(first.index) <= 4));
    // At the top, the top stays.
    scroll_to(&tab, 0.0);
    tab.gallery_layout(Some(800.0));
    assert_eq!(offset(&tab), 0.0);
}

#[test]
fn an_entry_is_shown_where_its_card_is() {
    let mut tab = fixture("reveal");
    tab.show_at_top(60, 800.0);
    let top = tab.gallery_layout(None).unwrap().place(60).unwrap().top;
    assert!(top > 0.0);
    assert_eq!(offset(&tab), top);
    // The cursor at the end of the folder, in a pane that shrinks.
    tab.keyboard_cursor = Some("reveal/photo-089.jpg".into());
    tab.keep_cursor_visible(size(800.0, 400.0));
    let layout = tab.gallery_layout(None).unwrap();
    let place = layout.place(89).unwrap();
    assert!(offset(&tab) <= place.top && offset(&tab) > place.top - 400.0);
}

#[test]
fn the_choice_goes_with_the_tab_its_copies_and_the_session() {
    use crate::workspace::WorkspaceState;
    let mut state = WorkspaceState::with_tab(fixture("kept"));
    let pane = state.active_pane_id.clone();
    let shown = |state: &WorkspaceState| {
        let pane = state.find_pane(&state.active_pane_id).unwrap();
        pane.active_tab().gallery
    };
    state.add_tab(&pane, "elsewhere".into(), true);
    assert!(shown(&state));
    state.duplicate_tab(&pane, 0);
    assert!(shown(&state));
    let saved = serde_json::to_value(state.saved_snapshot(260.0)).unwrap();
    let restored = serde_json::from_value(saved).unwrap();
    let restored = WorkspaceState::from_saved_snapshot(restored).unwrap().0;
    assert!(shown(&restored));
    state.close_tab_id(&pane, 1);
    state.reopen_closed_tab().unwrap();
    assert!(shown(&state));
    // Nothing is written for the others.
    let plain = WorkspaceState::with_tab(TabState::new("plain".into(), "plain".into()));
    let saved = serde_json::to_string(&plain.saved_snapshot(260.0)).unwrap();
    assert!(!saved.contains("gallery"));
}
