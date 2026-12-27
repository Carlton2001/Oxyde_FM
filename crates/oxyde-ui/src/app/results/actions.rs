//! What the filter bar and the navigation bar of a search do, duplicates included.
use super::{FolderTree, OxydeApp};
use gpui::{Context, Window};

impl OxydeApp {
    /// Filters what the search of `tab_id` found again, off the UI thread.
    fn refresh_results(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        if self.tab_mut(tab_id).is_some_and(|tab| tab.is_duplicates()) {
            self.refresh_duplicate_groups(tab_id, cx);
        } else {
            self.prepare_current_tab(tab_id.to_owned(), cx);
        }
        cx.notify();
    }

    pub(super) fn change_results_text(
        &mut self,
        tab_id: &str,
        text: String,
        cx: &mut Context<Self>,
    ) {
        self.activate_pane_of_tab(tab_id, cx);
        if let Some(results) = self.tab_mut(tab_id).and_then(|tab| tab.results_mut()) {
            results.text = text;
            self.refresh_results(tab_id, cx);
        }
    }

    /// Empties the text of the filter field, the other filters staying.
    pub(in crate::app) fn clear_results_text(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(results) = self.tab_mut(tab_id).and_then(|tab| tab.results_mut()) else {
            return;
        };
        results.text.clear();
        if let Some(input) = results.input.clone() {
            input.update(cx, |input, cx| input.set_content(String::new(), cx));
        }
        self.refresh_results(tab_id, cx);
    }

    fn change_folder_tree(
        &mut self,
        tab_id: &str,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut FolderTree),
    ) {
        if let Some(tree) = self.tab_mut(tab_id).and_then(|tab| tab.folder_tree_mut()) {
            change(tree);
            self.refresh_results(tab_id, cx);
        }
    }

    /// Shows or hides the tree of folders to leave out.
    pub(crate) fn toggle_result_folders(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        self.change_folder_tree(tab_id, cx, |tree| tree.open = !tree.open);
    }

    pub(crate) fn toggle_ignored_folder(
        &mut self,
        tab_id: &str,
        folder: &str,
        cx: &mut Context<Self>,
    ) {
        self.change_folder_tree(tab_id, cx, |tree| tree.toggle_ignored(folder));
    }

    pub(crate) fn toggle_unfolded_folder(
        &mut self,
        tab_id: &str,
        folder: &str,
        cx: &mut Context<Self>,
    ) {
        if let Some(tree) = self.tab_mut(tab_id).and_then(|tab| tab.folder_tree_mut()) {
            tree.toggle_unfolded(folder);
        }
        cx.notify();
    }

    /// Stops the search of `tab_id`, which keeps what it found.
    pub(super) fn stop_search(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        if self.tab_mut(tab_id).is_some_and(|tab| tab.is_duplicates()) {
            self.stop_duplicate_search(tab_id, cx);
        } else {
            self.stop_quick_search(tab_id, cx);
        }
    }

    /// Searches again without a limit, which cut what the search of `tab_id` found.
    pub(super) fn show_all_results(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some((pane_id, index)) = self.search_tab_location(tab_id) else {
            return;
        };
        let Some(tab) = self.tab_mut(tab_id) else {
            return;
        };
        let path = tab.path.clone();
        if let Some(results) = tab.results_mut() {
            results.unlimited = true;
            self.request_quick_search(&pane_id, index, path, cx);
        }
    }

    /// Opens the window of the criteria `tab_id` was searched by.
    pub(super) fn edit_search(
        &mut self,
        pane_id: &str,
        tab_id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.tab_mut(tab_id).is_some_and(|tab| tab.is_duplicates()) {
            self.edit_duplicates(tab_id, window, cx);
        } else {
            self.activate_pane(pane_id, cx);
            // One left open may hold other criteria.
            crate::app::advanced_search::close_advanced_search_windows(cx);
            self.open_advanced_search(window, cx);
        }
    }
}
