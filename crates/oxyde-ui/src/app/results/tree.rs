//! The folders of what a search found, as the filter bar shows them, and those left out.
use super::folders::{is_ignored, unfolded, within, Folder};
use gpui::UniformListScrollHandle;
use std::collections::BTreeSet;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct FolderTree {
    /// Shown, and counted.
    pub(super) open: bool,
    /// Folders left out, from the search's start.
    ignored: BTreeSet<String>,
    expanded: BTreeSet<String>,
    pub(crate) folders: Arc<Vec<Folder>>,
    /// Those of `folders` that no folded one hides.
    pub(crate) rows: Arc<Vec<usize>>,
    pub(crate) scroll: UniformListScrollHandle,
}

impl Default for FolderTree {
    fn default() -> Self {
        Self {
            open: false,
            ignored: BTreeSet::new(),
            expanded: BTreeSet::new(),
            folders: Default::default(),
            rows: Default::default(),
            scroll: UniformListScrollHandle::new(),
        }
    }
}

impl FolderTree {
    /// The same folders in another tab, which scrolls on its own.
    pub(crate) fn for_another_tab(&self) -> Self {
        Self {
            scroll: UniformListScrollHandle::new(),
            ..self.clone()
        }
    }

    pub(crate) fn is_open(&self) -> bool {
        self.open
    }

    pub(crate) fn ignored(&self) -> &BTreeSet<String> {
        &self.ignored
    }

    pub(crate) fn is_unfolded(&self, folder: &Folder) -> bool {
        self.expanded.contains(&folder.path)
    }

    /// Shows `folders`, just counted.
    pub(crate) fn list(&mut self, folders: Vec<Folder>) {
        self.folders = Arc::new(folders);
        self.unfold_rows();
    }

    /// Leaves `folder` out with those it holds, or takes it back. One left out with the
    /// folder that holds it only comes back with that one.
    pub(crate) fn toggle_ignored(&mut self, folder: &str) {
        if self.ignored.remove(folder) || is_ignored(folder, &self.ignored) {
            return;
        }
        self.ignored.retain(|inner| !within(inner, folder));
        self.ignored.insert(folder.to_owned());
    }

    pub(crate) fn take_all_back(&mut self) {
        self.ignored.clear();
    }

    pub(super) fn toggle_unfolded(&mut self, folder: &str) {
        if !self.expanded.remove(folder) {
            self.expanded.insert(folder.to_owned());
        }
        self.unfold_rows();
    }

    fn unfold_rows(&mut self) {
        self.rows = Arc::new(unfolded(&self.folders, &self.expanded));
    }
}

#[cfg(test)]
#[path = "tests/tree.rs"]
mod tests;
