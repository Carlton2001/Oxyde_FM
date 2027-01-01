use super::{LayoutAxis, LayoutNode, PaneState, SortColumn, TabState, WorkspaceState};
use std::sync::atomic::{AtomicU64, Ordering};

/// Tab identifiers count across the process, so that no two windows share one: results
/// that arrive later find their tab by it.
static NEXT_TAB_ID: AtomicU64 = AtomicU64::new(0);

pub(crate) fn new_tab_id() -> String {
    format!("tab-{}", NEXT_TAB_ID.fetch_add(1, Ordering::Relaxed))
}

/// Keeps new identifiers past `tab-{last}`, restored from a saved layout.
pub(super) fn reserve_tab_ids_through(last: u64) {
    NEXT_TAB_ID.fetch_max(last.saturating_add(1), Ordering::Relaxed);
}

/// The tabs on one side of a tab, which its menu closes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TabSide {
    Left,
    Right,
}

impl WorkspaceState {
    /// Reads nothing from the system: volumes and Quick Access arrive from the
    /// watcher tasks, which survey at once, so an unreachable drive never delays
    /// the first window.
    pub(crate) fn new() -> Self {
        let initial_path = dirs::home_dir()
            .unwrap_or_else(|| std::path::PathBuf::from(std::path::MAIN_SEPARATOR.to_string()));
        let default_tab = TabState::new(new_tab_id(), initial_path.to_string_lossy().into_owned());

        let initial_pane = PaneState::new(default_tab);
        let pane_id = initial_pane.id.clone();

        Self {
            layout: LayoutNode::Pane(Box::new(initial_pane)),
            active_pane_id: pane_id,
            expanded_paths: std::collections::HashSet::new(),
            sidebar_items: Vec::new(),
            closed_tabs: Default::default(),
            chooser_places: None,
        }
    }

    pub fn find_pane_mut(&mut self, id: &str) -> Option<&mut PaneState> {
        self.layout.find_pane_mut(id)
    }

    pub fn find_pane(&self, id: &str) -> Option<&PaneState> {
        self.layout.find_pane(id)
    }

    /// The panes whose shown tab still waits for a listing.
    pub(crate) fn panes_showing_unlisted_tabs(&self) -> Vec<String> {
        let mut panes = Vec::new();
        self.layout.visit_panes(&mut |pane| {
            if pane.active_tab().awaits_listing() {
                panes.push(pane.id.clone());
            }
        });
        panes
    }

    pub fn find_tab_mut(&mut self, tab_id: &str) -> Option<&mut TabState> {
        let mut pane_id = None;
        self.layout.visit_panes(&mut |pane| {
            if pane_id.is_none() && pane.tabs.iter().any(|tab| tab.id == tab_id) {
                pane_id = Some(pane.id.clone());
            }
        });
        let pane = self.find_pane_mut(&pane_id?)?;
        pane.tabs.iter_mut().find(|tab| tab.id == tab_id)
    }

    pub fn active_tab_mut(&mut self) -> Option<&mut TabState> {
        let id = self.active_pane_id.clone();
        self.find_pane_mut(&id).map(|p| p.active_tab_mut())
    }

    pub fn remove_pane_by_id(&mut self, id: &str) {
        if self.active_pane_id == id {
            // Find another pane to activate
            let mut other_id = None;
            self.layout.visit_panes(&mut |p| {
                // Prefer an explorer: a tool's pane is never the active pane.
                if p.id != id && (other_id.is_none() || !p.active_tab().is_tool()) {
                    other_id = Some(p.id.clone());
                }
            });
            if let Some(oid) = other_id {
                self.active_pane_id = oid;
            }
        }

        if let LayoutNode::Pane(p) = &self.layout {
            if p.id == id {
                return;
            } // Cannot remove last pane
        }

        self.layout.remove_pane(id);
        self.normalize_layout();
    }

    fn normalize_layout(&mut self) {
        // Remove empty splits and collapse single-child splits
        fn normalize(node: &mut LayoutNode) {
            if let LayoutNode::Split {
                axis: _, children, ..
            } = node
            {
                for child in children.iter_mut() {
                    normalize(child);
                }

                if children.len() == 1 {
                    *node = children.remove(0);
                } else if children.is_empty() {
                    // This should probably be handled by the parent or by creating a placeholder pane
                }
            }
        }
        normalize(&mut self.layout);
    }

    /// One pane with a tab per location, the first one active.
    pub fn show_only(&mut self, locations: &[String]) {
        let Some((first, others)) = locations.split_first() else {
            return;
        };
        let id = new_tab_id();
        let pane = PaneState::new(TabState::new(id, first.clone()));
        let pane_id = pane.id.clone();
        self.active_pane_id = pane_id.clone();
        self.layout = LayoutNode::Pane(Box::new(pane));
        for location in others {
            self.add_tab(&pane_id, location.clone(), true);
        }
        if let Some(pane) = self.find_pane_mut(&pane_id) {
            pane.active_tab_index = 0;
        }
    }

    pub fn add_tab(&mut self, pane_id: &str, path: String, activate: bool) {
        // The settings open beside the panes from the application, which measures them.
        if super::is_tool_path(&path) {
            if path == super::viewer::VIEWER_PATH {
                self.add_viewer();
            }
            return;
        }
        if self.is_tool_pane(pane_id) {
            return;
        }
        let id = new_tab_id();

        let mut new_tab = TabState::new(id, path);
        new_tab.opened_at = Some(std::time::Instant::now());

        if let Some(pane) = self.find_pane_mut(pane_id) {
            let current = pane.active_tab();
            new_tab.view_mode = current.view_mode;
            new_tab.gallery = current.gallery;
            // The sort follows the tab it opens from, unless its column is missing here:
            // the Trash's own columns, or a search's Location.
            let column = current.sort_column;
            let available = match column {
                SortColumn::DeletedAt | SortColumn::OriginalLocation => new_tab.path == "trash://",
                SortColumn::Location => false,
                _ => true,
            };
            if available {
                new_tab.sort_column = column;
                new_tab.sort_direction = current.sort_direction;
            }
            let insertion_index = (pane.active_tab_index + 1).min(pane.tabs.len());
            pane.tabs.insert(insertion_index, new_tab);

            if activate {
                pane.active_tab_index = insertion_index;
                self.active_pane_id = pane_id.to_string();
            }
        }
    }

    /// Where a new tab or panel opens outside Windows, which opens drive C:.
    pub fn home_location() -> String {
        dirs::home_dir()
            .map(|path| path.to_string_lossy().into_owned())
            .unwrap_or_else(|| "/".to_string())
    }

    /// Insert a full-height column after the column containing the active pane.
    pub fn add_panel_right(&mut self) -> Option<String> {
        let current = self.find_pane(&self.active_pane_id)?.active_tab();
        let path = if cfg!(target_os = "windows") {
            "C:\\".to_string()
        } else {
            Self::home_location()
        };
        let (view_mode, gallery) = (current.view_mode, current.gallery);
        let mut tab = TabState::new(new_tab_id(), path);
        tab.view_mode = view_mode;
        tab.gallery = gallery;
        let pane = PaneState::new(tab);
        let id = pane.id.clone();
        let node = LayoutNode::Pane(Box::new(pane));
        if let LayoutNode::Split {
            axis: LayoutAxis::Horizontal,
            children,
            weights,
            ..
        } = &mut self.layout
        {
            let index = children
                .iter()
                .position(|child| child.find_pane(&self.active_pane_id).is_some())?;
            let weight = weights[index] / 2.0;
            weights[index] = weight;
            children.insert(index + 1, node);
            weights.insert(index + 1, weight);
        } else {
            let previous = std::mem::replace(&mut self.layout, node);
            let new_node = self.layout.clone();
            self.layout = LayoutNode::Split {
                id: format!("split-{}", uuid::Uuid::new_v4()),
                axis: LayoutAxis::Horizontal,
                children: vec![previous, new_node],
                weights: vec![1.0, 1.0],
            };
        }
        self.active_pane_id = id.clone();
        Some(id)
    }

    pub fn close_tab_id(&mut self, pane_id: &str, tab_idx: usize) {
        let mut pane_count = 0;
        let mut explorers = 0;
        self.layout.visit_panes(&mut |pane| {
            pane_count += 1;
            explorers += usize::from(!pane.active_tab().is_tool());
        });
        // The last explorer stays beside a tool, whose pane is never the active one.
        let last_explorer = explorers == 1 && !self.is_tool_pane(pane_id);
        if pane_count == 1 || last_explorer {
            let Some(pane) = self.find_pane(pane_id) else {
                return;
            };
            if tab_idx >= pane.tabs.len() {
                return;
            }
            if pane.tabs.len() == 1 {
                self.remember_closed_tab(pane_id, tab_idx);
                let Some(pane) = self.find_pane(pane_id) else {
                    return;
                };
                let path = if pane.tabs[0].is_tool() || pane.tabs[0].is_duplicates() {
                    if cfg!(target_os = "windows") {
                        "C:/".into()
                    } else {
                        Self::home_location()
                    }
                } else {
                    pane.tabs[0].path.clone()
                };
                let (view_mode, gallery) = (pane.tabs[0].view_mode, pane.tabs[0].gallery);
                let id = new_tab_id();
                if let Some(pane) = self.find_pane_mut(pane_id) {
                    let mut replacement = TabState::new(id, path);
                    replacement.view_mode = view_mode;
                    replacement.gallery = gallery;
                    pane.tabs[0] = replacement;
                    pane.active_tab_index = 0;
                }
                return;
            }
        }

        self.remember_closed_tab(pane_id, tab_idx);
        let mut should_remove_pane = false;
        if let Some(pane) = self.find_pane_mut(pane_id) {
            if tab_idx >= pane.tabs.len() {
                return;
            }
            let active_id = pane.active_tab().id.clone();
            if pane.tabs.len() > 1 {
                pane.tabs.remove(tab_idx);
                pane.active_tab_index = pane
                    .tabs
                    .iter()
                    .position(|tab| tab.id == active_id)
                    .unwrap_or_else(|| tab_idx.min(pane.tabs.len() - 1));
            } else {
                should_remove_pane = true;
            }
        }

        if should_remove_pane {
            self.remove_pane_by_id(pane_id);
        }
    }

    pub fn duplicate_tab(&mut self, pane_id: &str, tab_idx: usize) -> Option<usize> {
        if let Some(tab) = self
            .find_pane(pane_id)
            .and_then(|pane| pane.tabs.get(tab_idx))
            .filter(|tab| tab.is_tool())
        {
            if tab.is_viewer() {
                self.add_viewer()?;
            }
            return None;
        }
        let duplicate = if let Some(pane) = self.find_pane(pane_id) {
            pane.tabs.get(tab_idx).map(|tab| {
                (
                    tab.path.clone(),
                    (tab.view_mode, tab.gallery),
                    tab.group_mode,
                    (tab.sort_column, tab.sort_direction),
                    // Listed again rather than searched again.
                    tab.duplicates
                        .as_ref()
                        .and_then(|found| found.for_another_tab()),
                    tab.results_for_another_tab(),
                )
            })
        } else {
            None
        };

        if let Some((path, (view_mode, gallery), group_mode, sort, duplicates, results)) = duplicate
        {
            self.add_tab(pane_id, path, true);
            if let Some(pane) = self.find_pane_mut(pane_id) {
                let tab = pane.active_tab_mut();
                tab.view_mode = view_mode;
                tab.gallery = gallery;
                tab.group_mode = group_mode;
                // The copied tab's, not the active one's that `add_tab` followed.
                (tab.sort_column, tab.sort_direction) = sort;
                tab.duplicates = duplicates;
                tab.results = results;
            }
            self.find_pane(pane_id).map(|pane| pane.active_tab_index)
        } else {
            None
        }
    }

    pub fn close_other_tabs(&mut self, pane_id: &str, tab_idx: usize) {
        self.keep_tabs(pane_id, tab_idx..tab_idx + 1, tab_idx);
    }

    /// Closes the tabs on `side` of `tab_idx`, which becomes active if the active one closes.
    pub fn close_tabs_beside(&mut self, pane_id: &str, tab_idx: usize, side: TabSide) {
        let count = self.find_pane(pane_id).map_or(0, |pane| pane.tabs.len());
        let keep = match side {
            TabSide::Left => tab_idx..count,
            TabSide::Right => 0..tab_idx + 1,
        };
        self.keep_tabs(pane_id, keep, tab_idx);
    }

    /// The tabs of `pane_id` showing a location another of its tabs keeps: each location
    /// keeps the active tab, else `tab_idx`, else its leftmost tab.
    pub fn duplicate_tabs(&self, pane_id: &str, tab_idx: usize) -> Vec<usize> {
        let Some(pane) = self.find_pane(pane_id) else {
            return Vec::new();
        };
        let same =
            |a: usize, b: usize| crate::paths::paths_match(&pane.tabs[a].path, &pane.tabs[b].path);
        let mut kept: Vec<usize> = Vec::new();
        for index in [pane.active_tab_index, tab_idx]
            .into_iter()
            .chain(0..pane.tabs.len())
        {
            if index < pane.tabs.len()
                && !pane.tabs[index].is_tool()
                && !kept.iter().any(|&other| same(other, index))
            {
                kept.push(index);
            }
        }
        (0..pane.tabs.len())
            .filter(|index| !pane.tabs[*index].is_tool() && !kept.contains(index))
            .collect()
    }

    pub fn close_duplicate_tabs(&mut self, pane_id: &str, tab_idx: usize) {
        let duplicates = self.duplicate_tabs(pane_id, tab_idx);
        // Remembered right to left, so reopening restores them left to right at their places.
        for &index in duplicates.iter().rev() {
            self.remember_closed_tab(pane_id, index);
        }
        if let Some(pane) = self.find_pane_mut(pane_id) {
            let active_id = pane.active_tab().id.clone();
            let mut index = 0;
            pane.tabs.retain(|_| {
                let keep = !duplicates.contains(&index);
                index += 1;
                keep
            });
            pane.active_tab_index = pane
                .tabs
                .iter()
                .position(|tab| tab.id == active_id)
                .unwrap_or(0);
        }
    }

    /// Closes every tab outside `keep`; the active tab stays active when kept, else `tab_idx`.
    fn keep_tabs(&mut self, pane_id: &str, keep: std::ops::Range<usize>, tab_idx: usize) {
        let count = self.find_pane(pane_id).map_or(0, |pane| pane.tabs.len());
        if tab_idx >= count || !keep.contains(&tab_idx) || keep.end > count {
            return;
        }
        // Remembered right to left, so reopening restores them left to right at their places.
        for index in (0..count).rev().filter(|index| !keep.contains(index)) {
            self.remember_closed_tab(pane_id, index);
        }
        if let Some(pane) = self.find_pane_mut(pane_id) {
            let active = if keep.contains(&pane.active_tab_index) {
                pane.active_tab_index
            } else {
                tab_idx
            };
            pane.active_tab_index = active - keep.start;
            pane.tabs.truncate(keep.end);
            pane.tabs.drain(..keep.start);
        }
    }

    pub fn split_tab_to_axis(
        &mut self,
        from_pane_id: &str,
        from_tab_idx: usize,
        to_pane_id: &str,
        axis: LayoutAxis,
        after: bool,
    ) {
        if self.find_pane(to_pane_id).is_none()
            || (from_pane_id == to_pane_id
                && self
                    .find_pane(from_pane_id)
                    .is_some_and(|pane| pane.tabs.len() == 1))
        {
            return;
        }
        let previous = if self.is_tool_pane(from_pane_id) {
            self.active_pane_id.clone()
        } else {
            from_pane_id.to_string()
        };
        self.split_tab_to_axis_inner(from_pane_id, from_tab_idx, to_pane_id, axis, after);
        self.keep_explorer_active(&previous);
    }

    fn split_tab_to_axis_inner(
        &mut self,
        from_pane_id: &str,
        from_tab_idx: usize,
        to_pane_id: &str,
        axis: LayoutAxis,
        after: bool,
    ) {
        let tab = if let Some(pane) = self.find_pane_mut(from_pane_id) {
            if from_tab_idx < pane.tabs.len() {
                let active_id = pane.active_tab().id.clone();
                let t = pane.tabs.remove(from_tab_idx);
                if !pane.tabs.is_empty() {
                    pane.active_tab_index = pane
                        .tabs
                        .iter()
                        .position(|tab| tab.id == active_id)
                        .unwrap_or_else(|| from_tab_idx.min(pane.tabs.len() - 1));
                }
                Some(t)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(tab) = tab {
            let new_pane = PaneState::new(tab);
            let new_id = new_pane.id.clone();

            // Special case for root pane
            if let LayoutNode::Pane(p) = &self.layout {
                if p.id == to_pane_id {
                    let old_root = self.layout.clone();
                    self.layout = LayoutNode::Split {
                        id: format!("split-{}", uuid::Uuid::new_v4()),
                        axis,
                        children: if after {
                            vec![old_root, LayoutNode::Pane(Box::new(new_pane))]
                        } else {
                            vec![LayoutNode::Pane(Box::new(new_pane)), old_root]
                        },
                        weights: vec![1.0, 1.0],
                    };
                    self.active_pane_id = new_id;
                    // Check if old pane became empty
                    if self
                        .find_pane_mut(from_pane_id)
                        .map(|p| p.tabs.is_empty())
                        .unwrap_or(false)
                    {
                        self.remove_pane_by_id(from_pane_id);
                    }
                    return;
                }
            }

            if self.layout.split_pane(to_pane_id, new_pane, axis, after) {
                self.active_pane_id = new_id;
            }

            // Check if from_pane became empty
            if self
                .find_pane_mut(from_pane_id)
                .map(|p| p.tabs.is_empty())
                .unwrap_or(false)
            {
                self.remove_pane_by_id(from_pane_id);
            }
        }
    }

    // Bridge for old methods to avoid breaking everything at once? No, let's replace
    pub fn reorder_tabs_id(&mut self, pane_id: &str, from: usize, to: usize) {
        if let Some(pane) = self.find_pane_mut(pane_id) {
            let len = pane.tabs.len();
            if from < len && to <= len {
                if from == to {
                    return;
                }
                let active_tab_id = pane
                    .tabs
                    .get(pane.active_tab_index)
                    .map(|tab| tab.id.clone());
                let tab = pane.tabs.remove(from);
                let mut target_idx = to;
                if from < to {
                    target_idx = target_idx.saturating_sub(1);
                }

                pane.tabs.insert(target_idx.min(pane.tabs.len()), tab);
                pane.active_tab_index = active_tab_id
                    .and_then(|id| pane.tabs.iter().position(|tab| tab.id == id))
                    .unwrap_or_else(|| target_idx.min(pane.tabs.len().saturating_sub(1)));
            }
        }
    }

    pub fn move_tab_to_pane_id(&mut self, from_pane_id: &str, from_tab: usize, to_pane_id: &str) {
        if !self.can_merge_tab(from_pane_id, from_tab, to_pane_id) {
            return;
        }
        if from_pane_id == to_pane_id {
            return;
        }
        if self.find_pane(to_pane_id).is_none() {
            return;
        }
        let tab = if let Some(pane) = self.find_pane_mut(from_pane_id) {
            if from_tab < pane.tabs.len() {
                let active_id = pane.active_tab().id.clone();
                let t = pane.tabs.remove(from_tab);
                if !pane.tabs.is_empty() {
                    pane.active_tab_index = pane
                        .tabs
                        .iter()
                        .position(|tab| tab.id == active_id)
                        .unwrap_or_else(|| from_tab.min(pane.tabs.len() - 1));
                }
                Some(t)
            } else {
                None
            }
        } else {
            None
        };

        if let Some(tab) = tab {
            if let Some(to_pane) = self.find_pane_mut(to_pane_id) {
                to_pane.tabs.push(tab);
                to_pane.active_tab_index = to_pane.tabs.len() - 1;
                self.active_pane_id = to_pane_id.to_string();
            }

            if self
                .find_pane_mut(from_pane_id)
                .map(|p| p.tabs.is_empty())
                .unwrap_or(false)
            {
                self.remove_pane_by_id(from_pane_id);
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/operations.rs"]
mod tests;
