//! The results of a quick or advanced search as its tab shows them, and what narrows them.
use super::folders::{is_ignored, FolderCounts, ResultFolders, Roots};
use super::found::{Asked, Found};
use super::{FolderTree, Text};
use crate::components::input::TextInput;
use crate::workspace::TabState;
use gpui::Entity;
use oxyde_platform_api::models::FileEntry;
use std::borrow::Cow;
use std::cell::Cell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

#[derive(Clone)]
pub(crate) struct ResultsView {
    /// The search these belong to: another one starts without any.
    path: String,
    roots: Arc<Roots>,
    pub(super) asked: Asked,
    /// The user asked for everything, past the limit of an ordinary search.
    pub(in crate::app) unlimited: bool,
    /// What the search found, once it is over.
    pub(super) found: Option<Found>,
    /// An operation ended while the search ran: what it found is read again at its end.
    pub(super) outdated: bool,
    pub(super) text: String,
    pub(super) input: Option<Entity<TextInput>>,
    pub(crate) tree: FolderTree,
    /// Height of the filter bar and its folders, as last painted.
    pub(crate) bar_height: Rc<Cell<f32>>,
}

impl ResultsView {
    fn new(path: &str, root: &str, asked: Asked) -> Self {
        Self {
            path: path.to_owned(),
            roots: Arc::new(Roots::new(&[root.to_owned()])),
            asked,
            unlimited: false,
            found: None,
            outdated: false,
            text: String::new(),
            input: None,
            tree: FolderTree::default(),
            bar_height: Default::default(),
        }
    }

    /// The same results in another tab, with a field and a tree of its own.
    pub(super) fn for_another_tab(&self, found: Found) -> Self {
        Self {
            found: Some(found),
            outdated: false,
            input: None,
            tree: self.tree.for_another_tab(),
            bar_height: Default::default(),
            ..self.clone()
        }
    }

    pub(crate) fn filter(&self) -> ResultsFilter {
        ResultsFilter {
            roots: Some(self.roots.clone()),
            text: self.text().to_owned(),
            ignored: self.tree.ignored().clone(),
        }
    }

    pub(crate) fn text(&self) -> &str {
        self.text.trim()
    }

    /// Whether the text or a folder left out narrows the results.
    pub(crate) fn narrows(&self) -> bool {
        !self.text().is_empty() || !self.tree.ignored().is_empty()
    }
}

/// What the filter bar keeps of the results, as their preparation reads it.
#[derive(Clone, Default, PartialEq)]
pub(crate) struct ResultsFilter {
    /// Where the search ran; `None` for a folder's list.
    roots: Option<Arc<Roots>>,
    text: String,
    ignored: BTreeSet<String>,
}

impl ResultsFilter {
    pub(crate) fn is_empty(&self) -> bool {
        self.text.is_empty() && self.ignored.is_empty()
    }

    pub(crate) fn matcher(&self) -> ResultsMatcher<'_> {
        ResultsMatcher {
            filter: self,
            text: (!self.text.is_empty()).then(|| Text::new(&self.text)),
        }
    }
}

/// The filter with its pattern compiled once.
pub(crate) struct ResultsMatcher<'a> {
    filter: &'a ResultsFilter,
    text: Option<Text>,
}

impl ResultsMatcher<'_> {
    pub(crate) fn finds(&self, file: &FileEntry) -> bool {
        match (&self.text, &self.filter.roots) {
            (Some(text), Some(roots)) => text.matches(file, roots),
            _ => true,
        }
    }

    pub(crate) fn ignores(&self, file: &FileEntry) -> bool {
        !self.filter.ignored.is_empty() && is_ignored(&self.place(file), &self.filter.ignored)
    }

    pub(crate) fn count(&self, file: &FileEntry, counts: &mut FolderCounts) {
        counts.add(std::iter::once(self.place(file)));
    }

    /// The folder `file` is listed in, from the search's start; `None` out of a search.
    pub(crate) fn folder<'a>(&self, file: &'a FileEntry) -> Option<Cow<'a, str>> {
        Some(self.filter.roots.as_ref()?.folder(&file.path))
    }

    /// Where `file` counts in the tree: a folder found is one of its folders.
    fn place<'a>(&self, file: &'a FileEntry) -> Cow<'a, str> {
        match &self.filter.roots {
            Some(roots) if file.is_dir => roots.relative(&file.path),
            Some(roots) => roots.folder(&file.path),
            None => Cow::Borrowed(""),
        }
    }
}

impl TabState {
    /// Whether the tab lists what a search found, duplicates included.
    pub(crate) fn is_search(&self) -> bool {
        self.path.starts_with("search://")
    }

    /// What narrows the results of the quick or advanced search the tab shows.
    pub(crate) fn results(&self) -> Option<&ResultsView> {
        self.results
            .as_ref()
            .filter(|results| results.path == self.path)
    }

    pub(crate) fn results_mut(&mut self) -> Option<&mut ResultsView> {
        self.results
            .as_mut()
            .filter(|results| results.path == self.path)
    }

    /// The tab searches `root` for its location: the same search again keeps its filters.
    pub(in crate::app) fn start_results(&mut self, root: &str, asked: Asked) {
        let fresh = ResultsView::new(&self.path, root, asked);
        self.results = Some(match self.results.take() {
            Some(before) if before.path == self.path => ResultsView {
                unlimited: before.unlimited,
                text: before.text,
                input: before.input,
                tree: before.tree,
                bar_height: before.bar_height,
                ..fresh
            },
            _ => fresh,
        });
    }

    /// The folders of what the search shown found, duplicates included.
    pub(crate) fn folder_tree(&self) -> Option<&FolderTree> {
        if self.is_duplicates() {
            self.duplicate_groups().map(|view| &view.tree)
        } else {
            self.results().map(|results| &results.tree)
        }
    }

    pub(super) fn folder_tree_mut(&mut self) -> Option<&mut FolderTree> {
        if self.is_duplicates() {
            self.duplicate_groups_mut().map(|view| &mut view.tree)
        } else {
            self.results_mut().map(|results| &mut results.tree)
        }
    }

    /// The field that narrows what a search found; the quick search's own asks for more.
    pub(crate) fn results_field(&self) -> Option<&Entity<TextInput>> {
        if self.is_duplicates() {
            self.search_input.as_ref()
        } else {
            self.results().and_then(|results| results.input.as_ref())
        }
    }

    /// What tells the entries of a search apart: the folder of each.
    pub(crate) fn result_folders(&self) -> Option<ResultFolders> {
        let roots = if self.is_duplicates() {
            &self.duplicate_groups()?.shown.listing.roots
        } else {
            &self.results()?.roots
        };
        Some(ResultFolders(roots.clone()))
    }

    /// Whether a filter hides, or could hide, entries of the list: a column's, the filter
    /// bar's, or the text searched in the trash.
    pub(crate) fn is_filtered(&self) -> bool {
        if self.is_duplicates() {
            return self.filters_duplicates();
        }
        self.has_column_filters()
            || self.results().is_some_and(ResultsView::narrows)
            || (self.filters_in_place() && !self.search_text.trim().is_empty())
    }
}

#[cfg(test)]
#[path = "tests/view.rs"]
mod tests;
