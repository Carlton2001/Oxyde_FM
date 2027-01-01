pub(crate) mod tool_geometry;
use crate::scale::rem_pixels;
pub use crate::theme::{OxydeTheme, ThemeContext};
pub use crate::workspace::WorkspaceState;
pub use gpui::prelude::*;
use gpui::*;
pub use oxyde_platform_api::models::FileEntry;

pub(crate) mod filters;
pub(crate) use filters::GridMenuKind;
mod cards;
pub(crate) mod disk_images;
pub(crate) mod drive_format;
mod drive_watchers;
pub(crate) use drive_watchers::AfterMount;
mod group_selection;
mod grouping;
pub(crate) mod layout;
pub(crate) mod navigation;
mod preferences;
pub(crate) mod properties;
pub mod shutdown;
mod sizes;
pub(crate) mod subfolder_checks;
pub(crate) mod trash_settings;
pub(crate) use group_selection::GroupSelection;
mod kept_places;
mod keyboard;
mod keyboard_menu;
mod open_elsewhere;
pub(crate) mod regions;
mod shortcuts_page;
mod sidebar_keys;
mod toasts;
mod type_select;
mod updates;
pub(crate) use updates::{receives_updates, updates_by_hand, UpdateStatus};
mod pinned_order;
mod portable_files;
mod shell_features;
mod shell_pins;
mod shortcut_target;
pub(crate) use pinned_order::{PinnedReorder, PlaceList};
mod favorites;
pub(crate) use favorites::eligible as favorites_eligible;
mod archive_folder;
mod archives;
mod calendar;
mod clipboard;
mod cloud_availability;
pub(crate) use cloud_availability::CloudBadges;
mod created_selection;
pub(crate) mod failed_items;
mod file_operations;
mod file_preparation;
pub(crate) use archives::archive_extension;
pub(crate) mod action_bar;
pub(crate) mod administered;
mod batch_rename;
mod context_menus;
mod drag;
mod new_item;
pub(crate) mod new_link;
mod new_menu;
mod pasted_image;
mod rename;
pub(crate) mod volume_names;
pub(crate) use drag::external::FileDropTargetExt;
#[cfg(target_os = "windows")]
pub(crate) use drag::native::close as close_file_drag;
pub(crate) use drag::outgoing::resolver as outgoing_drag;
pub(crate) use drag::programs::{may_take_files, ProgramDropExt, ProgramRows};
pub(crate) use drag::SECONDARY_DRAG;
mod dialog_windows;
pub(crate) use dialog_windows::close_dialog_windows;
mod context_menu_render;
mod render;
pub(crate) mod viewer;
use toasts::reading_time;
use toasts::Toast;
pub(crate) use toasts::ToastKind;
pub(crate) mod advanced_search;
pub(crate) mod archive_password;
pub(crate) mod archive_protection;
pub(crate) mod duplicate_tab;
pub(crate) mod duplicates;
pub(crate) mod file_chooser;
mod folder_handler;
mod instance;
mod item_pointer;
pub mod main_windows;
pub(crate) mod network;
mod open_many;
pub(crate) mod open_with;
mod own_shell_commands;
pub(crate) mod password_prompt;
mod quit;
pub(crate) mod remote;
pub(crate) mod results;
pub(crate) mod run_program;
pub(crate) mod search;
pub(crate) mod selection;
mod system_menus;
pub(crate) mod theme_window;
mod themes;
pub(crate) mod volume_password;

use crate::components::input::TextInput;
use crate::i18n::{FluentArgs, I18nContext, Message};

actions!(
    oxyde,
    [
        Ouvrir,
        Copier,
        CopierNom,
        CopierChemin,
        Couper,
        Coller,
        Renommer,
        Supprimer,
        ToutSelectionner,
        Annuler,
        Refaire,
        Actualiser
    ]
);

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SettingsDataAction {
    ClearCache,
    ResetPreferences,
}

pub(crate) struct SettingsDataConfirmation {
    pub action: SettingsDataAction,
    pub focus: FocusHandle,
    pub confirm_focus: FocusHandle,
}

#[derive(Debug, PartialEq, Clone)]
pub enum DragTarget {
    SidebarV {
        viewport_h: f32,
        content_h: f32,
        track_id: String,
    },
    SidebarH {
        viewport_w: f32,
        content_w: f32,
        track_id: String,
    },
    SidebarResize,
    FileListV {
        pane_id: String,
        viewport_h: f32,
        content_h: f32,
        track_id: String,
    },
    FileListH {
        pane_id: String,
        viewport_w: f32,
        content_w: f32,
        track_id: String,
    },
    BreadcrumbV {
        viewport_h: f32,
        content_h: f32,
        track_id: String,
    },
    ContextMenuV {
        menu_idx: usize,
        viewport_h: f32,
        content_h: f32,
        track_id: String,
    },
    /// The thumb of the folders a search's filter bar shows.
    ResultFoldersV {
        pane_id: String,
        viewport_h: f32,
        content_h: f32,
        track_id: String,
    },
    /// The thumbs of a duplicates tab's groups.
    DuplicatesV {
        pane_id: String,
        viewport_h: f32,
        content_h: f32,
        track_id: String,
    },
    DuplicatesH {
        pane_id: String,
        viewport_w: f32,
        content_w: f32,
        track_id: String,
    },
    /// The separator between a duplicates tab's groups and the copies below.
    DuplicatesResize {
        pane_id: String,
    },
    PaneResize {
        split_id: String,
        child_idx: usize,
        initial_weights: Vec<f32>,
    },
    SelectionRectangle {
        pane_id: String,
        start_pos: Point<Pixels>,
        current_pos: Point<Pixels>,
        modifiers: Modifiers,
        /// Empty unless the rectangle adds to it: shared, never copied while it moves.
        initial_selection: std::sync::Arc<std::collections::HashSet<String>>,
        /// The indices the rectangle covered when the selection was last set, `None`
        /// before.
        covered: Option<std::sync::Arc<[usize]>>,
    },
}

#[derive(Clone)]
pub(crate) enum ContextMenuContent {
    Items(Vec<crate::components::dropdown::DropdownItem>),
    NativeItems {
        path: Vec<String>,
        is_background: bool,
        items: Vec<oxyde_platform_api::models::WinMenuItem>,
        /// The Windows menu the entries come from, which runs their commands.
        session: u64,
        level: context_menus::NativeMenuLevel,
    },
    /// The filter panel of a details column.
    ColumnFilter(Box<filters::ColumnFilterPanel>),
    /// Sort by or Filter by of the grid view, rebuilt from the tab while it stays open.
    Grid(filters::GridMenu),
    /// The grid's three card sizes on one line, for the pane with this identifier.
    GridSize(String),
}

impl ContextMenuContent {
    /// The rows of a menu of Oxyde's own entries.
    pub(crate) fn items(&self) -> Option<&[crate::components::dropdown::DropdownItem]> {
        match self {
            Self::Items(items) => Some(items),
            Self::Grid(menu) => Some(&menu.items),
            _ => None,
        }
    }
}

#[derive(Clone)]
pub struct ContextMenuInstance {
    pub(crate) native_bounds: Option<Bounds<Pixels>>,
    pub position: Point<Pixels>,
    pub(crate) content: ContextMenuContent,
    pub scroll_handle: UniformListScrollHandle,
    pub width: Pixels,
    /// If true, the menu opens to the LEFT of its anchor (use Anchor::TopRight).
    pub open_left: bool,
    /// Opens above `position` instead of below it.
    pub open_up: bool,
    pub hovered_item: Option<usize>,
    /// Request token for an in-flight native submenu; stale replies are discarded.
    pub native_request_id: Option<u64>,
    /// The keyboard acts on this menu's target, so its entries show their shortcuts:
    /// the file list's items and folder, a text field. Submenus follow their parent.
    pub shortcuts: bool,
}

#[derive(Clone)]
enum PendingTarget {
    Folder(String),
    /// The folder of each path: what leaves the trash goes back to its own.
    Folders(std::collections::HashMap<String, String>),
}

#[derive(Clone)]
pub(crate) struct PendingFileOperation {
    pub(crate) paths: Vec<String>,
    target: PendingTarget,
    pub(crate) is_move: bool,
    pub(crate) conflicts: Vec<oxyde_platform_api::models::ConflictEntry>,
    pub(crate) dialog: crate::components::conflict_dialog::ConflictDialogState,
    runtime: tokio::runtime::Handle,
    /// Removed with the pending operation unless the operation takes it over.
    staging: Option<std::rc::Rc<crate::platform::DropStaging>>,
    /// The main window it was asked in (`reporting_window`).
    window: Option<WindowId>,
    /// Tells it from the others, once it waits for an answer.
    id: u64,
    /// Shown long after the user asked for the operation, or after other conflicts.
    opens_by_itself: bool,
}

#[derive(Clone)]
pub struct FileDragData {
    pub paths: std::rc::Rc<Vec<String>>,
    pub source_pane_id: String,
    /// Set when the drag starts: the active tab may change before the pointer leaves the window.
    pub from_trash: bool,
}

pub struct FileDragPreview {
    pub paths: Vec<String>,
    single_is_dir: bool,
    /// Whether links can be made of all of them, found at the first frame.
    linkable: std::cell::OnceCell<bool>,
    pub cursor_offset: Point<Pixels>,
    pub app_handle: Entity<OxydeApp>,
    _subscription: Subscription,
    #[cfg(test)]
    rendered_copy_mode: Option<bool>,
}

pub struct OxydeApp {
    pub state: WorkspaceState,
    /// The places every window's sidebar lists.
    pub places: crate::workspace::Places,
    pub(crate) viewers: std::collections::HashMap<String, Entity<viewer::Viewer>>,
    /// Deletions running, by operation: a Viewer opened meanwhile keeps their files closed.
    pub(super) viewer_deletions: std::collections::HashMap<String, Vec<std::path::PathBuf>>,
    pub handle: Option<Entity<Self>>,
    pub(crate) next_file_request: u64,
    pub(crate) next_native_menu_request: u64,
    /// The Windows menu's entries the user pinned to Oxyde's own.
    shell_pins: shell_pins::ShellPins,
    /// Menus were open at the last render: their closing lets the Windows menu go.
    pub(crate) menus_were_open: bool,
    /// The window's actions bar, listed for its active pane before each frame.
    pub(crate) action_bar: action_bar::ActionBar,
    cloud_badges: std::sync::Arc<cloud_availability::CloudBadges>,
    next_cloud_change: u64,
    pub(crate) pending_file_requests: std::collections::HashMap<String, u64>,
    /// Set when a tab's listing is superseded, so an archive listing gives up.
    pub(crate) listing_cancels:
        std::collections::HashMap<String, std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pending_preparations: std::collections::HashMap<String, (u64, Task<()>)>,
    next_preparation: u64,
    pub folder_has_subdirs: std::sync::Arc<std::collections::HashMap<String, bool>>,
    pub(crate) pending_sidebar_requests: std::collections::HashMap<String, u64>,
    pub(crate) sidebar_reading: navigation::sidebar_nodes::SidebarReading,
    pub history: std::sync::Arc<oxyde_fs::models::HistoryManager>,
    pub(crate) history_operation_in_progress: bool,
    pub focus_handle: FocusHandle,
    pub(crate) sidebar_scroll: UniformListScrollHandle,
    pub(crate) sidebar_scroll_h: ScrollHandle,
    pub(crate) sidebar_rail_scroll: ScrollHandle,
    pub(crate) breadcrumb_scroll: UniformListScrollHandle,
    pub drag_target: Option<DragTarget>,
    item_press: Option<item_pointer::ItemPress>,
    item_selection_drag: bool,
    /// List scroll at the last rectangle update, to keep its start on the content.
    selection_scroll_y: Option<f32>,
    /// Time of the last rectangle autoscroll step.
    selection_autoscroll_at: Option<std::time::Instant>,
    /// Redraws while the rectangle autoscrolls under a still pointer.
    selection_autoscroll_task: Option<Task<()>>,
    type_select: type_select::TypeSelect,
    pub(crate) suppress_item_selection_click: bool,
    pub drop_target_idx: Option<usize>,
    pub drop_target_pane: Option<String>,
    pub highlight_right_zone: bool,
    pub highlight_left_zone: bool,
    pub highlight_top_zone: bool,
    pub highlight_bottom_zone: bool,
    pub highlight_split_pane: Option<String>,
    /// Last pane offered a split highlight during the current tab drag, kept so the highlight can fade out.
    pub(crate) split_highlight_last: Option<String>,
    /// Pane whose vertical scrollbar zone is under the pointer.
    pub(crate) scroll_zone_hover: Option<String>,
    /// Pane and path of the grid card under the pointer, which shows its whole name.
    pub(crate) hovered_card: Option<(String, String)>,
    /// Touchpad scrolling with Ctrl held, added up until it changes the grid's size.
    pub(crate) grid_wheel: f32,
    pub grab_offset: f32,
    pub sidebar_width: f32,
    pub(crate) sidebar_collapsed: bool,
    /// Radii of the main window's corners, for what reaches them.
    pub(crate) window_corners: Corners<Pixels>,
    pub sidebar_content_width: f32,
    /// The sidebar width that fits its widest row, in display pixels.
    pub sidebar_fit_width: f32,
    pub sidebar_selected_path: Option<String>,
    pub(crate) sidebar_follow_path: Option<String>,
    pub(crate) sidebar_follow_task: Option<Task<()>>,
    pub(crate) sidebar_glide: crate::components::sidebar::glide::Glide,
    /// « Expand all » walks in flight, by root folder, so collapsing stops them.
    pub(crate) sidebar_bulk_expands:
        std::collections::HashMap<String, std::sync::Arc<std::sync::atomic::AtomicBool>>,
    pub list_height: f32,
    pub list_width: f32,
    pub split_sizes: std::collections::HashMap<String, f32>,
    pub pane_sizes: std::collections::HashMap<String, Size<f32>>,
    pub list_bounds: std::collections::HashMap<String, Bounds<f32>>,
    pub scrollbar_origins: std::collections::HashMap<String, Point<f32>>,
    pub breadcrumb_menu: Option<(String, String, usize, Vec<FileEntry>)>, // (pane_id, path, index, dirs)
    /// The chevron whose folder is being listed, before its menu opens.
    pub(crate) breadcrumb_menu_request: Option<(String, String, usize)>,
    pub context_menus: Vec<ContextMenuInstance>,
    new_menu_catalog: new_menu::Catalog,
    /// Control that opened the current root menu, identified with that menu's scroll state.
    pub(crate) context_menu_owner: Option<(SharedString, UniformListScrollHandle)>,
    /// Owner whose menu the native outside click just dismissed, before the click reaches it.
    pub(crate) dismissed_menu_owner: Option<(SharedString, std::time::Instant)>,
    pub(crate) context_anchor_points: std::collections::HashMap<String, Point<Pixels>>,
    pub submenu_timer: Option<Task<()>>,
    pub submenu_close_timer: Option<Task<()>>,
    pub dragging_tab: Option<(String, usize)>,
    /// The main window a tab dragged out of its own is over, which the pointer is passed on to.
    pub(crate) tab_drag_over: Option<AnyWindowHandle>,
    pub file_ops: std::sync::Arc<oxyde_fs::systems::file_ops::FileOperationManager>,
    updates: std::sync::Arc<dyn crate::services::Updates>,
    shutdown_trace: std::sync::Arc<dyn crate::services::ShutdownTrace>,
    pub watcher_changes: drive_watchers::WatcherChanges,
    pub(super) watcher_pending_listings: std::collections::HashSet<String>,
    pub _path_watchers: std::collections::HashMap<String, drive_watchers::DirectoryWatcher>,
    pub(super) pending_watchers: std::collections::HashMap<String, (u64, bool, bool)>,
    pub(super) starting_watchers: drive_watchers::StartingWatchers,
    /// When to try again to watch the folders that refused it.
    pub(super) failed_watchers: std::collections::HashMap<String, std::time::Instant>,
    /// Folders to list again once watched again (`drive_watchers/renewal.rs`).
    pub(super) watchers_to_relist: std::collections::HashSet<String>,
    /// Watched folders removed or renamed, until watched again.
    pub(super) gone_folders: std::collections::HashSet<String>,
    pub(super) next_watcher_request: u64,
    pub(super) drive_metadata_ready: bool,
    pub(super) drive_refresh_epoch: u64,
    pub _watcher_task: Option<Task<()>>,
    #[cfg(not(target_os = "windows"))]
    _clipboard_subscription: Option<Subscription>,
    pub(super) shell_features_task: Option<Task<()>>,
    calendar_task: Option<Task<()>>,
    pub(super) quick_access_request: u64,
    pub(crate) has_cloud_roots: bool,
    /// Whether other applications open folders with Oxyde; None until read, or when the
    /// system offers no such choice.
    pub(crate) opens_folders: Option<bool>,
    pub(super) changing_folder_handler: bool,
    /// Whether applications choose their files with Oxyde through the desktop portal;
    /// None until read, or without a portal.
    pub(crate) chooses_files: Option<bool>,
    pub(super) changing_file_chooser: bool,
    /// Counts the changes of the folder handler and file chooser settings: a reading
    /// begun before one is stale.
    pub(super) system_setting_revision: u64,
    /// Folder watching and listings started, which a file chooser alone does not need.
    browsing: bool,
    pub _drive_refresh_task: Option<Task<()>>,
    pub(super) drive_details_task: Option<Task<()>>,
    /// The epoch of the details being read, and whether they were asked for again since.
    pub(super) drive_details_reading: Option<(u64, bool)>,
    pub(crate) ejecting_drive: bool,
    /// A network drive is being mapped, which releases nothing.
    pub(crate) mapping_drive: bool,
    /// UDisks2 object being mounted from the sidebar.
    pub(crate) mounting_volume: Option<String>,
    pub(crate) mounted_disk_images: Vec<crate::platform::MountedDiskImage>,
    /// Disk images whose readability is being checked before they open.
    pub(super) probing_disk_images: std::collections::HashSet<String>,
    pub(super) disk_image_refresh_task: Option<Task<()>>,
    pub(crate) shift_delete: bool,
    pub(crate) trash_delete_policy: trash_settings::DeletePolicy,
    /// Mounts that refuse writes, from the last drive survey.
    pub(super) write_protection: crate::platform::WriteProtection,
    pub(super) trash_delete_check_pending: bool,
    deletions_checked: duplicate_tab::CheckedDeletions,
    /// Deletions started from a duplicates tab, by operation, for their Retry.
    copies_to_keep: std::collections::HashMap<String, duplicate_tab::CopiesToKeep>,
    pub(crate) pending_trash_delete: Option<trash_settings::PendingDelete>,
    pub(crate) trash_settings: Option<trash_settings::TrashSettings>,
    dialog_windows_open: std::collections::HashSet<dialog_windows::DialogSlot>,
    pub(crate) network_dialog: Option<network::NetworkDialog>,
    pub(crate) remote_login: Option<remote::RemoteLogin>,
    pub(crate) archive_password: Option<archive_password::ArchivePasswordPrompt>,
    pub(crate) volume_password: Option<volume_password::VolumePasswordPrompt>,
    /// Drives whose unlock window, Windows' own, is open.
    unlocking_drives: std::collections::HashSet<String>,
    /// Clipboard writes and reads run one after the other, in the order they were asked.
    pub(crate) clipboard_gate: std::sync::Arc<clipboard::Gate>,
    /// Password requests that came while a prompt was open: asked once it is closed.
    pub(crate) archive_password_queue: Vec<archive_password::QueuedAsk>,
    pub(crate) open_with: Option<open_with::OpenWithPrompt>,
    /// Servers and network lists connected this session, listed by URI.
    pub(super) browsable_remotes: std::collections::HashSet<String>,
    /// Files of a phone being copied to be opened.
    portable_openings: std::collections::HashSet<String>,
    /// Connections in progress by tab.
    pub(super) remote_connections: std::collections::HashMap<String, remote::Connection>,
    pub(crate) network_dialog_revision: u64,
    pub(crate) network_force_confirmation: Option<network::NetworkForceConfirmation>,
    pub(crate) quit_confirmation: Option<quit::QuitConfirmation>,
    pub(crate) open_many: Option<open_many::OpenManyConfirmation>,
    pub(crate) run_program: Option<run_program::RunProgramPrompt>,
    /// Files that proved to be no program: their menus offer no run.
    run_program_refused: std::collections::HashSet<run_program::MenuFile>,
    /// Oxyde's Format window for a removable volume (Windows).
    pub(crate) format_prompt: Option<drive_format::FormatPrompt>,
    pub(crate) format_prompt_revision: u64,
    pub(crate) network_force_focus_pending: bool,
    pub(crate) network_focus_restore: bool,
    pub _subscriptions: Vec<Subscription>,
    /// A save of the session the windows' moves wait for.
    pub(crate) window_geometry_save_task: Option<Task<()>>,
    pub(crate) window_placement: Option<oxyde_config::models::config::WindowPlacement>,
    /// The saved windows past the first, opened with it, and the one active last.
    pending_windows: Vec<main_windows::WindowFields>,
    pending_active: usize,
    /// Every main window closes to quit: the session keeps them.
    session_final: bool,
    /// The browsing windows closed last, each soon after the one before, as the desktop's
    /// Quit closes them one by one (`main_windows::session`).
    closing_windows: main_windows::session::ClosingWindows,
    /// Those closed with the last browsing window, saved before it while it has none.
    closed_with_last: Vec<main_windows::session::SavedWindow>,
    /// Effective drag operation: true = copy, false = move.
    /// Derived from `drag_modifier_copy` (if Some) or `drag_target_default_copy` otherwise,
    /// and always a copy from a read-only location.
    pub drag_copy_mode: bool,
    pub(crate) drag_new_tab: bool,
    pub(crate) file_drag_origin: Option<(String, String)>,
    external_drop: drag::external::ExternalDropState,
    /// What the drag in progress does over the files of the lists.
    program_drop: drag::programs::ProgramDrop,
    #[cfg(target_os = "windows")]
    file_drag_session: Option<drag::native::Outgoing>,
    /// Alive while the files of a drag to another application are written.
    #[cfg(target_os = "windows")]
    drag_writing: std::rc::Weak<()>,
    /// The tab being dragged, as its ghost shows it, with where the pointer holds it.
    #[cfg(target_os = "windows")]
    pub(crate) tab_drag_ghost: Option<(crate::components::tabs::TabDragPreview, Point<Pixels>)>,
    /// What releasing the dragged tab would do, while the pointer is outside its window.
    #[cfg(target_os = "windows")]
    pub(crate) tab_drag_action: Option<main_windows::OutsideTabDrop>,
    /// Modifier override: Some(true) = Ctrl (always copy), Some(false) = Shift (always move),
    /// None = auto (determined by whether source and target are on different drives).
    pub drag_modifier_copy: Option<bool>,
    /// Ctrl and Shift are held: a drop makes links.
    pub(crate) drag_modifier_link: bool,
    /// Drive-based default for the currently hovered drop target:
    /// true if source and target are on different drives → default to copy.
    pub drag_target_default_copy: bool,
    /// The dragged items come from a read-only location: dropping them copies, even with Shift.
    pub(crate) drag_source_read_only: bool,
    /// The hovered drop target refuses writes (read-only volume or archive): the ghost says so.
    pub(crate) drag_target_refused: bool,
    pub(crate) drag_tab_switch: Option<drag::DragTabSwitch>,
    /// The tree folder waiting for a drag to rest on it long enough to expand.
    pub(crate) drag_tree_expand: Option<drag::DragTreeExpand>,
    /// The last press was made with the secondary button.
    pub(crate) secondary_press: bool,
    /// The press being dispatched landed on an item's icon or name, which drag it.
    item_label_press: bool,
    /// The file drag in progress started with the secondary button: its drop asks.
    pub(crate) drag_secondary: bool,
    /// Where a button was last released, where a drop menu opens.
    pub(crate) last_release: Point<Pixels>,

    pub editing_path: Option<String>,
    /// Whether the item being renamed is a folder, whose name has no extension.
    pub(crate) editing_is_dir: bool,
    pub editing_text: String,
    pub editing_view: Option<Entity<TextInput>>,
    pub inline_rename: bool,
    created_item_rename: Option<(String, String, bool)>,
    /// The volume the rename dialog names instead of a file, only in Oxyde.
    pub(crate) volume_rename: Option<volume_names::VolumeRename>,
    pub(crate) trash_busy: bool,
    /// The whole Trash empties from its Properties, which may close and reopen meanwhile.
    trash_emptying: bool,
    pub(crate) clipboard_has_files: bool,
    /// An image Paste can write as a file.
    pub(crate) clipboard_has_image: bool,
    /// The clipboard's types could not be told when last looked at (Linux).
    pub(crate) clipboard_unknown: bool,
    pub breadcrumb_editing: bool,
    /// The rail's menu of pinned or favorite folders that is open.
    pub(crate) pinned_rail_open: Option<PlaceList>,
    /// That menu was opened by resting the pointer on its button: the click
    /// that usually follows keeps it open instead of closing it.
    pub(crate) pinned_rail_by_hover: bool,
    /// That click kept the menu: the dismissal the compositor sends for it must not close it.
    pub(crate) pinned_rail_kept: bool,
    /// Pressed pinned or favorite folder and press position, until it moves or is released.
    pub(crate) pinned_press: Option<(PlaceList, String, Point<Pixels>)>,
    /// A check of the favorites' presence runs off the UI thread.
    pub(crate) favorites_checking: bool,
    pub(crate) pinned_reorder: Option<PinnedReorder>,
    pub breadcrumb_text: String,
    pub breadcrumb_pane_id: Option<String>,
    pub breadcrumb_shake_id: u64,
    pub breadcrumb_invalid: bool,
    breadcrumb_validation_revision: u64,
    breadcrumb_validation_task: Option<Task<()>>,
    rename_click_candidate: Option<(String, std::time::Instant)>,
    rename_pending: bool,
    rename_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    rename_generation: u64,
    /// The questions waiting for an administrator's agreement: the first is shown.
    pub(crate) administrator_prompts: std::collections::VecDeque<administered::AdministratorPrompt>,
    rename_consent: administered::RenameConsent,
    created_as_administrator: Option<administered::NamingAgreement>,
    pub(crate) pending_file_operations: std::collections::VecDeque<PendingFileOperation>,
    /// The first is shown, the others are those of other operations.
    pub(crate) failed_items: std::collections::VecDeque<failed_items::FailedItemPrompt>,
    /// Staging folders of dropped streamed files, kept until their copy ends.
    drop_stagings: std::collections::HashMap<String, std::rc::Rc<crate::platform::DropStaging>>,
    /// Folders being created in archives, by operation: the tab that renames each and its parent.
    archive_folders: std::collections::HashMap<String, (String, String)>,
    file_operation_notice: Option<(Message, String)>,
    /// The main window the notice shown comes from (`reporting_window`).
    notice_window: Option<WindowId>,
    /// What the notice shown offers to do again.
    notice_retry: Option<file_operations::Retry>,
    /// Failure notices reported while another is shown, with their retries and the
    /// window each comes from.
    queued_notices: std::collections::VecDeque<(
        (Message, String),
        Option<file_operations::Retry>,
        Option<WindowId>,
    )>,
    toasts: Vec<Toast>,
    next_toast_id: u64,
    pub(crate) update_status: UpdateStatus,
    /// The main windows; see `main_windows`.
    main_windows: Vec<main_windows::MainWindow>,
    presence: main_windows::presence::Presence,
    /// The main window whose fields `OxydeApp` holds, None before the first opens.
    current_window: Option<WindowId>,
    last_active_window: Option<WindowId>,
    /// The main window what is reported now comes from, set while an operation's
    /// outcome is handled (`reporting_from`); else the current one.
    reporting: Option<WindowId>,
    /// The main window each watched operation started in, where its progress shows.
    operation_windows: std::collections::HashMap<String, Option<WindowId>>,
    /// The tabs that select what queued operations create once they end.
    created_selections: created_selection::CreatedSelections,
    /// The fields of no window (the session's, before a browsing window shows them or
    /// after the last one closed) while a file chooser's window has its own on.
    windowless: Option<main_windows::WindowFields>,
    /// The current window's file chooser, when it is one (`WindowFields::chooser`).
    pub(crate) chooser: Option<Box<file_chooser::ChooserMode>>,
    /// The sidebar's and the settings' keyboard, which F6 and Tab reach.
    pub(crate) regions: regions::RegionFocus,
    pub operations_panel_view: Option<Entity<crate::components::operations::OperationsPanelView>>,
    pub(crate) archive_creation: Option<(Vec<std::path::PathBuf>, String)>,
    pub(crate) archive_protection: Option<archive_protection::ArchiveProtection>,
    pub(crate) rename_error: Option<Message>,
    pub(crate) rename_shake_id: u64,

    // ── Settings ─────────────────────────────────────────────────────────────
    pub show_hidden: bool,
    pub show_system: bool,
    pub show_media_previews: bool,
    pub show_grid_thumbnails: bool,
    pub(crate) tools_button_bounds: Option<Bounds<Pixels>>,
    pub(crate) archive_format_bounds: Option<Bounds<Pixels>>,
    pub(crate) settings_picker: Option<crate::components::settings::SettingsPicker>,
    pub(crate) settings_confirmation: Option<SettingsDataConfirmation>,
    pub(crate) theme_selection: crate::theme::ThemeSelection,
    /// A theme being edited is drawn instead of the one chosen.
    pub(crate) theme_previewed: bool,
    pub(crate) language: crate::i18n::Language,
    pub(crate) settings_error: Option<Message>,
    /// Quick previewers found installed, suggested for Space once its row unfolds.
    pub(crate) installed_viewer_applications: Vec<String>,
    /// Restarts the shake of the settings' application field for each path refused.
    pub(crate) viewer_application_shake: u64,
    pub(crate) clearing_cache: bool,
    config: oxyde_config::models::AppConfig,
    config_path: Option<std::path::PathBuf>,
    preferences_load_failed: bool,
    /// Opened on given locations: the saved tabs stay as they are for the next launch.
    keeps_saved_workspace: bool,
    preferences_save_generation: u64,
    preferences_save_task: Option<Task<()>>,
}

impl OxydeApp {
    pub fn new(
        config: oxyde_config::models::AppConfig,
        config_path: Option<std::path::PathBuf>,
        load_failed: bool,
        services: crate::services::Services,
        cx: &mut Context<Self>,
    ) -> Self {
        oxyde_archive::commands::io::set_folder_size_turbo(config.default_turbo_mode);
        tool_geometry::set_owner(cx.weak_entity(), cx);
        let (mut restored, pending_active) = main_windows::session::restore(&config);
        let first = restored.remove(0);
        let mut places = crate::workspace::Places::default();
        places.favorites.items = config
            .favorites
            .iter()
            .map(|path| favorites::item(path))
            .collect();
        places.favorites.expanded = !config.favorites_collapsed;
        places.pinned_expanded = !config.pinned_collapsed;
        // The other windows open after the first, on their own fields.
        let pending_windows = restored
            .into_iter()
            .map(|window| {
                let mut state = window.state;
                state.refresh_sidebar(&places);
                main_windows::WindowFields::new(
                    state,
                    window.sidebar_width,
                    window.sidebar_collapsed,
                    window.placement,
                    cx,
                )
            })
            .collect();
        let mut state = first.state;
        state.refresh_sidebar(&places);
        let main_windows::WindowFields {
            state,
            focus_handle,
            sidebar_scroll,
            sidebar_scroll_h,
            sidebar_rail_scroll,
            breadcrumb_scroll,
            drag_target,
            item_press,
            item_selection_drag,
            selection_scroll_y,
            selection_autoscroll_at,
            selection_autoscroll_task,
            type_select,
            suppress_item_selection_click,
            sidebar_width,
            sidebar_collapsed,
            window_corners,
            sidebar_content_width,
            sidebar_fit_width,
            sidebar_selected_path,
            sidebar_follow_path,
            sidebar_follow_task,
            sidebar_glide,
            list_height,
            list_width,
            breadcrumb_menu,
            breadcrumb_menu_request,
            context_menus,
            context_menu_owner,
            dismissed_menu_owner,
            context_anchor_points,
            submenu_timer,
            submenu_close_timer,
            menus_were_open,
            action_bar,
            last_release,
            editing_path,
            editing_is_dir,
            editing_text,
            editing_view,
            inline_rename,
            rename_consent,
            rename_pending,
            rename_cancel,
            rename_generation,
            created_as_administrator,
            archive_creation,
            archive_protection,
            created_item_rename,
            volume_rename,
            rename_click_candidate,
            rename_error,
            rename_shake_id,
            breadcrumb_editing,
            breadcrumb_text,
            breadcrumb_pane_id,
            breadcrumb_shake_id,
            breadcrumb_invalid,
            breadcrumb_validation_revision,
            breadcrumb_validation_task,
            pinned_rail_open,
            pinned_rail_by_hover,
            pinned_rail_kept,
            pinned_press,
            pinned_reorder,
            tools_button_bounds,
            archive_format_bounds,
            settings_picker,
            window_placement,
            chooser,
            regions,
        } = main_windows::WindowFields::new(
            state,
            first.sidebar_width,
            first.sidebar_collapsed,
            first.placement,
            cx,
        );
        Self {
            places,
            state,
            focus_handle,
            sidebar_scroll,
            sidebar_scroll_h,
            sidebar_rail_scroll,
            breadcrumb_scroll,
            drag_target,
            item_press,
            item_selection_drag,
            selection_scroll_y,
            selection_autoscroll_at,
            selection_autoscroll_task,
            type_select,
            suppress_item_selection_click,
            sidebar_width,
            sidebar_collapsed,
            window_corners,
            sidebar_content_width,
            sidebar_fit_width,
            sidebar_selected_path,
            sidebar_follow_path,
            sidebar_follow_task,
            sidebar_glide,
            list_height,
            list_width,
            breadcrumb_menu,
            breadcrumb_menu_request,
            context_menus,
            context_menu_owner,
            dismissed_menu_owner,
            context_anchor_points,
            submenu_timer,
            submenu_close_timer,
            menus_were_open,
            action_bar,
            last_release,
            editing_path,
            editing_is_dir,
            editing_text,
            editing_view,
            inline_rename,
            rename_consent,
            rename_pending,
            rename_cancel,
            rename_generation,
            created_as_administrator,
            archive_creation,
            archive_protection,
            created_item_rename,
            volume_rename,
            rename_click_candidate,
            rename_error,
            rename_shake_id,
            breadcrumb_editing,
            breadcrumb_text,
            breadcrumb_pane_id,
            breadcrumb_shake_id,
            breadcrumb_invalid,
            breadcrumb_validation_revision,
            breadcrumb_validation_task,
            pinned_rail_open,
            pinned_rail_by_hover,
            pinned_rail_kept,
            pinned_press,
            pinned_reorder,
            tools_button_bounds,
            archive_format_bounds,
            settings_picker,
            window_placement,
            chooser,
            regions,
            window_geometry_save_task: None,
            pending_windows,
            pending_active,
            viewers: Default::default(),
            viewer_deletions: Default::default(),
            handle: None,
            next_file_request: 0,
            next_native_menu_request: 0,
            shell_pins: Default::default(),
            cloud_badges: Default::default(),
            next_cloud_change: 0,
            pending_file_requests: std::collections::HashMap::new(),
            listing_cancels: Default::default(),
            folder_has_subdirs: Default::default(),
            pending_preparations: Default::default(),
            next_preparation: 0,
            pending_sidebar_requests: std::collections::HashMap::new(),
            sidebar_reading: Default::default(),
            history: std::sync::Arc::new(oxyde_fs::models::HistoryManager::new()),
            history_operation_in_progress: false,
            drop_target_idx: None,
            drop_target_pane: None,
            highlight_right_zone: false,
            highlight_left_zone: false,
            highlight_top_zone: false,
            highlight_bottom_zone: false,
            highlight_split_pane: None,
            split_highlight_last: None,
            scroll_zone_hover: None,
            hovered_card: None,
            grid_wheel: 0.0,
            grab_offset: 0.0,
            sidebar_bulk_expands: std::collections::HashMap::new(),
            split_sizes: std::collections::HashMap::new(),
            pane_sizes: std::collections::HashMap::new(),
            list_bounds: std::collections::HashMap::new(),
            scrollbar_origins: std::collections::HashMap::new(),
            new_menu_catalog: Default::default(),
            dragging_tab: None,
            tab_drag_over: None,
            file_ops: services.file_ops,
            updates: services.updates,
            shutdown_trace: services.shutdown,
            watcher_changes: std::sync::Arc::new(std::sync::Mutex::new(
                std::collections::HashMap::new(),
            )),
            watcher_pending_listings: Default::default(),
            _path_watchers: std::collections::HashMap::new(),
            pending_watchers: std::collections::HashMap::new(),
            starting_watchers: Default::default(),
            failed_watchers: std::collections::HashMap::new(),
            watchers_to_relist: Default::default(),
            gone_folders: Default::default(),
            next_watcher_request: 0,
            drive_metadata_ready: false,
            drive_refresh_epoch: 0,
            _watcher_task: None,
            #[cfg(not(target_os = "windows"))]
            _clipboard_subscription: None,
            shell_features_task: None,
            calendar_task: None,
            quick_access_request: 0,
            has_cloud_roots: false,
            opens_folders: None,
            changing_folder_handler: false,
            chooses_files: None,
            changing_file_chooser: false,
            system_setting_revision: 0,
            browsing: false,
            _drive_refresh_task: None,
            drive_details_task: None,
            drive_details_reading: None,
            ejecting_drive: false,
            mapping_drive: false,
            mounting_volume: None,
            mounted_disk_images: Vec::new(),
            probing_disk_images: std::collections::HashSet::new(),
            disk_image_refresh_task: None,
            network_dialog: None,
            remote_login: None,
            archive_password: None,
            volume_password: None,
            unlocking_drives: Default::default(),
            clipboard_gate: Default::default(),
            archive_password_queue: Vec::new(),
            open_with: None,
            browsable_remotes: std::collections::HashSet::new(),
            portable_openings: Default::default(),
            remote_connections: std::collections::HashMap::new(),
            trash_settings: None,
            dialog_windows_open: Default::default(),
            pending_trash_delete: None,
            shift_delete: false,
            trash_delete_policy: Default::default(),
            write_protection: Default::default(),
            trash_delete_check_pending: false,
            deletions_checked: Default::default(),
            copies_to_keep: Default::default(),
            network_dialog_revision: 0,
            network_force_confirmation: None,
            open_many: None,
            run_program: None,
            run_program_refused: Default::default(),
            format_prompt: None,
            format_prompt_revision: 0,
            quit_confirmation: None,
            network_force_focus_pending: false,
            network_focus_restore: false,
            _subscriptions: vec![cx.on_app_quit(|this, cx| {
                // Before the saves below: a folder another launch hands over from now
                // on would never be shown.
                crate::platform::platform().release_instance();
                this.flush_window_geometry(cx);
                let trace = this.shutdown_trace.clone();
                trace.requested("GPUI quit hook");
                // Undo history is session-only, so its replacement backups must
                // not outlive a normal application shutdown. Keep the last
                // history owner with the physical cleanup, away from the UI.
                let cleanup = shutdown::begin_history_cleanup(this.history.clone(), trace.clone());
                let save = this.final_preferences_write();
                async move {
                    if let Some(save) = save {
                        trace.stage("waiting for preference saves");
                        save.await;
                    }
                    cleanup.await;
                    trace.stage("GPUI quit hook completed");
                }
            })],
            drag_copy_mode: false,
            drag_new_tab: false,
            file_drag_origin: None,
            external_drop: Default::default(),
            program_drop: Default::default(),
            #[cfg(target_os = "windows")]
            file_drag_session: None,
            #[cfg(target_os = "windows")]
            drag_writing: Default::default(),
            #[cfg(target_os = "windows")]
            tab_drag_ghost: None,
            #[cfg(target_os = "windows")]
            tab_drag_action: None,
            drag_modifier_copy: None,
            drag_modifier_link: false,
            drag_target_default_copy: false,
            drag_source_read_only: false,
            drag_target_refused: false,
            drag_tab_switch: None,
            drag_tree_expand: None,
            secondary_press: false,
            item_label_press: false,
            drag_secondary: false,
            trash_busy: false,
            trash_emptying: false,
            clipboard_has_files: false,
            clipboard_has_image: false,
            clipboard_unknown: cfg!(not(target_os = "windows")),
            favorites_checking: false,
            administrator_prompts: std::collections::VecDeque::new(),
            pending_file_operations: std::collections::VecDeque::new(),
            failed_items: std::collections::VecDeque::new(),
            drop_stagings: Default::default(),
            archive_folders: Default::default(),
            file_operation_notice: None,
            notice_window: None,
            notice_retry: None,
            queued_notices: std::collections::VecDeque::new(),
            toasts: Vec::new(),
            next_toast_id: 0,
            update_status: UpdateStatus::Idle,
            main_windows: Vec::new(),
            presence: main_windows::presence::Presence::new(),
            current_window: None,
            last_active_window: None,
            reporting: None,
            operation_windows: Default::default(),
            created_selections: Default::default(),
            windowless: None,
            operations_panel_view: None,
            show_hidden: config.show_hidden,
            show_system: config.show_system,
            show_media_previews: config.show_previews,
            show_grid_thumbnails: config.show_grid_thumbnails,
            settings_confirmation: None,
            theme_selection: crate::theme::ThemeSelection::from_config(&config, None),
            theme_previewed: false,
            language: crate::i18n::Language::from_id(&config.language),
            settings_error: load_failed.then_some(Message::SettingsLoadError),
            installed_viewer_applications: Vec::new(),
            viewer_application_shake: 0,
            clearing_cache: false,
            config,
            config_path,
            preferences_load_failed: load_failed,
            keeps_saved_workspace: false,
            session_final: false,
            closing_windows: Default::default(),
            closed_with_last: Vec::new(),
            preferences_save_generation: 0,
            preferences_save_task: None,
        }
    }
}

#[cfg(test)]
#[path = "tests/headless.rs"]
mod headless_tests;
