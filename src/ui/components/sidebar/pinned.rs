//! The menus of pinned and favorite folders, one open at a time: the collapsed rail's,
//! and each list's beside its folded entry in the expanded sidebar.
use super::{menus, pinned_display_name};
use crate::ui::app::{ContextMenuContent, ContextMenuInstance, OxydeApp, PlaceList};
use crate::ui::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

/// The popup that shows the menu of either list, which context menus opened from it
/// attach to: moving from one list's button to the other's swaps its contents in place
/// instead of closing one window and opening another.
pub(crate) const PLACE_MENU_ID: &str = "place-menu";

/// What keys the elements of the menu of `list`.
fn menu_key(list: PlaceList) -> &'static str {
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
    let supported = crate::ui::components::popup::supported(window, cx);
    let Some(list) = view.shown_place_menu() else {
        // Its window is made ahead, hidden: the menu then opens as fast as a tooltip shows.
        if supported
            && (!view.places.favorites.items.is_empty() || !view.places.pinned_items.is_empty())
        {
            crate::ui::components::popup::prepare_kept(
                PLACE_MENU_ID,
                None,
                handle,
                window,
                cx,
                menu_alive,
                menu_contents,
                menu_closed,
            );
        }
        return div().into_any_element();
    };
    if supported {
        let bounds = anchor_bounds(view, list, window.rem_size());
        crate::ui::components::popup::show_kept(
            PLACE_MENU_ID,
            crate::ui::components::popup::PopupAnchor::beside(bounds, false),
            handle.clone(),
            window,
            cx,
            menu_alive,
            menu_contents,
            menu_closed,
        );
        return div().into_any_element();
    }
    render_pinned_contents(view, list, handle, window, cx)
}

fn menu_alive(view: &OxydeApp) -> bool {
    view.shown_place_menu().is_some()
}

fn menu_contents(
    view: &mut OxydeApp,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    match view.shown_place_menu() {
        Some(list) => render_pinned_contents(view, list, cx.entity(), window, cx),
        None => div().into_any_element(),
    }
}

fn menu_closed(view: &mut OxydeApp, _: &mut Window, cx: &mut Context<OxydeApp>) {
    // The compositor closes a menu on any click outside it, the click on a list's button
    // included, after the button has seen it: keep what the button decided, the other list's
    // menu that a click on its button opened included.
    if !std::mem::take(&mut view.pinned_rail_kept) {
        view.pinned_rail_open = None;
    }
    cx.notify();
}

/// Closes the open menu once the pointer rests outside it and its button, unless a
/// context menu opened from one of its entries holds the pointer.
pub(super) fn close_soon(handle: &Entity<OxydeApp>, window: &mut Window, cx: &mut App) {
    if handle.read(cx).pinned_rail_open.is_none() {
        return;
    }
    let close = handle.clone();
    crate::ui::components::popup::hover::intend(
        "pinned-rail-close",
        window,
        cx,
        move |window, cx| {
            // A menu opens with the pointer position its window had when created, under the
            // pointer: it may report a leave the pointer never made, still on the button.
            if rests_on_button(&close, window, cx) {
                return;
            }
            close.update(cx, |this, cx| {
                if this.context_menus.is_empty() {
                    this.pinned_rail_open = None;
                    cx.notify();
                }
            });
        },
    );
}

/// Whether the pointer rests on what opened the menu on screen, seen from the window
/// that holds it.
fn rests_on_button(handle: &Entity<OxydeApp>, window: &mut Window, cx: &mut App) -> bool {
    let Some(list) = handle.read(cx).pinned_rail_open else {
        return false;
    };
    let on_button = |window: &Window, cx: &App| {
        let bounds = anchor_bounds(handle.read(cx), list, window.rem_size());
        window.is_window_hovered() && bounds.contains(&window.mouse_position())
    };
    match crate::ui::components::popup::owner(window, cx) {
        Some(owner) => owner
            .update(cx, |_, window, cx| on_button(window, cx))
            .unwrap_or(false),
        None => on_button(window, cx),
    }
}

/// Opens the menu of `list` once the pointer rests on what opens it; moving over that
/// while the menu is open keeps it.
pub(super) fn rest_to_open(
    handle: &Entity<OxydeApp>,
    list: PlaceList,
    window: &mut Window,
    cx: &mut App,
) {
    use crate::ui::components::popup::hover;
    match handle.read(cx).pinned_rail_open {
        Some(open) if open == list => {
            hover::cancel(cx);
            return;
        }
        // The other list's menu is open: the pointer moves on to this one at once, as
        // across a menu bar.
        Some(_) => {
            hover::cancel(cx);
            open_under_pointer(handle, list, window, cx);
            return;
        }
        None => {}
    }
    let open = handle.clone();
    hover::intend(
        format!("{}-open", anchor_key(list)),
        window,
        cx,
        move |window, cx| open_under_pointer(&open, list, window, cx),
    );
}

/// Entering what opens the menu of `list` while tooltips are warm opens it at once, as
/// the tooltips themselves follow the pointer from one item to the next.
pub(super) fn enter_to_open(
    handle: &Entity<OxydeApp>,
    list: PlaceList,
    window: &mut Window,
    cx: &mut App,
) {
    let open = handle.read(cx).pinned_rail_open;
    if open == Some(list)
        || open.is_none() && !crate::ui::components::tooltip::hover::warm(window, cx)
    {
        return;
    }
    crate::ui::components::popup::hover::cancel(cx);
    open_under_pointer(handle, list, window, cx);
}

fn open_under_pointer(
    handle: &Entity<OxydeApp>,
    list: PlaceList,
    window: &mut Window,
    cx: &mut App,
) {
    // Not over an inactive window, behind Properties or another tool window: a pointer
    // passing there only highlights, as it does over the rest of the window.
    if !window.is_window_activated()
        && !crate::ui::components::popup::has_interactive_menu(window, cx)
    {
        return;
    }
    handle.update(cx, |this, cx| {
        // Not once the pointer has left, nor once the favorites have unfolded.
        let anchor = anchor_bounds(this, list, window.rem_size());
        if !this.place_menu_available(list) || !anchor.contains(&window.mouse_position()) {
            return;
        }
        this.context_menus.clear();
        this.pinned_rail_open = Some(list);
        this.pinned_rail_by_hover = true;
        cx.notify();
    });
}

/// Records where what opens the menu of `list` lies, filling its parent.
pub(super) fn record_anchor(handle: Entity<OxydeApp>, list: PlaceList) -> impl IntoElement {
    canvas(
        |bounds, _, _| bounds,
        move |_, bounds: Bounds<Pixels>, _, cx| {
            handle.update(cx, |this, _| {
                this.context_anchor_points
                    .insert(anchor_key(list).into(), bounds.origin);
            })
        },
    )
    .absolute()
    .left_0()
    .top_0()
    .size_full()
}

/// What the menu of `list` opens beside: its button's cell in the rail, or its folded
/// entry in the expanded sidebar.
fn anchor_bounds(view: &OxydeApp, list: PlaceList, rem: Pixels) -> Bounds<Pixels> {
    let origin = view
        .context_anchor_points
        .get(anchor_key(list))
        .copied()
        .unwrap_or_default();
    if view.sidebar_collapsed {
        rail_anchor(origin, rem, view.action_bar_scale())
    } else {
        entry_anchor(origin, px(view.sidebar_display_width()), rem)
    }
}

// Include the rail's trailing padding so the menu starts outside the sidebar, while
// clicks on the button still reach its toggle.
fn rail_anchor(origin: Point<Pixels>, rem: Pixels, scale: f32) -> Bounds<Pixels> {
    let side = super::rail_width(scale).to_pixels(rem);
    Bounds::new(origin, size(side + rem * 0.25, side))
}

// The entry's row up to the sidebar's edge and the same trailing padding, whatever the
// sidebar's horizontal scroll.
fn entry_anchor(origin: Point<Pixels>, sidebar_width: Pixels, rem: Pixels) -> Bounds<Pixels> {
    let edge = sidebar_width + rem * 0.25;
    Bounds::new(
        origin,
        size((edge - origin.x).max(px(0.0)), px(super::sidebar_entry_h())),
    )
}

fn render_pinned_contents(
    view: &OxydeApp,
    list: PlaceList,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let theme = *cx.theme();
    // A press on what opened the menu is its own: its toggle or its unfolding.
    let button_bounds = anchor_bounds(view, list, window.rem_size());
    let menu = crate::ui::components::select_menu::surface(theme)
        .id(SharedString::from(format!("{}-menu", menu_key(list))))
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
    // From the rail, whose button has no label, the menu is headed with the list's name,
    // as the settings head their sections. Beside the folded entry, that entry names it.
    let header = view.sidebar_collapsed.then(|| {
        let label = cx.i18n().text(match list {
            PlaceList::Pinned => Message::SidebarPinned,
            PlaceList::Favorites => Message::SidebarFavorites,
        });
        div()
            .flex_none()
            .px(rems(0.5))
            .py(rems(0.375))
            .text_size(rems(0.6875))
            .font_weight(FontWeight::SEMIBOLD)
            .text_color(theme.text_muted)
            .truncate()
            .child(label.to_uppercase())
    });
    let mut contents = div()
        .id(SharedString::from(format!("{}-scroll", menu_key(list))))
        // The header takes its height from the list's, within the menu's 30 rem.
        .max_h(rems(if header.is_some() { 27.25 } else { 29.0 }))
        .overflow_y_scroll();
    // Favorites stay listed whatever their name; pinned folders follow the hidden files.
    let shown = view.place_list(list).iter().filter(|item| {
        list == PlaceList::Favorites || view.show_hidden || !item.name.starts_with('.')
    });
    for (index, item) in shown.enumerate() {
        let path = item.path.clone();
        // A missing favorite opens nothing; its menu still removes it.
        let missing = list == PlaceList::Favorites && view.places.favorites.missing.contains(&path);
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
        // Its menu is open: highlighted and outlined as the tree's entries are.
        let menu_open = view.place_list_menu_on(list, &item.path);
        contents = contents.child(crate::ui::components::popup::keyboard::item(
            crate::ui::components::select_menu::row(
                div().id((menu_key(list), index)),
                theme,
                menu_open,
            )
            .min_w_0()
            .when(menu_open, |row| {
                row.relative()
                    .child(super::selection_outline(theme.accent).rounded(rems(0.3125)))
            })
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
                let scroll_handle = UniformListScrollHandle::new();
                context.update(cx, |this, cx| {
                    this.mark_place_list_menu(list, &context_path, &scroll_handle);
                    this.context_menus.clear();
                    this.context_menus.push(ContextMenuInstance {
                        shortcuts: false,
                        native_bounds: None,
                        position,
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
            }),
            key_action,
            None,
            None,
        ));
    }
    let shut = handle.clone();
    let menu = menu
        .children(header)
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
    let shut = std::rc::Rc::new(move |_: &mut Window, cx: &mut App| {
        shut.update(cx, |this, cx| {
            if this.pinned_rail_open == Some(list) {
                this.pinned_rail_open = None;
                cx.notify();
            }
        })
    });
    deferred(
        anchored()
            .position(button_bounds.top_right())
            .snap_to_window()
            .child(crate::ui::components::popup::keyboard::integrated(
                "pinned-menu",
                shut,
                menu,
            )),
    )
    .into_any_element()
}

#[cfg(test)]
#[path = "tests/pinned_tests.rs"]
mod tests;
