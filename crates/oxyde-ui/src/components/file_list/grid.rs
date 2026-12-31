use super::cells::{Cells, Slot};
use super::status_bar_height;
use crate::app::{ContextMenuContent, ContextMenuInstance, DragTarget, OxydeApp};
use crate::app::{FileDragData, FileDropTargetExt};
use crate::components::scrollbar::{render_scrollbar, ScrollbarAxis};
use crate::components::{pane_context_menu_items, with_grid_sort};
use crate::date_groups::DisplayRow;
use crate::i18n::I18nContext;
use crate::scale::logical;
use crate::style::TabularFigures;
use crate::theme::ThemeContext;
use gpui::prelude::*;
use gpui::*;

pub(super) fn render_grid_file_list(
    view: &OxydeApp,
    pane_id: String,
    handle: Entity<OxydeApp>,
    cx: &mut Context<OxydeApp>,
) -> impl IntoElement {
    let status_corner = view.pane_corner(&pane_id);
    let pane = view.state.layout.find_pane(&pane_id).expect("pane exists");
    let tab = pane.active_tab();
    let active = view.state.active_pane_id == pane_id;
    let theme = *cx.theme();
    let pane_width = view
        .pane_sizes
        .get(&pane_id)
        .map(|s| s.width)
        .unwrap_or(view.list_width)
        .max(1.0);
    // Keep the grid inside the panel's padded viewport and leave a clear lane
    // for the overlay scrollbar, especially in the rightmost split pane.
    let layout = tab
        .view_mode
        .cards()
        .unwrap_or_else(crate::style::CardLayout::grid);
    let grid = crate::style::GridGeometry::for_viewport(
        layout,
        pane_width,
        crate::components::scrollbar::track_width(),
    );
    // First, as a new layout may move the list to keep what is in view.
    let gallery = tab.gallery_layout(Some(pane_width));
    let presentation = if gallery.is_some() {
        tab.presentation(None, 1)
    } else {
        tab.presentation(Some(layout), grid.columns)
    };
    let cells = Cells::new(
        view,
        tab,
        &pane_id,
        handle.clone(),
        &presentation,
        layout,
        cx,
    );
    let total = gallery.as_ref().map_or_else(
        || presentation.heights.last().copied().unwrap_or(0.0),
        |gallery| gallery.height,
    );
    let barred = super::is_barred(tab);
    let empty_message = super::filter_status::list_message(tab, cx.i18n());
    let folders = presentation.folders;
    let file_count = presentation.files.len().saturating_sub(folders);
    let contents = if let Some(message) = empty_message {
        div()
            .id(SharedString::from(format!("file-grid-empty-{pane_id}")))
            .flex_1()
            .flex()
            .justify_center()
            .when(!barred, |empty| {
                empty.pt(px(crate::style::column_header_height() + logical(18.0)))
            })
            .when(barred, |empty| empty.items_center())
            .text_color(theme.text_muted)
            .text_size(rems(0.8125))
            // A search's progress stays still while it counts.
            .when(tab.is_duplicates(), |empty| empty.tabular_figures())
            .child(if barred {
                super::barred_message(message, tab, &pane_id, handle.clone(), cx).into_any_element()
            } else {
                super::filter_status::empty_message(message, tab, &pane_id, handle.clone(), cx)
            })
            .on_mouse_down(MouseButton::Left, {
                let h = handle.clone();
                let pid = pane_id.clone();
                move |event, window, cx| {
                    h.update(cx, |this, cx| {
                        this.activate_pane(&pid, cx);
                        this.focus_handle.focus(window, cx);
                        if this.go_up_on_double_click(&pid, event, cx) {
                            return;
                        }
                        if !event.modifiers.control && !event.modifiers.shift {
                            if let Some(pane) = this.state.find_pane_mut(&pid) {
                                pane.active_tab_mut().selected_paths.clear();
                                pane.active_tab_mut().selection_anchor = None;
                            }
                        }
                        cx.notify();
                    });
                }
            })
            .on_mouse_down(MouseButton::Right, {
                let h = handle.clone();
                let pid = pane_id.clone();
                move |event, _, cx| {
                    h.update(cx, |this, cx| {
                        this.activate_pane(&pid, cx);
                        this.note_clipboard(cx);
                        let items = with_grid_sort(
                            pane_context_menu_items(cx.i18n(), h.clone(), pid.clone(), this),
                            this,
                            h.clone(),
                            &pid,
                            cx.i18n(),
                        );
                        this.context_menus.clear();
                        this.context_menus.push(ContextMenuInstance {
                            shortcuts: true,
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
                        this.show_pinned_background_entries(&pid, cx);
                        cx.notify();
                    });
                }
            })
            .into_any_element()
    } else {
        let list = {
            let scroll = tab.list_scroll.0.borrow().base_handle.clone();
            let viewport = view
                .pane_sizes
                .get(&pane_id)
                .map(|size| size.height)
                .unwrap_or_else(|| view.panes_height())
                .max(logical(200.0));
            let actual_viewport = scroll.bounds().size.height.as_f32();
            let viewport = if actual_viewport > 0.0 {
                actual_viewport
            } else {
                viewport
            };
            let max_scroll = (total + crate::style::row_height() - viewport).max(0.0);
            let offset = (-scroll.offset().y.as_f32()).clamp(0.0, max_scroll);
            if scroll.offset().y.as_f32() != -offset {
                scroll.set_offset(point(px(0.0), px(-offset)));
            }
            let content = if let Some(gallery) = &gallery {
                tab.gallery_state.measuring.follow(
                    gallery,
                    &presentation.files,
                    gallery.position_at(offset),
                    cx,
                );
                vec![super::gallery::render(
                    gallery, &cells, offset, viewport, cx,
                )]
            } else {
                let visible = super::grid_scroll::visible_prefix(
                    &presentation.heights,
                    tab.is_grouped(),
                    layout.row_height(),
                    offset,
                    viewport,
                );
                let slot = Slot {
                    width: grid.slot_width(),
                    height: layout.row_height(),
                    picture: false,
                };
                let mut content = vec![div().h(px(visible.top)).flex_none()];
                for row in &presentation.rows[visible.range] {
                    content.push(match row {
                        DisplayRow::Header(group, count) => {
                            div().flex_none().child(cells.header(group, *count, cx))
                        }
                        DisplayRow::Files(indices) => div()
                            .w_full()
                            .flex_none()
                            .h(px(layout.row_height()))
                            .flex()
                            .items_start()
                            .children(indices.iter().map(|index| cells.card(*index, slot, cx))),
                    });
                }
                content.push(div().h(px((total - visible.bottom).max(0.0))).flex_none());
                content
            };
            let scroll_handle = handle.clone();
            div()
                .id(SharedString::from(if tab.is_grouped() {
                    format!("file-grid-grouped-{pane_id}")
                } else {
                    format!("file-grid-{pane_id}")
                }))
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .pt_1()
                .overflow_y_scroll()
                .track_scroll(&scroll)
                .on_scroll(move |_, _, cx| {
                    scroll_handle.update(cx, |this, cx| {
                        // The content moves under a still pointer: the hovered card is no longer known.
                        this.hovered_card = None;
                        cx.notify();
                    })
                })
                .children(content)
                .child(div().w_full().flex_none().h(px(crate::style::row_height())))
                .into_any_element()
        };
        let viewport_height = tab
            .list_scroll
            .0
            .borrow()
            .base_handle
            .bounds()
            .size
            .height
            .as_f32();
        // Derive the content from GPUI's measured scroll range when available, so the
        // thumb reaches the rail end exactly when the list cannot scroll further.
        let measured_max = tab
            .list_scroll
            .0
            .borrow()
            .base_handle
            .max_offset()
            .y
            .as_f32();
        let content_height = if viewport_height > 0.0 && measured_max > 0.0 {
            viewport_height + measured_max
        } else {
            total + crate::style::row_height()
        };
        let scroll_offset = -tab.list_scroll.0.borrow().base_handle.offset().y.as_f32();
        let is_dragging = matches!(view.drag_target, Some(DragTarget::FileListV { pane_id: ref drag_pane_id, .. }) if drag_pane_id == &pane_id);
        div()
            .id(SharedString::from(format!("file-grid-scroll-{pane_id}")))
            .relative()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .overflow_hidden()
            .px_2()
            .pr(px(crate::components::scrollbar::track_width()))
            .child(
                canvas(|bounds, _, _| bounds, {
                    let h = handle.clone();
                    let pid = pane_id.clone();
                    move |_, bounds: Bounds<Pixels>, _, cx| {
                        h.update(cx, |this, _| {
                            this.list_bounds.insert(
                                pid.clone(),
                                Bounds {
                                    origin: Point {
                                        x: bounds.origin.x.as_f32(),
                                        y: bounds.origin.y.as_f32(),
                                    },
                                    size: Size {
                                        width: bounds.size.width.as_f32(),
                                        height: bounds.size.height.as_f32(),
                                    },
                                },
                            );
                        });
                    }
                })
                // Insets place it on the padding box, where the rectangle overlay and
                // the selection hit test count from; without them it starts inside the padding.
                .absolute()
                .top_0()
                .left_0()
                .size_full(),
            )
            .child(list)
            .child(
                div()
                    .absolute()
                    .map(|zone| {
                        match super::measured_rail(
                            view,
                            &pane_id,
                            &tab.list_scroll.0.borrow().base_handle,
                        ) {
                            Some((top, height)) => zone.top(px(top)).h(px(height)),
                            None => zone.top_0().bottom_0(),
                        }
                    })
                    .right_0()
                    .w(rems(3.625))
                    .group("file-list-scroll-zone")
                    .map(|zone| super::scroll_top::hover_zone(zone, handle.clone(), &pane_id))
                    .child(render_scrollbar(
                        theme,
                        handle.clone(),
                        ScrollbarAxis::Vertical,
                        viewport_height,
                        content_height,
                        scroll_offset,
                        is_dragging,
                        format!("grid-{pane_id}"),
                        None,
                        tab.list_scroll.0.borrow().base_handle.clone(),
                        {
                            let pid = pane_id.clone();
                            move |this, track_id, viewport_h, content_h, _| {
                                this.drag_target = Some(DragTarget::FileListV {
                                    pane_id: pid.clone(),
                                    viewport_h,
                                    content_h,
                                    track_id,
                                });
                            }
                        },
                    ))
                    .child(super::scroll_top::button(
                        theme,
                        handle.clone(),
                        pane_id.clone(),
                        view.scroll_zone_hover.as_deref() == Some(pane_id.as_str()),
                        &tab.scroll_top_anchor,
                        scroll_offset,
                        viewport_height,
                        content_height,
                    )),
            )
            .on_mouse_down(MouseButton::Left, {
                let h = handle.clone();
                let pid = pane_id.clone();
                move |e, _, cx| {
                    let position = e.position;
                    let modifiers = e.modifiers;
                    h.update(cx, |this, cx| {
                        this.activate_pane(&pid, cx);
                        if this.go_up_on_double_click(&pid, e, cx) {
                            return;
                        }
                        if !modifiers.control && !modifiers.shift {
                            if let Some(pane) = this.state.find_pane_mut(&pid) {
                                pane.active_tab_mut().selected_paths.clear();
                                pane.active_tab_mut().selection_anchor = None;
                            }
                        }
                        let initial_selection = this.rectangle_initial_selection(&pid, modifiers);
                        this.drag_target = Some(DragTarget::SelectionRectangle {
                            pane_id: pid.clone(),
                            start_pos: position,
                            current_pos: position,
                            modifiers,
                            initial_selection,
                            covered: None,
                        });
                        cx.notify();
                    });
                }
            })
            .on_mouse_down(MouseButton::Right, {
                let h = handle.clone();
                let pid = pane_id.clone();
                move |e, _, cx| {
                    let position = e.position;
                    h.update(cx, |this, cx| {
                        this.activate_pane(&pid, cx);
                        this.note_clipboard(cx);
                        this.context_menus.clear();
                        this.context_menus.push(ContextMenuInstance {
                            shortcuts: true,
                            native_bounds: None,
                            position,
                            content: ContextMenuContent::Items(with_grid_sort(
                                pane_context_menu_items(cx.i18n(), h.clone(), pid.clone(), this),
                                this,
                                h.clone(),
                                &pid,
                                cx.i18n(),
                            )),
                            scroll_handle: UniformListScrollHandle::new(),
                            width: px(0.0),
                            open_left: false,
                            hovered_item: None,
                            native_request_id: None,
                            open_up: false,
                        });
                        this.show_pinned_background_entries(&pid, cx);
                        cx.notify();
                    });
                }
            })
            .into_any_element()
    };

    div()
        .flex_1()
        .min_h_0()
        .min_w_0()
        .flex()
        .flex_col()
        .relative()
        .pb(px(status_bar_height()))
        .external_file_drop(handle.clone(), tab.path.clone())
        .drag_over::<FileDragData>({
            let handle = handle.clone();
            let target = tab.path.clone();
            move |style, data, _, cx| {
                if handle.update(cx, |app, cx| app.note_drag_target(&data.paths, &target, cx)) {
                    return style;
                }
                style.bg(cx.theme().drag_hover)
            }
        })
        .on_drop({
            let handle = handle.clone();
            let target = tab.path.clone();
            move |data: &FileDragData, _, cx| {
                handle.update(cx, |app, cx| {
                    app.note_drag_target(&data.paths, &target, cx);
                    app.execute_file_drop(data.paths.to_vec(), target.clone(), cx);
                });
            }
        })
        .on_scroll(|_, window, cx| crate::components::tooltip::hover::dismiss(window, cx))
        .child(crate::components::tooltip::hover::container(
            handle.clone(),
            pane_id.clone(),
            px(0.0),
            px(status_bar_height()),
            cx,
        ))
        .overflow_hidden()
        .rounded_br(status_corner)
        .bg(if active {
            theme.active_background
        } else {
            theme.background
        })
        .child(contents)
        .when(!tab.is_duplicates(), |list| {
            list.child(super::selection_button::render(
                view,
                &pane_id,
                handle.clone(),
                theme,
                cx,
            ))
        })
        .when_some(
            match &view.drag_target {
                Some(DragTarget::SelectionRectangle {
                    pane_id: drag_pane_id,
                    start_pos,
                    current_pos,
                    ..
                }) if drag_pane_id == &pane_id => view.list_bounds.get(&pane_id).map(|bounds| {
                    let x = start_pos.x.as_f32().min(current_pos.x.as_f32()) - bounds.origin.x;
                    let y = start_pos.y.as_f32().min(current_pos.y.as_f32()) - bounds.origin.y;
                    let width = (start_pos.x.as_f32() - current_pos.x.as_f32()).abs();
                    let height = (start_pos.y.as_f32() - current_pos.y.as_f32()).abs();
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(width))
                        .h(px(height))
                        .bg(theme.selected)
                        .border(rems(0.0625))
                        .border_color(theme.accent)
                }),
                _ => None,
            },
            |root, overlay| root.child(overlay),
        )
        .child(super::status_bar::render(
            view,
            tab,
            &pane_id,
            (folders, file_count),
            handle.clone(),
            cx,
        ))
}
