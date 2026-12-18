use super::pinned_display_name;
use super::toolbar::{list_cell, rail_button, sidebar_toolbar};
use crate::ui::app::{ContextMenuContent, ContextMenuInstance, OxydeApp, PlaceList};
use crate::ui::components::tooltip::Tooltip;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::ThemeContext;
use crate::ui::workspace::SidebarItem;
use gpui::prelude::*;
use gpui::*;

pub(super) fn render_sidebar_rail(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> Div {
    let theme = *cx.theme();
    // Entries are square cells that touch, as the bars' buttons, as wide as the rail,
    // which follows the actions bar's size.
    let scale = view.action_bar_scale();
    let row = super::rail_width(scale);
    let rail_hover = handle.clone();
    let rail = div()
        .size_full()
        .relative()
        .flex()
        .flex_col()
        .bg(theme.sidebar)
        .rounded_bl(view.window_corners.bottom_left)
        // Resting on another entry closes the pinned menu; its button stops the move.
        .on_mouse_move(move |_, window, cx| super::pinned::close_soon(&rail_hover, window, cx))
        .child(sidebar_toolbar(view, handle.clone(), false, cx));
    let mut entries = div()
        .id("sidebar-rail-scroll")
        .track_scroll(&view.sidebar_rail_scroll)
        .size_full()
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        // The entries move from under a still pointer: their tooltip would name another.
        .on_scroll(|_, window, cx| crate::ui::components::tooltip::hover::dismiss(window, cx))
        .flex()
        .flex_col()
        .pb_2();
    let current_path = view
        .state
        .layout
        .find_pane(&view.state.active_pane_id)
        .map(|pane| pane.active_tab().path.clone());
    // Volumes and Home stand for everything beneath them: only the deepest one that
    // holds the current folder lights, so the root does not light with every mount.
    let owner = current_path.as_deref().and_then(|current| {
        let roots = view
            .state
            .sidebar_items
            .iter()
            .filter_map(|item| match item {
                SidebarItem::Drive { drive, .. } => Some(drive.path.as_str()),
                SidebarItem::Pinned { item } if item.name.is_empty() => Some(item.path.as_str()),
                _ => None,
            });
        deepest_root(current, roots).map(str::to_string)
    });
    for item in super::visible_sidebar_items(
        &view.state.sidebar_items,
        view.show_hidden,
        view.show_system,
        view.show_network(),
    ) {
        // Sections part as in the expanded tree.
        if let SidebarItem::Header = item {
            entries =
                entries.child(crate::ui::elements::separator::horizontal(theme.border).px_2());
            continue;
        }
        // The favorites and the pinned folders open their menu from a button of their own,
        // where their entry stands in the expanded tree.
        match item {
            SidebarItem::Favorites { .. } => {
                entries =
                    entries.child(list_button(handle.clone(), PlaceList::Favorites, scale, cx));
                continue;
            }
            SidebarItem::PinnedGroup { .. } => {
                entries = entries.child(list_button(handle.clone(), PlaceList::Pinned, scale, cx));
                continue;
            }
            SidebarItem::Favorite { .. } => continue,
            _ => {}
        }
        // An unmounted volume mounts on a click, as its row in the tree, and has its menu.
        if let SidebarItem::Volume { volume } = item {
            let label = super::volume_row::name(volume, cx);
            let id = volume.id.clone();
            let mount = handle.clone();
            let menu = handle.clone();
            let menu_item = item.clone();
            let menu_open = view.sidebar_menu_on(item);
            let icon = if volume.removable {
                "icons/usb.svg"
            } else {
                "icons/hard-drive.svg"
            };
            entries = entries.child(
                rail_button(
                    handle.clone(),
                    format!("rail-volume-{}", volume.id),
                    Tooltip::text(label),
                    None,
                    None,
                    theme,
                    false,
                    scale,
                    move |_, _, cx| {
                        mount.update(cx, |this, cx| {
                            this.mount_volume(id.clone(), crate::ui::app::AfterMount::Open, cx)
                        })
                    },
                    cx,
                )
                .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                    cx.stop_propagation();
                    menu.update(cx, |this, _| this.pinned_rail_open = None);
                    super::menus::open_item_menu(&menu_item, menu.clone(), event.position, cx);
                })
                // Muted, as its row in the tree, apart from the mounted drives.
                .child(
                    crate::ui::elements::bar_button::icon(icon, theme.text_muted).size(rems(scale)),
                )
                .when(menu_open, |d| {
                    d.relative()
                        .bg(theme.control_hover)
                        .child(super::selection_outline(theme.accent))
                })
                .w_full()
                .h(row),
            );
            continue;
        }
        let (path, label, icon, text) = match item {
            SidebarItem::Drive { drive, .. } => (
                drive.path.clone(),
                crate::ui::format::drive_name(drive, cx),
                drive_letter(&drive.path)
                    .is_none()
                    .then(|| crate::ui::components::icons::drive_icon_path(drive)),
                drive_letter(&drive.path),
            ),
            SidebarItem::CloudRoot { item } => (
                item.path.clone(),
                item.name.clone(),
                Some("icons/cloudy.svg"),
                None,
            ),
            SidebarItem::Linux { .. } => (
                oxyde_lib::platform::WSL_ROOT.to_string(),
                cx.i18n().text(Message::SidebarLinux).to_string(),
                Some("icons/box.svg"),
                None,
            ),
            SidebarItem::Pinned { item }
                if item.path == "__network_vincinity__"
                    || item.path == "trash://"
                    || item.name.is_empty() =>
            {
                (
                    item.path.clone(),
                    pinned_display_name(item, cx.i18n()),
                    Some(if item.path == "trash://" {
                        "icons/trash-sidebar.svg"
                    } else if item.name.is_empty() {
                        "icons/house.svg"
                    } else {
                        "icons/globe.svg"
                    }),
                    None,
                )
            }
            _ => continue,
        };
        let is_home = matches!(item, SidebarItem::Pinned { item } if item.name.is_empty());
        let h = handle.clone();
        let middle = handle.clone();
        let middle_path = path.clone();
        let menu = handle.clone();
        let menu_path = path.clone();
        let menu_item = item.clone();
        // Its menu is open: marked as the tree marks the entry, since a right click
        // does not open it.
        let menu_open = view.sidebar_menu_on(item);
        let is_drive = matches!(item, SidebarItem::Drive { .. });
        let tooltip: Box<dyn Fn(&mut Window, &mut App) -> AnyView> = match item {
            SidebarItem::Drive { drive, .. } => Box::new(Tooltip::for_drive(label, drive.clone())),
            _ => Box::new(Tooltip::text(label)),
        };
        let selected = if is_drive || is_home {
            owner.as_deref().is_some_and(|owner| owner == path)
        } else {
            current_path
                .as_deref()
                .is_some_and(|current| crate::ui::paths::paths_match(current, &path))
        };
        entries = entries.child(
            rail_button(
                handle.clone(),
                format!("rail-{path}"),
                tooltip,
                icon,
                text,
                theme,
                selected,
                scale,
                move |_, _, cx| {
                    h.update(cx, |this, cx| {
                        this.context_menus.clear();
                        let id = this.state.active_pane_id.clone();
                        this.navigate_to(&id, path.clone(), cx);
                    });
                },
                cx,
            )
            .w_full()
            .h(row)
            .on_mouse_down(MouseButton::Middle, move |_, window, cx| {
                cx.stop_propagation();
                crate::ui::components::tooltip::hover::dismiss(window, cx);
                middle.update(cx, |this, cx| {
                    this.pinned_rail_open = None;
                    this.context_menus.clear();
                    let pane = this.state.active_pane_id.clone();
                    this.add_tab(&pane, middle_path.clone(), false, cx);
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, _, cx| {
                cx.stop_propagation();
                let items = match &menu_item {
                    SidebarItem::Drive { drive, .. } => super::menus::drive_menu_with_image(
                        cx,
                        menu.clone(),
                        menu_path.clone(),
                        oxyde_lib::platform::platform().volumes().actions(drive),
                        drive.drive_type == "remote",
                    ),
                    SidebarItem::Linux { .. } => {
                        super::menus::linux_context_menu(cx.i18n(), menu.clone())
                    }
                    _ => super::menus::location_context_menu(
                        cx.i18n(),
                        menu.clone(),
                        menu_path.clone(),
                    ),
                };
                let expand = cx.i18n().text(Message::ExpandAll);
                let collapse = cx.i18n().text(Message::CollapseAll);
                // Re-section after filtering so no empty section remains.
                let items = super::super::context_menu_sections(
                    items
                        .into_iter()
                        .filter(|item| {
                            item.label != expand.as_ref() && item.label != collapse.as_ref()
                        })
                        .collect(),
                    cx.i18n(),
                );
                let scroll_handle = UniformListScrollHandle::new();
                menu.update(cx, |this, cx| {
                    this.pinned_rail_open = None;
                    this.mark_sidebar_menu(&menu_item, &scroll_handle);
                    this.context_menus.clear();
                    this.context_menus.push(ContextMenuInstance {
                        shortcuts: false,
                        native_bounds: None,
                        position: event.position,
                        content: ContextMenuContent::Items(items),
                        scroll_handle,
                        width: px(0.0),
                        open_left: false,
                        hovered_item: None,
                        native_request_id: None,
                        open_up: false,
                    });
                    cx.notify();
                });
            })
            .when(is_drive && icon.is_none(), |d| {
                // The letter stands for the drive's icon: it scales as the icons do.
                d.font_weight(FontWeight::BOLD)
                    .text_size(rems(0.75 * scale))
            })
            .when(menu_open, |d| {
                d.relative()
                    .when(!selected, |d| d.bg(theme.control_hover))
                    .child(super::selection_outline(theme.accent))
            }),
        );
    }
    // Mark the fixed header edge only once entries have scrolled beneath it.
    let scrolled = crate::ui::components::scrollbar::scrolled_from_top(&view.sidebar_rail_scroll);
    // Leaving the rail closes the pinned menu too, unless the pointer reaches the menu.
    let leave = handle.clone();
    // One tooltip session for the entries: leaving the rail ends it.
    let rail = rail.child(crate::ui::components::tooltip::hover::region_container(
        handle.clone(),
        crate::ui::components::tooltip::hover::HoverRegion::Rail,
        px(0.0),
        px(0.0),
        cx,
    ));
    let rail = rail.child(
        div()
            .id("sidebar-rail-hover")
            .absolute()
            .inset_0()
            .on_hover(move |hovered, window, cx| {
                if !hovered {
                    super::pinned::close_soon(&leave, window, cx);
                }
            }),
    );
    rail.child(
        div()
            .relative()
            .flex_1()
            .min_h_0()
            .child(entries)
            .when(scrolled, |d| {
                d.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(rems(0.0625))
                        .bg(theme.border),
                )
            }),
    )
}

/// The button that opens the menu of the pinned folders or of the favorites, on a
/// click or once the pointer rests on it.
fn list_button(
    handle: Entity<OxydeApp>,
    list: PlaceList,
    scale: f32,
    cx: &mut Context<OxydeApp>,
) -> Div {
    let theme = *cx.theme();
    let icon = match list {
        PlaceList::Pinned => "icons/pin.svg",
        PlaceList::Favorites => "icons/star.svg",
    };
    let key = super::pinned::anchor_key(list);
    let h = handle.clone();
    // No tooltip: the menu is headed with the list's name.
    div().w_full().child(
        list_cell(key.into(), icon, theme, scale, move |_, _, cx| {
            crate::ui::components::popup::hover::cancel(cx);
            h.update(cx, |this, cx| {
                this.context_menus.clear();
                // The click that follows a hover keeps the menu it opened.
                let by_hover = std::mem::take(&mut this.pinned_rail_by_hover);
                if by_hover && this.pinned_rail_open == Some(list) {
                    this.pinned_rail_kept = true;
                } else if this.pinned_rail_open == Some(list) {
                    this.pinned_rail_open = None;
                } else {
                    // Switching from the other list's menu: the compositor's dismissal of
                    // that click must not close the menu now showing this one. Windows
                    // sends none for a click in the main window.
                    this.pinned_rail_kept =
                        cfg!(not(target_os = "windows")) && this.pinned_rail_open.is_some();
                    this.pinned_rail_open = Some(list);
                }
                cx.notify();
            })
        })
        .w_full()
        .h(super::rail_width(scale))
        .relative()
        .on_mouse_move({
            let rest = handle.clone();
            move |_, window, cx| {
                cx.stop_propagation();
                super::pinned::rest_to_open(&rest, list, window, cx);
            }
        })
        .on_hover({
            let enter = handle.clone();
            move |hovered, window, cx| {
                if *hovered {
                    super::pinned::enter_to_open(&enter, list, window, cx);
                }
            }
        })
        .child(super::pinned::record_anchor(handle.clone(), list)),
    )
}

/// The deepest of `roots` that holds `path`, as a mount table resolves a file's volume.
fn deepest_root<'a>(path: &str, roots: impl IntoIterator<Item = &'a str>) -> Option<&'a str> {
    let path = std::path::Path::new(path);
    roots
        .into_iter()
        .filter(|root| crate::ui::paths::path_within(path, std::path::Path::new(root)))
        .max_by_key(|root| std::path::Path::new(root).components().count())
}

/// Windows drives show their letter; volumes without one show their type icon.
fn drive_letter(path: &str) -> Option<String> {
    let mut chars = path.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), Some(':')) if letter.is_ascii_alphabetic() => {
            Some(letter.to_ascii_uppercase().to_string())
        }
        _ => None,
    }
}

#[cfg(test)]
#[path = "tests/rail_tests.rs"]
mod tests;
