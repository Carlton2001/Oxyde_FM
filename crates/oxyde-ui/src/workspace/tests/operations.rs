use super::*;

#[test]
fn show_only_replaces_the_layout_and_keeps_the_given_order() {
    let pane = PaneState::new(TabState::new("tab-0".into(), "/saved".into()));
    let saved = pane.id.clone();
    let mut state = WorkspaceState {
        active_pane_id: saved.clone(),
        layout: LayoutNode::Pane(Box::new(pane)),
        expanded_paths: Default::default(),
        sidebar_items: Vec::new(),
        closed_tabs: Default::default(),
        chooser_places: None,
    };
    state.show_only(&["/a".into(), "/b".into(), "smb://server/share".into()]);
    let LayoutNode::Pane(pane) = &state.layout else {
        panic!("one pane expected")
    };
    assert_ne!(pane.id, saved);
    assert_eq!(state.active_pane_id, pane.id);
    assert_eq!(pane.active_tab_index, 0);
    let paths: Vec<_> = pane.tabs.iter().map(|tab| tab.path.as_str()).collect();
    assert_eq!(paths, ["/a", "/b", "smb://server/share"]);
    let ids: std::collections::HashSet<_> = pane.tabs.iter().map(|tab| tab.id.as_str()).collect();
    assert_eq!(ids.len(), 3);
}

#[test]
fn a_new_tab_takes_the_sort_of_the_tab_it_opens_from() {
    use crate::workspace::{SortColumn, SortDirection};
    let open_from = |path: &str, column: SortColumn| {
        let mut state = WorkspaceState::new();
        let pane_id = state.active_pane_id.clone();
        let pane = state.find_pane_mut(&pane_id).unwrap();
        pane.active_tab_mut().path = "trash://".into();
        pane.active_tab_mut().sort_column = column;
        pane.active_tab_mut().sort_direction = SortDirection::Descending;
        state.add_tab(&pane_id, path.into(), true);
        let tab = state.find_pane(&pane_id).unwrap().active_tab();
        (tab.sort_column, tab.sort_direction)
    };
    assert_eq!(
        open_from("/home", SortColumn::Modified),
        (SortColumn::Modified, SortDirection::Descending)
    );
    assert_eq!(
        open_from("trash://", SortColumn::DeletedAt),
        (SortColumn::DeletedAt, SortDirection::Descending)
    );
    assert_eq!(
        open_from("/home", SortColumn::DeletedAt),
        (SortColumn::Name, SortDirection::Ascending)
    );
    assert_eq!(
        open_from("/home", SortColumn::OriginalLocation),
        (SortColumn::Name, SortDirection::Ascending)
    );
    assert_eq!(
        open_from("/home", SortColumn::Location),
        (SortColumn::Name, SortDirection::Ascending)
    );
}

#[test]
fn closing_the_last_explorer_beside_the_viewer_keeps_an_explorer_active() {
    let mut state = WorkspaceState::new();
    let explorer = state.active_pane_id.clone();
    state.add_viewer().unwrap();
    let path = state.find_pane(&explorer).unwrap().tabs[0].path.clone();
    state.close_tab_id(&explorer, 0);
    let pane = state.find_pane(&explorer).expect("the explorer stays");
    assert_eq!(state.active_pane_id, explorer);
    assert_eq!(pane.tabs.len(), 1);
    assert_eq!(pane.tabs[0].path, path);
    assert!(!state.is_tool_pane(&state.active_pane_id));
}

#[test]
fn moving_a_tab_reports_the_never_listed_tab_it_uncovers() {
    use crate::workspace::TabLoadStatus;
    // A restored session: only the tab each pane shows was listed.
    let restored = || {
        let tab = |id: &str, listed: bool| {
            let mut tab = TabState::new(id.into(), format!("/{id}"));
            if listed {
                tab.load_status = TabLoadStatus::Ready;
            }
            tab
        };
        let mut left = PaneState::new(tab("a", false));
        left.tabs.push(tab("b", true));
        left.active_tab_index = 1;
        let right = PaneState::new(tab("c", true));
        let ids = (left.id.clone(), right.id.clone());
        let mut state = WorkspaceState::new();
        state.active_pane_id = ids.0.clone();
        state.layout = LayoutNode::Split {
            id: "split".into(),
            axis: LayoutAxis::Horizontal,
            children: vec![
                LayoutNode::Pane(Box::new(left)),
                LayoutNode::Pane(Box::new(right)),
            ],
            weights: vec![1.0, 1.0],
        };
        (state, ids.0, ids.1)
    };

    let (mut state, left, right) = restored();
    assert!(state.panes_showing_unlisted_tabs().is_empty());
    state.move_tab_to_pane_id(&left, 1, &right);
    assert_eq!(state.panes_showing_unlisted_tabs(), [left]);

    let (mut state, left, right) = restored();
    state.split_tab_to_axis(&left, 1, &right, LayoutAxis::Vertical, true);
    assert_eq!(state.panes_showing_unlisted_tabs(), [left]);

    // The tab moved from behind another one is the one to list.
    let (mut state, left, right) = restored();
    state.move_tab_to_pane_id(&left, 0, &right);
    assert_eq!(state.panes_showing_unlisted_tabs(), [right]);
}

#[test]
fn duplicating_an_inactive_tab_keeps_its_own_sort() {
    use crate::workspace::{SortColumn, SortDirection};
    let active = TabState::new("tab-0".into(), "/a".into());
    let mut other = TabState::new("tab-1".into(), "/b".into());
    other.sort_column = SortColumn::Modified;
    other.sort_direction = SortDirection::Descending;
    let mut pane = PaneState::new(active);
    pane.tabs.push(other);
    let id = pane.id.clone();
    let mut state = WorkspaceState::new();
    state.layout = LayoutNode::Pane(Box::new(pane));
    let copy = state.duplicate_tab(&id, 1).unwrap();
    let copy = &state.find_pane(&id).unwrap().tabs[copy];
    assert_eq!(copy.path, "/b");
    assert_eq!(copy.sort_column, SortColumn::Modified);
    assert_eq!(copy.sort_direction, SortDirection::Descending);
}
