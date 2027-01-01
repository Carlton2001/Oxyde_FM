use super::{SortColumn, SortDirection, TabLoadStatus, TabState, ViewMode};
use gpui::{ScrollHandle, UniformListScrollHandle};
use oxyde_platform_api::models::FileEntry;
mod action_target;
pub(super) mod created_items;
pub(super) mod gallery;
mod scroll;
pub(crate) use scroll::Place;

#[cfg(test)]
mod prepared_sort_tests;

#[cfg(test)]
#[path = "tab/tests/archive_watchers.rs"]
mod archive_watcher_tests;

impl TabState {
    /// Whether the search field filters what is listed rather than searching a folder.
    pub(crate) fn filters_in_place(&self) -> bool {
        self.path == "trash://"
    }

    pub(crate) fn grouping(&self) -> crate::date_groups::GroupMode {
        if self.supports_grouping(self.group_mode) {
            self.group_mode
        } else {
            crate::date_groups::GroupMode::None
        }
    }
    pub(crate) fn is_grouped(&self) -> bool {
        self.grouping() != crate::date_groups::GroupMode::None
    }
    pub(crate) fn supports_grouping(&self, mode: crate::date_groups::GroupMode) -> bool {
        use crate::date_groups::GroupMode;
        if self.path == "__network_vincinity__" {
            return mode == GroupMode::None;
        }
        // The copies of one group: nothing to group further.
        if self.is_duplicates() {
            return mode == GroupMode::None;
        }
        match mode {
            GroupMode::Deleted => self.path == "trash://",
            GroupMode::Origin => self.path == "trash://" || self.quick_search.is_some(),
            GroupMode::Created => self.path != "trash://" && self.archive_root.is_none(),
            _ => true,
        }
    }
    /// The name of `mode` here: grouping by origin reads Location in search results.
    pub(crate) fn grouping_message(
        &self,
        mode: crate::date_groups::GroupMode,
    ) -> crate::i18n::Message {
        if mode == crate::date_groups::GroupMode::Origin && self.path != "trash://" {
            crate::i18n::Message::ColumnLocation
        } else {
            mode.message()
        }
    }
    pub(crate) fn available_groupings(&self) -> Vec<crate::date_groups::GroupMode> {
        crate::date_groups::GroupMode::ALL
            .into_iter()
            .filter(|mode| self.supports_grouping(*mode))
            .collect()
    }

    /// A renamed item stays selected under its new name, as in Nautilus.
    /// Returns whether it was selected.
    pub(crate) fn follow_renamed_item(&mut self, old_path: &str, new_path: &str) -> bool {
        self.follow_renamed_duplicate(old_path, new_path);
        self.follow_renamed_selection(old_path, new_path)
    }

    /// Follows the renames of a batch, and gives the first new name that was selected.
    pub(crate) fn follow_renamed_items<'a>(
        &mut self,
        renames: &'a [(String, String)],
    ) -> Option<&'a String> {
        // The duplicates listed are read once for the whole batch.
        self.follow_renamed_duplicates(renames);
        let mut first = None;
        for (from, to) in renames {
            if self.follow_renamed_selection(from, to) && first.is_none() {
                first = Some(to);
            }
        }
        first
    }

    fn follow_renamed_selection(&mut self, old_path: &str, new_path: &str) -> bool {
        for path in [&mut self.selection_anchor, &mut self.keyboard_cursor]
            .into_iter()
            .flatten()
        {
            if path == old_path {
                *path = new_path.to_owned();
            }
        }
        let selected = self.selected_paths.remove(old_path);
        if selected {
            self.selected_paths.insert(new_path.to_owned());
        }
        selected
    }

    /// The archive's containing directory reports replacement/deletion events.
    /// This consumes the location resolved by the listing worker, without I/O.
    pub(crate) fn watched_path(&self) -> String {
        self.archive_root
            .as_ref()
            .and_then(|root| root.parent())
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.path.clone())
    }

    /// Entries per display row in a pane `width` wide: a line of cards, or one row. One in
    /// the gallery, whose cards have no lines: see `gallery_layout`.
    pub(crate) fn card_columns(&self, width: f32) -> usize {
        let lines = self.view_mode.cards().filter(|_| !self.shows_gallery());
        lines.map_or(1, |layout| {
            crate::style::GridGeometry::for_viewport(
                layout,
                width,
                crate::components::scrollbar::track_width(),
            )
            .columns
        })
    }

    pub(crate) fn reveal_pending_item(&mut self, width: f32) {
        let Some(path) = self.pending_reveal.take() else {
            return;
        };
        let Some(index) = self
            .filtered_files()
            .iter()
            .position(|file| file.path == path)
        else {
            return;
        };
        let group = crate::date_groups::group_for_file(
            &self.filtered_files()[index],
            self.grouping(),
            chrono::Local::now().date_naive(),
        );
        self.collapsed_groups.remove(&group);
        self.show_at_top(index, width);
    }

    pub fn new(id: String, path: String) -> Self {
        Self {
            id,
            quick_search: None,
            duplicates: None,
            results: None,
            search_input: None,
            search_slide: Default::default(),
            search_text: String::new(),
            search_revision: 0,
            pending_reveal: None,
            pending_rename_reveal: None,
            pending_created_items: None,
            restored: false,
            stale: false,
            opened_at: None,
            path: path.clone(),
            archive_root: None,
            denied_folder: None,
            administrator_reach: false,
            denied_subfolders: Default::default(),
            reachable_subfolders: Default::default(),
            undeletable_entries: Default::default(),
            subfolder_checks: Default::default(),
            files: Default::default(),
            show_size_histogram: false,
            sizes_paused: false,
            sizes_left: None,
            size_calculation: None,
            folder_sizes: Default::default(),
            back_stack: Vec::new(),
            forward_stack: Vec::new(),
            list_scroll: UniformListScrollHandle::new(),
            drawn_scale: Default::default(),
            permanent_selection: Default::default(),
            list_scroll_h: ScrollHandle::new(),
            breadcrumb_scroll: ScrollHandle::new(),
            breadcrumb_scroll_path: std::cell::RefCell::new(String::new()),
            breadcrumb_widths: Default::default(),
            breadcrumb_glide: Default::default(),
            scroll_top_anchor: Default::default(),
            sort_column: SortColumn::Name,
            sort_direction: SortDirection::Ascending,
            admission: None,
            filter_types: std::collections::HashSet::new(),
            filter_name: String::new(),
            filter_name_regex: false,
            filter_original_location: String::new(),
            filter_sizes: std::collections::HashSet::new(),
            filter_size_range: None,
            filter_permissions: std::collections::HashSet::new(),
            filter_dates: std::collections::HashSet::new(),
            filter_date_range: None,
            filter_deleted: std::collections::HashSet::new(),
            filter_deleted_range: None,
            keep_filters: false,
            selected_paths: Default::default(),
            selection_anchor: None,
            keyboard_cursor: None,
            cursor_detached: false,
            view_mode: ViewMode::Grid,
            gallery: false,
            gallery_state: Default::default(),
            group_mode: crate::date_groups::GroupMode::None,
            collapsed_groups: Default::default(),
            cached_filtered_files: Default::default(),
            presentation_cache: Default::default(),
            selection_cache: Default::default(),
            position_cache: Default::default(),
            filter_flags_cache: Default::default(),
            filter_cache_revision: 0,
            files_sorted: None,
            calendar_reference: None,
            type_col_width: 100.0,
            size_col_width: 100.0,
            date_col_width: 180.0,
            deleted_col_width: 180.0,
            permissions_col_width: 64.0,
            column_type_labels: Default::default(),
            column_size_values: Default::default(),
            column_measurement_key: None,
            load_status: if super::tool_panes::is_tool_path(&path) {
                TabLoadStatus::Ready
            } else {
                TabLoadStatus::Loading
            },
        }
    }

    /// Whether the folder still waits for its first listing: a session lists only the tabs
    /// it shows, the others when they are first shown.
    pub(crate) fn is_unlisted(&self) -> bool {
        matches!(self.load_status, TabLoadStatus::Loading)
            && self.files.is_empty()
            && self.quick_search.is_none()
    }

    /// Whether showing the tab lists its folder: never listed, or left by a refresh.
    pub(crate) fn awaits_listing(&self) -> bool {
        self.stale || self.is_unlisted()
    }

    pub fn recalculate_column_widths(&mut self) {
        self.column_type_labels.clear();
        self.column_size_values.clear();
        self.column_measurement_key = None;

        // We use the full files list instead of cached_filtered_files
        // to keep columns stable while the user interacts with filters.
        for f in self.files.iter() {
            self.column_type_labels
                .insert(crate::components::file_list::file_type_label(f));

            self.column_size_values
                .insert((f.size, f.is_dir, f.is_calculated));
        }
    }

    /// Baseline width of the Permissions column, zero where it is not shown.
    pub fn permissions_column_width(&self, enabled: bool) -> f32 {
        if enabled && self.path != "__network_vincinity__" {
            self.permissions_col_width
        } else {
            0.0
        }
    }

    /// Baseline width of the columns kept outside the shared layout: Permissions and Deleted.
    pub fn fixed_columns_width(&self, permissions: bool) -> f32 {
        self.permissions_column_width(permissions)
            + if self.path == "trash://" {
                self.deleted_col_width
            } else {
                0.0
            }
    }

    pub fn filtered_files(&self) -> &[FileEntry] {
        &self.cached_filtered_files
    }

    /// The selection as the list draws it, kept while neither the selection nor the
    /// shown files change: a large selection is not copied and summed at each frame.
    pub(crate) fn selection_snapshot(&self) -> std::rc::Rc<SelectionSnapshot> {
        let mut cache = self.selection_cache.borrow_mut();
        if let Some(cached) = cache.as_ref() {
            if std::sync::Arc::ptr_eq(&cached.files, &self.cached_filtered_files)
                && cached.stamp == self.selected_paths.stamp()
            {
                return cached.clone();
            }
        }
        let shown = self.shown_selection();
        let folders = shown.iter().filter(|file| file.is_dir).count();
        let snapshot = std::rc::Rc::new(SelectionSnapshot {
            files: self.cached_filtered_files.clone(),
            paths: std::rc::Rc::new((*self.selected_paths).clone()),
            stamp: self.selected_paths.stamp(),
            folders,
            file_count: shown.len() - folders,
            bytes: shown
                .iter()
                .filter(|file| !file.is_dir || file.is_calculated)
                .map(|file| file.size)
                .sum(),
            shown: std::rc::Rc::new(shown.iter().map(|file| file.path.clone()).collect()),
            first_displayed: Default::default(),
        });
        *cache = Some(snapshot.clone());
        snapshot
    }

    /// The selected entries an action applies to, in display order: what the filters
    /// show, members of collapsed groups included. A selected path hidden by a filter or
    /// gone from the listing is never copied, moved, compressed or deleted.
    pub(crate) fn actionable_selection(&self) -> Vec<String> {
        self.shown_selection()
            .into_iter()
            .map(|file| file.path.clone())
            .collect()
    }

    /// [`Self::actionable_selection`] as Open takes it: each path and whether it is a folder.
    pub(crate) fn actionable_entries(&self) -> Vec<(String, bool)> {
        self.shown_selection()
            .into_iter()
            .map(|file| (file.path.clone(), file.is_dir))
            .collect()
    }

    /// Whether `path` is selected and the list shows it.
    pub(crate) fn selects_shown(&self, path: &str) -> bool {
        self.selected_paths.contains(path) && self.position_of(path).is_some()
    }

    /// The shown selection when `path` is part of it: what a menu opened on it takes.
    pub(crate) fn shown_selection_with(&self, path: &str) -> Option<std::rc::Rc<Vec<String>>> {
        self.selects_shown(path)
            .then(|| self.selection_snapshot().shown.clone())
    }

    #[cfg(test)]
    pub fn sort_files(&mut self) {
        super::sorting::sort_files(
            std::sync::Arc::make_mut(&mut self.files).as_mut_slice(),
            self.sort_column,
            self.sort_direction,
        );
    }
}

#[cfg(test)]
#[path = "tab/tests/grouping.rs"]
mod grouping_tests;

#[cfg(test)]
#[path = "tab/tests/renamed_selection.rs"]
mod renamed_selection_tests;

#[cfg(test)]
#[path = "tab/tests/actionable_selection.rs"]
mod actionable_selection_tests;

#[cfg(test)]
#[path = "tab/tests/selection_snapshot.rs"]
mod selection_snapshot_tests;

/// What [`TabState::selection_snapshot`] keeps.
pub(crate) struct SelectionSnapshot {
    /// The shown files it was taken from.
    files: std::sync::Arc<Vec<FileEntry>>,
    pub(crate) paths: std::rc::Rc<std::collections::HashSet<String>>,
    /// The [`SelectedPaths`](super::SelectedPaths) stamp `paths` was copied at.
    stamp: u64,
    /// The shown selected paths, in display order: what a drag carries.
    pub(crate) shown: std::rc::Rc<Vec<String>>,
    pub(crate) folders: usize,
    pub(crate) file_count: usize,
    pub(crate) bytes: u64,
    /// The first selected entry of the rows a list drew, and those rows.
    first_displayed: std::cell::RefCell<
        Option<(
            std::sync::Arc<Vec<crate::date_groups::DisplayRow>>,
            Option<String>,
        )>,
    >,
}
