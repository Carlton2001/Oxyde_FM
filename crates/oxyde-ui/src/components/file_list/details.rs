use super::details_row::{render_details_row, DetailsRowParams};
use super::duplicate_header;
use super::group_header::render as group_header;
use super::headers::render_headers;
use super::presentation::status_actions;
use super::status_bar_height;
use crate::app::FileDropTargetExt;
use crate::app::GroupSelection;
use crate::app::{ContextMenuContent, ContextMenuInstance, DragTarget, FileDragData, OxydeApp};
use crate::components::scrollbar::{render_scrollbar, ScrollbarAxis};
use crate::components::tooltip::NativeTooltipExt;
use crate::components::tooltip::Tooltip;
use crate::components::{pane_context_menu_items, with_grid_sort};
use crate::date_groups::{DisplayRow, GroupKey};
use crate::format::{format_number, format_size};
use crate::i18n::{FluentArgs, I18nContext, Language, Message};
use crate::scale::{logical, rem_pixels};
use crate::style::DetailsColumnWidths;
use crate::style::TabularFigures;
use crate::theme::OxydeTheme;
use crate::workspace::{PaneState, TabLoadStatus, ViewMode};
use gpui::prelude::*;
use gpui::*;

pub(super) fn render_details_file_list(
    view: &OxydeApp,
    pane_id: String,
    handle: Entity<OxydeApp>,
    p_id_cap: String,
    theme: OxydeTheme,
    language: Language,
    pane: &PaneState,
    cx: &mut Context<OxydeApp>,
) -> AnyElement {
    let active_tab = pane.active_tab();
    let search_results = active_tab.quick_search.is_some();
    let calculating_sizes = active_tab.size_calculation.is_some()
        || active_tab.folder_sizes.has_pending()
        || active_tab.folder_sizes.has_ready();
    let presentation = active_tab.presentation(None, 1);
    let files = presentation.files.clone();
    let histogram_total = if active_tab.show_size_histogram {
        presentation.histogram_total
    } else {
        0
    };
    let rows = presentation.rows.clone();
    let count = (rows.len() + 1) as f32;
    let protected_folder = matches!(
        &active_tab.load_status,
        TabLoadStatus::Error(Message::PathAccessDenied)
    );
    let empty_message = if !files.is_empty() {
        None
    } else if !active_tab.files.is_empty() {
        Some(cx.i18n().text(Message::EmptyFiltered).to_string())
    } else {
        match &active_tab.load_status {
            TabLoadStatus::Loading if active_tab.is_duplicates() => {
                Some(cx.i18n().text(Message::QuickSearchRunning).to_string())
            }
            TabLoadStatus::Loading => Some(cx.i18n().text(Message::FolderLoading).to_string()),
            TabLoadStatus::Ready => Some(
                cx.i18n()
                    .text(if active_tab.is_duplicates() {
                        active_tab.no_duplicates_message()
                    } else if active_tab.quick_search.is_some() {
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

    let pane_size = view.pane_sizes.get(&pane_id).cloned().unwrap_or(Size {
        width: view.list_width,
        height: view.panes_height(),
    });
    let pane_viewport_w = pane_size.width.max(1.0);

    let trash_panel = active_tab.path == "trash://";
    let active_deleted_width = active_tab.deleted_col_width;
    let show_permissions = view.show_permissions_column();
    let fixed_w = logical(active_tab.fixed_columns_width(show_permissions));
    let permissions_w = logical(active_tab.permissions_column_width(show_permissions));
    let columns = DetailsColumnWidths::for_viewport_with_search(
        pane_viewport_w - fixed_w,
        active_tab.type_col_width,
        active_tab.size_col_width,
        active_tab.date_col_width,
        search_results || trash_panel,
    );
    // Reserve the horizontal track only when the columns overflow the pane.
    let h_track = if columns.content_width() + fixed_w > pane_viewport_w + 1.0 {
        crate::components::scrollbar::track_width()
    } else {
        0.0
    };
    let estimated_v_h = (pane_size.height
        - rem_pixels(crate::style::TAB_BAR_HEIGHT).as_f32()
        - rem_pixels(crate::style::NAV_BAR_HEIGHT).as_f32()
        - if active_tab.quick_search_query().is_some() {
            logical(32.0)
        } else {
            0.0
        }
        - crate::style::column_header_height()
        - status_bar_height()
        - h_track)
        .max(1.0);
    let content_h = (count * crate::style::row_height()).max(1.0);
    let network_panel = active_tab.path == "__network_vincinity__";
    let name_w = if network_panel {
        columns.total() * 0.34
    } else {
        columns.name
    };
    let type_w = if network_panel {
        columns.total() * 0.22
    } else {
        columns.file_type
    };
    let size_w = if network_panel {
        columns.total() * 0.22
    } else {
        columns.size
    };
    let date_w = if network_panel {
        columns.total() * 0.22
    } else {
        columns.date
    };
    let location_w = columns.location;
    let total_w = columns.total() + fixed_w;

    let is_active_pane = view.state.active_pane_id == pane_id;
    let status_corner = view.pane_corner(&pane_id);
    let is_dragging_v = matches!(view.drag_target, Some(DragTarget::FileListV { ref pane_id, .. }) if pane_id == &p_id_cap);
    let use_system_icons = cfg!(target_os = "windows") && view.use_system_icons();
    let show_checkboxes = view.show_checkboxes();
    let show_media_previews = view.show_media_previews;

    let selection = active_tab.selection_snapshot();
    let selected_paths = selection.paths.clone();
    let action_target = active_tab.displayed_outline(&presentation.rows);
    let displayed_folders = presentation.folders;
    let displayed_files = files.len().saturating_sub(displayed_folders);
    // A drag carries only what the filters show, never a hidden or vanished entry.
    let drag_selection = selection.shown.clone();
    let selected_folders = selection.folders;
    let selected_files = selection.file_count;
    let selected_bytes = selection.bytes;
    let selection_summary = if drag_selection.is_empty() {
        None
    } else {
        let mut args = FluentArgs::new();
        args.set("count", drag_selection.len());
        args.set(
            "number",
            format_number(drag_selection.len() as u64, language),
        );
        args.set("folder_count", selected_folders);
        args.set("file_count", selected_files);
        args.set("folders", format_number(selected_folders as u64, language));
        args.set("files", format_number(selected_files as u64, language));
        args.set("size", format_size(selected_bytes, false, false, language));
        let message = match (selected_folders, selected_files) {
            (0, _) => Message::SelectedFiles,
            (_, 0) => Message::SelectedFolders,
            _ => Message::SelectedMixed,
        };
        Some(cx.i18n().text_with_args(message, &args))
    };
    let inline_rename = view.inline_rename;
    let inline_rename_path = view.editing_path.clone();
    let inline_rename_view = view.editing_view.clone();
    let inline_rename_error = view.rename_error.map(|message| cx.i18n().text(message));
    let rename_shake_id = view.rename_shake_id;
    let folder_subdirectory_flags = view.folder_has_subdirs.clone();
    let cloud_badges = view.cloud_badge_snapshot();

    let mut container = div()
        .on_scroll(|_, window, cx| crate::components::tooltip::hover::dismiss(window, cx))
        .child(crate::components::tooltip::hover::container(
            handle.clone(),
            pane_id.clone(),
            px(crate::style::column_header_height()),
            px(status_bar_height()),
            cx,
        ))
        .flex_1()
        .min_h_0()
        .flex()
        .flex_col()
        .rounded_br(status_corner)
        .bg(if is_active_pane {
            theme.active_background
        } else {
            theme.background
        })
        .overflow_hidden()
        .relative()
        .child(
            canvas(|bounds, _, _| bounds, {
                let h = handle.clone();
                let p_id = pane_id.clone();
                move |_, bounds: Bounds<Pixels>, _, cx| {
                    let b = Bounds {
                        origin: Point {
                            x: bounds.origin.x.as_f32(),
                            y: bounds.origin.y.as_f32(),
                        },
                        size: Size {
                            width: bounds.size.width.as_f32(),
                            height: (bounds.size.height.as_f32() - status_bar_height() - h_track)
                                .max(1.0),
                        },
                    };
                    h.update(cx, |this, _| {
                        this.list_bounds.insert(p_id.clone(), b);
                    });
                }
            })
            .absolute()
            .size_full(),
        )
        // 1. Background fixe du header (en dessous)
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(crate::style::COLUMN_HEADER_HEIGHT)
                .bg(theme.header)
                // The full-width strip owns the separator: the header cells only span the columns.
                .border_b(rems(0.0625))
                .border_color(theme.border),
        )
        // 2. Contenu défilant (Headers + List)
        .child(
            div().size_full().child(
                div()
                    .absolute()
                    .left(active_tab.list_scroll_h.offset().x + rem_pixels(rems(0.5)))
                    .w(px(total_w))
                    .top_0()
                    .bottom(px(status_bar_height() + h_track))
                    .flex()
                    .flex_col()
                    .child(render_headers(
                        view,
                        pane_id.clone(),
                        handle.clone(),
                        name_w,
                        location_w,
                        type_w,
                        size_w,
                        permissions_w,
                        date_w,
                        if trash_panel {
                            logical(active_tab.deleted_col_width)
                        } else {
                            0.0
                        },
                        &theme,
                        cx.i18n(),
                        crate::format::date_format(cx),
                    ))
                    .child(
                        uniform_list(
                            SharedString::from(format!("file-list-{}", pane_id)),
                            rows.len() + 1,
                            {
                                let files = files.clone();
                                let rows = rows.clone();
                                let groups = presentation.groups.clone();
                                let collapsed = active_tab.collapsed_groups.clone();
                                let h_inner = handle.clone();
                                let p_id_for_list = pane_id.clone();
                                let selected_paths = selected_paths.clone();
                                let action_target = action_target.clone();
                                let drag_selection = drag_selection.clone();
                                let comparing = active_tab.compared_groups();
                                let size_flashes = active_tab.folder_sizes.size_flashes();
                                let provisional_sizes = active_tab.folder_sizes.provisional_paths();
                                let folder_subdirectory_flags = folder_subdirectory_flags.clone();
                                move |range, _, cx| {
                                    let folder_subdirectory_flags =
                                        folder_subdirectory_flags.clone();
                                    range
                                        .map(|i| {
                                            if i == rows.len() {
                                                return div()
                                                    .w_full()
                                                    .h(px(crate::style::row_height()))
                                                    .into_any_element();
                                            }
                                            let theme = *OxydeTheme::global(cx);
                                            let index = match &rows[i] {
                                                DisplayRow::Header(
                                                    group @ GroupKey::Duplicate {
                                                        group: rank, ..
                                                    },
                                                    _,
                                                ) => {
                                                    return duplicate_header::render(
                                                        group.clone(),
                                                        &files,
                                                        groups
                                                            .get(group)
                                                            .map(Vec::as_slice)
                                                            .unwrap_or_default(),
                                                        collapsed.contains(group),
                                                        comparing.contains(rank),
                                                        p_id_for_list.clone(),
                                                        h_inner.clone(),
                                                        crate::style::row_height(),
                                                        cx,
                                                    )
                                                }
                                                DisplayRow::Header(group, count) => {
                                                    return group_header(
                                                        group.clone(),
                                                        *count,
                                                        collapsed.contains(group),
                                                        GroupSelection::for_members(
                                                            &files,
                                                            groups
                                                                .get(group)
                                                                .map(Vec::as_slice)
                                                                .unwrap_or_default(),
                                                            &selected_paths,
                                                        ),
                                                        p_id_for_list.clone(),
                                                        h_inner.clone(),
                                                        crate::style::row_height(),
                                                        cx,
                                                    )
                                                }
                                                DisplayRow::Files(indices) => indices[0],
                                            };
                                            let file = cloud_badges.entry(&files[index]);
                                            let file = file.as_ref();
                                            let is_dir = file.is_dir;
                                            let path = file.path.clone();
                                            let size_flash = size_flashes.get(&path).copied();
                                            let provisional_size = is_dir
                                                && file.is_calculated
                                                && provisional_sizes.contains(&path);
                                            let is_selected = selected_paths.contains(&path);
                                            let is_action_target =
                                                action_target.as_deref() == Some(path.as_str());
                                            let has_subdirectories = is_dir
                                                && folder_subdirectory_flags
                                                    .get(&path)
                                                    .copied()
                                                    .unwrap_or(false);
                                            let p_id = p_id_for_list.clone();
                                            let h = h_inner.clone();
                                            let inline_editing = inline_rename
                                                && inline_rename_path.as_deref()
                                                    == Some(path.as_str());
                                            let editing_view = inline_editing
                                                .then(|| inline_rename_view.clone())
                                                .flatten();
                                            let rename_error = inline_editing
                                                .then(|| inline_rename_error.clone())
                                                .flatten();

                                            render_details_row(
                                                DetailsRowParams {
                                                    file,
                                                    path,
                                                    is_dir,
                                                    is_selected,
                                                    is_action_target,
                                                    has_subdirectories,
                                                    p_id,
                                                    h,
                                                    editing_view,
                                                    rename_error,
                                                    rename_shake_id,
                                                    selection: &drag_selection,
                                                    theme,
                                                    histogram_total,
                                                    total_w,
                                                    name_w,
                                                    location_w,
                                                    type_w,
                                                    size_w,
                                                    permissions_w,
                                                    date_w,
                                                    active_deleted_width,
                                                    is_active_pane,
                                                    show_media_previews,
                                                    show_checkboxes,
                                                    use_system_icons,
                                                    search_results,
                                                    network_panel,
                                                    calculating_sizes,
                                                    provisional_size,
                                                    size_flash,
                                                    trash_panel,
                                                    language,
                                                },
                                                cx,
                                            )
                                        })
                                        .collect::<Vec<_>>()
                                }
                            },
                        )
                        .on_mouse_down(MouseButton::Left, {
                            let h = handle.clone();
                            let p_id_cap = pane_id.clone();
                            move |e, _, cx| {
                                let pos = e.position;
                                let modifiers = e.modifiers;
                                h.update(cx, |this, cx| {
                                    this.activate_pane(&p_id_cap, cx);
                                    if this.go_up_on_double_click(&p_id_cap, e, cx) {
                                        return;
                                    }
                                    if !modifiers.control && !modifiers.shift {
                                        if let Some(pane) = this.state.find_pane_mut(&p_id_cap) {
                                            let tab = pane.active_tab_mut();
                                            tab.selected_paths.clear();
                                            tab.selection_anchor = None;
                                        }
                                    }
                                    this.drag_target = Some(DragTarget::SelectionRectangle {
                                        pane_id: p_id_cap.clone(),
                                        start_pos: pos,
                                        current_pos: pos,
                                        modifiers,
                                        initial_selection: this
                                            .rectangle_initial_selection(&p_id_cap, modifiers),
                                        covered: None,
                                    });
                                    cx.notify();
                                });
                            }
                        })
                        .on_mouse_down(
                            MouseButton::Right,
                            background_menu(handle.clone(), pane_id.clone()),
                        )
                        .external_file_drop(handle.clone(), active_tab.path.clone())
                        .drag_over::<FileDragData>({
                            let p_id_cap = pane_id.clone();
                            let h_over = handle.clone();
                            let current_path = active_tab.path.clone();
                            move |style, data, _, cx| {
                                if data.source_pane_id != p_id_cap {
                                    if h_over.update(cx, |this, cx| {
                                        this.note_drag_target(&data.paths, &current_path, cx)
                                    }) {
                                        return style;
                                    }
                                    style.bg(theme.selected)
                                } else {
                                    style
                                }
                            }
                        })
                        .on_drop({
                            let h = handle.clone();
                            let p_id_cap = pane_id.clone();
                            move |data: &FileDragData, _, cx| {
                                let paths = data.paths.clone();
                                h.update(cx, |this, cx| {
                                    let target = this
                                        .state
                                        .find_pane(&p_id_cap)
                                        .map(|p| p.active_tab().path.clone())
                                        .unwrap_or_default();
                                    if !target.is_empty() {
                                        this.execute_file_drop(paths.to_vec(), target, cx);
                                    }
                                });
                            }
                        })
                        .track_scroll(&active_tab.list_scroll)
                        .w_full()
                        .flex_1()
                        .min_h_0(),
                    ),
            ),
        )
        // Blank area right of the last column also opens the background menu.
        .child(
            div()
                .absolute()
                .top(px(crate::style::column_header_height()))
                .bottom(px(status_bar_height() + h_track))
                .left(active_tab.list_scroll_h.offset().x + rem_pixels(rems(0.5)) + px(total_w))
                .right_0()
                .on_mouse_down(
                    MouseButton::Right,
                    background_menu(handle.clone(), pane_id.clone()),
                ),
        )
        .when(!active_tab.is_duplicates(), |list| {
            list.child(super::selection_button::render(
                view,
                &pane_id,
                handle.clone(),
                theme,
                cx,
            ))
        })
        // 3. Gutters interactifs
        .child(
            div()
                .absolute()
                .top(px(crate::style::column_header_height()))
                .left_0()
                .bottom_0()
                .w(rems(0.5))
                .on_mouse_down(
                    MouseButton::Right,
                    background_menu(handle.clone(), pane_id.clone()),
                )
                .on_mouse_down(MouseButton::Left, {
                    let h = handle.clone();
                    let p_id_cap = pane_id.clone();
                    move |e, _, cx| {
                        cx.stop_propagation();
                        let pos = e.position;
                        let modifiers = e.modifiers;
                        h.update(cx, |this, cx| {
                            this.activate_pane(&p_id_cap, cx);
                            if this.go_up_on_double_click(&p_id_cap, e, cx) {
                                return;
                            }
                            if !modifiers.control && !modifiers.shift {
                                if let Some(pane) = this.state.find_pane_mut(&p_id_cap) {
                                    let tab = pane.active_tab_mut();
                                    tab.selected_paths.clear();
                                    tab.selection_anchor = None;
                                }
                            }
                            this.drag_target = Some(DragTarget::SelectionRectangle {
                                pane_id: p_id_cap.clone(),
                                start_pos: pos,
                                current_pos: pos,
                                modifiers,
                                initial_selection: this
                                    .rectangle_initial_selection(&p_id_cap, modifiers),
                                covered: None,
                            });
                            cx.notify();
                        });
                    }
                }),
        )
        .child(
            div()
                .absolute()
                .top(px(crate::style::column_header_height()))
                .right(px(crate::components::scrollbar::track_width()))
                .bottom_0()
                .w(rems(0.5))
                .on_mouse_down(
                    MouseButton::Right,
                    background_menu(handle.clone(), pane_id.clone()),
                )
                .on_mouse_down(MouseButton::Left, {
                    let h = handle.clone();
                    let p_id_cap = pane_id.clone();
                    move |e, _, cx| {
                        cx.stop_propagation();
                        let pos = e.position;
                        let modifiers = e.modifiers;
                        h.update(cx, |this, cx| {
                            this.activate_pane(&p_id_cap, cx);
                            if this.go_up_on_double_click(&p_id_cap, e, cx) {
                                return;
                            }
                            if !modifiers.control && !modifiers.shift {
                                if let Some(pane) = this.state.find_pane_mut(&p_id_cap) {
                                    let tab = pane.active_tab_mut();
                                    tab.selected_paths.clear();
                                    tab.selection_anchor = None;
                                }
                            }
                            this.drag_target = Some(DragTarget::SelectionRectangle {
                                pane_id: p_id_cap.clone(),
                                start_pos: pos,
                                current_pos: pos,
                                modifiers,
                                initial_selection: this
                                    .rectangle_initial_selection(&p_id_cap, modifiers),
                                covered: None,
                            });
                            cx.notify();
                        });
                    }
                }),
        );

    // Selection Rectangle
    if let Some(DragTarget::SelectionRectangle {
        pane_id: ref drag_pane_id,
        start_pos,
        current_pos,
        ..
    }) = view.drag_target
    {
        if drag_pane_id == &pane_id {
            let list_origin = view
                .list_bounds
                .get(&pane_id)
                .map(|b| b.origin)
                .unwrap_or(Point { x: 0.0, y: 0.0 });

            let rect_x = start_pos.x.as_f32().min(current_pos.x.as_f32()) - list_origin.x;
            let rect_y = start_pos.y.as_f32().min(current_pos.y.as_f32()) - list_origin.y;
            let rect_w = (start_pos.x.as_f32() - current_pos.x.as_f32()).abs();
            let rect_h = (start_pos.y.as_f32() - current_pos.y.as_f32()).abs();

            container = container.child(
                div()
                    .absolute()
                    .left(px(rect_x))
                    .top(px(rect_y))
                    .w(px(rect_w))
                    .h(px(rect_h))
                    .bg(theme.selected)
                    .border(rems(0.0625))
                    .border_color(theme.accent),
            );
        }
    }

    // Prefer the measured list viewport, like the grid, so the thumb reaches the rail end.
    let measured_v_h = active_tab
        .list_scroll
        .0
        .borrow()
        .base_handle
        .bounds()
        .size
        .height
        .as_f32();
    let v_v_h = if measured_v_h > 0.0 {
        measured_v_h
    } else {
        estimated_v_h
    };
    let pane_suffix = format!("pane-{}", pane_id);
    let v_offset = -active_tab
        .list_scroll
        .0
        .borrow()
        .base_handle
        .offset()
        .y
        .as_f32();

    // Vertical scrollbar and its scroll-to-top affordance.
    let rail = super::measured_rail(
        view,
        &pane_id,
        &active_tab.list_scroll.0.borrow().base_handle,
    );
    let mut vertical_scroll_zone = div()
        .absolute()
        .map(|zone| match rail {
            Some((top, height)) => zone.top(px(top)).h(px(height)),
            None => zone
                .top(px(crate::style::column_header_height()))
                .bottom(px(status_bar_height() + h_track)),
        })
        .right_0()
        .w(rems(3.625))
        .group("file-list-scroll-zone")
        .map(|zone| super::scroll_top::hover_zone(zone, handle.clone(), &pane_id))
        .child(render_scrollbar(
            theme,
            handle.clone(),
            ScrollbarAxis::Vertical,
            v_v_h,
            content_h,
            v_offset,
            is_dragging_v,
            format!("v-{}", pane_suffix),
            None,
            active_tab.list_scroll.0.borrow().base_handle.clone(),
            {
                let p_id = p_id_cap.clone();
                move |this, track_id, v_h, c_h, _| {
                    this.drag_target = Some(DragTarget::FileListV {
                        pane_id: p_id.clone(),
                        viewport_h: v_h,
                        content_h: c_h,
                        track_id,
                    });
                }
            },
        ));

    vertical_scroll_zone = vertical_scroll_zone.child(super::scroll_top::button(
        theme,
        handle.clone(),
        pane_id.clone(),
        view.scroll_zone_hover.as_deref() == Some(pane_id.as_str()),
        &active_tab.scroll_top_anchor,
        v_offset,
        v_v_h,
        content_h,
    ));
    container = container.child(vertical_scroll_zone);

    // Horizontal scrollbar overlay
    container = container.child(
        div().absolute().left_0().bottom(px(status_bar_height())).right(px(crate::components::scrollbar::track_width())).h(px(crate::components::scrollbar::track_width()))
            .child(render_scrollbar(theme, handle.clone(), ScrollbarAxis::Horizontal, pane_viewport_w, columns.content_width() + fixed_w, -active_tab.list_scroll_h.offset().x.as_f32(), matches!(view.drag_target, Some(DragTarget::FileListH { ref pane_id, .. }) if pane_id == &p_id_cap), format!("h-{}", pane_suffix), None, active_tab.list_scroll_h.clone(), {
                let p_id = p_id_cap.clone();
                move |this, track_id, v_w, c_w, _| {
                    this.drag_target = Some(DragTarget::FileListH { pane_id: p_id.clone(), viewport_w: v_w, content_w: c_w, track_id });
                }
            }))
    );

    if let Some(message) = empty_message {
        container = container.child(
            div()
                .absolute()
                .when(!protected_folder, |empty| {
                    empty.top(px(crate::style::column_header_height() + logical(18.0)))
                })
                .when(protected_folder, |empty| {
                    empty
                        .top(px(crate::style::column_header_height()))
                        .bottom(px(status_bar_height()))
                        .items_center()
                })
                .left_0()
                .right_0()
                .flex()
                .justify_center()
                .text_color(theme.text_muted)
                .text_size(rems(0.8125))
                .child(if protected_folder {
                    super::protected_folder_message(message, &theme).into_any_element()
                } else {
                    super::filter_status::empty_message(
                        message,
                        active_tab,
                        &pane_id,
                        handle.clone(),
                        cx,
                    )
                }),
        );
    }

    let count_label = |count: usize, message| {
        let mut args = FluentArgs::new();
        args.set("count", count);
        args.set("number", format_number(count as u64, language));
        cx.i18n().text_with_args(message, &args)
    };
    let folders_label = count_label(displayed_folders, Message::StatusFolders);
    let files_label = count_label(displayed_files, Message::StatusFiles);
    container = container.child(
        div()
            .occlude()
            .on_any_mouse_down(|_, _, cx| cx.stop_propagation())
            .on_scroll(|_, _, cx| cx.stop_propagation())
            .absolute()
            .left_0()
            .right_0()
            .bottom_0()
            .h(px(status_bar_height()))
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
            .child(folders_label)
            .child(files_label)
            .children(super::filter_status::chip(
                active_tab,
                &pane_id,
                handle.clone(),
                theme,
                cx,
            ))
            .when_some(selection_summary, |bar, summary| {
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
                active_tab.show_size_histogram,
                (!active_tab.is_duplicates()).then(|| active_tab.is_grouped()),
                ViewMode::Details,
                status_corner,
                handle.clone(),
                theme,
                cx,
            )),
    );

    container.into_any_element()
}

/// Opens the folder background menu from any blank area of the details view.
fn background_menu(
    handle: Entity<OxydeApp>,
    pane_id: String,
) -> impl Fn(&MouseDownEvent, &mut Window, &mut App) + 'static {
    move |event, _, cx| {
        cx.stop_propagation();
        let position = event.position;
        handle.update(cx, |this, cx| {
            this.activate_pane(&pane_id, cx);
            let items = with_grid_sort(
                pane_context_menu_items(cx.i18n(), handle.clone(), pane_id.clone(), this),
                this,
                handle.clone(),
                &pane_id,
                cx.i18n(),
            );
            this.context_menus.clear();
            this.context_menus.push(ContextMenuInstance {
                shortcuts: true,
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
    }
}
