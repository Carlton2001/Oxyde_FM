//! The collapsed rail's menus of pinned and favorite folders, one open at a time.
use super::{menus, pinned_display_name};
use crate::ui::app::{ContextMenuContent, ContextMenuInstance, OxydeApp, PlaceList};
use crate::ui::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// The popup of the menu of `list`, which context menus opened from it attach to.
pub(crate) fn rail_menu_id(list: PlaceList) -> &'static str {
    match list {
        PlaceList::Pinned => "pinned-rail",
        PlaceList::Favorites => "favorites-rail",
    }
}

/// Where the button of `list` records its position.
pub(super) fn anchor_key(list: PlaceList) -> &'static str {
    match list {
        PlaceList::Pinned => "sidebar-pinned",
        PlaceList::Favorites => "sidebar-favorites",
    }
}

pub(crate) fn render_pinned_menu(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let Some(list) = view.pinned_rail_open else {
        return div().into_any_element();
    };
    if crate::ui::components::popup::supported(window, cx) {
        let origin = view
            .context_anchor_points
            .get(anchor_key(list))
            .copied()
            .unwrap_or_default();
        // Include the rail's trailing padding so the menu starts outside
        // the sidebar, while clicks on the button still reach its toggle.
        let bounds = Bounds::new(
            origin,
            size(
                window.rem_size() * 2.5,
                super::RAIL_WIDTH.to_pixels(window.rem_size()),
            ),
        );
        crate::ui::components::popup::show(
            rail_menu_id(list),
            crate::ui::components::popup::PopupAnchor::beside(bounds, false),
            handle.clone(),
            window,
            cx,
            move |view| view.sidebar_collapsed && view.pinned_rail_open == Some(list),
            move |view, window, cx| render_pinned_contents(view, list, cx.entity(), window, cx),
            move |view, _, cx| {
                // The compositor closes a menu on any click outside it, the click on its own
                // button included, after the button has seen it: keep what the button decided,
                // and the other list's menu that a click on its button opened.
                let kept = std::mem::take(&mut view.pinned_rail_kept);
                if !kept && view.pinned_rail_open == Some(list) {
                    view.pinned_rail_open = None;
                }
                cx.notify();
            },
        );
        return div().into_any_element();
    }
    render_pinned_contents(view, list, handle, window, cx)
}

/// Closes the open menu once the pointer rests outside it and its button, unless a
/// context menu opened from one of its entries holds the pointer.
pub(super) fn close_soon(handle: &Entity<OxydeApp>, window: &mut Window, cx: &mut App) {
    if handle.read(cx).pinned_rail_open.is_none() {
        return;
    }
    let close = handle.clone();
    crate::ui::components::popup::hover::intend("pinned-rail-close", window, cx, move |_, cx| {
        close.update(cx, |this, cx| {
            if this.context_menus.is_empty() {
                this.pinned_rail_open = None;
                cx.notify();
            }
        });
    });
}

// Align with the rail's outer edge, including its half-rem trailing padding.
fn menu_position(origin: Point<Pixels>, rem: Pixels) -> Point<Pixels> {
    point(origin.x + rem * 2.5, origin.y)
}

fn render_pinned_contents(
    view: &OxydeApp,
    list: PlaceList,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let theme = *cx.theme();
    let origin = view
        .context_anchor_points
        .get(anchor_key(list))
        .copied()
        .unwrap_or_default();
    // The button's whole cell, square in the rail: a press on its edge is the button's.
    let cell = super::RAIL_WIDTH.to_pixels(window.rem_size());
    let button_bounds = Bounds::new(origin, size(cell, cell));
    let menu = crate::ui::components::select_menu::surface(theme)
        .id(SharedString::from(format!("{}-menu", rail_menu_id(list))))
        .w(rems(17.0))
        .max_h(rems(30.0))
        // Reaching the menu keeps it, whatever entries the pointer crossed on the way;
        // leaving it for anything but its button closes it.
        .on_mouse_move(|_, _, cx| crate::ui::components::popup::hover::cancel(cx))
        .on_hover({
            let handle = handle.clone();
            move |hovered, window, cx| {
                if !hovered {
                    close_soon(&handle, window, cx);
                }
            }
        });
    let icon = match list {
        PlaceList::Pinned => "icons/pin.svg",
        PlaceList::Favorites => "icons/star.svg",
    };
    let mut contents = div()
        .id(SharedString::from(format!("{}-scroll", rail_menu_id(list))))
        .max_h(rems(29.0))
        .overflow_y_scroll();
    // Favorites stay listed whatever their name; pinned folders follow the hidden files.
    let shown = view.place_list(list).iter().filter(|item| {
        list == PlaceList::Favorites || view.show_hidden || !item.name.starts_with('.')
    });
    for (index, item) in shown.enumerate() {
        let path = item.path.clone();
        // A missing favorite opens nothing; its menu still removes it.
        let missing = list == PlaceList::Favorites && view.state.favorites.missing.contains(&path);
        let open = handle.clone();
        let middle = handle.clone();
        let middle_path = path.clone();
        let key_open = handle.clone();
        let key_path = path.clone();
        let key_action = std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
            if missing {
                return;
            }
            key_open.update(cx, |this, cx| {
                this.pinned_rail_open = None;
                let pane = this.state.active_pane_id.clone();
                this.navigate_to(&pane, key_path.clone(), cx);
            });
        });
        let context = handle.clone();
        let context_path = path.clone();
        let name = pinned_display_name(item, cx.i18n());
        contents = contents.child(crate::ui::components::popup::keyboard::item(
            crate::ui::components::select_menu::row(
                div().id((rail_menu_id(list), index)),
                theme,
                false,
            )
            .min_w_0()
            .child(
                svg()
                    .path(icon)
                    .size(rems(1.0))
                    .flex_none()
                    .text_color(theme.text),
            )
            .child(div().flex_1().min_w_0().truncate().child(name.clone()))
            .when(missing, |row| {
                row.opacity(0.5).native_tooltip(Tooltip::with_meta(
                    name,
                    format!(
                        "{path}\n{}",
                        cx.i18n().text(Message::SidebarFavoriteMissing)
                    ),
                ))
            })
            .on_mouse_down(MouseButton::Left, move |_, _, cx| {
                cx.stop_propagation();
                if missing {
                    return;
                }
                open.update(cx, |this, cx| {
                    this.pinned_rail_open = None;
                    let pane = this.state.active_pane_id.clone();
                    this.navigate_to(&pane, path.clone(), cx);
                });
            })
            .on_mouse_down(MouseButton::Middle, move |_, _, cx| {
                cx.stop_propagation();
                if missing {
                    return;
                }
                middle.update(cx, |this, cx| {
                    this.pinned_rail_open = None;
                    let pane = this.state.active_pane_id.clone();
                    this.add_tab(&pane, middle_path.clone(), false, cx);
                });
            })
            .on_mouse_down(MouseButton::Right, move |event, window, cx| {
                cx.stop_propagation();
                let position =
                    crate::ui::components::popup::owner_point(window, cx, event.position);
                let items = match list {
                    PlaceList::Pinned => {
                        menus::pinned_context_menu(cx.i18n(), context.clone(), context_path.clone())
                    }
                    PlaceList::Favorites => menus::favorite_context_menu(
                        cx.i18n(),
                        context.clone(),
                        context_path.clone(),
                        missing,
                    ),
                };
                context.update(cx, |this, cx| {
                    this.context_menus.clear();
                    this.context_menus.push(ContextMenuInstance {
                        native_bounds: None,
                        position,
                        content: ContextMenuContent::Items(items),
                        scroll_handle: UniformListScrollHandle::new(),
                        width: px(0.0),
                        open_left: false,
                        hovered_item: None,
                        native_request_id: None,
                        open_up: false,
                    });
                    cx.notify();
                });
            }),
            key_action,
            None,
            None,
        ));
    }
    let menu = menu
        .child(contents)
        .on_mouse_down_out(move |event, window, cx| {
            let position = crate::ui::components::popup::owner_point(window, cx, event.position);
            if button_bounds.contains(&position) {
                return;
            }
            handle.update(cx, |this, cx| {
                if this.pinned_rail_open == Some(list) {
                    this.pinned_rail_open = None;
                }
                cx.notify();
            });
        });
    if crate::ui::components::popup::is_menu(window, cx) {
        return menu.into_any_element();
    }
    deferred(
        anchored()
            .position(menu_position(origin, window.rem_size()))
            .snap_to_window()
            .child(menu),
    )
    .into_any_element()
}

#[cfg(test)]
#[path = "tests/pinned_tests.rs"]
mod tests;
