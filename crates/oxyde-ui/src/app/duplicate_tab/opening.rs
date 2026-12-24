//! Where a duplicate search lands, and the way back to its criteria.
use super::{duplicates_path, parse_duplicates_path, OxydeApp, TabState};
use crate::workspace::{SortColumn, SortDirection, ViewMode, WorkspaceState};
use gpui::{Context, Window};
use oxyde_search::commands::duplicates::DuplicateSearchOptions;

impl OxydeApp {
    /// Searches `roots` in the duplicates tab already open, whichever window has it, else in
    /// a new one beside the active tab, and brings its window forward.
    pub(crate) fn show_duplicates(
        &mut self,
        roots: Vec<String>,
        options: DuplicateSearchOptions,
        cx: &mut Context<Self>,
    ) {
        let path = duplicates_path(&roots, options);
        let open = self
            .workspaces()
            .find_map(WorkspaceState::duplicates_tab_id);
        let open = open.and_then(|id| Some((self.search_tab_location(&id)?, id)));
        if let Some(((pane, index), id)) = open {
            if let Some(tab) = self.tab_mut(&id) {
                // The same criteria search again too.
                tab.duplicates = None;
            }
            self.switch_tab(&pane, index, cx);
            self.load_path(&pane, path, cx);
        } else {
            let pane = self.state.active_pane_id.clone();
            self.add_tab(&pane, path, true, cx);
            if let Some(tab) = self
                .state
                .find_pane_mut(&pane)
                .map(|pane| pane.active_tab_mut())
                .filter(|tab| tab.is_duplicates())
            {
                // Copies share their name: what tells them apart is where they are.
                tab.view_mode = ViewMode::Details;
                tab.sort_column = SortColumn::Location;
                tab.sort_direction = SortDirection::Ascending;
            }
        }
        if let Some(window) = self.current_main_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| window.activate_window());
            });
        }
        cx.notify();
    }

    /// Opens the criteria window on those of the tab `tab_id`.
    pub(super) fn edit_duplicates(
        &mut self,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let criteria = self
            .tab_mut(tab_id)
            .and_then(|tab| parse_duplicates_path(&tab.path));
        if let Some(criteria) = criteria {
            self.open_duplicate_criteria(Some(criteria), window, cx);
        }
    }

    /// Closes the tab; the only one of its window goes to the home folder instead.
    pub(super) fn close_duplicates(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some((pane, index)) = self.search_tab_location(tab_id) else {
            return;
        };
        if self.state.can_close_tabs_of(&pane) {
            self.close_tab(&pane, index, cx);
            return;
        }
        if let Some(tab) = self.tab_mut(tab_id) {
            tab.duplicates = None;
        }
        self.load_path(&pane, WorkspaceState::home_location(), cx);
    }
}

impl WorkspaceState {
    /// The first tab listing duplicates.
    fn duplicates_tab_id(&self) -> Option<String> {
        let mut found = None;
        self.layout.visit_panes(&mut |pane| {
            if found.is_none() {
                found = pane
                    .tabs
                    .iter()
                    .find(|tab| TabState::is_duplicates(tab))
                    .map(|tab| tab.id.clone());
            }
        });
        found
    }
}
