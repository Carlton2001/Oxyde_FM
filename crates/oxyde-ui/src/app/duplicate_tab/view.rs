//! What a duplicates tab shows: its table of groups, the group selected in it, whose copies
//! the list below holds, and what filters and sorts them.
use super::consulted::LostFiles;
use super::folders::{is_ignored, unfolded, Folder};
use super::groups::{Criteria, Group, GroupColumn, GroupId, Listing, Shown};
use super::SearchCancellation;
use crate::format::DateFormat;
use crate::i18n::Language;
use crate::workspace::SortDirection;
use gpui::{ScrollStrategy, UniformListScrollHandle};
use std::cell::Cell;
use std::collections::{BTreeSet, HashMap};
use std::rc::Rc;
use std::sync::Arc;

/// Share of the tab's height the table takes until its separator is dragged.
pub(super) const TABLE_SHARE: f32 = 0.5;
/// What the separator leaves to each side.
const LEAST_SHARE: f32 = 0.15;

/// Baseline widths of the columns measured from their texts.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct GroupWidths {
    pub(crate) copies: f32,
    pub(crate) size: f32,
    pub(crate) modified: f32,
}

/// What the measured widths depend on: the scale, the language, the format of dates, and
/// of the listing, its largest number of copies and whether a group has several sizes.
pub(super) type WidthsKey = (u32, Language, DateFormat, usize, bool);

#[derive(Clone)]
pub(crate) struct GroupsView {
    /// What the search found and is still there, as last read.
    pub(super) listing: Arc<Listing>,
    pub(crate) shown: Arc<Shown>,
    pub(super) criteria: Criteria,
    expanded: BTreeSet<String>,
    /// The folders of the filter's tree that no folded one hides.
    pub(crate) folder_rows: Arc<Vec<usize>>,
    pub(crate) selected: Option<GroupId>,
    /// What another program took from it.
    pub(super) lost: Option<LostFiles>,
    /// Whether the files of a group are one file under several names, told of as many
    /// files as it had.
    pub(super) one_file: Arc<HashMap<GroupId, (usize, bool)>>,
    /// The reading behind `one_file`, which another one replaces.
    pub(super) linking: Option<Arc<SearchCancellation>>,
    /// Sorted since what is shown was calculated.
    sorted: bool,
    /// Changes with whatever decides what is shown, being calculated while `refreshing`.
    pub(super) revision: u64,
    pub(super) refreshing: bool,
    /// The group in the list below, and the results it was taken from.
    pub(super) opened: Option<(GroupId, Arc<Listing>)>,
    /// Tells the last group opened from those before it, still being prepared.
    pub(super) opening: u64,
    /// `opened` as its folders were last set to be watched.
    pub(super) followed: Option<(GroupId, Arc<Listing>)>,
    /// Its files are to be read again, which waits while they are being read.
    pub(super) unread: bool,
    pub(super) reading: bool,
    pub(crate) scroll: UniformListScrollHandle,
    pub(crate) folder_scroll: UniformListScrollHandle,
    pub(crate) share: f32,
    /// Top and height of the table and the list together, as last painted.
    pub(crate) area: Rc<Cell<(f32, f32)>>,
    pub(crate) widths: GroupWidths,
    pub(super) widths_key: Option<WidthsKey>,
}

impl Default for GroupsView {
    fn default() -> Self {
        Self {
            listing: Default::default(),
            shown: Default::default(),
            criteria: Criteria {
                filters: Default::default(),
                text: String::new(),
                ignored: BTreeSet::new(),
                column: GroupColumn::Size,
                direction: SortDirection::Descending,
                folders: false,
            },
            expanded: BTreeSet::new(),
            folder_rows: Default::default(),
            selected: None,
            lost: None,
            one_file: Default::default(),
            linking: None,
            sorted: false,
            revision: 0,
            refreshing: false,
            opened: None,
            opening: 0,
            followed: None,
            unread: false,
            reading: false,
            scroll: UniformListScrollHandle::new(),
            folder_scroll: UniformListScrollHandle::new(),
            share: TABLE_SHARE,
            area: Default::default(),
            widths: GroupWidths::default(),
            widths_key: None,
        }
    }
}

impl GroupsView {
    /// The same table in another tab, which scrolls and is prepared on its own.
    pub(super) fn for_another_tab(&self) -> Self {
        Self {
            linking: None,
            refreshing: false,
            opened: None,
            followed: None,
            reading: false,
            scroll: UniformListScrollHandle::new(),
            folder_scroll: UniformListScrollHandle::new(),
            area: Default::default(),
            ..self.clone()
        }
    }

    pub(crate) fn column(&self) -> GroupColumn {
        self.criteria.column
    }

    pub(crate) fn direction(&self) -> SortDirection {
        self.criteria.direction
    }

    pub(crate) fn ignored(&self) -> &BTreeSet<String> {
        &self.criteria.ignored
    }

    pub(crate) fn shows_folders(&self) -> bool {
        self.criteria.folders
    }

    pub(crate) fn is_unfolded(&self, folder: &Folder) -> bool {
        self.expanded.contains(&folder.path)
    }

    /// The group whose copies are listed below.
    pub(crate) fn selected_group(&self) -> Option<&Group> {
        self.shown.listing.group(self.selected?)
    }

    pub(crate) fn is_one_file(&self, group: &Group) -> bool {
        self.one_file
            .get(&group.id)
            .is_some_and(|(copies, one)| *one && *copies == group.copies())
    }

    /// The row of the selected group.
    fn position(&self) -> Option<usize> {
        let id = self.selected?;
        self.shown
            .groups
            .iter()
            .position(|index| self.shown.listing.groups[*index].id == id)
    }

    /// Puts `shown` in the table. The selected group stays while it is shown; hidden by a
    /// filter it leaves its place to the first one, and once gone, to its neighbour, unless
    /// another program took its copies: nothing is selected until the user goes on.
    /// Sorted again, the table shows its first groups; filtered, the selected one; with the
    /// files read again, it does not move.
    pub(super) fn show(&mut self, shown: Shown) {
        let filtered = Arc::ptr_eq(&shown.listing, &self.shown.listing)
            && shown.groups.len() != self.shown.groups.len();
        let sorted = std::mem::take(&mut self.sorted);
        let position = self.position();
        let gone = self
            .selected
            .is_some_and(|id| shown.listing.group(id).is_none());
        self.shown = Arc::new(shown);
        self.unfold_rows();
        if self.position().is_none() {
            if let Some(lost) = self.lost_group_mut().filter(|_| !sorted && !filtered) {
                lost.row = position.unwrap_or(lost.row);
                return;
            }
            let row = match position.filter(|_| gone) {
                Some(position) => position.min(self.shown.groups.len().saturating_sub(1)),
                None => 0,
            };
            self.select_row(row);
        } else if sorted {
            self.scroll.scroll_to_item(0, ScrollStrategy::Top);
        } else if filtered {
            self.reveal();
        }
    }

    /// Brings the selected group into view.
    fn reveal(&self) {
        if let Some(row) = self.position() {
            self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn select(&mut self, group: Option<GroupId>) {
        if self.selected != group {
            self.lost = None;
        }
        self.selected = group;
    }

    /// Selects the group of `row` and brings it into view.
    fn select_row(&mut self, row: usize) {
        self.select(
            self.shown
                .groups
                .get(row)
                .map(|index| self.shown.listing.groups[*index].id),
        );
        self.scroll.scroll_to_item(row, ScrollStrategy::Nearest);
    }

    /// Moves the selection as `key` tells; false when it is not a key of the table.
    pub(super) fn step(&mut self, key: &str) -> bool {
        let count = self.shown.groups.len();
        let last = count.saturating_sub(1);
        let current = self.position();
        let page = {
            let height = self.scroll.0.borrow().base_handle.bounds().size.height;
            ((height.as_f32() / crate::style::row_height()) as usize)
                .saturating_sub(1)
                .max(1)
        };
        // A group lost to another program left its row to the next one.
        let at = current
            .or(self.lost_group().map(|lost| lost.row))
            .unwrap_or(0);
        let row = match key {
            "home" => 0,
            "end" => last,
            "up" => at.saturating_sub(1),
            "pageup" => at.saturating_sub(page),
            "down" if current.is_some() => at + 1,
            "down" => at,
            "pagedown" => at + page,
            _ => return false,
        };
        if count > 0 {
            self.select_row(row.min(last));
        }
        true
    }

    /// Sorts by `column`, the other way when it already is.
    pub(super) fn sort(&mut self, column: GroupColumn) {
        self.criteria.direction = if self.criteria.column != column {
            column.first_direction()
        } else if self.criteria.direction == SortDirection::Ascending {
            SortDirection::Descending
        } else {
            SortDirection::Ascending
        };
        self.criteria.column = column;
        self.sorted = true;
    }

    /// Leaves `folder` out with those it holds, or takes it back. One left out with the
    /// folder that holds it only comes back with that one.
    pub(super) fn toggle_ignored(&mut self, folder: &str) {
        let ignored = &mut self.criteria.ignored;
        if ignored.remove(folder) || is_ignored(folder, ignored) {
            return;
        }
        ignored.retain(|inner| !super::folders::within(inner, folder));
        ignored.insert(folder.to_owned());
    }

    pub(super) fn toggle_unfolded(&mut self, folder: &str) {
        if !self.expanded.remove(folder) {
            self.expanded.insert(folder.to_owned());
        }
        self.unfold_rows();
    }

    fn unfold_rows(&mut self) {
        self.folder_rows = Arc::new(unfolded(&self.shown.folders, &self.expanded));
    }

    pub(super) fn edge(&self) -> f32 {
        let (top, height) = self.area.get();
        top + height * self.share
    }

    /// The table's share of the height with its lower edge at `edge`, in the window.
    pub(super) fn resize(&mut self, edge: f32) {
        let (top, height) = self.area.get();
        if height > 0.0 {
            self.share = ((edge - top) / height).clamp(LEAST_SHARE, 1.0 - LEAST_SHARE);
        }
    }
}

#[cfg(test)]
#[path = "tests/view.rs"]
mod tests;
