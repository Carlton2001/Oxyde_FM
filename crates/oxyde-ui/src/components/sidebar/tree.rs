use super::reorder;
use super::rows::{render_sidebar_rows, SidebarRowPresentation};
use super::toolbar::sidebar_toolbar;
use super::{pinned_display_name, sidebar_item_height, sidebar_row_h, visible_sidebar_items};
use crate::app::{DragTarget, OxydeApp, PlaceList};
use crate::components::scrollbar::{render_scrollbar, ScrollbarAxis};
use crate::i18n::I18nContext;
use crate::scale::logical;
use crate::theme::ThemeContext;
use crate::workspace::SidebarItem;
use gpui::prelude::*;
use gpui::*;

pub(super) fn render_sidebar_tree(
    view: &OxydeApp,
    handle: Entity<OxydeApp>,
    window: &mut Window,
    _cx: &mut Context<OxydeApp>,
) -> Div {
    let show_hidden = view.show_hidden;
    let show_system = view.show_system;
    let expandable_drives: std::collections::HashSet<String> = view
        .places
        .roots()
        .filter(|drive| {
            // Read when unfolded: a phone is not opened to know whether it has folders.
            if drive.drive_type == crate::platform::PORTABLE_DRIVE {
                return true;
            }
            view.places
                .sidebar_nodes
                .get(&drive.path)
                .is_some_and(|nodes| {
                    nodes.iter().any(|node| {
                        (show_hidden || !node.is_hidden) && (show_system || !node.is_system)
                    })
                })
        })
        .map(|drive| drive.path.clone())
        .collect();
    // Paths that are genuinely in Quick Access — only these get "Désépingler"
    let pinned_paths: std::collections::HashSet<String> = view
        .places
        .pinned_items
        .iter()
        .map(|i| i.path.clone())
        .collect();
    // Shared with the list's row callback rather than copied for it.
    let sidebar_items: std::rc::Rc<Vec<SidebarItem>> = std::rc::Rc::new(
        visible_sidebar_items(
            &view.state.sidebar_items,
            show_hidden,
            show_system,
            view.show_network(),
        )
        .cloned()
        .collect(),
    );
    let theme = *_cx.theme();
    let use_system_icons = cfg!(target_os = "windows") && view.use_system_icons();

    // Each row's exact width from its measured name, its weight and its fixed chrome.
    use super::measure::{list_margins, LabelWidths, DEVICE_CHROME, PLACE_CHROME};
    let mut labels = LabelWidths::new(window);
    let rem = |value: Rems| crate::scale::rem_pixels(value).as_f32();
    let natural_row_w = sidebar_items
        .iter()
        .map(|item| match item {
            SidebarItem::Header => 0.0,
            SidebarItem::Pinned { item } | SidebarItem::CloudRoot { item } => {
                // The pinned folders sit one chevron's width in, under their entry.
                let indent = if !item.name.is_empty() && pinned_paths.contains(&item.path) {
                    super::favorite_row::INDENT
                } else {
                    rems(0.0)
                };
                labels.width(&pinned_display_name(item, _cx.i18n())) + rem(PLACE_CHROME + indent)
            }
            SidebarItem::Linux { .. } => {
                labels.width(&_cx.i18n().text(crate::i18n::Message::SidebarLinux))
                    + rem(DEVICE_CHROME)
            }
            SidebarItem::Favorites { .. } => {
                labels.width(&_cx.i18n().text(crate::i18n::Message::SidebarFavorites))
                    + rem(DEVICE_CHROME)
            }
            SidebarItem::PinnedGroup { .. } => {
                labels.width(&_cx.i18n().text(crate::i18n::Message::SidebarPinned))
                    + rem(DEVICE_CHROME)
            }
            SidebarItem::Favorite { item, .. } => {
                labels.width(&item.name) + rem(PLACE_CHROME + super::favorite_row::INDENT)
            }
            SidebarItem::Drive { drive, .. } => {
                labels.width(&crate::format::drive_name(drive, _cx)) + rem(DEVICE_CHROME)
            }
            SidebarItem::Volume { volume } => {
                labels.width(&super::volume_row::name(volume, _cx)) + rem(DEVICE_CHROME)
            }
            SidebarItem::Directory { node, depth, .. } => {
                super::folder_row::chrome(*depth) + labels.width(&node.name)
            }
        })
        .fold(0.0_f32, f32::max);
    let viewport_w = view.sidebar_display_width();
    let list_top = crate::scale::rem_pixels(list_top_rems(view)).as_f32();
    // The paddings belong to the content, so the scrollbar covers them too.
    let padding = crate::scale::rem_pixels(super::LIST_PADDING).as_f32();
    let content_h =
        (sidebar_items.iter().map(sidebar_item_height).sum::<f32>() + padding * 2.0).max(1.0);
    // The list's side insets: a left margin, and on the right the vertical scrollbar's
    // gutter when the rows overflow even without a horizontal scrollbar.
    let natural_gutter = list_margins(content_h > (view.list_height - list_top).max(1.0));
    // The width that shows the widest row exactly, for the edge's double click.
    let fit_w = natural_row_w + natural_gutter;
    // Rows keep to the visible width: a long label ends with an ellipsis instead of
    // scrolling, so the selected row's outline stays whole. They fill the list rather
    // than take a computed width: GPUI rounds each length to device pixels on its own,
    // so a width computed from the margins could exceed the list by one pixel and
    // clip the outline's right edge.
    let calculated_content_w = viewport_w;
    let content_w = calculated_content_w;
    // Reserve scrollbar gutters only when their axis actually overflows.
    let h_overflow = content_w > viewport_w + 1.0;
    let list_bottom = if h_overflow {
        crate::components::scrollbar::track_width()
    } else {
        0.0
    };
    let viewport_h = (view.list_height - list_top - list_bottom).max(1.0);
    let list_right = if content_h > viewport_h {
        rems(1.125)
    } else {
        rems(0.5)
    };

    if (calculated_content_w - view.sidebar_content_width).abs() > 1.0
        || (fit_w - view.sidebar_fit_width).abs() > 0.5
    {
        let h = handle.clone();
        _cx.defer(move |cx| {
            h.update(cx, |this, _| {
                this.sidebar_content_width = calculated_content_w;
                this.sidebar_fit_width = fit_w;
            });
        });
    }

    // Highlight only the folder currently open in the active pane's active tab.
    let selected_path = view
        .state
        .layout
        .find_pane(&view.state.active_pane_id)
        .map(|pane| pane.active_tab().path.clone());
    let (guide_levels, branch_guides) = {
        let depths: Vec<_> = sidebar_items
            .iter()
            .map(|item| match item {
                SidebarItem::Directory { depth, .. } => Some(*depth),
                _ => None,
            })
            .collect();
        let open = sidebar_items
            .iter()
            .enumerate()
            .filter_map(|(row, item)| match item {
                SidebarItem::Directory { node, .. }
                    if selected_path.as_deref().is_some_and(|selected| {
                        crate::paths::paths_match(selected, &node.path)
                    }) =>
                {
                    Some(row)
                }
                _ => None,
            });
        (
            super::branch::levels(&depths),
            super::branch::branch(&depths, open),
        )
    };
    // An open menu hides them as any tooltip (`hover::scope`); a pinned folder dragged too.
    let show_tooltips = view.pinned_reorder.is_none();
    // The keyboard's entry while the sidebar holds it, outlined over a hover fill.
    let keyboard_row = view.sidebar_keyboard_row(&sidebar_items, window);
    // The entry whose menu is open, marked the same way while the menu shows.
    let menu_row = view.sidebar_menu_row(&sidebar_items);
    let mounting_volume = view.mounting_volume.clone();

    // Clamp before rendering the toolbar so its state matches the visible rows.
    let scroll = view.sidebar_scroll.0.borrow().base_handle.clone();
    view.sidebar_glide.advance(&scroll, window);
    let actual_viewport = scroll.bounds().size.height.as_f32();
    let viewport = actual_viewport.max(logical(200.0));
    let max_scroll = (content_h
        - if actual_viewport > 0.0 {
            actual_viewport
        } else {
            viewport
        })
    .max(0.0);
    let offset = (-scroll.offset().y.as_f32()).clamp(0.0, max_scroll);
    if scroll.offset().y.as_f32() != -offset {
        scroll.set_offset(point(scroll.offset().x, px(-offset)));
    }
    let scrolled = offset >= 0.5;
    let mut reorder_slots = Vec::new();
    if let Some(reorder) = &view.pinned_reorder {
        let mut top = padding;
        for item in sidebar_items.iter() {
            let path = match (reorder.list, item) {
                (PlaceList::Pinned, SidebarItem::Pinned { item: pinned })
                    if !pinned.name.is_empty() && pinned_paths.contains(&pinned.path) =>
                {
                    Some(&pinned.path)
                }
                (PlaceList::Favorites, SidebarItem::Favorite { item: favorite, .. }) => {
                    Some(&favorite.path)
                }
                _ => None,
            };
            if let Some(path) = path {
                reorder_slots.push(reorder::Slot {
                    top,
                    height: sidebar_item_height(item),
                    path: path.clone(),
                });
            }
            top += sidebar_item_height(item);
        }
    }

    let mut container = div()
        .w_full()
        .h_full()
        .bg(theme.sidebar)
        // The keyboard's stop, out of the pointer's way: a click keeps the file list's.
        .child(div().absolute().size_0().track_focus(&view.regions.sidebar))
        .rounded_bl(view.window_corners.bottom_left)
        // Moving a pressed pinned or favorite folder starts the reorder; releasing first keeps the order.
        .when(view.pinned_reorder.is_none(), |d| {
            d.on_mouse_move(_cx.listener(|this, event: &MouseMoveEvent, _, cx| {
                if event.pressed_button == Some(MouseButton::Left) {
                    this.drag_pinned(event.position, cx);
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                _cx.listener(|this, _, _, cx| this.release_pinned(false, cx)),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                _cx.listener(|this, _, _, cx| this.release_pinned(false, cx)),
            )
        })
        .on_scroll(_cx.listener(|this, _, window, cx| {
            crate::components::tooltip::hover::dismiss(window, cx);
            // The favorites' menu would stay behind its entry.
            this.pinned_rail_open = None;
            cx.notify();
        }))
        // Inset the virtual list itself so selection backgrounds keep both margins.
        .overflow_hidden()
        .relative()
        .child(
            div()
                .size_full()
                .child(sidebar_toolbar(view, handle.clone(), scrolled, _cx))
                .child(
                    div()
                        .absolute()
                        .top(list_top_rems(view))
                        .bottom(px(list_bottom))
                        .left(rems(0.5))
                        .right(list_right) // 12 px scrollbar track + 6 px clear margin when needed.
                        .overflow_hidden()
                        .child(crate::components::tooltip::hover::region_container(
                            handle.clone(),
                            crate::components::tooltip::hover::HoverRegion::DirectoryTree,
                            px(0.0),
                            px(0.0),
                            _cx,
                        ))
                        .child(
                            div()
                                .relative()
                                .h_full()
                                .left(view.sidebar_scroll_h.offset().x)
                                .w_full()
                                .child({
                                    let items_for_list = sidebar_items.clone();
                                    let h = handle.clone();
                                    let sel = selected_path.clone();
                                    let pinned_paths_for_list = pinned_paths.clone();
                                    let presentation = SidebarRowPresentation {
                                        pinned_paths: pinned_paths_for_list,
                                        expandable_drives,
                                        show_tooltips,
                                        use_system_icons,
                                        mounting_volume: mounting_volume.clone(),
                                        pinned_reorder: view.pinned_reorder.clone(),
                                        pinned_shifts: view
                                            .pinned_reorder
                                            .as_ref()
                                            .map(|reorder| reorder::shifts(&reorder_slots, reorder))
                                            .unwrap_or_default(),
                                        guide_levels,
                                        branch_guides,
                                        chooser_places: view.state.chooser_places.clone(),
                                    };
                                    let render_rows =
                                        move |range: std::ops::Range<usize>, cx: &mut App| {
                                            render_sidebar_rows(
                                                range,
                                                cx,
                                                &items_for_list,
                                                &h,
                                                &sel,
                                                &presentation,
                                            )
                                        };
                                    let scroll = scroll.clone();
                                    let mut start = 0;
                                    let mut top = padding;
                                    while start < sidebar_items.len()
                                        && top + sidebar_item_height(&sidebar_items[start]) < offset
                                    {
                                        top += sidebar_item_height(&sidebar_items[start]);
                                        start += 1;
                                    }
                                    let mut end = start;
                                    let mut bottom = top;
                                    while end < sidebar_items.len()
                                        && bottom < offset + viewport + sidebar_row_h()
                                    {
                                        bottom += sidebar_item_height(&sidebar_items[end]);
                                        end += 1;
                                    }
                                    let scroll_handle = handle.clone();
                                    div()
                                        .id("sidebar-list")
                                        .size_full()
                                        .flex()
                                        .flex_col()
                                        .overflow_y_scroll()
                                        .track_scroll(&scroll)
                                        .on_scroll(move |_, _, cx| {
                                            scroll_handle.update(cx, |_, cx| cx.notify())
                                        })
                                        .child(div().flex_none().h(px(top)))
                                        .children(
                                            render_rows(start..end, _cx)
                                                .into_iter()
                                                .zip(start..end)
                                                .map(|(row, index)| {
                                                    div().flex_none().w_full().child(row).when(
                                                        keyboard_row == Some(index)
                                                            || menu_row == Some(index),
                                                        |row| {
                                                            row.relative().bg(theme.hover).child(
                                                                super::selection_outline(
                                                                    theme.accent,
                                                                ),
                                                            )
                                                        },
                                                    )
                                                }),
                                        )
                                        .child(
                                            div().flex_none().h(px((content_h - bottom).max(0.0))),
                                        )
                                }),
                        )
                        .children(reorder::overlay(
                            view,
                            handle.clone(),
                            reorder_slots,
                            scroll.clone(),
                            theme,
                        )),
                ),
        );

    // Mark the toolbar edge only once rows have scrolled beneath it.
    if scrolled {
        container = container.child(
            div()
                .absolute()
                // Align with the tab bar separator.
                .top(list_top_rems(view) - rems(0.0625))
                .left_0()
                .right_0()
                .h(rems(0.0625))
                .bg(theme.border),
        );
    }

    // Vertical scrollbar
    container = container.child({
        let offset = -view
            .sidebar_scroll
            .0
            .borrow()
            .base_handle
            .offset()
            .y
            .as_f32();
        div()
            .absolute()
            .top(list_top_rems(view))
            .bottom(px(list_bottom))
            .right_0()
            .w(rems(0.75))
            .child(render_scrollbar(
                theme,
                handle.clone(),
                ScrollbarAxis::Vertical,
                viewport_h,
                content_h,
                offset,
                matches!(view.drag_target, Some(DragTarget::SidebarV { .. })),
                "sidebar-v".to_string(),
                None,
                view.sidebar_scroll.0.borrow().base_handle.clone(),
                |this, track_id, v_h, c_h, _| {
                    this.drag_target = Some(DragTarget::SidebarV {
                        viewport_h: v_h,
                        content_h: c_h,
                        track_id,
                    });
                },
            ))
    });

    // Horizontal scrollbar
    container = container.child(render_scrollbar(
        theme,
        handle.clone(),
        ScrollbarAxis::Horizontal,
        viewport_w,
        content_w,
        -view.sidebar_scroll_h.offset().x.as_f32(),
        matches!(view.drag_target, Some(DragTarget::SidebarH { .. })),
        "sidebar-h".to_string(),
        None,
        view.sidebar_scroll_h.clone(),
        |this, track_id, v_w, c_w, _| {
            this.drag_target = Some(DragTarget::SidebarH {
                viewport_w: v_w,
                content_w: c_w,
                track_id,
            });
        },
    ));

    container
}

/// The list starts right under the toolbar, as high as the actions bar.
fn list_top_rems(view: &crate::app::OxydeApp) -> Rems {
    super::rail_width(view.action_bar_scale())
}
