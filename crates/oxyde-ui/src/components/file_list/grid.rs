use super::duplicate_header;
use super::grid_card::{render_grid_card, GridCardParams};
use super::group_header::render as group_header;
use super::presentation::status_actions;
use super::status_bar_height;
use crate::app::GroupSelection;
use crate::app::{ContextMenuContent, ContextMenuInstance, DragTarget, OxydeApp};
use crate::app::{FileDragData, FileDropTargetExt};
use crate::components::scrollbar::{render_scrollbar, ScrollbarAxis};
use crate::components::tooltip::NativeTooltipExt;
use crate::components::tooltip::Tooltip;
use crate::components::{pane_context_menu_items, with_grid_sort};
use crate::date_groups::{DisplayRow, GroupKey};
use crate::format::{format_number, format_size};
use crate::i18n::{FluentArgs, I18nContext, Message};
use crate::scale::logical;
use crate::style::TabularFigures;
use crate::theme::{OxydeTheme, ThemeContext};
use crate::workspace::TabLoadStatus;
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
    let search_results = tab.quick_search.is_some();
    let trash_panel = tab.path == "trash://";
    let calculating_sizes = tab.size_calculation.is_some()
        || tab.folder_sizes.has_pending()
        || tab.folder_sizes.has_ready();
    let files = tab.cached_filtered_files.clone();
    let selection = tab.selection_snapshot();
    let selected = selection.paths.clone();
    // A drag carries only what the filters show, never a hidden or vanished entry.
    let drag_selection = selection.shown.clone();
    let inline_rename = view.inline_rename;
    let editing_path = view.editing_path.clone();
    let editing_view = view.editing_view.clone();
    let rename_error = view.rename_error.map(|message| cx.i18n().text(message));
    let use_system_icons = cfg!(target_os = "windows") && view.use_system_icons();
    let show_checkboxes = view.show_checkboxes();
    let show_media_previews = view.show_media_previews;
    let show_grid_thumbnails = view.show_grid_thumbnails;
    let folder_subdirectory_flags = view.folder_has_subdirs.clone();
    let active = view.state.active_pane_id == pane_id;
    let theme = *cx.theme();
    let lang = cx.i18n().language();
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
    let columns = grid.columns;
    let card_width = grid.slot_width();
    let presentation = tab.presentation(Some(layout), columns);
    let action_target = tab.displayed_outline(&presentation.rows);
    // A single selection shows its whole name, as the card under the pointer does,
    // except while a rectangle selects.
    let selecting = matches!(
        view.drag_target,
        Some(DragTarget::SelectionRectangle { .. })
    );
    let hovered_card = view
        .hovered_card
        .as_ref()
        .filter(|(pane, _)| *pane == pane_id && !selecting)
        .map(|(_, path)| path.clone());
    let rows = presentation.rows.clone();
    let histogram_total = if tab.show_size_histogram {
        presentation.histogram_total
    } else {
        0
    };
    let protected_folder = matches!(
        &tab.load_status,
        TabLoadStatus::Error(Message::PathAccessDenied)
    );
    let empty_message = if !files.is_empty() {
        None
    } else if !tab.files.is_empty() {
        Some(cx.i18n().text(Message::EmptyFiltered).to_string())
    } else {
        match &tab.load_status {
            TabLoadStatus::Loading if tab.is_duplicates() => {
                Some(cx.i18n().text(Message::QuickSearchRunning).to_string())
            }
            TabLoadStatus::Loading => Some(cx.i18n().text(Message::FolderLoading).to_string()),
            TabLoadStatus::Ready => Some(
                cx.i18n()
                    .text(if tab.is_duplicates() {
                        tab.no_duplicates_message()
                    } else if tab.quick_search.is_some() {
                        Message::QuickSearchEmpty
                    } else {
                        Message::FolderEmpty
                    })
                    .to_string(),
            ),
            TabLoadStatus::Error(message) => Some(cx.i18n().text(*message).to_string()),
            TabLoadStatus::ArchiveLimit(failure) => {
                Some(crate::format::error_detail(&failure.to_string(), cx.i18n()))
            }
            TabLoadStatus::ArchiveListing(failure) => {
                Some(crate::format::error_detail(&failure.to_string(), cx.i18n()))
            }
        }
    };
    let folders = presentation.folders;
    let file_count = files.len().saturating_sub(folders);
    let mut folder_args = FluentArgs::new();
    folder_args.set("count", folders);
    folder_args.set("number", format_number(folders as u64, lang));
    let mut file_args = FluentArgs::new();
    file_args.set("count", file_count);
    file_args.set("number", format_number(file_count as u64, lang));
    let contents = if let Some(message) = empty_message {
        div()
            .id(SharedString::from(format!("file-grid-empty-{pane_id}")))
            .flex_1()
            .flex()
            .justify_center()
            .when(!protected_folder, |empty| {
                empty.pt(px(crate::style::column_header_height() + logical(18.0)))
            })
            .when(protected_folder, |empty| empty.items_center())
            .text_color(theme.text_muted)
            .text_size(rems(0.8125))
            .child(if protected_folder {
                super::protected_folder_message(message, &theme).into_any_element()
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
                        cx.notify();
                    });
                }
            })
            .into_any_element()
    } else {
        let render_rows = {
            let files = files.clone();
            let rows = rows.clone();
            let groups = presentation.groups.clone();
            let collapsed = tab.collapsed_groups.clone();
            let comparing = tab.compared_groups();
            let provisional_sizes = tab.folder_sizes.provisional_paths();
            let selected = selected.clone();
            let drag_selection = drag_selection.clone();
            let pane_id = pane_id.clone();
            let handle = handle.clone();
            let editing_path = editing_path.clone();
            let editing_view = editing_view.clone();
            let rename_error = rename_error.clone();
            let folder_subdirectory_flags = folder_subdirectory_flags.clone();
            let hovered_card = hovered_card.clone();
            let cloud_badges = view.cloud_badge_snapshot();
            move |range: std::ops::Range<usize>, cx: &mut App| {
                range
                    .map(|row_index| {
                        let theme = *OxydeTheme::global(cx);
                        let indices = match &rows[row_index] {
                            DisplayRow::Header(
                                group @ GroupKey::Duplicate { group: rank, .. },
                                _,
                            ) => {
                                return div().flex_none().child(duplicate_header::render(
                                    group.clone(),
                                    &files,
                                    groups.get(group).map(Vec::as_slice).unwrap_or_default(),
                                    collapsed.contains(group),
                                    comparing.contains(rank),
                                    pane_id.clone(),
                                    handle.clone(),
                                    crate::style::row_height(),
                                    cx,
                                ))
                            }
                            DisplayRow::Header(group, count) => {
                                return div().flex_none().child(group_header(
                                    group.clone(),
                                    *count,
                                    collapsed.contains(group),
                                    GroupSelection::for_members(
                                        &files,
                                        groups.get(group).map(Vec::as_slice).unwrap_or_default(),
                                        &selected,
                                    ),
                                    pane_id.clone(),
                                    handle.clone(),
                                    crate::style::row_height(),
                                    cx,
                                ))
                            }
                            DisplayRow::Files(indices) => indices,
                        };
                        let cells = indices
                            .iter()
                            .map(|index| {
                                let file = cloud_badges.entry(&files[*index]);
                                let file = file.as_ref();
                                let path = file.path.clone();
                                let name = crate::format::entry_name(file, cx.i18n());
                                let is_dir = file.is_dir;
                                let provisional_size = is_dir
                                    && file.is_calculated
                                    && provisional_sizes.contains(&path);
                                let has_subdirectories = is_dir
                                    && folder_subdirectory_flags
                                        .get(&path)
                                        .copied()
                                        .unwrap_or(false);
                                let is_selected = selected.contains(&path);
                                let is_action_target =
                                    action_target.as_deref() == Some(path.as_str());
                                let h = handle.clone();
                                let pid = pane_id.clone();
                                let paths = if is_selected && drag_selection.len() > 1 {
                                    drag_selection.clone()
                                } else {
                                    std::rc::Rc::new(vec![path.clone()])
                                };
                                let icon = crate::components::icons::entry_icon(file);
                                let inline_editing =
                                    inline_rename && editing_path.as_deref() == Some(path.as_str());
                                let editing_view =
                                    inline_editing.then(|| editing_view.clone()).flatten();
                                let rename_error =
                                    inline_editing.then(|| rename_error.clone()).flatten();
                                let has_rename_error = rename_error.is_some();
                                let expanded = hovered_card.as_deref() == Some(path.as_str())
                                    || (is_selected && selected.len() == 1);
                                render_grid_card(
                                    GridCardParams {
                                        file,
                                        path,
                                        name,
                                        is_dir,
                                        has_subdirectories,
                                        is_selected,
                                        is_action_target,
                                        h,
                                        pid,
                                        paths,
                                        icon,
                                        editing_view,
                                        has_rename_error,
                                        theme,
                                        calculating_sizes,
                                        provisional_size,
                                        histogram_total,
                                        card_width,
                                        active,
                                        show_media_previews,
                                        search_results,
                                        trash_panel,
                                        show_grid_thumbnails,
                                        use_system_icons,
                                        show_checkboxes,
                                        layout,
                                        expanded,
                                    },
                                    cx,
                                )
                            })
                            .collect::<Vec<_>>();
                        div()
                            .w_full()
                            .flex_none()
                            .h(px(layout.row_height()))
                            .flex()
                            .items_start()
                            .children(cells)
                    })
                    .collect::<Vec<_>>()
            }
        };
        let list = {
            let scroll = tab.list_scroll.0.borrow().base_handle.clone();
            let viewport = view
                .pane_sizes
                .get(&pane_id)
                .map(|size| size.height)
                .unwrap_or_else(|| view.panes_height())
                .max(logical(200.0));
            let actual_viewport = scroll.bounds().size.height.as_f32();
            let max_scroll = (*presentation.heights.last().unwrap() + crate::style::row_height()
                - if actual_viewport > 0.0 {
                    actual_viewport
                } else {
                    viewport
                })
            .max(0.0);
            let offset = (-scroll.offset().y.as_f32()).clamp(0.0, max_scroll);
            if scroll.offset().y.as_f32() != -offset {
                scroll.set_offset(point(px(0.0), px(-offset)));
            }
            let visible = super::grid_scroll::visible_prefix(
                &presentation.heights,
                tab.is_grouped(),
                layout.row_height(),
                offset,
                if actual_viewport > 0.0 {
                    actual_viewport
                } else {
                    viewport
                },
            );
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
                .child(div().h(px(visible.top)).flex_none())
                .children(render_rows(visible.range, cx))
                .child(
                    div()
                        .h(px(
                            (*presentation.heights.last().unwrap() - visible.bottom).max(0.0)
                        ))
                        .flex_none(),
                )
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
            *presentation.heights.last().unwrap() + crate::style::row_height()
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
        .child(
            div()
                .absolute()
                .left_0()
                .right_0()
                .bottom_0()
                .h(px(status_bar_height()))
                .occlude()
                .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
                .on_scroll(|_, _, cx| cx.stop_propagation())
                .min_w_0()
                .flex_none()
                .overflow_hidden()
                .flex()
                .items_center()
                .gap_3()
                .px_3()
                // The action cells span the bar's height.
                .pr_0()
                .bg(theme.header)
                .rounded_br(status_corner)
                .border_t(rems(0.0625))
                .border_color(theme.border)
                .text_size(rems(0.75))
                .text_color(theme.text)
                .tabular_figures()
                .child(
                    cx.i18n()
                        .text_with_args(Message::StatusFolders, &folder_args),
                )
                .child(cx.i18n().text_with_args(Message::StatusFiles, &file_args))
                .children(super::filter_status::chip(
                    tab,
                    &pane_id,
                    handle.clone(),
                    theme,
                    cx,
                ))
                .when(!selected.is_empty(), |bar| {
                    let (folder_count, file_count, size) =
                        (selection.folders, selection.file_count, selection.bytes);
                    let count = selection.shown.len();
                    let mut args = FluentArgs::new();
                    args.set("count", count);
                    args.set("number", format_number(count as u64, lang));
                    args.set("folder_count", folder_count);
                    args.set("file_count", file_count);
                    args.set("folders", format_number(folder_count as u64, lang));
                    args.set("files", format_number(file_count as u64, lang));
                    args.set("size", format_size(size, false, false, lang));
                    let message = match (folder_count, file_count) {
                        (0, _) => Message::SelectedFiles,
                        (_, 0) => Message::SelectedFolders,
                        _ => Message::SelectedMixed,
                    };
                    let summary = cx.i18n().text_with_args(message, &args);
                    bar.child("•").child(
                        div()
                            .id(SharedString::from(format!(
                                "file-selection-summary-{pane_id}"
                            )))
                            .min_w_0()
                            .text_ellipsis()
                            .overflow_hidden()
                            .text_color(theme.accent)
                            .fixed_tooltip(Tooltip::text(summary.clone()))
                            .child(summary),
                    )
                })
                .child(div().flex_1())
                .child(status_actions(
                    &pane_id,
                    tab.show_size_histogram,
                    (!tab.is_duplicates()).then(|| tab.is_grouped()),
                    tab.view_mode,
                    status_corner,
                    handle.clone(),
                    theme,
                    cx,
                )),
        )
}
