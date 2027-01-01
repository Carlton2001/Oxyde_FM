use crate::app::drive_watchers::DirectoryWatcher;
use crate::app::OxydeApp;
use crate::components::input::{InputAppearance, TextInput, TextInputOptions};
use crate::i18n::{I18nContext, Message};
use crate::paths::paths_match;
use crate::scale::logical;
use crate::workspace::remember_place;
use gpui::*;
use oxyde_archive::commands::io::list_dir_unsorted_until as list_dir;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

mod trash_loading;

mod breadcrumb;

impl OxydeApp {
    /// Refresh the file list of a specific tab without disturbing its scroll / selection / filters.
    pub fn refresh_tab_files(
        &mut self,
        pane_id: &str,
        tab_idx: usize,
        path: String,
        cx: &mut Context<Self>,
    ) {
        self.enter_window_of_pane(pane_id);
        self.request_tab_files(pane_id, tab_idx, path, false, cx);
    }

    pub(crate) fn follow_active_path(&mut self, cx: &mut Context<Self>) {
        if !self.follows_active_path() || self.sidebar_collapsed || self.places.drives.is_empty() {
            self.sidebar_follow_task = None;
            self.sidebar_follow_path = None;
            return;
        }
        let Some(path) = self
            .state
            .find_pane(&self.state.active_pane_id)
            .map(|pane| pane.active_tab().path.clone())
        else {
            return;
        };
        if self.sidebar_follow_path.as_ref() == Some(&path) {
            return;
        }
        self.sidebar_follow_task = None;
        self.sidebar_follow_path = Some(path.clone());
        let ancestors: Vec<String> = std::path::Path::new(&path)
            .ancestors()
            .filter(|p| !p.as_os_str().is_empty())
            .map(|p| p.to_string_lossy().into_owned())
            .collect();
        let Some((root, root_index)) = self.places.roots().find_map(|drive| {
            ancestors
                .iter()
                .position(|ancestor| paths_match(ancestor, &drive.path))
                .map(|index| (drive.path.clone(), index))
        }) else {
            return;
        };
        let targets: Vec<String> = ancestors[..root_index].iter().rev().cloned().collect();
        let cached: std::collections::HashMap<_, _> = std::iter::once(&root)
            .chain(targets.iter())
            .take(targets.len())
            .filter_map(|parent| {
                self.places
                    .sidebar_nodes
                    .get(parent)
                    .map(|nodes| (parent.clone(), nodes.clone()))
            })
            .collect();
        let window = self.current_window;
        self.sidebar_follow_task = Some(cx.spawn(async move |this, cx| {
            let mut current = root;
            let mut loaded = Vec::new();
            for (index, target) in targets.iter().enumerate() {
                // Refresh the immediate parent so newly created folders can be revealed,
                // and any cached level that lacks the next folder: it was made since.
                let nodes = if index + 1 < targets.len() {
                    cached
                        .get(&current)
                        .filter(|nodes| nodes.iter().any(|node| paths_match(&node.path, target)))
                        .cloned()
                } else {
                    None
                };
                let nodes = match nodes {
                    Some(nodes) => nodes,
                    None => match oxyde_fs::commands::sidebar::get_sidebar_nodes(current.clone())
                        .await
                    {
                        Ok(nodes) => nodes,
                        Err(error) => {
                            log::warn!("Cannot follow sidebar path {current}: {error:?}");
                            break;
                        }
                    },
                };
                let next = nodes
                    .iter()
                    .find(|node| paths_match(&node.path, target))
                    .map(|node| node.path.clone());
                loaded.push((current.clone(), nodes));
                let Some(next) = next else {
                    break;
                };
                current = next;
            }
            let _ = this.update(cx, |this, cx| {
                if !this.return_to_window(window)
                    || !this.follows_active_path()
                    || this.sidebar_collapsed
                    || this.sidebar_follow_path.as_ref() != Some(&path)
                    || this
                        .state
                        .find_pane(&this.state.active_pane_id)
                        .is_none_or(|pane| pane.active_tab().path != path)
                {
                    return;
                }
                for (parent, nodes) in loaded {
                    this.state.expanded_paths.insert(parent.clone());
                    this.places.sidebar_nodes.insert(parent, nodes);
                }
                this.refresh_sidebars();
                if let Some(index) = sidebar_reveal_index(
                    &this.state.sidebar_items,
                    &path,
                    this.show_hidden,
                    this.show_system,
                    this.show_network(),
                ) {
                    this.sidebar_selected_path = Some(current);
                    let visible: Vec<_> = crate::components::sidebar::visible_sidebar_items(
                        &this.state.sidebar_items,
                        this.show_hidden,
                        this.show_system,
                        this.show_network(),
                    )
                    .collect();
                    let top: f32 =
                        crate::scale::rem_pixels(crate::components::sidebar::LIST_PADDING).as_f32()
                            + visible
                                .iter()
                                .take(index)
                                .map(|item| crate::components::sidebar::sidebar_item_height(item))
                                .sum::<f32>();
                    let height = visible
                        .get(index)
                        .map(|item| crate::components::sidebar::sidebar_item_height(item))
                        .unwrap_or(0.0);
                    let content =
                        crate::scale::rem_pixels(crate::components::sidebar::LIST_PADDING).as_f32()
                            * 2.0
                            + visible
                                .iter()
                                .map(|item| crate::components::sidebar::sidebar_item_height(item))
                                .sum::<f32>();
                    let scroll = this.sidebar_scroll.0.borrow().base_handle.clone();
                    this.sidebar_glide.reveal(&scroll, top, height, content);
                }
                this.reconcile_watchers(cx);
                cx.notify();
            });
        }));
    }

    pub(crate) fn sidebar_display_width(&self) -> f32 {
        if self.sidebar_collapsed {
            // The rail is as wide as its square cells.
            crate::scale::rem_pixels(crate::components::sidebar::rail_width(
                self.action_bar_scale(),
            ))
            .as_f32()
        } else {
            logical(self.sidebar_width)
        }
    }

    pub(crate) fn toggle_sidebar_panel(&mut self, cx: &mut Context<Self>) {
        self.sidebar_collapsed = !self.sidebar_collapsed;
        self.pinned_rail_open = None;
        self.context_menus.clear();
        self.save_workspace(cx);
        cx.notify();
    }

    pub(crate) fn resize_sidebar(&mut self, width: f32) {
        let baseline_width = width / logical(1.0);
        resize_sidebar_state(
            &mut self.sidebar_width,
            &mut self.sidebar_collapsed,
            baseline_width,
        );
    }

    /// Double click on the sidebar's edge: the width of its widest row.
    pub(crate) fn fit_sidebar(&mut self) {
        if self.sidebar_collapsed || self.sidebar_fit_width <= 0.0 {
            return;
        }
        self.resize_sidebar(self.sidebar_fit_width.max(logical(150.0)));
    }

    pub(crate) fn expand_all_sidebar_path(&mut self, path: String, cx: &mut Context<Self>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let show_hidden = self.show_hidden;
        let show_system = self.show_system;
        let cancel = Arc::new(AtomicBool::new(false));
        let window = self.current_window;
        if let Some(previous) = self
            .sidebar_bulk_expands
            .insert(path.clone(), cancel.clone())
        {
            previous.store(true, Ordering::Relaxed);
        }
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = oxyde_fs::commands::sidebar::get_subtree_nodes(
                    path.clone(),
                    show_hidden,
                    show_system,
                    cancel.clone(),
                )
                .await;
                handle.update(&mut cx, move |this, cx| {
                    if this
                        .sidebar_bulk_expands
                        .get(&path)
                        .is_some_and(|current| Arc::ptr_eq(current, &cancel))
                    {
                        this.sidebar_bulk_expands.remove(&path);
                    }
                    // A folder collapsed during the walk stays collapsed.
                    let Ok(tree) = result else {
                        return;
                    };
                    // Read with other visibility settings: newer nodes must not be replaced.
                    if cancel.load(Ordering::Relaxed)
                        || !this.return_to_window(window)
                        || this.show_hidden != show_hidden
                        || this.show_system != show_system
                    {
                        return;
                    }
                    this.state.expanded_paths.insert(path);
                    for (parent, nodes) in &tree {
                        if nodes.iter().any(|node| node.has_subdirs) {
                            this.state.expanded_paths.insert(parent.clone());
                        }
                    }
                    this.places.sidebar_nodes.extend(tree);
                    this.refresh_sidebars();
                    this.reconcile_watchers(cx);
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Stops the « Expand all » walks at or under a folder the user collapsed.
    pub(crate) fn cancel_sidebar_bulk_expands(&mut self, collapsed: &str) {
        self.sidebar_bulk_expands.retain(|root, cancel| {
            let stop = crate::paths::path_within(
                std::path::Path::new(root),
                std::path::Path::new(collapsed),
            );
            if stop {
                cancel.store(true, Ordering::Relaxed);
            }
            !stop
        });
    }

    pub(crate) fn activate_pane(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        self.enter_window_of_pane(pane_id);
        if self.state.find_pane(pane_id).is_some()
            && self.state.active_pane_id != pane_id
            && !self.state.is_tool_pane(pane_id)
        {
            self.state.active_pane_id = pane_id.to_string();
            self.save_workspace(cx);
        }
    }

    pub fn toggle_sidebar_path(&mut self, path: String, cx: &mut Context<Self>) {
        // A manual tree interaction takes precedence over an in-flight reveal.
        self.sidebar_follow_task = None;
        self.state.toggle_sidebar_path(&self.places, path.clone());
        if !self.state.expanded_paths.contains(&path) {
            self.cancel_sidebar_bulk_expands(&path);
        }
        self.reconcile_watchers(cx);
        cx.notify();
        // Nothing reports what changes on a phone: unfolding reads its folder again.
        let force = crate::platform::platform().is_portable_path(&path)
            && self.state.expanded_paths.contains(&path);
        self.request_sidebar_nodes(path, force, cx);
    }

    pub(crate) fn request_sidebar_nodes(
        &mut self,
        path: String,
        force: bool,
        cx: &mut Context<Self>,
    ) {
        let is_drive = self.places.drives.iter().any(|drive| drive.path == path);
        if self.ejecting_drive {
            return;
        }
        if (!self.state.expanded_paths.contains(&path) && !is_drive)
            || (!force && self.places.sidebar_nodes.contains_key(&path))
            || (!force && self.pending_sidebar_requests.contains_key(&path))
        {
            return;
        }
        self.next_file_request = self.next_file_request.wrapping_add(1);
        let request_id = self.next_file_request;
        self.pending_sidebar_requests
            .insert(path.clone(), request_id);
        let Some(handle) = self.handle.clone() else {
            return;
        };
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let result = oxyde_fs::commands::sidebar::get_sidebar_nodes(path.clone()).await;
                handle.update(&mut cx, move |this, cx| {
                    if this.pending_sidebar_requests.get(&path) != Some(&request_id) {
                        return;
                    }
                    this.pending_sidebar_requests.remove(&path);
                    match result {
                        Ok(nodes)
                            if this
                                .workspaces()
                                .any(|state| state.expanded_paths.contains(&path))
                                || this
                                    .places
                                    .drives
                                    .iter()
                                    .any(|drive| paths_match(&drive.path, &path)) =>
                        {
                            this.places.sidebar_nodes.insert(path, nodes);
                            this.refresh_sidebars();
                            this.reconcile_watchers(cx);
                            cx.notify();
                        }
                        Err(error) => {
                            this.places.sidebar_nodes.remove(&path);
                            this.refresh_sidebars();
                            cx.notify();
                            log::warn!("Cannot expand sidebar path {}: {error:?}", path);
                        }
                        Ok(_) => {}
                    }
                });
            }
        })
        .detach();
    }

    pub fn navigate_to(&mut self, pane_id: &str, path: String, cx: &mut Context<Self>) {
        // Called for another window's pane, its fields go on `OxydeApp`.
        self.enter_window_of_pane(pane_id);
        if crate::workspace::is_tool_path(&path) {
            if path == "viewer://" {
                self.open_viewer(cx);
            }
            return;
        }
        if self.state.is_tool_pane(pane_id) {
            self.add_panel_right(cx);
            let target = self.state.active_pane_id.clone();
            self.load_path(&target, path, cx);
            return;
        }
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let active_tab = pane.active_tab_mut();
            if path == active_tab.path {
                return;
            }
            let old_path = active_tab.path.clone();
            remember_place(&mut active_tab.back_stack, old_path);
            active_tab.forward_stack.clear();
            self.load_path(pane_id, path, cx);
        }
    }

    /// Opens `target`'s folder in the pane and selects `target` alone, scrolled into view.
    pub(crate) fn reveal_item(&mut self, pane_id: &str, target: String, cx: &mut Context<Self>) {
        self.enter_window_of_pane(pane_id);
        let Some(parent) = std::path::Path::new(&target)
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
        else {
            return;
        };
        self.navigate_to(pane_id, parent, cx);
        let width = self
            .pane_sizes
            .get(pane_id)
            .map_or(self.list_width, |size| size.width);
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab = pane.active_tab_mut();
            tab.selected_paths.clear();
            tab.selected_paths.insert(target.clone());
            tab.selection_anchor = Some(target.clone());
            tab.keyboard_cursor = Some(target.clone());
            tab.pending_reveal = Some(target);
            // Already in that folder: its listing is there, reveal now.
            if matches!(tab.load_status, crate::workspace::TabLoadStatus::Ready) {
                tab.reveal_pending_item(width);
            }
        }
        cx.notify();
    }

    fn pane_showing_tab(&mut self, tab_id: &str) -> Option<String> {
        if !self.enter_window_of_tab(tab_id) {
            return None;
        }
        let mut found = None;
        self.state.layout.visit_panes(&mut |pane| {
            if pane.active_tab().id == tab_id {
                found = Some(pane.id.clone());
            }
        });
        found
    }

    /// The Viewer's double-click: reveal in the pane whose tab it follows, without activating it.
    pub(crate) fn reveal_in_tab(&mut self, tab_id: &str, target: String, cx: &mut Context<Self>) {
        if let Some(pane) = self.pane_showing_tab(tab_id) {
            self.reveal_item(&pane, target, cx);
        }
    }

    pub(crate) fn open_in_tab(&mut self, tab_id: &str, folder: String, cx: &mut Context<Self>) {
        if let Some(pane) = self.pane_showing_tab(tab_id) {
            self.navigate_to(&pane, folder, cx);
        }
    }

    pub fn go_back(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let active_tab = pane.active_tab_mut();
            if let Some(path) = active_tab.back_stack.pop() {
                let current = active_tab.path.clone();
                remember_place(&mut active_tab.forward_stack, current);
                self.load_path(pane_id, path, cx);
            }
        }
    }

    /// A plain double click on a pane's background goes up one level. False when it
    /// is no such click or the location has nothing above it.
    pub(crate) fn go_up_on_double_click(
        &mut self,
        pane_id: &str,
        event: &MouseDownEvent,
        cx: &mut Context<Self>,
    ) -> bool {
        if event.click_count != 2 || event.modifiers.control || event.modifiers.shift {
            return false;
        }
        let Some(parent) = self.state.find_pane(pane_id).and_then(|pane| {
            crate::paths::up_location(&pane.active_tab().path, &self.places.drives)
        }) else {
            return false;
        };
        self.navigate_to(pane_id, parent, cx);
        true
    }

    pub fn go_forward(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let active_tab = pane.active_tab_mut();
            if let Some(path) = active_tab.forward_stack.pop() {
                let current = active_tab.path.clone();
                remember_place(&mut active_tab.back_stack, current);
                self.load_path(pane_id, path, cx);
            }
        }
    }

    /// Moves `steps` locations back or forward at once, keeping the skipped ones on the other side.
    pub(crate) fn go_through_history(
        &mut self,
        pane_id: &str,
        forward: bool,
        steps: usize,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.state.find_pane_mut(pane_id) else {
            return;
        };
        let tab = pane.active_tab_mut();
        let (from, to) = if forward {
            (&mut tab.forward_stack, &mut tab.back_stack)
        } else {
            (&mut tab.back_stack, &mut tab.forward_stack)
        };
        if steps == 0 || steps > from.len() {
            return;
        }
        let mut target = tab.path.clone();
        for _ in 0..steps {
            remember_place(to, target);
            target = from.pop().expect("checked length");
        }
        self.load_path(pane_id, target, cx);
    }

    pub fn add_tab(&mut self, pane_id: &str, path: String, activate: bool, cx: &mut Context<Self>) {
        self.enter_window_of_pane(pane_id);
        // A file chooser shows one tab, and no Viewer panel.
        if self.chooser.is_some() {
            return;
        }
        if crate::workspace::is_tool_path(&path) {
            if path == "viewer://" {
                self.open_viewer(cx);
            }
            return;
        }
        if self.state.is_tool_pane(pane_id) {
            self.navigate_to(pane_id, path, cx);
            return;
        }
        let tab_idx = self
            .state
            .find_pane(pane_id)
            .map(|pane| (pane.active_tab_index + 1).min(pane.tabs.len()));
        self.state.add_tab(pane_id, path, activate);
        if let (Some(pane), Some(tab_idx)) = (self.state.find_pane(pane_id), tab_idx) {
            let path = pane.tabs[tab_idx].path.clone();
            self.request_tab_files(pane_id, tab_idx, path, false, cx);
        }
        self.reconcile_watchers(cx);
        self.save_workspace(cx);
        cx.notify();
    }

    /// Duplicate a tab and populate the new tab's file list.
    ///
    /// `WorkspaceState::duplicate_tab` only updates the synchronous UI state;
    /// directory contents are loaded through `request_tab_files`.
    pub fn duplicate_tab(&mut self, pane_id: &str, tab_idx: usize, cx: &mut Context<Self>) {
        if let Some(viewer) = self
            .state
            .find_pane(pane_id)
            .and_then(|pane| pane.tabs.get(tab_idx))
            .filter(|tab| tab.is_tool())
            .map(|tab| tab.is_viewer())
        {
            if viewer {
                self.open_viewer(cx);
            }
            return;
        }
        if let Some(new_tab_idx) = self.state.duplicate_tab(pane_id, tab_idx) {
            let path = self
                .state
                .find_pane(pane_id)
                .map(|pane| pane.tabs[new_tab_idx].path.clone());
            if let Some(path) = path {
                self.request_tab_files(pane_id, new_tab_idx, path, false, cx);
            }
        }

        self.reconcile_watchers(cx);
        self.save_workspace(cx);
        cx.notify();
    }

    pub fn switch_tab(&mut self, pane_id: &str, tab_idx: usize, cx: &mut Context<Self>) {
        self.enter_window_of_pane(pane_id);
        if self.breadcrumb_pane_id.as_deref() == Some(pane_id) {
            self.cancel_breadcrumb_edit(cx);
        }
        let mut load_path = None;
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            if tab_idx >= pane.tabs.len() {
                return;
            }
            pane.active_tab_index = tab_idx;
            if pane.active_tab().awaits_listing()
                // A listing still in flight (slow share) goes on rather than starting over.
                && !self.pending_file_requests.contains_key(&pane.active_tab().id)
            {
                load_path = Some(pane.active_tab().path.clone());
            }
            if !pane.active_tab().is_tool() {
                self.state.active_pane_id = pane_id.to_string();
            }
        }
        if let Some(path) = load_path {
            self.request_tab_files(pane_id, tab_idx, path, false, cx);
        }
        self.save_workspace(cx);
        cx.notify();
    }

    pub fn close_tab(&mut self, pane_id: &str, tab_idx: usize, cx: &mut Context<Self>) {
        self.enter_window_of_pane(pane_id);
        // The window's last tab: the window goes, as its close button does, while
        // another main window stays.
        if !self.state.can_close_tabs_of(pane_id) && self.browsing_window_count() > 1 {
            if let Some(window) = self.current_main_window() {
                let app = cx.entity();
                cx.defer(move |cx| {
                    let _ = window.update(cx, |_, window, cx| {
                        super::main_windows::lifecycle::close(&app, "last tab closed", window, cx)
                    });
                });
            }
            return;
        }
        let active = self.active_tab_id(pane_id);
        self.state.close_tab_id(pane_id, tab_idx);
        self.end_breadcrumb_edit_if_tab_changed(pane_id, active, cx);
        self.load_uncovered_tab(pane_id, cx);
        self.reconcile_watchers(cx);
        self.save_workspace(cx);
        cx.notify();
    }

    /// Lists the folder of the tab of `pane_id` that a closed or departed tab left
    /// active, if it still waits for a listing.
    pub(crate) fn load_uncovered_tab(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        let reload = self.state.find_pane(pane_id).and_then(|pane| {
            (pane.active_tab().awaits_listing()
                && !self
                    .pending_file_requests
                    .contains_key(&pane.active_tab().id))
            .then(|| (pane.active_tab_index, pane.active_tab().path.clone()))
        });
        if let Some((index, path)) = reload {
            self.request_tab_files(pane_id, index, path, false, cx);
        }
    }

    /// Lists the folders of the tabs the current window shows and that wait for a listing:
    /// a tab moved between panes uncovers another one and is shown itself.
    pub(crate) fn load_unlisted_tabs(&mut self, cx: &mut Context<Self>) {
        for pane_id in self.state.panes_showing_unlisted_tabs() {
            self.load_uncovered_tab(&pane_id, cx);
        }
    }

    /// Reopen the last closed tab, with its opening flash, where it was closed when possible.
    pub fn reopen_closed_tab(&mut self, cx: &mut Context<Self>) {
        let Some((pane_id, index)) = self.state.reopen_closed_tab() else {
            return;
        };
        if let Some(path) = self
            .state
            .find_pane(&pane_id)
            .map(|pane| pane.tabs[index].path.clone())
        {
            self.request_tab_files(&pane_id, index, path, false, cx);
        }
        self.reconcile_watchers(cx);
        self.save_workspace(cx);
        cx.notify();
    }

    pub fn close_other_tabs(&mut self, pane_id: &str, tab_idx: usize, cx: &mut Context<Self>) {
        self.close_tabs_with(pane_id, cx, |state| {
            state.close_other_tabs(pane_id, tab_idx)
        });
    }

    pub fn close_tabs_beside(
        &mut self,
        pane_id: &str,
        tab_idx: usize,
        side: crate::workspace::TabSide,
        cx: &mut Context<Self>,
    ) {
        self.close_tabs_with(pane_id, cx, |state| {
            state.close_tabs_beside(pane_id, tab_idx, side)
        });
    }

    pub fn close_duplicate_tabs(&mut self, pane_id: &str, tab_idx: usize, cx: &mut Context<Self>) {
        self.close_tabs_with(pane_id, cx, |state| {
            state.close_duplicate_tabs(pane_id, tab_idx)
        });
    }

    /// Closes several tabs of `pane_id` at once; the tab left active may never have been listed.
    fn close_tabs_with(
        &mut self,
        pane_id: &str,
        cx: &mut Context<Self>,
        close: impl FnOnce(&mut crate::workspace::WorkspaceState),
    ) {
        let active = self.active_tab_id(pane_id);
        close(&mut self.state);
        self.end_breadcrumb_edit_if_tab_changed(pane_id, active, cx);
        self.load_uncovered_tab(pane_id, cx);
        self.reconcile_watchers(cx);
        self.save_workspace(cx);
        cx.notify();
    }

    fn active_tab_id(&self, pane_id: &str) -> Option<String> {
        self.state
            .find_pane(pane_id)
            .map(|pane| pane.active_tab().id.clone())
    }

    /// The path typed in a pane belongs to the tab it was typed in: another tab shown
    /// there, or the pane gone, ends its edit.
    fn end_breadcrumb_edit_if_tab_changed(
        &mut self,
        pane_id: &str,
        before: Option<String>,
        cx: &mut Context<Self>,
    ) {
        if self.breadcrumb_pane_id.as_deref() == Some(pane_id)
            && self.active_tab_id(pane_id) != before
        {
            self.cancel_breadcrumb_edit(cx);
        }
    }

    pub fn load_path(&mut self, pane_id: &str, path: String, cx: &mut Context<Self>) {
        self.enter_window_of_pane(pane_id);
        if crate::workspace::is_tool_path(&path) || self.state.is_tool_pane(pane_id) {
            return;
        }
        if self.breadcrumb_pane_id.as_deref() == Some(pane_id) {
            self.cancel_breadcrumb_edit(cx);
        }
        let share_left = self.state.find_pane(pane_id).and_then(|pane| {
            crate::paths::share_left_for_server(&path, &pane.active_tab().path, &self.places.drives)
        });
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab_idx = pane.active_tab_index;
            let active_tab = pane.active_tab_mut();
            active_tab.leave_folder_sizes();
            super::sizes::follow_sizes(active_tab, &path, &self.places.drives);
            active_tab.leave_results();
            let previous = std::mem::replace(&mut active_tab.path, path.clone());
            // Within the same archive the root is known before the listing: until it
            // arrives, the tab still watches the archive's folder, not a path inside it.
            active_tab.archive_root = active_tab
                .archive_root
                .take()
                .filter(|root| crate::paths::path_within(std::path::Path::new(&path), root));
            active_tab.search_revision = active_tab.search_revision.wrapping_add(1);
            active_tab.search_input = None;
            active_tab.search_text.clear();
            active_tab.pending_reveal = None;
            if let Some(search) = active_tab.quick_search.take() {
                search
                    .cancellation
                    .0
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
            active_tab.clear_files();
            if !active_tab.keep_filters {
                active_tab.clear_column_filters();
            }
            active_tab.selected_paths.clear();
            active_tab.selection_anchor = None;
            // Back in an ancestor, or a share's server, the folder just left is selected and shown.
            if let Some(child) = child_toward(&path, &previous).or(share_left) {
                active_tab.selected_paths.insert(child.clone());
                active_tab.selection_anchor = Some(child.clone());
                active_tab.keyboard_cursor = Some(child.clone());
                active_tab.pending_reveal = Some(child);
            }
            active_tab.load_status = crate::workspace::TabLoadStatus::Loading;
            active_tab.list_scroll = UniformListScrollHandle::new();
            active_tab.list_scroll_h.set_offset(point(px(0.0), px(0.0)));
            self.request_tab_files(pane_id, tab_idx, path, true, cx);
            self.reconcile_watchers(cx);
            self.save_workspace(cx);
            cx.notify();
        }
    }

    pub(crate) fn request_tab_files(
        &mut self,
        pane_id: &str,
        tab_idx: usize,
        path: String,
        reset_scroll: bool,
        cx: &mut Context<Self>,
    ) {
        self.enter_window_of_pane(pane_id);
        if let Some(id) = self
            .state
            .find_pane(pane_id)
            .and_then(|pane| pane.tabs.get(tab_idx))
            .filter(|tab| tab.path == path)
            .map(|tab| tab.id.clone())
        {
            if let Some(tab) = self.tab_mut(&id) {
                tab.subfolder_checks.demand();
            }
            self.refresh_folder_size_requests(&id, cx);
        }
        self.request_tab_listing(pane_id, tab_idx, path, reset_scroll, cx);
    }

    /// A restored tab whose location vanished while Oxyde was closed opens home,
    /// as a tab on a volume removed while Oxyde runs does.
    fn leave_vanished_location(&mut self, tab_id: &str, cx: &mut Context<Self>) {
        let Some(home) = dirs::home_dir().map(|path| path.to_string_lossy().into_owned()) else {
            return;
        };
        if !self.enter_window_of_tab(tab_id) {
            return;
        }
        let mut request = None;
        self.state.layout.visit_panes_mut(&mut |pane| {
            if let Some(index) = pane.tabs.iter().position(|tab| tab.id == tab_id) {
                let tab = &mut pane.tabs[index];
                tab.reset_folder_sizes();
                tab.path = home.clone();
                tab.selected_paths.clear();
                tab.selection_anchor = None;
                tab.load_status = crate::workspace::TabLoadStatus::Loading;
                request = Some((pane.id.clone(), index));
            }
        });
        if let Some((pane, index)) = request {
            self.request_tab_files(&pane, index, home, true, cx);
            self.save_workspace(cx);
        }
    }

    pub(super) fn request_tab_listing(
        &mut self,
        pane_id: &str,
        tab_idx: usize,
        path: String,
        reset_scroll: bool,
        cx: &mut Context<Self>,
    ) {
        self.list_tab(pane_id, tab_idx, path, reset_scroll, true, cx);
    }

    /// `may_sign_in`: a server that refuses the session may ask for credentials, which it
    /// does not a second time once they were given.
    pub(super) fn list_tab(
        &mut self,
        pane_id: &str,
        tab_idx: usize,
        path: String,
        reset_scroll: bool,
        may_sign_in: bool,
        cx: &mut Context<Self>,
    ) {
        self.enter_window_of_pane(pane_id);
        if crate::workspace::is_tool_path(&path) {
            return;
        }
        if let Some(tab) = self
            .state
            .find_pane_mut(pane_id)
            .and_then(|pane| pane.tabs.get_mut(tab_idx))
            .filter(|tab| tab.path == path)
        {
            tab.stale = false;
        }
        if super::duplicate_tab::is_duplicates_path(&path) {
            self.request_duplicates(pane_id, tab_idx, path, cx);
            return;
        }
        if path.starts_with("search://") {
            self.request_results(pane_id, tab_idx, path, cx);
            return;
        }
        let Some(tab_id) = self
            .state
            .find_pane(pane_id)
            .and_then(|pane| pane.tabs.get(tab_idx))
            .filter(|tab| tab.path == path)
            .map(|tab| tab.id.clone())
        else {
            return;
        };
        let Some(handle) = self.handle.clone() else {
            return;
        };
        self.watcher_pending_listings.remove(&tab_id);
        self.next_file_request = self.next_file_request.wrapping_add(1);
        let request_id = self.next_file_request;
        self.pending_file_requests
            .insert(tab_id.clone(), request_id);
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        if let Some(previous) = self
            .listing_cancels
            .insert(tab_id.clone(), cancelled.clone())
        {
            previous.store(true, std::sync::atomic::Ordering::Release);
        }
        self.cancel_remote_connection(&tab_id);
        let show_hidden = self.lists_hidden();
        let show_system = self.show_system;
        let pane_width = self
            .pane_sizes
            .get(pane_id)
            .map(|size| size.width)
            .unwrap_or(self.list_width);
        if path == "trash://" {
            self.request_trash_files(tab_id, request_id, pane_width, reset_scroll, cx);
            return;
        }
        if crate::platform::platform().is_remote_uri(&path)
            && !crate::platform::platform().is_portable_path(&path)
            && !self.browsable_remotes.contains(&path)
        {
            self.connect_remote_tab(tab_id, request_id, path, cx);
            return;
        }
        let started = std::time::Instant::now();
        let limit = crate::platform::platform().listing_limit(std::path::Path::new(&path));
        let deadline = limit.map(|limit| cx.background_executor().timer(limit));
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let context_path = path.clone();
                let listed_path = path.clone();
                let listing_cancelled = cancelled.clone();
                let listing = Box::pin(async move {
                    let (archive_root, denied, reach) = tokio::task::spawn_blocking(move || {
                        let path = std::path::Path::new(&context_path);
                        let archive = oxyde_core::utils::archive::resolve_virtual_path(path)
                            .map(|(archive, _)| archive);
                        let platform = crate::platform::platform();
                        let denied = archive.is_none() && platform.folder_denies_writes(path);
                        let reach = denied
                            && platform.administrator_reach(
                                crate::platform::ProtectedChange::AddFile { folder: path },
                            );
                        (archive, denied, reach)
                    })
                    .await
                    .unwrap_or((None, false, false));
                    let result = list_dir(
                        listed_path,
                        Some(show_hidden),
                        Some(show_system),
                        listing_cancelled,
                    )
                    .await;
                    (archive_root, denied, reach, result)
                });
                // A server that stopped answering holds the read: the tab says so in time.
                let (archive_root, denied, reach, result) = match deadline {
                    None => listing.await,
                    Some(deadline) => match futures::future::select(listing, deadline).await {
                        futures::future::Either::Left((listed, _)) => listed,
                        futures::future::Either::Right(_) => {
                            cancelled.store(true, std::sync::atomic::Ordering::Release);
                            log::warn!("Gave up listing {path}: the server did not answer in time");
                            let error =
                                oxyde_core::models::error::ServerNoAnswer { path: path.clone() };
                            (
                                None,
                                false,
                                false,
                                Err(oxyde_core::models::CommandError::IoError(error.to_string())),
                            )
                        }
                    },
                };
                let result = match result {
                    Ok(entries) => {
                        let owner = super::file_preparation::Owner::Listing {
                            id: tab_id.clone(),
                            path: path.clone(),
                            request: request_id,
                        };
                        // Network-provider listings did not receive the old natural
                        // pre-sort. Keep their UI ties in provider arrival order.
                        let update = if cfg!(target_os = "windows")
                            && (path == "__network_vincinity__"
                                || oxyde_archive::commands::io::is_network_server(&path))
                        {
                            crate::workspace::FileUpdate::Replace(entries.into())
                        } else {
                            crate::workspace::FileUpdate::Listing(entries.into())
                        };
                        if !super::file_preparation::prepare(&handle, &mut cx, &owner, update).await
                        {
                            // Superseded or failed: a request left pending would keep later
                            // tab switches from listing this tab again.
                            handle.update(&mut cx, |this, _| {
                                if this.pending_file_requests.get(&tab_id) == Some(&request_id) {
                                    this.pending_file_requests.remove(&tab_id);
                                }
                            });
                            return;
                        }
                        Ok(())
                    }
                    Err(error) => Err(error),
                };
                handle.update(&mut cx, move |this, cx| {
                    if this
                        .listing_cancels
                        .get(&tab_id)
                        .is_some_and(|flag| std::sync::Arc::ptr_eq(flag, &cancelled))
                    {
                        this.listing_cancels.remove(&tab_id);
                    }
                    if this.pending_file_requests.get(&tab_id) != Some(&request_id) {
                        return;
                    }
                    this.pending_file_requests.remove(&tab_id);
                    if let Err(error) = &result {
                        let waited = started.elapsed();
                        if may_sign_in
                            && this.sign_in_after_refusal(&tab_id, &path, error, denied, waited, cx)
                        {
                            this.watcher_pending_listings.remove(&tab_id);
                            return;
                        }
                    }
                    // A tab can be moved to another pane while its listing is in flight.
                    // Its stable id, not the pane captured at request time, owns the result.
                    let mut listed = false;
                    let mut vanished = false;
                    let mut locked = None;
                    let mut watched = None;
                    let drive_locked = matches!(
                        result,
                        Err(oxyde_core::models::CommandError::VolumeLocked(_))
                    );
                    if let Some(tab) = this.tab_mut(&tab_id) {
                        if tab.path != path {
                            return;
                        }
                        let restored = std::mem::take(&mut tab.restored);
                        match result {
                            Ok(()) => {
                                listed = true;
                                tab.archive_root = archive_root;
                                watched = Some(tab.watched_path());
                                tab.denied_folder = denied.then(|| path.clone());
                                tab.administrator_reach = reach;
                                if tab.archive_root.is_some() {
                                    tab.leave_folder_sizes();
                                }
                                tab.queue_missing_folder_sizes();
                                tab.load_status = crate::workspace::TabLoadStatus::Ready;
                                if reset_scroll {
                                    tab.list_scroll = UniformListScrollHandle::new();
                                }
                                tab.reveal_pending_item(pane_width);
                                tab.select_created_items();
                                super::rename::reveal_renamed_item(tab, pane_width);
                            }
                            // A refresh of a folder already shown that fails for a passing
                            // reason (network drop, busy volume) keeps its list; a folder
                            // gone, refused or locked still says so.
                            Err(error)
                                if !reset_scroll
                                    && matches!(
                                        tab.load_status,
                                        crate::workspace::TabLoadStatus::Ready
                                    )
                                    && !tab.files.is_empty()
                                    && matches!(
                                        crate::errors::path_load_status(&error),
                                        crate::workspace::TabLoadStatus::Error(
                                            Message::PathLoadFailed | Message::PathServerNoAnswer
                                        )
                                    ) =>
                            {
                                log::warn!("Cannot refresh {}, keeping its list: {error:?}", path);
                            }
                            Err(error) => {
                                tab.clear_files();
                                // A folder that refuses listing may refuse writes too (System
                                // Volume Information): its menus must not offer them.
                                tab.denied_folder = denied.then(|| path.clone());
                                tab.administrator_reach = reach;
                                tab.load_status = crate::errors::path_load_status(&error).at(&path);
                                log::warn!("Cannot list {}: {error:?}", path);
                                locked = Some(error.to_string());
                                vanished = restored
                                    && matches!(
                                        error,
                                        oxyde_core::models::CommandError::PathNotFound(_)
                                    );
                            }
                        }
                        cx.notify();
                    }
                    if vanished {
                        this.leave_vanished_location(&tab_id, cx);
                        return;
                    }
                    if let Some(watched) = watched {
                        this.retry_returned_folder(&watched);
                    }
                    this.check_drive_lock(&path, drive_locked, cx);
                    if let Some(detail) = locked {
                        this.ask_listing_password(&tab_id, &path, &detail, cx);
                    }
                    // A watcher burst during the listing needs one follow-up,
                    // not another concurrent directory read on every tick.
                    if this.watcher_pending_listings.remove(&tab_id) {
                        let mut reload = None;
                        this.state.layout.visit_panes(&mut |pane| {
                            if let Some(index) = pane
                                .tabs
                                .iter()
                                .position(|tab| tab.id == tab_id && tab.path == path)
                            {
                                reload = Some((pane.id.clone(), index));
                            }
                        });
                        if let Some((pane, index)) = reload {
                            this.request_tab_listing(&pane, index, path.clone(), false, cx);
                        }
                    }
                    this.reconcile_watchers(cx);
                    this.schedule_folder_sizes(&tab_id, cx);
                    // A refresh that failed keeps its answers with its list.
                    if listed {
                        this.check_subfolders(&tab_id, cx);
                    }
                });
            }
        })
        .detach();
    }
    /// The refresh button: as F5, on every tab shown.
    pub(crate) fn refresh_shown_tabs(&mut self, cx: &mut Context<Self>) {
        self.for_each_main_window(cx, |this, _| {
            let mut shown = Vec::new();
            this.state
                .layout
                .visit_panes(&mut |pane| shown.push(pane.active_tab().id.clone()));
            for id in shown {
                this.retry_unfinished_search(&id);
            }
        });
        self.refresh_all(cx);
    }

    pub fn refresh_all(&mut self, cx: &mut Context<Self>) {
        // Refreshing should update filesystem contents without resetting the users'
        // filters, selection, scroll position, or loading state on each tab.
        self.for_each_main_window(cx, |this, cx| this.request_shown_tabs(cx));
        self.refresh_sidebars();
        cx.notify();
    }

    pub fn add_panel_right(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.state.add_panel_right() {
            let path = self.state.find_pane(&id).unwrap().active_tab().path.clone();
            self.request_tab_files(&id, 0, path, false, cx);
            self.reconcile_watchers(cx);
            self.save_workspace(cx);
            cx.notify();
        }
    }

    pub fn refresh_all_tabs(&mut self, cx: &mut Context<Self>) {
        if self.breadcrumb_editing {
            if let Some(input) = self.editing_view.clone() {
                input.update(cx, |input, cx| {
                    input.set_path_visibility(self.show_hidden, self.show_system, cx)
                });
            }
        }
        // A hidden tab waits to be shown where that loses nothing: never listed, as a
        // listing could ask for a password, or watched, as its changes reload it.
        self.for_each_main_window(cx, |this, cx| {
            let mut requests = Vec::new();
            let (pending, watchers) = (&this.pending_file_requests, &this._path_watchers);
            this.state.layout.visit_panes_mut(&mut |pane| {
                let shown = pane.active_tab_index;
                for (index, tab) in pane.tabs.iter_mut().enumerate() {
                    if index != shown && !pending.contains_key(&tab.id) {
                        if tab.is_unlisted() {
                            continue;
                        }
                        if watchers
                            .get(&tab.watched_path())
                            .is_some_and(DirectoryWatcher::reports_changes)
                        {
                            tab.stale = true;
                            tab.subfolder_checks.demand();
                            continue;
                        }
                    }
                    requests.push((pane.id.clone(), index, tab.path.clone()));
                }
            });
            for (pane_id, index, path) in requests {
                this.request_tab_files(&pane_id, index, path, false, cx);
            }
        });
        self.refresh_sidebars();
        cx.notify();
    }
}

fn sidebar_reveal_index(
    items: &[crate::workspace::SidebarItem],
    path: &str,
    show_hidden: bool,
    show_system: bool,
    show_network: bool,
) -> Option<usize> {
    use crate::workspace::SidebarItem;
    crate::components::sidebar::visible_sidebar_items(items, show_hidden, show_system, show_network)
        .position(|item| match item {
            SidebarItem::Drive { drive, .. } => paths_match(&drive.path, path),
            SidebarItem::Directory { node, .. } => paths_match(&node.path, path),
            _ => false,
        })
}

fn resize_sidebar_state(saved_width: &mut f32, collapsed: &mut bool, requested_width: f32) {
    if requested_width < 120.0 {
        *collapsed = true;
    } else {
        *collapsed = false;
        *saved_width = requested_width.clamp(150.0, 600.0);
    }
}

/// The entry of `ancestor` that leads to `descendant`, when `ancestor` contains it.
fn child_toward(ancestor: &str, descendant: &str) -> Option<String> {
    let ancestor_path = std::path::Path::new(ancestor);
    let rest = std::path::Path::new(descendant)
        .strip_prefix(ancestor_path)
        .ok()?;
    let first = rest.components().next()?;
    // A URI keeps its slashes, which joining would replace under Windows.
    if ancestor.contains("://") {
        let first = first.as_os_str().to_string_lossy();
        return Some(format!("{}/{first}", ancestor.trim_end_matches('/')));
    }
    Some(ancestor_path.join(first).to_string_lossy().into_owned())
}

#[cfg(test)]
#[path = "navigation/tests/child_toward.rs"]
mod child_toward_tests;

#[cfg(test)]
mod sidebar_tests {
    use super::resize_sidebar_state;

    #[test]
    fn reveal_uses_visible_rows_instead_of_unfiltered_tree_indices() {
        use crate::workspace::SidebarItem;
        let directory = |path: &str, hidden, system| SidebarItem::Directory {
            node: oxyde_platform_api::models::SidebarNode {
                name: path.into(),
                path: path.into(),
                is_hidden: hidden,
                is_system: system,
                has_subdirs: false,
            },
            depth: 1,
            is_expanded: false,
        };
        let items = vec![
            SidebarItem::Header,
            directory("/hidden", true, false),
            directory("/system", false, true),
            directory("/current", false, false),
        ];
        assert_eq!(
            super::sidebar_reveal_index(&items, "/current", false, false, true),
            Some(1)
        );
        assert_eq!(
            super::sidebar_reveal_index(&items, "/current", true, false, true),
            Some(2)
        );
        assert_eq!(
            super::sidebar_reveal_index(&items, "/current", true, true, true),
            Some(3)
        );
        assert_eq!(
            super::sidebar_reveal_index(&items, "/missing", true, true, true),
            None
        );
    }

    #[test]
    fn network_visibility_keeps_reveal_indices_in_sync() {
        use crate::workspace::SidebarItem;
        let items = vec![
            SidebarItem::Pinned {
                item: oxyde_platform_api::models::QuickAccessItem {
                    name: "Network".into(),
                    path: "__network_vincinity__".into(),
                },
            },
            SidebarItem::Directory {
                node: oxyde_platform_api::models::SidebarNode {
                    name: "current".into(),
                    path: "/current".into(),
                    is_hidden: false,
                    is_system: false,
                    has_subdirs: false,
                },
                depth: 1,
                is_expanded: false,
            },
        ];
        assert_eq!(
            super::sidebar_reveal_index(&items, "/current", false, false, true),
            Some(1)
        );
        assert_eq!(
            super::sidebar_reveal_index(&items, "/current", false, false, false),
            Some(0)
        );
    }

    #[test]
    fn dragging_beyond_minimum_collapses_and_preserves_restore_width() {
        let mut width = 260.0;
        let mut collapsed = false;
        resize_sidebar_state(&mut width, &mut collapsed, 140.0);
        assert_eq!(width, 150.0);
        assert!(!collapsed);
        resize_sidebar_state(&mut width, &mut collapsed, 119.0);
        assert!(collapsed);
        assert_eq!(width, 150.0);
        resize_sidebar_state(&mut width, &mut collapsed, 280.0);
        assert!(!collapsed);
        assert_eq!(width, 280.0);
        resize_sidebar_state(&mut width, &mut collapsed, 900.0);
        assert_eq!(width, 600.0);
    }
}
