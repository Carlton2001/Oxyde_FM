pub(crate) mod admission;
mod closed_tabs;
mod filters;
mod folder_sizes;
mod history;
mod operations;
mod places;
mod positions;
mod preparation;
mod presentation;
mod selected_paths;
mod settings;
pub(crate) mod sidebar;
mod snapshots;
mod sorting;
mod tab;
mod tab_transfer;
mod tool_panes;
#[cfg(test)]
pub(crate) use filters::ColumnFilterFlags;
pub(crate) use filters::{deleted_ms, FacetKey, NameMatcher};
pub use filters::{DateRange, FilterColumn, FilterValue, SizeRange};
pub(crate) use folder_sizes::{
    measurable as measurable_folder, measurable_place, SIZE_FLASH_DURATION,
};
pub(crate) use history::{distinct_places, remember_place};
pub(crate) use operations::{new_tab_id, TabSide};
pub use places::Places;
pub(crate) use preparation::{resolve_native_kinds, FileUpdate};
pub(crate) use presentation::Presentation;
pub(crate) use selected_paths::SelectedPaths;
pub(crate) use sorting::sort_files;
pub(crate) use tab::created_items::CreatedItems;
pub(crate) use tab::Place;
pub(crate) use tab::SelectionSnapshot;
pub(crate) use tool_panes::is_tool_path;
mod tree;
mod viewer;

use crate::date_groups::{CalendarReference, DateGroup};
use crate::i18n::Message;
use gpui::{ScrollHandle, UniformListScrollHandle};
use oxyde_platform_api::models::{DriveInfo, FileEntry, QuickAccessItem, SidebarNode};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedWorkspace {
    pub layout: SavedLayoutNode,
    pub active_pane_id: String,
    #[serde(default = "default_sidebar_width")]
    pub sidebar_width: f32,
    #[serde(default)]
    pub sidebar_collapsed: bool,
    #[serde(default)]
    pub(crate) closed_tabs: closed_tabs::ClosedTabs,
}

fn default_sidebar_width() -> f32 {
    260.0
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum SavedLayoutNode {
    Pane {
        id: String,
        tabs: Vec<SavedTab>,
        active_tab_index: usize,
    },
    Split {
        id: String,
        axis: SavedLayoutAxis,
        children: Vec<SavedLayoutNode>,
        weights: Vec<f32>,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ViewMode {
    Details,
    #[default]
    Grid,
    Tiles,
}

impl ViewMode {
    /// The card layout of the grid and the tiles; the details view has rows.
    pub fn cards(self) -> Option<crate::style::CardLayout> {
        match self {
            Self::Details => None,
            Self::Grid => Some(crate::style::CardLayout::grid()),
            Self::Tiles => Some(crate::style::CardLayout::Tiles),
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SavedLayoutAxis {
    Horizontal,
    Vertical,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SavedTab {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub view_mode: ViewMode,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub gallery: bool,
    #[serde(default)]
    pub grouping: crate::date_groups::GroupMode,
    #[serde(default)]
    pub sort_column: SortColumn,
    #[serde(default)]
    pub sort_direction: SortDirection,
    #[serde(default)]
    pub back_stack: Vec<String>,
    #[serde(default)]
    pub forward_stack: Vec<String>,
    /// The archive the tab browsed, so that a restored tab watches its folder at once.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub archive_root: Option<std::path::PathBuf>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortColumn {
    #[default]
    Name,
    Location,
    OriginalLocation,
    DeletedAt,
    Type,
    Size,
    Permissions,
    Modified,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortDirection {
    #[default]
    Ascending,
    Descending,
}

#[derive(Clone, Debug)]
pub enum SidebarItem {
    CloudRoot {
        item: QuickAccessItem,
    },
    /// Parent of the WSL distributions, whose rows are ordinary directories.
    Linux {
        is_expanded: bool,
    },
    /// A separator between groups, as in menus.
    Header,
    Pinned {
        item: QuickAccessItem,
    },
    /// Heads Oxyde's own favorite folders, which it folds and unfolds.
    Favorites {
        is_expanded: bool,
    },
    /// Heads the folders pinned in the system file manager, which it folds and unfolds.
    PinnedGroup {
        is_expanded: bool,
    },
    /// A favorite folder; `missing` when it could not be found at the last check.
    Favorite {
        item: QuickAccessItem,
        missing: bool,
    },
    Drive {
        drive: DriveInfo,
        is_expanded: bool,
    },
    /// A filesystem that a left click mounts; Windows lists none.
    Volume {
        volume: crate::platform::UnmountedVolume,
    },
    Directory {
        node: SidebarNode,
        depth: usize,
        is_expanded: bool,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SizeCategory {
    Minuscule, // < 10 KB
    Petit,     // 10 KB - 1 MB
    Moyen,     // 1 MB - 100 MB
    Grand,     // 100 MB - 1 GB
    Huge,      // > 1 GB
}

#[derive(Clone)]
pub struct TabState {
    pub quick_search: Option<crate::app::search::QuickSearchState>,
    /// What a duplicate search found here, kept while the tab shows another location.
    pub(crate) duplicates: Option<crate::app::duplicate_tab::DuplicateResults>,
    /// What narrows the results of a quick or advanced search.
    pub(crate) results: Option<crate::app::results::ResultsView>,
    pub search_input: Option<gpui::Entity<crate::components::input::TextInput>>,
    pub search_slide: crate::app::search::SearchInputSlide,
    pub search_text: String,
    pub search_revision: u64,
    pub pending_reveal: Option<String>,
    /// Renamed while selected: shown by the least scroll once the listing has it.
    pub pending_rename_reveal: Option<String>,
    /// What a paste, a compression or an extraction created here, selected once the
    /// listing has it.
    pub pending_created_items: Option<CreatedItems>,
    /// Restored from the saved workspace and not listed yet: a location that
    /// vanished meanwhile, such as an unmounted volume, falls back home.
    pub restored: bool,
    /// A refresh passed over this hidden tab: its folder is listed again once shown.
    pub stale: bool,
    /// When the tab was created by the user, for its opening flash. Never saved.
    pub opened_at: Option<std::time::Instant>,
    pub id: String,
    pub path: String,
    pub archive_root: Option<std::path::PathBuf>,
    /// The listed folder, when its permissions refuse the user's writes.
    pub denied_folder: Option<String>,
    /// There, the system can ask for an administrator.
    pub administrator_reach: bool,
    /// Its listed subfolders whose permissions refuse the user's writes.
    pub denied_subfolders: std::sync::Arc<std::collections::HashSet<String>>,
    /// Those the system can ask for an administrator in: the others take no drop.
    pub reachable_subfolders: std::sync::Arc<std::collections::HashSet<String>>,
    /// Its entries the user may not rename or remove (others' files in `/tmp`).
    pub undeletable_entries: std::sync::Arc<std::collections::HashSet<String>>,
    pub(crate) subfolder_checks: crate::app::subfolder_checks::SubfolderChecks,
    pub files: std::sync::Arc<Vec<FileEntry>>,
    /// The sizes button is on; `shows_folder_sizes` tells whether they show here.
    pub show_size_histogram: bool,
    /// It turned off on entering a drive costly to measure, until the tab leaves it.
    pub(crate) sizes_paused: bool,
    /// The last folder that could be measured, while the tab is where nothing is.
    pub(crate) sizes_left: Option<String>,
    pub size_calculation: Option<std::sync::Arc<gpui::Task<()>>>,
    pub(crate) folder_sizes: folder_sizes::FolderSizes,
    pub back_stack: Vec<String>,
    pub forward_stack: Vec<String>,
    pub list_scroll: UniformListScrollHandle,
    /// The scale factor the details list was last drawn at, zero before that.
    pub(crate) drawn_scale: std::cell::Cell<f32>,
    /// Whether the selection deletes permanently, with the selection's stamp and the count
    /// of drive changes it was read at.
    pub(crate) permanent_selection: std::cell::Cell<Option<((u64, u64), bool)>>,
    pub list_scroll_h: ScrollHandle,
    pub breadcrumb_scroll: ScrollHandle,
    pub breadcrumb_scroll_path: std::cell::RefCell<String>,
    /// The room and the width of the breadcrumb, when last drawn.
    pub breadcrumb_widths: std::rc::Rc<std::cell::Cell<(f32, f32)>>,
    /// Last position of the scroll-to-top button, kept while it fades out.
    pub scroll_top_anchor: std::rc::Rc<std::cell::Cell<f32>>,
    /// Start time, start offset and target of a breadcrumb glide; no target means its end.
    pub breadcrumb_glide:
        std::rc::Rc<std::cell::Cell<Option<(std::time::Instant, f32, Option<f32>)>>>,
    pub sort_column: SortColumn,
    pub sort_direction: SortDirection,
    /// What a file chooser's request lets the list show; `None` outside a chooser.
    pub(crate) admission: Option<std::sync::Arc<admission::Admission>>,
    pub filter_types: std::collections::HashSet<String>,
    pub filter_name: String,
    /// The name filter is a regular expression rather than a text or a `*` pattern.
    pub filter_name_regex: bool,
    pub filter_original_location: String,
    pub filter_sizes: std::collections::HashSet<SizeCategory>,
    /// Custom size bounds, set instead of `filter_sizes`.
    pub filter_size_range: Option<SizeRange>,
    /// Unix permission bits kept by the Permissions column filter.
    pub filter_permissions: std::collections::HashSet<u32>,
    pub filter_dates: std::collections::HashSet<DateGroup>,
    /// Custom days, set instead of `filter_dates`.
    pub filter_date_range: Option<DateRange>,
    /// Periods of deletion kept in the trash.
    pub filter_deleted: std::collections::HashSet<DateGroup>,
    /// Custom days of deletion, set instead of `filter_deleted`.
    pub filter_deleted_range: Option<DateRange>,
    /// Column filters survive navigating to another folder.
    pub keep_filters: bool,
    pub selected_paths: SelectedPaths,
    pub selection_anchor: Option<String>,
    pub keyboard_cursor: Option<String>,
    /// The cursor left the selection (Ctrl with the arrows): the list outlines it
    /// although it is not selected, until the selection follows it again.
    pub cursor_detached: bool,
    pub view_mode: ViewMode,
    /// The grid shows its pictures as a gallery; the other views keep the choice for it.
    pub gallery: bool,
    pub(crate) gallery_state: tab::gallery::GalleryState,
    pub group_mode: crate::date_groups::GroupMode,
    pub collapsed_groups: std::collections::HashSet<crate::date_groups::GroupKey>,
    pub cached_filtered_files: std::sync::Arc<Vec<FileEntry>>,
    presentation_cache: std::cell::RefCell<Option<std::sync::Arc<presentation::Presentation>>>,
    selection_cache: std::cell::RefCell<Option<std::rc::Rc<SelectionSnapshot>>>,
    position_cache: std::cell::RefCell<Option<std::rc::Rc<positions::Positions>>>,
    filter_flags_cache: std::cell::RefCell<Option<filters::FlagScan>>,
    filter_cache_revision: u64,
    /// The order the last preparation left `files` in. Valid for that vector only:
    /// its Weak keeps the address from another.
    files_sorted: Option<(
        SortColumn,
        SortDirection,
        std::sync::Weak<Vec<oxyde_platform_api::models::FileEntry>>,
    )>,
    calendar_reference: Option<CalendarReference>,
    pub type_col_width: f32,
    pub size_col_width: f32,
    pub date_col_width: f32,
    pub deleted_col_width: f32,
    pub permissions_col_width: f32,
    pub column_type_labels: std::collections::HashSet<String>,
    pub column_size_values: std::collections::HashSet<(u64, bool, bool)>,
    pub column_measurement_key: Option<(u32, crate::i18n::Language, crate::format::DateFormat)>,
    pub load_status: TabLoadStatus,
}

#[derive(Clone)]
pub enum TabLoadStatus {
    Loading,
    Ready,
    Error(Message),
    ArchiveLimit(oxyde_core::models::error::ArchiveLimitFailure),
    ArchiveListing(oxyde_core::models::error::ArchiveListingFailure),
}

impl TabLoadStatus {
    /// Of a folder at `path`: what another computer refuses has nothing to do with this one's
    /// administrators.
    pub(crate) fn at(self, path: &str) -> Self {
        match self {
            Self::Error(Message::PathAccessDenied)
                if crate::platform::platform().is_network_path(std::path::Path::new(path)) =>
            {
                Self::Error(Message::PathAccessDeniedByServer)
            }
            status => status,
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub(crate) struct FileFilters {
    admission: Option<std::sync::Arc<admission::Admission>>,
    filter_types: std::collections::HashSet<String>,
    filter_name: String,
    filter_name_regex: bool,
    /// The text of the search field where it filters the list, in lowercase.
    search_text: String,
    results: crate::app::results::ResultsFilter,
    filter_original_location: String,
    filter_sizes: std::collections::HashSet<SizeCategory>,
    filter_size_range: Option<SizeRange>,
    filter_permissions: std::collections::HashSet<u32>,
    filter_dates: std::collections::HashSet<DateGroup>,
    filter_date_range: Option<DateRange>,
    filter_deleted: std::collections::HashSet<DateGroup>,
    filter_deleted_range: Option<DateRange>,
}
pub(crate) struct CalendarFilterRequest {
    tab_id: String,
    revision: u64,
    reference: CalendarReference,
    files: std::sync::Arc<Vec<FileEntry>>,
    filters: FileFilters,
}
pub(crate) struct CalendarFilterResult {
    tab_id: String,
    revision: u64,
    reference: CalendarReference,
    files: std::sync::Arc<Vec<FileEntry>>,
}
#[derive(Clone)]
pub struct TabStripState {
    pub animation_generation: std::rc::Rc<std::cell::Cell<u64>>,
    pub animation_target: std::rc::Rc<std::cell::Cell<Option<f32>>>,
    pub scroll: ScrollHandle,
    pub overflow: std::rc::Rc<std::cell::Cell<bool>>,
    pub active_id: std::rc::Rc<std::cell::RefCell<String>>,
    pub active_index: std::rc::Rc<std::cell::Cell<usize>>,
    /// Width of each tab, measured at paint: the room a dragged tab opens or leaves.
    pub tab_widths: std::rc::Rc<std::cell::RefCell<Vec<f32>>>,
    /// While something is dragged near an edge of an overflowing strip: how deep the
    /// pointer is in the edge band (negative on the left), and the last scroll step.
    pub drag_scroll: std::rc::Rc<std::cell::Cell<Option<(f32, std::time::Instant)>>>,
    /// When the chain of frames scrolling the strip last ran: a drag back into the band
    /// before its next frame keeps that chain rather than starting a second one.
    pub drag_scroll_frame: std::rc::Rc<std::cell::Cell<Option<std::time::Instant>>>,
}

#[derive(Clone)]
pub struct PaneState {
    pub id: String,
    pub tabs: Vec<TabState>,
    pub active_tab_index: usize,
    pub tab_strip: TabStripState,
}

#[derive(Clone)]
pub enum LayoutAxis {
    Horizontal,
    Vertical,
}

#[derive(Clone)]
pub enum LayoutNode {
    Pane(Box<PaneState>),
    Split {
        id: String,
        axis: LayoutAxis,
        children: Vec<LayoutNode>,
        weights: Vec<f32>,
    },
}

/// Oxyde's own favorite folders, apart from the pinned ones the system shares.
#[derive(Clone, Debug, Default)]
pub struct Favorites {
    /// In the user's order, named after their folder.
    pub items: Vec<QuickAccessItem>,
    /// Those found missing at the last check (deleted, or on an unplugged drive).
    pub missing: std::collections::HashSet<String>,
    pub expanded: bool,
}

/// What one main window shows: its panes and tabs, and its sidebar's unfolded rows.
/// The places the sidebars list are shared by every window (`Places`).
pub struct WorkspaceState {
    pub layout: LayoutNode,
    pub active_pane_id: String,
    pub expanded_paths: std::collections::HashSet<String>,
    pub sidebar_items: Vec<SidebarItem>,
    pub(crate) closed_tabs: closed_tabs::ClosedTabs,
    /// A file chooser's: the places its application leaves out or adds.
    pub(crate) chooser_places: Option<std::sync::Arc<sidebar::ChooserPlaces>>,
}
