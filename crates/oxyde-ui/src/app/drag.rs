use super::{DragTarget, FileDragPreview, OxydeApp, OxydeTheme, ThemeContext};
use crate::components::scrollbar::drag_scrolled;
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::scale::rem_pixels;
use gpui::prelude::*;
use gpui::*;
pub(super) mod export;
pub(super) mod external;
#[cfg(not(target_os = "windows"))]
mod icon;
mod menu;
#[cfg(not(target_os = "windows"))]
pub(super) use icon::open_tab as wayland_tab_icon;
#[cfg(target_os = "windows")]
pub(super) mod native;
pub(crate) mod outgoing;
mod popup;
pub(super) mod programs;
mod tree;
pub(super) mod volumes;
pub(crate) use menu::PendingDrop;
pub(crate) use tree::DragTreeExpand;

/// The secondary button drags files too, and the menus of what it drags open at its
/// release, as in Explorer. Linux desktops open those menus at the press.
pub(crate) const SECONDARY_DRAG: bool = cfg!(target_os = "windows");

/// Whether a copy could read what is dragged, as Copy checks: not a server.
fn droppable(paths: &[String]) -> bool {
    !paths
        .iter()
        .any(|path| crate::paths::is_network_place(path))
}

fn actionable_drop_paths(mut paths: Vec<String>, target: &str) -> Vec<String> {
    use crate::paths::paths_match;
    paths.retain(|path| {
        !paths_match(path, target)
            && !std::path::Path::new(path)
                .parent()
                .is_some_and(|parent| paths_match(&parent.to_string_lossy(), target))
    });
    paths
}

#[cfg(test)]
#[path = "drag/tests/drop_paths.rs"]
mod drop_paths_tests;

/// New weight of the left pane of a pair, keeping both at 0.1 or more.
/// A pair lighter than 0.2 is split in half instead of panicking in `clamp`.
fn resized_pair_weight(initial: f32, pair_total: f32, delta: f32) -> f32 {
    const MIN: f32 = 0.1;
    if pair_total <= 2.0 * MIN {
        return pair_total / 2.0;
    }
    (initial + delta).clamp(MIN, pair_total - MIN)
}

#[cfg(test)]
#[path = "drag/tests/pane_weights.rs"]
mod pane_weight_tests;

fn drag_copy_override(modifiers: Modifiers) -> Option<bool> {
    if modifiers.control {
        Some(true)
    } else if modifiers.shift {
        Some(false)
    } else {
        None
    }
}

/// Ctrl and Shift together ask for links, as in Explorer and Nautilus.
fn drag_link_override(modifiers: Modifiers) -> bool {
    modifiers.control && modifiers.shift
}

/// Whether the pointer still holds the button of the interaction in progress: the
/// secondary one for a file drag it started, else the primary one.
fn holds_drag_button(pressed: Option<MouseButton>, secondary: bool) -> bool {
    pressed == Some(MouseButton::Left) || (secondary && pressed == Some(MouseButton::Right))
}

#[cfg(test)]
#[path = "drag/tests/modifiers.rs"]
mod modifier_tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "drag/tests/native_input.rs"]
mod native_input_tests;

/// Returns true if `src` and `dst` are on different drives/volumes.
/// On Windows this compares the drive or share (`\\?\` forms included), then the
/// volumes mounted in folders.
#[cfg(target_os = "windows")]
pub fn drives_differ(src: &str, dst: &str) -> bool {
    volumes::roots_differ(src, dst) || volumes::mounts_differ(src, dst)
}

/// Every absolute Linux path starts with `/`: compare mount points instead.
#[cfg(not(target_os = "windows"))]
pub fn drives_differ(src: &str, dst: &str) -> bool {
    volumes::mounts_differ(src, dst)
}

impl FileDragPreview {
    pub fn new(
        paths: Vec<String>,
        cursor_offset: Point<Pixels>,
        single_is_dir: bool,
        from_trash: bool,
        app_handle: Entity<OxydeApp>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::components::tooltip::hover::dismiss(window, cx);
        app_handle.update(cx, |app, cx| {
            // Modifier events follow the focus path, including with a stationary pointer.
            window.focus(&app.focus_handle, cx);
            app.begin_program_drag(window.mouse_position(), &paths);
            app.sync_pointer_modifiers(window.modifiers(), cx);
            // A completed drag must never become a filename rename click.
            app.suppress_item_selection_click = true;
            app.rename_click_candidate = None;
            // Only where the secondary button drags: elsewhere a chord of both buttons
            // must not turn a primary drag into one that asks at the drop.
            app.drag_secondary = SECONDARY_DRAG && app.secondary_press;
            app.file_drag_origin = app
                .state
                .find_pane(&app.state.active_pane_id)
                .map(|pane| (pane.id.clone(), pane.active_tab().id.clone()));
        });
        let sub = cx.observe(&app_handle, |_, _entity, cx| cx.notify());
        #[cfg(target_os = "windows")]
        native::begin(
            paths.clone(),
            single_is_dir,
            from_trash,
            app_handle.clone(),
            window,
            cx,
        );
        #[cfg(not(target_os = "windows"))]
        {
            let _ = from_trash;
            if crate::components::popup::available() {
                let token = cx.entity_id();
                icon::open_files(token, paths.clone(), single_is_dir, &app_handle, window, cx);
                cx.on_release(move |_, cx| icon::close_for(token, cx))
                    .detach();
            }
        }
        Self {
            paths,
            single_is_dir,
            linkable: Default::default(),
            cursor_offset,
            app_handle,
            _subscription: sub,
            #[cfg(test)]
            rendered_copy_mode: None,
        }
    }
}

/// One action of the ghost, set as a shortcut in a tooltip: the active one takes the
/// selected segment's fill and accent, its key stays muted.
fn drag_op_pill(key_hint: &str, label: &str, active: bool, theme: &OxydeTheme) -> impl IntoElement {
    use crate::components::tooltip::DETAIL_SIZE;
    div()
        .flex()
        .items_center()
        .gap(rems(0.375))
        .px(rems(0.375))
        .py(rems(0.125))
        .rounded(rems(0.25))
        .text_size(DETAIL_SIZE)
        .when(active, |pill| pill.bg(theme.selected))
        .child(
            div()
                // A program's name can be as long as a file's.
                .max_w(rems(22.0))
                .truncate()
                .text_color(if active {
                    theme.accent
                } else {
                    theme.text_muted
                })
                .when(active, |label| label.font_weight(FontWeight::MEDIUM))
                .child(label.to_string()),
        )
        .when(!key_hint.is_empty(), |pill| {
            pill.child(
                div()
                    .text_color(theme.text_muted)
                    .child(key_hint.to_string()),
            )
        })
}

impl Render for FileDragPreview {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_copy = self.app_handle.read(cx).drag_copy_mode;
        #[cfg(test)]
        {
            self.rendered_copy_mode = Some(is_copy);
        }
        let new_tab = self.app_handle.read(cx).drag_new_tab;
        let refused = self.app_handle.read(cx).drag_target_refused;
        let secondary = self.app_handle.read(cx).drag_secondary;
        let link = self.app_handle.read(cx).drag_modifier_link;
        let program = self
            .app_handle
            .read(cx)
            .dragged_program()
            .map(str::to_owned);
        #[cfg(target_os = "windows")]
        if native::has_ghost(cx) {
            return div().into_any_element();
        }
        // Wayland: the compositor shows it as the drag's icon.
        if cx.platform_drag_shows_icon() {
            return div().into_any_element();
        }
        let linkable = *self
            .linkable
            .get_or_init(|| super::new_link::all_linkable(&self.paths));
        let offset = self.cursor_offset;
        div()
            .relative()
            .child(
                ghost_content(
                    &self.paths,
                    self.single_is_dir,
                    is_copy,
                    new_tab,
                    refused,
                    false,
                    secondary,
                    Some((link, linkable)),
                    program,
                    cx,
                )
                .absolute()
                .left(offset.x + rem_pixels(rems(0.75)))
                .top(offset.y + rem_pixels(rems(0.25))),
            )
            .into_any_element()
    }
}

/// A drag ghost: the tooltips' frame and type, lifted by the same shadow, with `icon`
/// and `name` on its first row.
fn ghost_frame(icon: impl IntoElement, name: String, theme: &OxydeTheme) -> Div {
    use crate::components::tooltip::{frame, TITLE_SIZE};
    frame(*theme)
        .font_family("Inter")
        .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
        .line_height(relative(1.25))
        .px(rems(0.75))
        .py(rems(0.5))
        .flex()
        .flex_col()
        .gap(rems(0.375))
        .whitespace_nowrap()
        .child(
            div()
                .flex()
                .items_center()
                .gap(rems(0.5))
                .child(icon)
                .child(
                    div()
                        .max_w(rems(24.0))
                        .truncate()
                        .text_color(theme.text)
                        .text_size(TITLE_SIZE)
                        .font_weight(FontWeight::MEDIUM)
                        .child(name),
                ),
        )
}

/// The row of a ghost's actions, under its name.
fn ghost_actions() -> Div {
    div().flex().gap(rems(0.25)).ml(rems(-0.375))
}

/// A files ghost without its actions: their icon, and the name of one or their count.
fn files_ghost(paths: &[String], single_is_dir: bool, cx: &App) -> Div {
    let theme = *cx.theme();
    let (icon_path, name_label) = if paths.len() == 1 {
        let p = std::path::Path::new(&paths[0]);
        let is_dir = single_is_dir;
        let name = p
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(cx.i18n().text(Message::FileTypeFile).as_ref())
            .to_string();
        (
            if is_dir {
                "icons/folder.svg"
            } else {
                "icons/file.svg"
            },
            name,
        )
    } else {
        ("icons/file.svg", {
            let mut args = FluentArgs::new();
            args.set("count", paths.len());
            args.set(
                "number",
                crate::format::format_number(paths.len() as u64, cx.i18n().language()),
            );
            cx.i18n()
                .text_with_args(Message::DragItems, &args)
                .to_string()
        })
    };
    ghost_frame(
        svg()
            .path(icon_path)
            .size(rems(1.0))
            .flex_none()
            .text_color(theme.accent),
        name_label,
        &theme,
    )
}

/// The lifted tab as it looks in its strip, with what releasing it would do under its
/// name when told: a message, the action's own or a refusal.
fn tab_ghost(
    preview: &crate::components::tabs::TabDragPreview,
    action: Option<(Message, bool)>,
    cx: &App,
) -> AnyElement {
    let theme = *cx.theme();
    let below = action.map(|(message, active)| {
        ghost_actions()
            .child(drag_op_pill(
                "",
                cx.i18n().text(message).as_ref(),
                active,
                &theme,
            ))
            .into_any_element()
    });
    preview.element_with(below, cx).into_any_element()
}

fn ghost_content(
    paths: &[String],
    single_is_dir: bool,
    is_copy: bool,
    new_tab: bool,
    unavailable: bool,
    link: bool,
    secondary: bool,
    // Whether Ctrl+Shift asks for links, and whether the items can be linked to, too long
    // to find at each frame for many; None where the keys cannot ask for them.
    link_keys: Option<(bool, bool)>,
    // The program a release would open the files with, which is then all it does.
    program: Option<String>,
    cx: &mut App,
) -> Div {
    if let Some(name) = program {
        let theme = *cx.theme();
        let mut args = FluentArgs::new();
        args.set("name", crate::platform::undisguised(&name));
        let label = cx.i18n().text_with_args(Message::DragOpenWith, &args);
        return files_ghost(paths, single_is_dir, cx)
            .child(ghost_actions().child(drag_op_pill("", &label, true, &theme)));
    }
    // A target linking to the items (Explorer with Alt, the taskbar pinning a program)
    // shows that alone: the keys choose between copy and move only.
    let link = link && !unavailable;
    let choice = !unavailable && !link;
    // Held where no link can be made, the drop is refused: neither Copy nor Move is named.
    let linking = link_keys.is_some_and(|(asked, _)| asked);
    let linkable = link_keys.is_some_and(|(_, linkable)| linkable);
    let theme = *cx.theme();

    files_ghost(paths, single_is_dir, cx).child(
        ghost_actions()
            .when(link, |row| {
                row.child(drag_op_pill(
                    "",
                    cx.i18n().text(Message::DragLink).as_ref(),
                    true,
                    &theme,
                ))
            })
            .when(unavailable, |row| {
                row.child(drag_op_pill(
                    "",
                    cx.i18n().text(Message::DragUnavailable).as_ref(),
                    false,
                    &theme,
                ))
            })
            .when(new_tab && choice, |row| {
                row.child(drag_op_pill(
                    "",
                    cx.i18n().text(Message::DragNewTab).as_ref(),
                    true,
                    &theme,
                ))
            })
            // A drag of the secondary button asks at the drop: no key changes it.
            .when(secondary && !new_tab && choice, |row| {
                row.child(drag_op_pill(
                    "",
                    cx.i18n().text(Message::DragChooseOnDrop).as_ref(),
                    true,
                    &theme,
                ))
            })
            .when(!secondary && !new_tab && choice, |row| {
                row.child(drag_op_pill(
                    &cx.i18n().text(Message::KeyCtrl),
                    cx.i18n().text(Message::DragCopy).as_ref(),
                    is_copy && !linking,
                    &theme,
                ))
            })
            .when(!secondary && choice, |row| {
                row.child(drag_op_pill(
                    &cx.i18n().text(Message::KeyShift),
                    cx.i18n().text(Message::DragMove).as_ref(),
                    !is_copy && !linking,
                    &theme,
                ))
            })
            .when(!secondary && !new_tab && choice && linkable, |row| {
                let keys = format!(
                    "{}+{}",
                    cx.i18n().text(Message::KeyCtrl),
                    cx.i18n().text(Message::KeyShift)
                );
                row.child(drag_op_pill(
                    &keys,
                    cx.i18n().text(Message::DragLink).as_ref(),
                    linking,
                    &theme,
                ))
            }),
    )
}

impl OxydeApp {
    pub(super) fn sync_pointer_modifiers(&mut self, modifiers: Modifiers, cx: &mut Context<Self>) {
        if self.shift_delete != modifiers.shift {
            self.shift_delete = modifiers.shift;
            cx.notify();
        }
        let link = drag_link_override(modifiers);
        if self.drag_modifier_link != link {
            self.drag_modifier_link = link;
            cx.notify();
        }
        let copy_override = drag_copy_override(modifiers);
        if self.drag_modifier_copy != copy_override {
            self.drag_modifier_copy = copy_override;
            self.update_drag_copy_mode(cx);
        }
    }

    /// End pointer interactions, including releases missed outside the window.
    pub(crate) fn finish_pointer_drag(&mut self, cx: &mut Context<Self>) {
        #[cfg(target_os = "windows")]
        if !self
            .file_drag_session
            .as_ref()
            .is_some_and(|session| session.native)
        {
            self.file_drag_session = None;
            native::close(cx);
        }
        #[cfg(target_os = "windows")]
        {
            self.tab_drag_ghost = None;
            self.tab_drag_action = None;
        }
        self.tab_drag_over = None;
        self.item_press = None;
        self.item_selection_drag = false;
        self.selection_scroll_y = None;
        self.selection_autoscroll_at = None;
        self.selection_autoscroll_task = None;
        self.file_drag_origin = None;
        self.drag_secondary = false;
        self.drag_tree_expand = None;
        self.drag_target_refused = false;
        if self.end_program_drag() {
            cx.notify();
        }
        // The next drag, or an external one, must not inherit this source's read-only copy.
        if std::mem::take(&mut self.drag_source_read_only) {
            self.update_drag_copy_mode(cx);
        }
        self.set_file_drag_new_tab(false, cx);
        let mut needs_notify = false;
        let workspace_layout_changed = matches!(
            self.drag_target.as_ref(),
            Some(DragTarget::PaneResize { .. } | DragTarget::SidebarResize)
        );
        if self.drag_target.is_some() {
            self.drag_target = None;
            needs_notify = true;
        }
        if self.dragging_tab.is_some() {
            self.dragging_tab = None;
            needs_notify = true;
        }
        if self.drop_target_idx.is_some() || self.drop_target_pane.is_some() {
            self.drop_target_idx = None;
            self.drop_target_pane = None;
            needs_notify = true;
        }
        if self.highlight_split_pane.is_some() {
            self.highlight_split_pane = None;
            needs_notify = true;
        }
        if workspace_layout_changed {
            self.save_workspace(cx);
        }
        if needs_notify {
            cx.notify();
        }
    }

    /// What the hovered drop target decides for an internal drag: the default operation
    /// and whether it takes nothing. Returns true when it refuses, so it takes no highlight.
    /// Nothing is dropped where nothing can be written: a read-only volume or archive,
    /// the Trash, the network list, or search results.
    pub(crate) fn refuses_drop(&self, target: &str) -> bool {
        matches!(target, "trash://" | "__network_vincinity__")
            || target.starts_with("search://")
            || self.refuses_writes(target)
    }

    /// Whether `target` takes none of `paths`.
    fn refuses_drop_of(&self, paths: &[String], target: &str) -> bool {
        self.refuses_drop(target)
            || !droppable(paths)
            || self.needs_administrator(target) && self.only_for_the_user(paths)
    }

    /// A drag out of a protected `folder` copies, unless the user asks for a move: a slip of
    /// the pointer takes nothing away from the system.
    fn copies_from(&self, folder: Option<&str>) -> bool {
        folder.is_some_and(|folder| self.needs_administrator(folder))
    }

    pub(crate) fn note_drag_target(
        &mut self,
        paths: &[String],
        target: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let refused = self.refuses_drop_of(paths, target);
        // The items of a drag share one folder: the first one tells for all.
        let source = paths
            .first()
            .and_then(|path| std::path::Path::new(path).parent())
            .map(|parent| parent.to_string_lossy());
        let source_read_only = source.as_deref().is_some_and(|it| self.refuses_writes(it))
            || self.stays_in_archive(paths, target);
        let default_copy = paths
            .first()
            .is_some_and(|path| drives_differ(path, target))
            || self.copies_from(source.as_deref());
        if self.drag_source_read_only != source_read_only {
            self.drag_source_read_only = source_read_only;
            self.update_drag_copy_mode(cx);
        }
        if self.drag_target_refused != refused {
            self.drag_target_refused = refused;
            cx.notify();
        }
        if self.drag_target_default_copy != default_copy {
            self.drag_target_default_copy = default_copy;
            self.update_drag_copy_mode(cx);
        }
        refused
    }

    /// Recompute `drag_copy_mode` from modifier override and drive-based default.
    /// Notifies if the value changed.
    pub fn update_drag_copy_mode(&mut self, cx: &mut Context<Self>) {
        // Wayland: the compositor holds the keyboard while it runs the drag, and tells the
        // keys held by the action it picks against this default.
        let default_copy = self.drag_source_read_only || self.drag_target_default_copy;
        if let Some(window) = self.current_main_window() {
            cx.defer(move |cx| {
                let _ = window.update(cx, |_, window, _| {
                    window.set_platform_drag_prefers_copy(default_copy)
                });
            });
        }
        // The drop turns a move from a read-only location into a copy: so does the ghost.
        let new_mode = self.drag_source_read_only
            || self
                .drag_modifier_copy
                .unwrap_or(self.drag_target_default_copy);
        if self.drag_copy_mode != new_mode {
            self.drag_copy_mode = new_mode;
            cx.notify();
        }
    }
}

impl OxydeApp {
    pub(crate) fn cancel_file_drag(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.file_drag_origin.is_none() || !cx.has_active_drag() {
            return false;
        }
        let origin = self.file_drag_origin.take();
        cx.stop_active_drag(window);
        self.finish_pointer_drag(cx);
        if let Some((pane_id, tab_id)) = origin {
            let index = self
                .state
                .find_pane(&pane_id)
                .and_then(|pane| pane.tabs.iter().position(|tab| tab.id == tab_id));
            if let Some(index) = index {
                self.switch_tab(&pane_id, index, cx);
                window.focus(&self.focus_handle, cx);
            }
        }
        cx.notify();
        true
    }

    pub(crate) fn set_file_drag_new_tab(&mut self, value: bool, cx: &mut Context<Self>) {
        if self.drag_new_tab != value {
            self.drag_new_tab = value;
            cx.notify();
        }
    }

    pub(crate) fn tab_drop_directories(&self, data: &super::FileDragData) -> Vec<String> {
        let dragged: std::collections::HashSet<&str> =
            data.paths.iter().map(String::as_str).collect();
        self.state
            .find_pane(&data.source_pane_id)
            .map(|pane| {
                pane.tabs
                    .iter()
                    .flat_map(|tab| tab.files.iter())
                    .filter(|file| file.is_dir && dragged.contains(file.path.as_str()))
                    .map(|file| file.path.clone())
                    .collect::<std::collections::BTreeSet<_>>()
                    .into_iter()
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn execute_file_drop(
        &mut self,
        paths: Vec<String>,
        target: String,
        cx: &mut Context<Self>,
    ) {
        if self.refuses_drop_of(&paths, &target) {
            return;
        }
        let paths = actionable_drop_paths(paths, &target);
        if self.drag_secondary {
            if !paths.is_empty() {
                let can_move = !self.drag_source_read_only;
                self.open_drop_menu(PendingDrop::new(paths, target, can_move), cx);
            }
            return;
        }
        if self.drag_modifier_link {
            self.create_links_into(paths, target, cx);
        } else if self.drag_copy_mode {
            self.execute_file_copy(paths, target, cx);
        } else {
            self.execute_file_move(paths, target, cx);
        }
    }

    /// Moves the list whose thumb `target` drags so the thumb follows `pos`, in owner
    /// coordinates. Shared by pointer moves and the press that starts the drag.
    pub(crate) fn move_scrollbar_thumb(&mut self, target: &DragTarget, pos: Point<Pixels>) -> bool {
        match target.clone() {
            DragTarget::SidebarV {
                viewport_h,
                content_h,
                track_id,
            } => {
                if let Some(origin) = self.scrollbar_origins.get(&track_id) {
                    let target_px = drag_scrolled(
                        viewport_h,
                        content_h,
                        viewport_h,
                        pos.y.as_f32() - origin.y,
                        self.grab_offset,
                    );
                    self.sidebar_scroll
                        .0
                        .borrow()
                        .base_handle
                        .set_offset(Point::new(px(0.0), px(-target_px)));
                    return true;
                }
            }
            DragTarget::SidebarH {
                viewport_w,
                content_w,
                track_id,
            } => {
                if let Some(origin) = self.scrollbar_origins.get(&track_id) {
                    let target_px = drag_scrolled(
                        viewport_w,
                        content_w,
                        viewport_w,
                        pos.x.as_f32() - origin.x,
                        self.grab_offset,
                    );
                    self.sidebar_scroll_h
                        .set_offset(Point::new(px(-target_px), px(0.0)));
                    return true;
                }
            }
            DragTarget::FileListV {
                pane_id,
                viewport_h,
                content_h,
                track_id,
            } => {
                if let Some(origin) = self.scrollbar_origins.get(&track_id) {
                    if let Some(pane) = self.state.layout.find_pane_mut(&pane_id) {
                        let target_px = drag_scrolled(
                            viewport_h,
                            content_h,
                            viewport_h,
                            pos.y.as_f32() - origin.y,
                            self.grab_offset,
                        );
                        pane.active_tab_mut()
                            .list_scroll
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(Point::new(px(0.0), px(-target_px)));
                        return true;
                    }
                }
            }
            ref target @ (DragTarget::FileListH {
                ref pane_id,
                viewport_w,
                content_w,
                ref track_id,
            }
            | DragTarget::DuplicatesH {
                ref pane_id,
                viewport_w,
                content_w,
                ref track_id,
            }) => {
                if let Some(origin) = self.scrollbar_origins.get(track_id) {
                    let tab = self.state.find_pane(pane_id).map(|pane| pane.active_tab());
                    let scroll = if matches!(target, DragTarget::DuplicatesH { .. }) {
                        tab.and_then(|tab| tab.duplicate_groups())
                            .map(|groups| &groups.scroll_h)
                    } else {
                        tab.map(|tab| &tab.list_scroll_h)
                    };
                    if let Some(scroll) = scroll {
                        let target_px = drag_scrolled(
                            viewport_w,
                            content_w,
                            viewport_w,
                            pos.x.as_f32() - origin.x,
                            self.grab_offset,
                        );
                        scroll.set_offset(Point::new(px(-target_px), px(0.0)));
                        return true;
                    }
                }
            }
            DragTarget::BreadcrumbV {
                viewport_h,
                content_h,
                track_id,
            } => {
                if let Some(origin) = self.scrollbar_origins.get(&track_id) {
                    let target_px = drag_scrolled(
                        viewport_h,
                        content_h,
                        viewport_h,
                        pos.y.as_f32() - origin.y,
                        self.grab_offset,
                    );
                    self.breadcrumb_scroll
                        .0
                        .borrow()
                        .base_handle
                        .set_offset(Point::new(px(0.0), px(-target_px)));
                    return true;
                }
            }
            ref target @ (DragTarget::DuplicatesV {
                ref pane_id,
                viewport_h,
                content_h,
                ref track_id,
            }
            | DragTarget::ResultFoldersV {
                ref pane_id,
                viewport_h,
                content_h,
                ref track_id,
            }) => {
                if let Some(origin) = self.scrollbar_origins.get(track_id) {
                    let tab = self.state.find_pane(pane_id).map(|pane| pane.active_tab());
                    let list = if matches!(target, DragTarget::ResultFoldersV { .. }) {
                        tab.and_then(|tab| tab.folder_tree())
                            .map(|tree| &tree.scroll)
                    } else {
                        tab.and_then(|tab| tab.duplicate_groups())
                            .map(|groups| &groups.scroll)
                    };
                    if let Some(list) = list {
                        let target_px = drag_scrolled(
                            viewport_h,
                            content_h,
                            viewport_h,
                            pos.y.as_f32() - origin.y,
                            self.grab_offset,
                        );
                        list.0
                            .borrow()
                            .base_handle
                            .set_offset(Point::new(px(0.0), px(-target_px)));
                        return true;
                    }
                }
            }
            DragTarget::ContextMenuV {
                menu_idx,
                viewport_h,
                content_h,
                track_id,
            } => {
                if let Some(origin) = self.scrollbar_origins.get(&track_id) {
                    if let Some(menu) = self.context_menus.get(menu_idx) {
                        let target_px = drag_scrolled(
                            viewport_h,
                            content_h,
                            viewport_h,
                            pos.y.as_f32() - origin.y,
                            self.grab_offset,
                        );
                        menu.scroll_handle
                            .0
                            .borrow()
                            .base_handle
                            .set_offset(Point::new(px(0.0), px(-target_px)));
                        return true;
                    }
                }
            }
            _ => {}
        }
        false
    }

    pub(super) fn handle_pointer_move(
        &mut self,
        e: &MouseMoveEvent,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Mouse events also carry current modifiers when a key event was missed.
        self.sync_pointer_modifiers(e.modifiers, cx);
        if !holds_drag_button(e.pressed_button, self.drag_secondary) {
            self.finish_pointer_drag(cx);
            return;
        }
        #[cfg(target_os = "windows")]
        {
            self.promote_file_drag(_window, cx);
            self.follow_tab_drag(e.position, _window, cx);
        }
        self.move_item_press(e, cx);
        if let Some(target) = self.drag_target.clone() {
            let pos = e.position;
            match target {
                DragTarget::SidebarResize => {
                    self.resize_sidebar(pos.x.as_f32() - self.grab_offset);
                    cx.notify();
                }
                DragTarget::SidebarV { .. }
                | DragTarget::SidebarH { .. }
                | DragTarget::FileListV { .. }
                | DragTarget::FileListH { .. }
                | DragTarget::BreadcrumbV { .. }
                | DragTarget::DuplicatesV { .. }
                | DragTarget::DuplicatesH { .. }
                | DragTarget::ResultFoldersV { .. }
                | DragTarget::ContextMenuV { .. } => {
                    if self.move_scrollbar_thumb(&target, pos) {
                        cx.notify();
                    }
                }
                DragTarget::DuplicatesResize { pane_id } => {
                    self.resize_duplicate_groups(&pane_id, pos.y.as_f32() - self.grab_offset);
                    cx.notify();
                }
                DragTarget::PaneResize {
                    split_id,
                    child_idx,
                    initial_weights,
                } => {
                    if let Some(total_size) = self.split_sizes.get(&split_id).cloned() {
                        if let Some((grid_handle, weights)) =
                            self.state.layout.find_split_mut(&split_id)
                        {
                            let current_pos = match grid_handle {
                                crate::workspace::LayoutAxis::Horizontal => pos.x.as_f32(),
                                crate::workspace::LayoutAxis::Vertical => pos.y.as_f32(),
                            };
                            let delta = current_pos - self.grab_offset;
                            let total_weight: f32 = initial_weights.iter().sum();
                            let weight_per_pixel = total_weight / total_size.max(1.0);
                            let delta_weight = delta * weight_per_pixel;

                            let i = child_idx;
                            let j = i + 1;

                            if i < weights.len() && j < weights.len() {
                                let total_pair_weight = initial_weights[i] + initial_weights[j];
                                let new_wi = resized_pair_weight(
                                    initial_weights[i],
                                    total_pair_weight,
                                    delta_weight,
                                );
                                let new_wj = total_pair_weight - new_wi;

                                weights[i] = new_wi;
                                weights[j] = new_wj;
                                cx.notify();
                            }
                        }
                    }
                }
                DragTarget::SelectionRectangle { .. } => {
                    if let Some(DragTarget::SelectionRectangle { current_pos, .. }) =
                        &mut self.drag_target
                    {
                        *current_pos = pos;
                    }
                    cx.notify();
                }
            }
        }
    }
}

/// Hover time over a tab before a drag activates it.
const DRAG_TAB_SWITCH_DELAY: std::time::Duration = std::time::Duration::from_millis(600);

/// A tab waiting for drag activation; dropping it cancels its timer.
pub(crate) struct DragTabSwitch {
    pane_id: String,
    tab_ix: usize,
    _timer: Task<()>,
}

impl DragTabSwitch {
    fn targets(&self, pane_id: &str, tab_ix: usize) -> bool {
        self.pane_id == pane_id && self.tab_ix == tab_ix
    }
}

impl OxydeApp {
    /// Activates the hovered tab once the drag pointer has rested on it long enough.
    pub(crate) fn hover_tab_during_drag(
        &mut self,
        pane_id: &str,
        tab_ix: usize,
        cx: &mut Context<Self>,
    ) {
        let already_active = self.state.active_pane_id == pane_id
            && self
                .state
                .find_pane(pane_id)
                .is_some_and(|pane| pane.active_tab_index == tab_ix);
        if already_active {
            self.drag_tab_switch = None;
            return;
        }
        if self
            .drag_tab_switch
            .as_ref()
            .is_some_and(|switch| switch.targets(pane_id, tab_ix))
        {
            return;
        }
        let pane = pane_id.to_owned();
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor().timer(DRAG_TAB_SWITCH_DELAY).await;
            let _ = this.update(cx, |this, cx| {
                this.drag_tab_switch = None;
                if cx.has_active_drag() {
                    this.switch_tab(&pane, tab_ix, cx);
                }
            });
        });
        self.drag_tab_switch = Some(DragTabSwitch {
            pane_id: pane_id.to_owned(),
            tab_ix,
            _timer: timer,
        });
    }

    /// Cancels a pending drag activation when the pointer leaves that tab.
    pub(crate) fn leave_tab_during_drag(&mut self, pane_id: &str, tab_ix: usize) {
        if self
            .drag_tab_switch
            .as_ref()
            .is_some_and(|switch| switch.targets(pane_id, tab_ix))
        {
            self.drag_tab_switch = None;
        }
    }
}
