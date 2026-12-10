//! Oxyde's favorites in the expanded sidebar: the Favorites entry that folds them and,
//! folded, opens their menu as the rail's button does once the pointer rests on it, as
//! the Pinned entry does for the pinned folders; then each favorite drawn as a pinned
//! folder's row, one chevron's width in. A
//! favorite found missing is unavailable: dimmed, its tooltip says why and it opens
//! nothing, while its menu still removes it and it still reorders.
use super::menus::favorite_context_menu;
use crate::ui::app::{
    ContextMenuContent, ContextMenuInstance, FileDragData, FileDropTargetExt, OxydeApp, PlaceList,
};
use crate::ui::components::tooltip::hover::{HoverRegion, SharedTooltipExt};
use crate::ui::components::tooltip::Tooltip;
use crate::ui::i18n::{I18nContext, Message};
use crate::ui::style::HIDDEN_OPACITY;
use crate::ui::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;
use oxyde_lib::models::QuickAccessItem;

/// What a favorite's row adds before its icon: the room of the Favorites entry's chevron.
pub(crate) const INDENT: Rems = rems(1.0 + 0.25);
/// The disabled look, as the settings' unavailable rows.
pub(crate) const UNAVAILABLE_OPACITY: f32 = 0.5;

/// The entry of `list`: a click anywhere on it folds or unfolds its folders; folded,
/// resting on it opens their menu. Its label says all a tooltip would.
pub(super) fn render_header(
    list: PlaceList,
    is_expanded: bool,
    h: Entity<OxydeApp>,
    theme: OxydeTheme,
    cx: &mut App,
) -> AnyElement {
    let (id, menu_id, label, icon) = match list {
        PlaceList::Favorites => (
            "sb-favorites",
            "sb-favorites-menu",
            Message::SidebarFavorites,
            "icons/star.svg",
        ),
        PlaceList::Pinned => (
            "sb-pinned",
            "sb-pinned-menu",
            Message::SidebarPinned,
            "icons/pin.svg",
        ),
    };
    let name = cx.i18n().text(label).to_string();
    let menu = h.clone();
    let row = div()
        .id(id)
        .w_full()
        .h(px(super::sidebar_entry_h()))
        .px_3()
        .flex()
        .items_center()
        .hover(move |s| s.bg(theme.hover))
        .on_mouse_down(MouseButton::Left, move |_, _, cx| {
            crate::ui::components::popup::hover::cancel(cx);
            h.update(cx, |this, cx| this.toggle_place_list_expanded(list, cx))
        })
        .child(
            div()
                .w_4()
                .h_4()
                .mr_1()
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(
                    svg()
                        .path(if is_expanded {
                            "icons/chevron-down.svg"
                        } else {
                            "icons/chevron-right.svg"
                        })
                        .size_full()
                        .text_color(theme.text),
                ),
        )
        .child(
            div()
                .w_4()
                .h_4()
                .mr_2()
                .flex()
                .items_center()
                .justify_center()
                .flex_shrink_0()
                .child(svg().path(icon).size_4().text_color(theme.text)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(theme.text)
                .child(name),
        );
    if is_expanded {
        return row.into_any_element();
    }
    // Folded, a wrapper watches the pointer for the menu.
    let rest = menu.clone();
    let leave = menu.clone();
    div()
        .id(menu_id)
        .relative()
        .on_mouse_move(move |_, window, cx| super::pinned::rest_to_open(&rest, list, window, cx))
        .on_hover(move |hovered, window, cx| {
            if *hovered {
                super::pinned::enter_to_open(&leave, list, window, cx);
            } else {
                super::pinned::close_soon(&leave, window, cx);
            }
        })
        .child(row)
        .child(super::pinned::record_anchor(menu, list))
        .into_any_element()
}

/// What a favorite's row shows.
pub(super) struct FavoriteRow<'a> {
    pub(super) item: &'a QuickAccessItem,
    pub(super) missing: bool,
    /// Its place in the list, which keys its slide.
    pub(super) index: usize,
    pub(super) show_tooltips: bool,
    pub(super) selected: bool,
    /// Lifted by a reorder: its place stays open until the others close it.
    pub(super) moving: bool,
    /// How far it slides aside while another favorite is moved.
    pub(super) shift: f32,
}

impl FavoriteRow<'_> {
    pub(super) fn render(
        self,
        h: &Entity<OxydeApp>,
        theme: OxydeTheme,
        cx: &mut App,
    ) -> AnyElement {
        let FavoriteRow {
            item,
            missing,
            index,
            show_tooltips,
            selected,
            moving,
            shift,
        } = self;
        let path = item.path.clone();
        let name = item.name.clone();
        let hov_bg = if selected {
            theme.selection_hover
        } else {
            theme.hover
        };
        let tooltip = if missing {
            Tooltip::with_meta(
                name.clone(),
                format!(
                    "{path}\n{}",
                    cx.i18n().text(Message::SidebarFavoriteMissing)
                ),
            )
        } else {
            Tooltip::with_meta(name.clone(), path.clone())
        };
        let row = div()
            .id(SharedString::from(format!("sb-fav-{path}")))
            .w_full()
            .h(px(super::sidebar_entry_h()))
            .pl(rems(0.75) + INDENT)
            .pr_3()
            .flex()
            .items_center()
            .when(name.starts_with('.') && !missing, |d| {
                d.opacity(HIDDEN_OPACITY)
            })
            .when(missing, |d| d.opacity(UNAVAILABLE_OPACITY))
            .relative()
            .when(selected, |d| {
                d.bg(theme.selected)
                    .child(crate::ui::components::sidebar::selection_outline(
                        theme.accent,
                    ))
            })
            .when(moving, |d| d.opacity(0.0))
            .hover(move |s| s.bg(hov_bg))
            .when(show_tooltips, |d| {
                d.shared_tooltip(
                    h.clone(),
                    HoverRegion::DirectoryTree,
                    format!("favorite:{path}"),
                    cx,
                    tooltip,
                )
            })
            // A press opens the folder and may start a reorder; a missing one only reorders.
            .on_mouse_down(MouseButton::Left, {
                let h = h.clone();
                let p = path.clone();
                move |event: &MouseDownEvent, _, cx| {
                    let pointer = event.position;
                    h.update(cx, |this, cx| {
                        if !missing {
                            this.sidebar_selected_path = Some(p.clone());
                            let id = this.state.active_pane_id.clone();
                            this.navigate_to(&id, p.clone(), cx);
                        }
                        this.press_pinned(PlaceList::Favorites, p.clone(), pointer);
                    });
                }
            })
            .when(!missing, |d| {
                d.on_mouse_down(MouseButton::Middle, {
                    let h = h.clone();
                    let p = path.clone();
                    move |_, _, cx| {
                        h.update(cx, |this, cx| {
                            let id = this.state.active_pane_id.clone();
                            this.add_tab(&id, p.clone(), false, cx);
                        });
                    }
                })
            })
            .on_mouse_down(MouseButton::Right, {
                let h = h.clone();
                let p = path.clone();
                move |event, _, cx| {
                    let items = favorite_context_menu(cx.i18n(), h.clone(), p.clone(), missing);
                    h.update(cx, |this, cx| {
                        this.context_menus.clear();
                        this.context_menus.push(ContextMenuInstance {
                            shortcuts: false,
                            native_bounds: None,
                            position: event.position,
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
                }
            })
            .child(
                div()
                    .w_4()
                    .h_4()
                    .mr_2()
                    .flex()
                    .items_center()
                    .justify_center()
                    .flex_shrink_0()
                    .child(
                        svg()
                            .path("icons/star.svg")
                            .size_4()
                            .text_color(theme.accent),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_color(theme.text)
                    .child(name),
            );
        // Files dropped on a favorite go into it, as on a pinned folder.
        let row = if missing {
            row
        } else {
            row.external_file_drop(h.clone(), path.clone())
                .drag_over::<FileDragData>({
                    let h = h.clone();
                    let target = path.clone();
                    move |style, data, _, cx| {
                        if h.update(cx, |this, cx| {
                            this.note_drag_target(&data.paths, &target, cx)
                        }) {
                            return style;
                        }
                        style.bg(theme.drag_hover)
                    }
                })
                .on_drop({
                    let h = h.clone();
                    let target = path.clone();
                    move |data: &FileDragData, _, cx| {
                        let paths = data.paths.clone();
                        h.update(cx, |this, cx| {
                            this.execute_file_drop(paths.to_vec(), target.clone(), cx)
                        });
                    }
                })
        };
        // Keyed by position too, as the pinned rows: a row at a new place starts settled.
        div()
            .relative()
            .child(row)
            .with_spring(
                SharedString::from(format!("sb-fav-shift-{path}-{index}")),
                crate::ui::elements::motion::glide(shift),
                |row, y| row.top(px(y)),
            )
            .into_any_element()
    }
}
