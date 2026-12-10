//! Opening beside the current view: the selected folders in new tabs (Ctrl+Enter, the
//! menu's Open in new tab) or new windows (Shift+Enter), as Nautilus does, and the
//! folder shown in a new window (Ctrl+N).
use super::OxydeApp;
use gpui::Context;

impl OxydeApp {
    /// The folders, browsable archives and disk images among `paths`, in the active
    /// pane's listing order.
    fn browsable_among(&self, paths: &[String]) -> Vec<(String, bool)> {
        let wanted: std::collections::HashSet<&str> = paths.iter().map(String::as_str).collect();
        self.state
            .find_pane(&self.state.active_pane_id)
            .into_iter()
            .flat_map(|pane| pane.active_tab().files.iter())
            .filter(|file| {
                wanted.contains(file.path.as_str())
                    && (file.is_dir
                        || file.is_navigable_archive()
                        || file.needs_mount_for_browsing())
            })
            .map(|file| (file.path.clone(), file.is_dir))
            .collect()
    }

    /// Opens each folder among `paths` in a tab of its own after the active one.
    pub(crate) fn open_in_new_tabs(&mut self, paths: &[String], cx: &mut Context<Self>) {
        let pane_id = self.state.active_pane_id.clone();
        for (path, _) in self.browsable_among(paths) {
            self.open_directory_item(&pane_id, path, true, cx);
        }
    }

    /// Ctrl+N: a main window on the folder shown, as Explorer and Nautilus open it;
    /// on the home folder from a search, the trash or a tool.
    pub(super) fn open_new_window(&mut self, cx: &mut Context<Self>) {
        let shown = self
            .state
            .find_pane(&self.state.active_pane_id)
            .map(|pane| pane.active_tab().path.clone())
            .filter(|path| {
                !crate::ui::workspace::is_tool_path(path)
                    && super::search::parse_search_path(path).is_none()
            });
        let state = match shown {
            Some(path) => crate::ui::workspace::WorkspaceState::with_tab(
                crate::ui::workspace::TabState::new(crate::ui::workspace::new_tab_id(), path),
            ),
            None => crate::ui::workspace::WorkspaceState::new(),
        };
        let app = cx.entity();
        cx.defer(move |cx| {
            super::main_windows::lifecycle::open_new(app.clone(), state, None, cx);
            app.update(cx, |app, cx| app.save_workspace(cx));
        });
    }

    /// The selection of the active tab, as Ctrl+Enter and Shift+Enter take it.
    fn selection(&self) -> Vec<String> {
        self.state
            .find_pane(&self.state.active_pane_id)
            .map(|pane| pane.active_tab().selected_paths.iter().cloned().collect())
            .unwrap_or_default()
    }

    pub(super) fn open_selection_in_new_tabs(&mut self, cx: &mut Context<Self>) {
        let selection = self.selection();
        self.open_in_new_tabs(&selection, cx);
    }

    /// Opens each selected folder in a main window of its own. Archives and disk
    /// images, which open through their tab, are left to Ctrl+Enter.
    pub(super) fn open_selection_in_new_windows(&mut self, cx: &mut Context<Self>) {
        let folders: Vec<String> = self
            .browsable_among(&self.selection())
            .into_iter()
            .filter(|(_, is_dir)| *is_dir)
            .map(|(path, _)| path)
            .collect();
        if folders.is_empty() {
            return;
        }
        let app = cx.entity();
        // Outside this update: GPUI draws each window before `open_new` returns.
        cx.defer(move |cx| {
            for folder in folders {
                let tab =
                    crate::ui::workspace::TabState::new(crate::ui::workspace::new_tab_id(), folder);
                let state = crate::ui::workspace::WorkspaceState::with_tab(tab);
                super::main_windows::lifecycle::open_new(app.clone(), state, None, cx);
            }
            app.update(cx, |app, cx| app.save_workspace(cx));
        });
    }
}
