//! What each main window keeps of its own. The window being worked on has its fields
//! on `OxydeApp`, where the code reads them; the others wait here until their turn.

use super::super::{
    item_pointer, type_select, ContextMenuInstance, DragTarget, PinnedReorder, PlaceList,
};
use crate::components::input::TextInput;
use crate::i18n::Message;
use crate::workspace::WorkspaceState;
use gpui::*;
use oxyde_config::models::config::WindowPlacement;
use oxyde_platform_api::models::FileEntry;
use std::collections::HashMap;
use std::time::Instant;

pub(crate) struct WindowFields {
    pub(in crate::app) state: WorkspaceState,
    pub(in crate::app) focus_handle: FocusHandle,
    pub(in crate::app) sidebar_scroll: UniformListScrollHandle,
    pub(in crate::app) sidebar_scroll_h: ScrollHandle,
    pub(in crate::app) sidebar_rail_scroll: ScrollHandle,
    pub(in crate::app) breadcrumb_scroll: UniformListScrollHandle,
    pub(in crate::app) drag_target: Option<DragTarget>,
    pub(in crate::app) item_press: Option<item_pointer::ItemPress>,
    pub(in crate::app) item_selection_drag: bool,
    pub(in crate::app) selection_scroll_y: Option<f32>,
    pub(in crate::app) selection_autoscroll_at: Option<Instant>,
    pub(in crate::app) selection_autoscroll_task: Option<Task<()>>,
    pub(in crate::app) type_select: type_select::TypeSelect,
    pub(in crate::app) suppress_item_selection_click: bool,
    pub(in crate::app) sidebar_width: f32,
    pub(in crate::app) sidebar_collapsed: bool,
    pub(in crate::app) window_corners: Corners<Pixels>,
    pub(in crate::app) sidebar_content_width: f32,
    pub(in crate::app) sidebar_fit_width: f32,
    pub(in crate::app) sidebar_selected_path: Option<String>,
    pub(in crate::app) sidebar_follow_path: Option<String>,
    pub(in crate::app) sidebar_follow_task: Option<Task<()>>,
    pub(in crate::app) sidebar_glide: crate::components::sidebar::glide::Glide,
    pub(in crate::app) list_height: f32,
    pub(in crate::app) list_width: f32,
    pub(in crate::app) breadcrumb_menu: Option<(String, String, usize, Vec<FileEntry>)>,
    pub(in crate::app) breadcrumb_menu_request: Option<(String, String, usize)>,
    pub(in crate::app) context_menus: Vec<ContextMenuInstance>,
    pub(in crate::app) context_menu_owner: Option<(SharedString, UniformListScrollHandle)>,
    pub(in crate::app) dismissed_menu_owner: Option<(SharedString, Instant)>,
    pub(in crate::app) context_anchor_points: HashMap<String, Point<Pixels>>,
    pub(in crate::app) submenu_timer: Option<Task<()>>,
    pub(in crate::app) submenu_close_timer: Option<Task<()>>,
    pub(in crate::app) menus_were_open: bool,
    pub(in crate::app) action_bar: crate::app::action_bar::ActionBar,
    pub(in crate::app) last_release: Point<Pixels>,
    pub(in crate::app) editing_path: Option<String>,
    pub(in crate::app) editing_is_dir: bool,
    pub(in crate::app) editing_text: String,
    pub(in crate::app) editing_view: Option<Entity<TextInput>>,
    pub(in crate::app) inline_rename: bool,
    pub(in crate::app) rename_consent: crate::app::administered::RenameConsent,
    pub(in crate::app) rename_pending: bool,
    pub(in crate::app) rename_cancel: std::sync::Arc<std::sync::atomic::AtomicBool>,
    pub(in crate::app) rename_generation: u64,
    pub(in crate::app) created_as_administrator: Option<crate::app::administered::NamingAgreement>,
    /// What the name being typed is given to: the paths to compress, and the format.
    pub(in crate::app) archive_creation: Option<(Vec<std::path::PathBuf>, String)>,
    pub(in crate::app) archive_protection:
        Option<crate::app::archive_protection::ArchiveProtection>,
    pub(in crate::app) created_item_rename: Option<(String, String, bool)>,
    pub(in crate::app) volume_rename: Option<crate::app::volume_names::VolumeRename>,
    pub(in crate::app) rename_click_candidate: Option<(String, Instant)>,
    pub(in crate::app) rename_error: Option<Message>,
    pub(in crate::app) rename_shake_id: u64,
    pub(in crate::app) breadcrumb_editing: bool,
    pub(in crate::app) breadcrumb_text: String,
    pub(in crate::app) breadcrumb_pane_id: Option<String>,
    pub(in crate::app) breadcrumb_shake_id: u64,
    pub(in crate::app) breadcrumb_invalid: bool,
    pub(in crate::app) breadcrumb_validation_revision: u64,
    pub(in crate::app) breadcrumb_validation_task: Option<Task<()>>,
    pub(in crate::app) pinned_rail_open: Option<PlaceList>,
    pub(in crate::app) pinned_rail_by_hover: bool,
    pub(in crate::app) pinned_rail_kept: bool,
    pub(in crate::app) pinned_press: Option<(PlaceList, String, Point<Pixels>)>,
    pub(in crate::app) pinned_reorder: Option<PinnedReorder>,
    pub(in crate::app) tools_button_bounds: Option<Bounds<Pixels>>,
    pub(in crate::app) archive_format_bounds: Option<Bounds<Pixels>>,
    pub(in crate::app) settings_picker: Option<crate::components::settings::SettingsPicker>,
    /// Where the window was last seen, saved with the session.
    pub(in crate::app) window_placement: Option<WindowPlacement>,
    /// What a file chooser's window answers; None in a browsing window.
    pub(in crate::app) chooser: Option<Box<crate::app::file_chooser::ChooserMode>>,
    /// The sidebar's and the settings' keyboard, which F6 and Tab reach.
    pub(in crate::app) regions: crate::app::regions::RegionFocus,
}

impl WindowFields {
    /// A window showing `state`, its sidebar `sidebar_width` wide, at `window_placement`.
    pub(crate) fn new(
        state: WorkspaceState,
        sidebar_width: f32,
        sidebar_collapsed: bool,
        window_placement: Option<WindowPlacement>,
        cx: &mut App,
    ) -> Self {
        Self {
            state,
            focus_handle: cx.focus_handle(),
            sidebar_scroll: UniformListScrollHandle::new(),
            sidebar_scroll_h: ScrollHandle::new(),
            sidebar_rail_scroll: ScrollHandle::new(),
            breadcrumb_scroll: UniformListScrollHandle::new(),
            drag_target: None,
            item_press: None,
            item_selection_drag: false,
            selection_scroll_y: None,
            selection_autoscroll_at: None,
            selection_autoscroll_task: None,
            type_select: Default::default(),
            suppress_item_selection_click: false,
            sidebar_width,
            sidebar_collapsed,
            window_corners: Corners::default(),
            sidebar_content_width: 260.0,
            sidebar_fit_width: 0.0,
            sidebar_selected_path: None,
            sidebar_follow_path: None,
            sidebar_follow_task: None,
            sidebar_glide: Default::default(),
            list_height: crate::scale::logical(800.0),
            list_width: crate::scale::logical(1000.0),
            breadcrumb_menu: None,
            breadcrumb_menu_request: None,
            context_menus: Vec::new(),
            context_menu_owner: None,
            dismissed_menu_owner: None,
            context_anchor_points: HashMap::new(),
            submenu_timer: None,
            submenu_close_timer: None,
            menus_were_open: false,
            action_bar: Default::default(),
            last_release: Point::default(),
            editing_path: None,
            editing_is_dir: false,
            editing_text: String::new(),
            editing_view: None,
            inline_rename: false,
            rename_consent: Default::default(),
            rename_pending: false,
            rename_cancel: Default::default(),
            rename_generation: 0,
            created_as_administrator: None,
            archive_creation: None,
            archive_protection: None,
            created_item_rename: None,
            volume_rename: None,
            rename_click_candidate: None,
            rename_error: None,
            rename_shake_id: 0,
            breadcrumb_editing: false,
            breadcrumb_text: String::new(),
            breadcrumb_pane_id: None,
            breadcrumb_shake_id: 0,
            breadcrumb_invalid: false,
            breadcrumb_validation_revision: 0,
            breadcrumb_validation_task: None,
            pinned_rail_open: None,
            pinned_rail_by_hover: false,
            pinned_rail_kept: false,
            pinned_press: None,
            pinned_reorder: None,
            tools_button_bounds: None,
            archive_format_bounds: None,
            settings_picker: None,
            window_placement,
            chooser: None,
            regions: crate::app::regions::RegionFocus::new(cx),
        }
    }

    pub(crate) fn state(&self) -> &WorkspaceState {
        &self.state
    }

    pub(crate) fn state_mut(&mut self) -> &mut WorkspaceState {
        &mut self.state
    }

    /// Exchanges these fields with the ones `app` holds. Every field is named, so that
    /// one added here and not exchanged does not build.
    pub(crate) fn swap(&mut self, app: &mut super::super::OxydeApp) {
        use std::mem::swap;
        let Self {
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
        } = self;
        swap(state, &mut app.state);
        swap(focus_handle, &mut app.focus_handle);
        swap(sidebar_scroll, &mut app.sidebar_scroll);
        swap(sidebar_scroll_h, &mut app.sidebar_scroll_h);
        swap(sidebar_rail_scroll, &mut app.sidebar_rail_scroll);
        swap(breadcrumb_scroll, &mut app.breadcrumb_scroll);
        swap(drag_target, &mut app.drag_target);
        swap(item_press, &mut app.item_press);
        swap(item_selection_drag, &mut app.item_selection_drag);
        swap(selection_scroll_y, &mut app.selection_scroll_y);
        swap(selection_autoscroll_at, &mut app.selection_autoscroll_at);
        swap(
            selection_autoscroll_task,
            &mut app.selection_autoscroll_task,
        );
        swap(type_select, &mut app.type_select);
        swap(
            suppress_item_selection_click,
            &mut app.suppress_item_selection_click,
        );
        swap(sidebar_width, &mut app.sidebar_width);
        swap(sidebar_collapsed, &mut app.sidebar_collapsed);
        swap(window_corners, &mut app.window_corners);
        swap(sidebar_content_width, &mut app.sidebar_content_width);
        swap(sidebar_fit_width, &mut app.sidebar_fit_width);
        swap(sidebar_selected_path, &mut app.sidebar_selected_path);
        swap(sidebar_follow_path, &mut app.sidebar_follow_path);
        swap(sidebar_follow_task, &mut app.sidebar_follow_task);
        swap(sidebar_glide, &mut app.sidebar_glide);
        swap(list_height, &mut app.list_height);
        swap(list_width, &mut app.list_width);
        swap(breadcrumb_menu, &mut app.breadcrumb_menu);
        swap(breadcrumb_menu_request, &mut app.breadcrumb_menu_request);
        swap(context_menus, &mut app.context_menus);
        swap(context_menu_owner, &mut app.context_menu_owner);
        swap(dismissed_menu_owner, &mut app.dismissed_menu_owner);
        swap(context_anchor_points, &mut app.context_anchor_points);
        swap(submenu_timer, &mut app.submenu_timer);
        swap(submenu_close_timer, &mut app.submenu_close_timer);
        swap(menus_were_open, &mut app.menus_were_open);
        swap(action_bar, &mut app.action_bar);
        swap(last_release, &mut app.last_release);
        swap(editing_path, &mut app.editing_path);
        swap(editing_is_dir, &mut app.editing_is_dir);
        swap(editing_text, &mut app.editing_text);
        swap(editing_view, &mut app.editing_view);
        swap(inline_rename, &mut app.inline_rename);
        swap(rename_consent, &mut app.rename_consent);
        swap(rename_pending, &mut app.rename_pending);
        swap(rename_cancel, &mut app.rename_cancel);
        swap(rename_generation, &mut app.rename_generation);
        swap(created_as_administrator, &mut app.created_as_administrator);
        swap(archive_creation, &mut app.archive_creation);
        swap(archive_protection, &mut app.archive_protection);
        swap(created_item_rename, &mut app.created_item_rename);
        swap(volume_rename, &mut app.volume_rename);
        swap(rename_click_candidate, &mut app.rename_click_candidate);
        swap(rename_error, &mut app.rename_error);
        swap(rename_shake_id, &mut app.rename_shake_id);
        swap(breadcrumb_editing, &mut app.breadcrumb_editing);
        swap(breadcrumb_text, &mut app.breadcrumb_text);
        swap(breadcrumb_pane_id, &mut app.breadcrumb_pane_id);
        swap(breadcrumb_shake_id, &mut app.breadcrumb_shake_id);
        swap(breadcrumb_invalid, &mut app.breadcrumb_invalid);
        swap(
            breadcrumb_validation_revision,
            &mut app.breadcrumb_validation_revision,
        );
        swap(
            breadcrumb_validation_task,
            &mut app.breadcrumb_validation_task,
        );
        swap(pinned_rail_open, &mut app.pinned_rail_open);
        swap(pinned_rail_by_hover, &mut app.pinned_rail_by_hover);
        swap(pinned_rail_kept, &mut app.pinned_rail_kept);
        swap(pinned_press, &mut app.pinned_press);
        swap(pinned_reorder, &mut app.pinned_reorder);
        swap(tools_button_bounds, &mut app.tools_button_bounds);
        swap(archive_format_bounds, &mut app.archive_format_bounds);
        swap(settings_picker, &mut app.settings_picker);
        swap(window_placement, &mut app.window_placement);
        swap(chooser, &mut app.chooser);
        swap(regions, &mut app.regions);
    }
}
