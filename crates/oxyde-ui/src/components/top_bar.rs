pub(crate) mod breadcrumb_fades;
pub(crate) mod breadcrumb_glide;
mod breadcrumb_menu;
mod history_menu;
use crate::app::{FileDragData, OxydeApp};
use crate::components::dropdown::IconName;
use crate::components::tooltip::NativeTooltipExt;
use crate::components::tooltip::Tooltip;
use crate::elements::bar_button;
use crate::i18n::{I18nContext, Message};
use crate::scale::logical;
use crate::shortcuts::Command;

use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// Returns the display label for a drive letter segment (e.g. "C:" → "Disque local (C:)").
/// Falls back to the raw part if no matching drive is found in sidebar_items.
fn drive_display(part: &str, view: &OxydeApp, i18n: &crate::i18n::I18n) -> String {
    use crate::workspace::SidebarItem;
    let part_upper = part.to_uppercase();
    for item in &view.state.sidebar_items {
        if let SidebarItem::Drive { drive, .. } = item {
            if drive.path.to_uppercase().starts_with(&part_upper) && !drive.label.is_empty() {
                // Named as the sidebar names it: an unnamed disk is « Local Disk » translated.
                return crate::format::drive_label(&drive.drive_type, &drive.label, part, i18n);
            }
        }
    }
    part.to_string()
}

/// The mounted volume or network share holding `path` (Linux), whose mount folder
/// (`/run/media/user/4E72…`, a GVfs socket) means nothing to users: the breadcrumb starts
/// there, under the volume's name, as Nautilus's. `/` keeps its folders. On Windows, the
/// phone holding it.
fn mount_root<'a>(
    path: &str,
    view: &'a OxydeApp,
) -> Option<&'a oxyde_platform_api::models::DriveInfo> {
    if cfg!(target_os = "windows") {
        return view
            .places
            .portable_devices
            .iter()
            .find(|device| std::path::Path::new(path).starts_with(&device.path));
    }
    view.places
        .drives
        .iter()
        .filter(|drive| {
            let named = if drive.drive_type == "remote" {
                drive.remote_path.is_some()
            } else {
                drive.path != "/"
            };
            named && std::path::Path::new(path).starts_with(&drive.path)
        })
        .max_by_key(|drive| drive.path.len())
}

fn breadcrumb_root_icon(path: &str, view: &OxydeApp) -> &'static str {
    if path == "trash://" || path.starts_with("trash:\\\\") {
        return "icons/trash-sidebar.svg";
    }
    if path == "__network_vincinity__" {
        return "icons/globe.svg";
    }
    if crate::platform::is_wsl_path(path) {
        return "icons/box.svg";
    }
    if crate::platform::platform().is_portable_path(path) {
        return "icons/smartphone.svg";
    }
    if path.starts_with("\\\\")
        || path.starts_with("::{")
        || path.starts_with('?')
        || crate::platform::platform().is_remote_uri(path)
    {
        return "icons/network.svg";
    }
    if crate::app::duplicate_tab::is_duplicates_path(path) {
        return "icons/files.svg";
    }
    if path.starts_with("search://") {
        return "icons/search.svg";
    }

    if let Some(drive) = view
        .places
        .drives
        .iter()
        .filter(|drive| {
            std::path::Path::new(path)
                .ancestors()
                .any(|ancestor| crate::paths::paths_match(&ancestor.to_string_lossy(), &drive.path))
        })
        .max_by_key(|drive| drive.path.len())
    {
        return crate::components::icons::drive_icon_path(drive);
    }

    "icons/hard-drive.svg"
}

/// The widths of a pane from which the Recycle Bin's buttons have their words, in the
/// language that needs the most room.
const TRASH_WORDED_FROM: f32 = 640.0;
const TRASH_WORDED_SELECTED_FROM: f32 = 820.0;

pub fn render_top_bar(
    view: &OxydeApp,
    pane_id: String,
    handle: Entity<OxydeApp>,
    _cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let pane = view.state.layout.find_pane(&pane_id).expect("pane exists");
    let active_tab = pane.active_tab();
    let current_path = active_tab.path.clone();
    let breadcrumb_scroll = active_tab.breadcrumb_scroll.clone();
    let breadcrumb_viewport_width = active_tab.breadcrumb_viewport_width.clone();
    let root_icon = breadcrumb_root_icon(&current_path, view);
    let is_trash_path = current_path == "trash://" || current_path.starts_with("trash:\\\\");
    let is_network_neighborhood = current_path == "__network_vincinity__";
    let special_path_label = special_location_label(&current_path, _cx.i18n());
    let theme = *_cx.theme();

    // A volume or a GVfs share starts at its mount, named as in the sidebar, as Nautilus
    // shows it; the field shows the whole path while editing.
    let share = mount_root(&current_path, view);
    let path_parts: Vec<&str> = if special_path_label.is_some() {
        vec![current_path.as_str()]
    } else if let Some(share) = share {
        std::iter::once(share.path.as_str())
            .chain(
                current_path
                    .get(share.path.len()..)
                    .unwrap_or_default()
                    .split(std::path::is_separator)
                    .filter(|s| !s.is_empty()),
            )
            .collect()
    } else {
        current_path
            .split(std::path::is_separator)
            .filter(|s: &&str| !s.is_empty())
            .collect()
    };
    let total_parts = path_parts.len();
    let breadcrumb_path_changed = *active_tab.breadcrumb_scroll_path.borrow() != current_path;
    if breadcrumb_path_changed {
        let previous = active_tab
            .breadcrumb_scroll_path
            .replace(current_path.clone());
        breadcrumb_glide::start(
            &active_tab.breadcrumb_glide,
            &previous,
            &current_path,
            &breadcrumb_scroll,
        );
        if total_parts == 0 {
            breadcrumb_scroll.set_offset(point(px(0.0), px(0.0)));
        }
        // The scroll handle's dimensions are updated during prepaint.
        _cx.notify();
    }

    let can_go_back = !active_tab.back_stack.is_empty();
    let can_go_forward = !active_tab.forward_stack.is_empty();

    let history_state = view.history.summary();
    let has_undo_entry = history_state.undo.is_some();
    let undo_blocked = history_state.undo_blocked;
    let can_undo = has_undo_entry && undo_blocked.is_none();
    let can_redo = history_state.redo.is_some();
    let parent_path = if special_path_label.is_none() {
        crate::paths::parent_location(&current_path, &view.places.drives)
    } else {
        None
    };
    let selected = !active_tab.selected_paths.is_empty();
    // A folder, an archive's included: neither the Recycle Bin, nor search results, nor a
    // network listing, which hold no folder to write in.
    let folder = special_path_label.is_none() && !crate::paths::is_network_listing(&current_path);
    // Entries a paste can read: not servers, devices nor shares by URI.
    let copyable = !is_trash_path && !crate::paths::is_network_place(&current_path);
    // Nothing can be written here: write actions hide, and New folder stays disabled, unless
    // an administrator can still be asked for.
    let read_only = view.is_read_only_location(&pane_id, &current_path);
    let refuses_changes = view.refuses_changes(&pane_id, &current_path);
    let keeps_entries = refuses_changes && !view.only_deletes_in(&current_path);
    // Others' entries in a sticky folder (`/tmp`) can be neither cut nor removed, nor the
    // folders the system needs.
    let selection_locked = !active_tab.undeletable_entries.is_empty()
        && active_tab
            .selected_paths
            .iter()
            .any(|path| active_tab.undeletable_entries.contains(path))
        || read_only && crate::app::OxydeApp::selects_system_folder(active_tab);

    let undo_tooltip = history_state.undo.map(|operation| {
        super::history_actions::operation_label(_cx.i18n(), Message::UndoOperation, operation)
    });
    let redo_tooltip = history_state.redo.map(|operation| {
        super::history_actions::operation_label(_cx.i18n(), Message::RedoOperation, operation)
    });
    let is_search = active_tab.is_search();
    // The other searches are changed in the windows of their criteria.
    let shows_quick_search = !is_network_neighborhood
        && !current_path.starts_with("::{")
        // Searches read files through their paths.
        && !crate::platform::platform().is_portable_path(&current_path)
        && !active_tab.is_duplicates()
        && !active_tab.is_advanced_search();
    // The actions bar below takes the folder and selection actions; the navigation,
    // the Recycle Bin's and the quick search's stay here.
    let action_bar = view.action_bar_shown();
    // A quick search result opens in its folder.
    let located = (active_tab.quick_search.is_some() && active_tab.selected_paths.len() == 1)
        .then(|| active_tab.selected_paths.iter().next().cloned())
        .flatten()
        .filter(|path| std::path::Path::new(path).parent().is_some());
    // Shared constants for consistent look
    let icon_active = theme.text;
    let icon_disabled = theme.icon_disabled;
    let hover_bg: Hsla = theme.control_hover;
    let crumb_sep: Hsla = theme.text_muted; // Slashes open the directory menu.
    let crumb_parent: Hsla = theme.text_muted; // parent segments — readable but recessed
    let crumb_current = theme.text; // current segment — full brightness

    div()
        .h(crate::style::NAV_BAR_HEIGHT)
        .flex_none()
        .text_size(rems(0.8125))
        .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
        .w_full()
        .flex()
        .items_center()
        // The quick search's cell closes the bar at its right edge, as a search's buttons.
        .when(!shows_quick_search && !is_search, |bar| bar
            .pr(rems(0.25))
            .when(view.breadcrumb_editing && view.breadcrumb_pane_id.as_deref() == Some(pane_id.as_str()), |bar| bar.pr(rems(0.5))))
        .bg(theme.surface)
        .border_b(rems(0.0625))
        .border_color(theme.border)
        .child(
            div()
                .h_full()
                .flex()
                .items_center()
                .child({
                    let mut btn = bar_button::fill(bar_button::cell("back-btn", crate::style::NAV_BAR_HEIGHT), can_go_back, false, theme);

                    if can_go_back {
                        let p_id = pane_id.clone();
                        btn = btn
                            .fixed_tooltip(Tooltip::with_shortcut(_cx.i18n().text(Message::Back), Some(Command::Back.label(_cx.i18n()).into())))
                            .on_mouse_down(MouseButton::Left, {
                                let h = handle.clone();
                                move |_, _, cx| { h.update(cx, |v: &mut OxydeApp, cx| v.go_back(&p_id, cx)); }
                            });
                        // A right click lists the locations to reach in one step.
                        btn = btn.on_mouse_down(MouseButton::Right, {
                            let (h, p_id) = (handle.clone(), pane_id.clone());
                            move |event, _, cx| {
                                cx.stop_propagation();
                                let menu = h.clone();
                                h.update(cx, |v: &mut OxydeApp, cx| history_menu::open(v, menu, &p_id, false, event.position, cx));
                            }
                        });
                    }

                    btn.child(bar_button::icon("icons/arrow-left.svg", bar_button::icon_color(can_go_back, false, theme)))
                })
                .child({
                    let mut btn = bar_button::fill(bar_button::cell("forward-btn", crate::style::NAV_BAR_HEIGHT), can_go_forward, false, theme);

                    if can_go_forward {
                        let p_id = pane_id.clone();
                        btn = btn
                            .fixed_tooltip(Tooltip::with_shortcut(_cx.i18n().text(Message::Forward), Some(Command::Forward.label(_cx.i18n()).into())))
                            .on_mouse_down(MouseButton::Left, {
                                let h = handle.clone();
                                move |_, _, cx| { h.update(cx, |v: &mut OxydeApp, cx| v.go_forward(&p_id, cx)); }
                            });
                        // A right click lists the locations to reach in one step.
                        btn = btn.on_mouse_down(MouseButton::Right, {
                            let (h, p_id) = (handle.clone(), pane_id.clone());
                            move |event, _, cx| {
                                cx.stop_propagation();
                                let menu = h.clone();
                                h.update(cx, |v: &mut OxydeApp, cx| history_menu::open(v, menu, &p_id, true, event.position, cx));
                            }
                        });
                    }

                    btn.child(bar_button::icon("icons/arrow-right.svg", bar_button::icon_color(can_go_forward, false, theme)))
                })
        )
        .child({
            let mut actions = div().h_full().flex().items_center().flex_shrink_0();
            let permanent_delete = view.shift_delete || view.pane_delete_is_permanent(&pane_id);
            let mut has_previous = false;
            // A selection adds its two buttons to the Recycle Bin's.
            let trash_worded = view.pane_spans(&pane_id, if selected { TRASH_WORDED_SELECTED_FROM } else { TRASH_WORDED_FROM });
            for (visible, id, icon, label, tip, action) in [
                (true, "up-btn", "icons/arrow-up.svg", Message::Up, Command::Up.label(_cx.i18n()), 0u8),
                (folder, "new-folder-btn", "icons/folder-plus.svg", Message::NewFolder, Command::NewFolder.label(_cx.i18n()), 11),
                (!is_trash_path && has_undo_entry, "undo-btn", "icons/undo-2.svg", Message::Undo,
                    match undo_blocked {
                        Some(oxyde_fs::models::transaction::UndoBlock::Overwrite) => _cx.i18n().text(Message::UndoOverwriteUnavailable).to_string(),
                        Some(oxyde_fs::models::transaction::UndoBlock::Archive) => _cx.i18n().text(Message::UndoArchiveUnavailable).to_string(),
                        Some(oxyde_fs::models::transaction::UndoBlock::Portable) => _cx.i18n().text(Message::UndoPortableUnavailable).to_string(),
                        Some(oxyde_fs::models::transaction::UndoBlock::Closed) => _cx.i18n().text(Message::UndoClosedUnavailable).to_string(),
                        None => undo_tooltip.clone().unwrap_or_default(),
                    }, 1),
                (!is_trash_path && can_redo, "redo-btn", "icons/redo-2.svg", Message::Redo, redo_tooltip.clone().unwrap_or_default(), 2),
                (selected && !view.trash_busy && !refuses_changes && !selection_locked, "cut-btn", "icons/scissors.svg", Message::Cut, Command::Cut.label(_cx.i18n()), 3),
                (selected && copyable, "copy-btn", "icons/copy.svg", Message::Copy, Command::Copy.label(_cx.i18n()), 4),
                (folder && view.offers_paste(&pane_id, &active_tab.path) && !refuses_changes, "paste-btn", "icons/clipboard-paste.svg", Message::Paste, Command::Paste.label(_cx.i18n()), 5),
                (selected && !is_trash_path && !keeps_entries && !selection_locked,
                    "delete-btn", if permanent_delete { "icons/trash-off.svg" } else { "icons/trash.svg" },
                    if permanent_delete { Message::TrashDeletePermanent } else { Message::Delete }, String::new(), 6),
                (active_tab.quick_search.is_some(), "file-location-btn", "icons/folder-search.svg", Message::OpenFileLocation, String::new(), 12),
                (is_trash_path && selected, "trash-restore-btn", "icons/rotate-ccw.svg", Message::TrashRestoreSelection, String::new(), 8),
                (is_trash_path && selected, "trash-delete-btn", "icons/trash-off.svg", Message::TrashDeletePermanent, String::new(), 7),
                (is_trash_path, "trash-restore-all-btn", "icons/rotate-ccw.svg", Message::TrashRestoreAll, String::new(), 9),
                (is_trash_path, "trash-delete-all-btn", "icons/trash-off.svg", Message::TrashDeleteAll, String::new(), 10),
            ] {
                if !visible || (action_bar && !matches!(action, 0 | 8 | 9 | 10 | 12)) { continue; }
                let enabled = (action != 0 || parent_path.is_some())
                    && (action != 11 || !refuses_changes)
                    && (action != 12 || located.is_some())
                    && (action != 1 || can_undo)
                    && (!matches!(action, 1 | 2) || !view.history_operation_in_progress)
                    && (!(7..=10).contains(&action) || (!view.trash_busy && (action < 9 || !active_tab.files.is_empty())));
                let labelled = trash_worded && matches!(action, 8 | 9 | 10);
                let mut button = bar_button::cell(id, crate::style::NAV_BAR_HEIGHT)
                    .when(action == 1, |d| d.fixed_tooltip(Tooltip::with_shortcut_and_meta(
                        _cx.i18n().text(label), Command::Undo.label(_cx.i18n()), tip.clone())))
                    .when(action == 2, |d| d.fixed_tooltip(Tooltip::with_shortcut_and_meta(
                        _cx.i18n().text(label), Command::Redo.label(_cx.i18n()), tip.clone())))
                    .when(action == 6, |d| d.fixed_tooltip(Tooltip::for_delete(handle.clone(), pane_id.clone())))
                    .when(!matches!(action, 1 | 2 | 6) && !labelled, |d| d.fixed_tooltip(Tooltip::with_shortcut(_cx.i18n().text(label),
                        (!tip.is_empty()).then(|| SharedString::from(tip)))));
                if enabled {
                    let h = handle.clone();
                    let p = pane_id.clone();
                    let parent = parent_path.clone();
                    let located = located.clone();
                    button = bar_button::fill(button, true, false, theme)
                        .on_mouse_down(MouseButton::Left, move |event, _, cx| {
                            h.update(cx, |this, cx| {
                                this.shift_delete = event.modifiers.shift;
                                this.activate_pane(&p, cx);
                                match action {
                                    0 => { if let Some(parent) = &parent { this.navigate_to(&p, parent.clone(), cx); } }
                                    1 => this.execute_undo(cx),
                                    2 => this.execute_redo(cx),
                                    3 => this.execute_couper(cx),
                                    4 => this.execute_copier(cx),
                                    5 => this.execute_coller(cx),
                                    7 => this.execute_trash_action(false, false, cx),
                                    8 => this.execute_trash_action(true, false, cx),
                                    9 => this.execute_trash_action(true, true, cx),
                                    10 => this.execute_trash_action(false, true, cx),
                                    11 => this.create_new_folder(&p, cx),
                                    12 => { if let Some(path) = &located { this.reveal_item(&p, path.clone(), cx); } }
                                    _ => this.execute_supprimer(cx),
                                }
                                cx.notify();
                            });
                        });
                }
                let color = if !enabled { icon_disabled } else if matches!(action, 7 | 10) || (action == 6 && permanent_delete) { theme.error } else { icon_active };
                // Restoring and the whole-bin actions carry their label where the pane has room;
                // the latter sit after a separator.
                if action == 9 && has_previous {
                    actions = actions.child(crate::elements::separator::vertical(theme.border));
                }
                // The button names the action alone, its tooltip also what it applies to.
                let label = if action == 8 { Message::TrashRestore } else { label };
                has_previous = true;
                actions = actions.child(button.child(bar_button::icon(icon, color))
                    .when(labelled, |button| bar_button::labelled(button, rems(0.375)).text_size(rems(0.8125)).text_color(color)
                        .child(_cx.i18n().text(label))));
            }
            actions
        })
        // The Recycle Bin shows its actions instead of a breadcrumb.
        .when(!is_trash_path, |bar| bar
        // The only separator divides the actions from the breadcrumb.
        .child(crate::elements::separator::vertical(theme.border))
        .child(
            div()
                .flex()
                .items_center()
                .flex_1()
                .min_w_0()
                .overflow_hidden()
                .when(view.breadcrumb_editing && view.editing_view.is_some() && view.breadcrumb_pane_id.as_deref() == Some(pane_id.as_str()), |bar| {
                    if let Some(input) = view.editing_view.clone() {
                        // The input draws its own frame, red while the path is refused.
                        let field_shell = div()
                            .flex_1()
                            .min_w_0()
                            .h(crate::components::input::BAR_FIELD_HEIGHT)
                            .flex()
                            .items_center()
                            .child(input.clone());
                        if view.breadcrumb_invalid {
                            let animation_id = SharedString::from(format!("breadcrumb-shake-{}", view.breadcrumb_shake_id));
                            bar.child(field_shell.with_animation(
                                animation_id,
                                Animation::new(std::time::Duration::from_millis(300)),
                                |field_shell, delta| {
                                    let amplitude = (1.0 - delta) * logical(8.0);
                                    let offset = (delta * std::f32::consts::PI * 6.0).sin() * amplitude;
                                    field_shell.relative().left(px(offset))
                                },
                            ))
                        } else {
                            bar.child(field_shell)
                        }
                    } else { bar }
                })
                .when(
                    !(view.breadcrumb_editing
                        && view.editing_view.is_some()
                        && view.breadcrumb_pane_id.as_deref() == Some(pane_id.as_str())),
                    |bar| {
                    if is_search {
                        return bar.child(view.render_search_location(&pane_id, _cx));
                    }
                    let separator = if current_path.contains("://") { '/' } else { std::path::MAIN_SEPARATOR };
                    let mut accumulated_path = if current_path.starts_with("\\\\") || current_path.starts_with("//") {
                        format!("{separator}{separator}")
                    } else if current_path.starts_with('/') {
                        separator.to_string()
                    } else {
                        String::new()
                    };
                    let mut elements: Vec<AnyElement> = Vec::new();
                    // A verbatim path (`\\?\UNC\server\share`, `\\?\C:\`) shows from its server or
                    // drive: its prefix is not a folder.
                    let hidden = if current_path.starts_with(r"\\?\UNC\") { 2 }
                        else if current_path.starts_with(r"\\?\") { 1 } else { 0 };

                    for (index, part) in path_parts.iter().enumerate() {
                        let p_id = pane_id.clone();
                        let is_last = index == total_parts - 1;

                        if index == 0 && special_path_label.is_some() {
                            accumulated_path = current_path.clone();
                        } else if index == 0 && share.is_some() {
                            accumulated_path = part.to_string();
                        } else if index == 0 && part.ends_with(':') && current_path.contains("://") {
                            // A scheme (smb:, sftp:) keeps both slashes of its URI.
                            accumulated_path = format!("{part}//");
                        } else if index == 0 && part.ends_with(':') && cfg!(windows) {
                            accumulated_path = format!("{}{separator}", part);
                        } else {
                            if !accumulated_path.is_empty() && !accumulated_path.ends_with(separator) {
                                accumulated_path.push(separator);
                            }
                            accumulated_path.push_str(part);
                        }

                        let level_path = accumulated_path.clone();
                        if index < hidden {
                            continue;
                        }

                        // Separator opening the folder's menu (not before the first element)
                        if index > hidden {
                            let mut parent_path = level_path.clone();
                            if parent_path.ends_with(part) {
                                parent_path = parent_path[..parent_path.len() - part.len()].to_string();
                            }
                            let open = view.breadcrumb_menu.as_ref()
                                .is_some_and(|(pane, path, current, _)| *pane == p_id && *path == parent_path && *current == index);
                            elements.push(
                               div()
                                   .relative()
                                   .flex_none()
                                   .child({
                                       let pane = p_id.clone(); let path = parent_path.clone();
                                       let test_pane = pane.clone(); let test_path = path.clone();
                                       crate::components::popup::anchored_surface(format!("breadcrumb-menu-{}-{index}", p_id), handle.clone(),
                                           move |view| view.breadcrumb_menu.as_ref().is_some_and(|(pane, path, current, _)| *pane == test_pane && *path == test_path && *current == index),
                                           move |view, _, cx| breadcrumb_menu::render(view, cx.entity(), &pane, &path, index),
                                           |view, _, cx| { view.breadcrumb_menu = None; cx.notify(); })
                                   })
                                   .child(
                                       div()
                                           .id(SharedString::from(format!("chevron-btn-{}-{}", p_id, index)))
                                           .h(crate::style::CRUMB_HEIGHT)
                                           .w(rems(1.125))
                                           .flex()
                                           .items_center()
                                           .justify_center()
                                           .rounded(crate::style::CRUMB_RADIUS)
                                           .text_color(crumb_sep)
                                           // The fill stays while its menu is open.
                                           .when(open, |chevron| chevron.bg(hover_bg))
                                           .hover(move |s| s.bg(hover_bg))
                                           // The path's own separator: a backslash on Windows, a slash in URIs.
                                           .child(SharedString::from(separator.to_string()))
                                           .on_mouse_down(MouseButton::Left, {
                                               let handle = handle.clone();
                                               let pane = p_id.clone();
                                               let path = parent_path.clone();
                                               move |_, _, cx: &mut App| {
                                                   handle.update(cx, |this, cx| this.toggle_breadcrumb_menu(pane.clone(), path.clone(), index, cx));
                                               }
                                           })
                                   )
                                   // Where owned menu windows are not available, the menu draws in this window.
                                   .when(open && !crate::components::popup::supported_source(&handle, _cx), |chevron| {
                                       chevron.child(deferred(anchored().anchor(Anchor::BottomLeft)
                                           .child(breadcrumb_menu::render(view, handle.clone(), &p_id, &parent_path, index))))
                                   })
                                   .into_any_element()
                            );
                        }

                        // Breadcrumb segment label
                        let target_path = level_path.clone();
                        let seg_color = if is_last { crumb_current } else { crumb_parent };

                        let display_label = if index == hidden {
                            if let Some(label) = special_path_label.as_ref() {
                                label.clone()
                            } else if let Some(share) = share {
                                crate::format::drive_name(share, _cx)
                            } else if part.ends_with(':') {
                                drive_display(part, view, _cx.i18n())
                            } else {
                                oxyde_core::utils::path_text::display(part)
                            }
                        } else {
                            oxyde_core::utils::path_text::display(part)
                        };

                        let segment_bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
                        let seg = div()
                            .id(SharedString::from(format!("breadcrumb-{}-{}", p_id, index)))
                            .relative()
                            .child(canvas({ let bounds = segment_bounds.clone(); move |rect, _, _| bounds.set(rect) }, |_, _, _, _| {}).absolute().left_0().top_0().size_full())
                            .flex_none()
                            .h(crate::style::CRUMB_HEIGHT)
                            .px(rems(0.375))
                            .flex()
                            .items_center()
                            .rounded(crate::style::CRUMB_RADIUS)
                            .text_color(seg_color)
                            .when(!is_last, |d| d.hover(move |s| s.text_color(theme.text).bg(hover_bg)))
                            .on_mouse_down(MouseButton::Left, {
                                let h = handle.clone();
                                let p = pane_id.clone();
                                let nav_path = target_path.clone();
                                let is_current = is_last;
                                move |event, window, cx| {
                                    if event.click_count >= 2 {
                                        cx.stop_propagation();
                                        h.update(cx, |this, cx| this.begin_breadcrumb_edit(p.clone(), window, cx));
                                    } else if !is_current {
                                        h.update(cx, |this, cx| this.navigate_to(&p, nav_path.clone(), cx));
                                    }
                                }
                            })
                            .when(!is_last, |d| d.on_mouse_down(MouseButton::Middle, {
                                let h = handle.clone();
                                let p = pane_id.clone();
                                let path = target_path.clone();
                                move |_, _, cx| {
                                    cx.stop_propagation();
                                    h.update(cx, |this, cx| this.add_tab(&p, path.clone(), false, cx));
                                }
                            }))
                            .drag_over::<FileDragData>({
                                let h_over = handle.clone();
                                let tgt = target_path.clone();
                                move |style, data, _, cx| {
                                    if h_over.update(cx, |this, cx| this.note_drag_target(&data.paths, &tgt, cx)) {
                                        return style;
                                    }
                                    style.bg(theme.selection_hover).text_color(theme.text)
                                }
                            })
                            .on_drop({
                                let h_drop = handle.clone();
                                let tgt = target_path.clone();
                                move |data: &FileDragData, _, cx| {
                                    let paths = data.paths.clone();
                                    let target = tgt.clone();
                                    h_drop.update(cx, |this, cx| {
                                        this.execute_file_drop(paths.to_vec(), target, cx);
                                    });
                                }
                            })
                            .on_mouse_down(MouseButton::Right, {
                                let bounds = segment_bounds.clone();
                                let h = handle.clone();
                                let path = target_path.clone();
                                let p = pane_id.clone();
                                move |_, _, cx| {
                                    cx.stop_propagation();
                                    let item = crate::components::dropdown::DropdownItem {
                                        label: cx.i18n().text(crate::i18n::Message::CopyPath).to_string(),
                                        icon: Some(IconName::Route),
                                        badge: None,
                                        stay_open: false,
                                        has_submenu: false,
                                        is_dimmed: false,
                                        is_faded: false,
                                        on_click: std::rc::Rc::new({
                                            let h = h.clone();
                                            let path = path.clone();
                                            move |_, app| {
                                                #[cfg(target_os = "windows")]
                                                let _ = crate::platform::platform().set_clipboard_text(path.clone());
                                                #[cfg(not(target_os = "windows"))]
                                                app.write_to_clipboard(ClipboardItem::new_string(path.clone()));
                                                h.update(app, |this, cx| { this.context_menus.clear(); cx.notify(); });
                                            }
                                        }),
                                        on_hover: None,
                                    };
                                    let mut items = Vec::new();
                                    if !is_last {
                                        items.push(crate::components::dropdown::DropdownItem {
                                            label: cx.i18n().text(Message::OpenNewTab).to_string(),
                                            icon: Some(IconName::RectangleHorizontalPlus),
                                            badge: None,
                                            stay_open: false,
                                            has_submenu: false,
                                            is_dimmed: false,
                                            is_faded: false,
                                            on_click: std::rc::Rc::new({
                                                let h = h.clone();
                                                let path = path.clone();
                                                let p = p.clone();
                                                move |_, app| {
                                                    h.update(app, |this, cx| {
                                                        this.context_menus.clear();
                                                        this.add_tab(&p, path.clone(), false, cx);
                                                    });
                                                }
                                            }),
                                            on_hover: None,
                                        });
                                    }
                                    items.push(item);
                                    let items = crate::components::with_terminal_action(items, h.clone(), &path, cx.i18n());
                                    h.update(cx, |this, cx| {
                                        this.context_menus.clear();
                                        this.context_menus.push(crate::app::ContextMenuInstance {
            shortcuts: false,
            native_bounds: None,
                                            position: point(bounds.get().left(), bounds.get().bottom() + crate::scale::rem_pixels(rems(0.25))),
                                            content: crate::app::ContextMenuContent::Items(items),
                                            scroll_handle: UniformListScrollHandle::new(),
                                            width: px(0.0), open_left: false,
                                            hovered_item: None, native_request_id: None, open_up: false,
                                        });
                                        cx.notify();
                                    });
                                }
                            })
                            .child(display_label);

                        elements.push(seg.into_any_element());
                    }
                    let blank_handle = handle.clone();
                    let blank_pane = pane_id.clone();
                    elements.push(
                        div()
                            .id("breadcrumb-edit-blank")
                            .flex_1()
                            .min_w(rems(1.5))
                            .h_full()
                            .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                                cx.stop_propagation();
                                blank_handle.update(cx, |this, cx| {
                                    this.begin_breadcrumb_edit(blank_pane.clone(), window, cx);
                                });
                            })
                            .into_any_element(),
                    );
                    let wheel_scroll = breadcrumb_scroll.clone();
                    let wheel_handle = handle.clone();
                    let measure_handle = handle.clone();
                    let viewport_width = breadcrumb_viewport_width.clone();
                    let resize_scroll = breadcrumb_scroll.clone();
                    let auto_scroll_to_end = breadcrumb_path_changed;
                    let glide = active_tab.breadcrumb_glide.clone();
                    let wheel_glide = active_tab.breadcrumb_glide.clone();
                    bar.child(
                        div()
                            .w_4()
                            .h_4()
                            .mr_2()
                            .flex()
                            .items_center()
                            .justify_center()
                            .flex_none()
                            .child(svg().path(root_icon).size_4().text_color(crumb_parent)),
                    )
                    .child(div()
                        .relative()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .h_full()
                        .child(canvas(|bounds, _, _| bounds, move |_, bounds: Bounds<Pixels>, window, cx| {
                            measure_handle.update(cx, |_, cx| {
                                {
                                    let available = bounds.size.width.as_f32().max(0.0);
                                    if !breadcrumb_glide::advance(&glide, &resize_scroll, window) && auto_scroll_to_end {
                                        resize_scroll.set_offset(point(-resize_scroll.max_offset().x, px(0.0)));
                                    }
                                    if (viewport_width.get() - available).abs() > 1.0 {
                                        viewport_width.set(available);
                                        // Up to the end, so the editable blank after the
                                        // final segment shows whole, not only that segment.
                                        resize_scroll.set_offset(point(-resize_scroll.max_offset().x, px(0.0)));
                                        cx.notify();
                                    }
                                }
                            });
                        }).absolute().size_full())
                        .child(
                            div()
                                .id(SharedString::from(format!("breadcrumb-scroll-{}", pane_id)))
                                .flex()
                                .flex_1()
                                .min_w_0()
                                .items_center()
                                .h_full()
                                .overflow_x_scroll()
                                .track_scroll(&breadcrumb_scroll)
                                .on_scroll(move |event, window, cx| {
                                    let delta = event.delta.pixel_delta(window.line_height());
                                    let amount = if delta.y.as_f32().abs() > delta.x.as_f32().abs() {
                                        delta.y
                                    } else {
                                        delta.x
                                    };
                                    let max = wheel_scroll.max_offset().x;
                                    if max > px(0.0) && amount != px(0.0) {
                                        breadcrumb_glide::scroll_by(&wheel_glide, &wheel_scroll, amount * 1.5);
                                        wheel_handle.update(cx, |_, cx| cx.notify());
                                    }
                                    // GPUI's default wheel listener otherwise applies an
                                    // unclamped offset, even when the whole path fits.
                                    cx.stop_propagation();
                                })
                                .children(elements),
                        )
                        .child(breadcrumb_fades::render(
                            breadcrumb_scroll.clone(),
                            total_parts.checked_mul(2).and_then(|count| count.checked_sub(2)),
                            theme.surface,
                        )))
                    },
                )
        ))
        .when(is_trash_path, |bar| bar.child(div().flex_1().min_w_0()))
        .map(|bar| {
            let controls = is_search.then(|| view.render_search_controls(&pane_id, _cx));
            if shows_quick_search {
                bar.child(view.render_quick_search_control(&pane_id, controls, _cx))
            } else {
                bar.children(controls)
            }
        })
}

/// The name the navigation bar gives a location that is not a folder path: the trash, the
/// network or a search.
fn special_location_label(path: &str, i18n: &crate::i18n::I18n) -> Option<String> {
    if path == "trash://" || path.starts_with("trash:\\\\") {
        Some(i18n.text(Message::SidebarTrash).to_string())
    } else if path == "__network_vincinity__" {
        Some(i18n.text(Message::SidebarNetwork).to_string())
    } else if path.starts_with("search://") {
        crate::app::search::search_label(path, i18n)
    } else {
        None
    }
}
