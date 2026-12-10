use super::menus::{
    directory_context_menu, location_context_menu, pinned_context_menu, FolderMarks,
};
use super::{pinned_display_name, sidebar_item_height};
use crate::ui::app::FileDropTargetExt;
use crate::ui::app::{
    ContextMenuContent, ContextMenuInstance, FileDragData, FileDragPreview, OxydeApp, PlaceList,
    SECONDARY_DRAG,
};
use crate::ui::components::tooltip::hover::{HoverRegion, SharedTooltipExt};
use crate::ui::components::tooltip::Tooltip;
use crate::ui::i18n::I18nContext;
use crate::ui::paths::paths_match;
use crate::ui::style::HIDDEN_OPACITY;
use crate::ui::theme::OxydeTheme;
use crate::ui::workspace::SidebarItem;
use gpui::prelude::*;
use gpui::*;
use std::collections::HashSet;

/// A collapsed folder opens under a drag resting on it, from Oxyde or another application.
fn opens_under_drag<E: InteractiveElement>(row: E, h: &Entity<OxydeApp>, path: &str) -> E {
    fn track(h: &Entity<OxydeApp>, path: &str, inside: bool, cx: &mut App) {
        h.update(cx, |this, cx| {
            if inside {
                this.hover_tree_during_drag(path, cx);
            } else {
                this.leave_tree_during_drag(path);
            }
        });
    }
    row.on_drag_move::<FileDragData>({
        let h = h.clone();
        let path = path.to_owned();
        move |event, _, cx| {
            let inside = event.bounds.contains(&event.event.position);
            track(&h, &path, inside, cx);
        }
    })
    .on_drag_move::<ExternalPaths>({
        let h = h.clone();
        let path = path.to_owned();
        move |event, _, cx| {
            let inside = event.bounds.contains(&event.event.position);
            track(&h, &path, inside, cx);
        }
    })
}

/// Network and the trash: places without a path, whose icon keeps the text color
/// and whose tooltip names no path.
pub(super) fn is_virtual_place(path: &str) -> bool {
    path == "__network_vincinity__" || path == "trash://"
}

pub(super) struct SidebarRowPresentation {
    pub(super) pinned_paths: HashSet<String>,
    pub(super) expandable_drives: HashSet<String>,
    pub(super) show_tooltips: bool,
    pub(super) use_system_icons: bool,
    /// Rows render while the app is being updated: they cannot read it.
    pub(super) mounting_volume: Option<String>,
    pub(super) pinned_reorder: Option<crate::ui::app::PinnedReorder>,
    /// How far each row of the reordered list slides aside while another is moved.
    pub(super) pinned_shifts: std::collections::HashMap<String, f32>,
    /// The depths of the tree's guides crossing each row.
    pub(super) guide_levels: Vec<std::ops::Range<usize>>,
    /// Those of the open folder's branch, by row.
    pub(super) branch_guides: std::collections::HashMap<usize, std::ops::Range<usize>>,
    /// A file chooser's places, whose application's folders show as folders.
    pub(super) chooser_places: Option<std::sync::Arc<crate::ui::workspace::sidebar::ChooserPlaces>>,
}

pub(super) fn render_sidebar_rows(
    range: std::ops::Range<usize>,
    cx: &mut App,
    items_for_list: &[SidebarItem],
    h: &Entity<OxydeApp>,
    sel: &Option<String>,
    presentation: &SidebarRowPresentation,
) -> Vec<AnyElement> {
    let SidebarRowPresentation {
        pinned_paths: pinned_paths_for_list,
        expandable_drives,
        show_tooltips,
        use_system_icons,
        mounting_volume,
        pinned_reorder,
        pinned_shifts,
        guide_levels,
        branch_guides,
        chooser_places,
    } = presentation;
    let (show_tooltips, use_system_icons) = (*show_tooltips, *use_system_icons);
    let items = items_for_list;
    let sel = sel.clone();
    range
        .map(|i| {
            let theme = *OxydeTheme::global(cx);
            let item = &items[i];
            let is_cloud_root = matches!(item, SidebarItem::CloudRoot { .. });
            let h = h.clone();

            match item {
                // ── Section header ─────────────────────────────
                SidebarItem::Header => crate::ui::elements::separator::horizontal(theme.border)
                    .w_full()
                    .h(px(sidebar_item_height(item)))
                    .px_3()
                    .into_any_element(),

                // ── Quick-access (pinned) item ─────────────────
                SidebarItem::Pinned { item } | SidebarItem::CloudRoot { item } => {
                    let path = item.path.clone();
                    let is_home = item.name.is_empty();
                    let reorderable =
                        !is_cloud_root && !is_home && pinned_paths_for_list.contains(&path);
                    let pinned_list = pinned_reorder
                        .as_ref()
                        .is_some_and(|reorder| reorder.list == PlaceList::Pinned);
                    let moving = pinned_list
                        && pinned_reorder
                            .as_ref()
                            .is_some_and(|reorder| reorder.path == path);
                    let shift = if pinned_list {
                        pinned_shifts.get(&path).copied().unwrap_or(0.0)
                    } else {
                        0.0
                    };
                    let is_sel = sel
                        .as_deref()
                        .is_some_and(|selected| paths_match(selected, &path));
                    let sel_bg: Hsla = theme.selected;
                    let hov_bg: Hsla = if is_sel {
                        theme.selection_hover
                    } else {
                        theme.hover
                    };
                    let is_dimmed = item.name.starts_with('.');

                    // The pinned folders sit one chevron's width in, under their entry.
                    let row = div()
                        .id(SharedString::from(format!("sb-pin-{}", path)))
                        .w_full()
                        .h(px(super::sidebar_entry_h()))
                        .px_3()
                        .when(reorderable, |d| {
                            d.pl(rems(0.75) + super::favorite_row::INDENT)
                        })
                        .flex()
                        .items_center()
                        .when(is_dimmed, |d| d.opacity(HIDDEN_OPACITY))
                        .relative()
                        .when(is_sel, |d| {
                            d.bg(sel_bg)
                                .child(crate::ui::components::sidebar::selection_outline(
                                    theme.accent,
                                ))
                        })
                        // Lifted: its place stays open until the others close it.
                        .when(moving, |d| d.opacity(0.0))
                        .hover(move |s| s.bg(hov_bg))
                        .when(show_tooltips, |d| {
                            let name = pinned_display_name(item, cx.i18n());
                            if is_virtual_place(&path) {
                                d.shared_tooltip(
                                    h.clone(),
                                    HoverRegion::DirectoryTree,
                                    format!("pinned:{path}"),
                                    cx,
                                    Tooltip::text(name),
                                )
                            } else {
                                d.shared_tooltip(
                                    h.clone(),
                                    HoverRegion::DirectoryTree,
                                    format!("pinned:{path}"),
                                    cx,
                                    Tooltip::with_meta(name, path.clone()),
                                )
                            }
                        })
                        // Left click → select + navigate
                        .on_mouse_down(MouseButton::Left, {
                            let h = h.clone();
                            let p = path.clone();
                            move |event: &MouseDownEvent, _, cx| {
                                let pointer = event.position;
                                h.update(cx, |this, cx| {
                                    this.sidebar_selected_path = Some(p.clone());
                                    let id = this.state.active_pane_id.clone();
                                    this.navigate_to(&id, p.clone(), cx);
                                    if reorderable {
                                        this.press_pinned(PlaceList::Pinned, p.clone(), pointer);
                                    }
                                });
                            }
                        })
                        // Middle click → open in new tab
                        .on_mouse_down(MouseButton::Middle, {
                            let h = h.clone();
                            let p = path.clone();
                            move |_, _, cx| {
                                h.update(cx, |this, cx| {
                                    let id = this.state.active_pane_id.clone();
                                    this.add_tab(&id, p.clone(), false, cx);
                                });
                            }
                        })
                        // Right click → select + context menu
                        .on_mouse_down(MouseButton::Right, {
                            let h = h.clone();
                            let p = path.clone();
                            let is_qa = pinned_paths_for_list
                                .iter()
                                .any(|pinned| crate::ui::paths::paths_match(pinned, &path));
                            move |e, _, cx| {
                                let pos = e.position;
                                let items = if is_qa {
                                    pinned_context_menu(cx.i18n(), h.clone(), p.clone())
                                } else {
                                    location_context_menu(cx.i18n(), h.clone(), p.clone())
                                };
                                h.update(cx, |this, cx| {
                                    this.sidebar_selected_path = Some(p.clone());
                                    this.context_menus.clear();
                                    this.context_menus.push(ContextMenuInstance {
                                        shortcuts: false,
                                        native_bounds: None,
                                        position: pos,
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
                                .child({
                                    let icon_path = if is_cloud_root {
                                        "icons/cloudy.svg"
                                    } else {
                                        match path.as_str() {
                                            "__network_vincinity__" => "icons/globe.svg",
                                            "trash://" => "icons/trash-sidebar.svg",
                                            _ if is_home => "icons/house.svg",
                                            _ if chooser_places
                                                .as_ref()
                                                .is_some_and(|places| places.added(&path)) =>
                                            {
                                                "icons/folder.svg"
                                            }
                                            _ => "icons/pin.svg",
                                        }
                                    };
                                    svg().path(icon_path).size_4().text_color(
                                        if is_home || is_virtual_place(&path) {
                                            theme.text
                                        } else {
                                            theme.accent
                                        },
                                    )
                                }),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(theme.text)
                                .child(pinned_display_name(item, cx.i18n())),
                        )
                        .external_file_drop(h.clone(), path.clone())
                        .drag_over::<FileDragData>({
                            let h = h.clone();
                            let tgt = path.clone();
                            move |style, data, _, cx| {
                                if h.update(cx, |this, cx| {
                                    this.note_drag_target(&data.paths, &tgt, cx)
                                }) {
                                    return style;
                                }
                                style.bg(theme.drag_hover)
                            }
                        })
                        .on_drop({
                            let h = h.clone();
                            let tgt = path.clone();
                            move |data: &FileDragData, _, cx| {
                                let paths = data.paths.clone();
                                h.update(cx, |this, cx| {
                                    this.execute_file_drop(paths.to_vec(), tgt.clone(), cx);
                                });
                            }
                        });
                    // Keyed by position too: after a drop, a row at a new place starts settled
                    // instead of gliding back from the offset its layout now includes.
                    div()
                        .relative()
                        .child(row)
                        .with_spring(
                            SharedString::from(format!("sb-pin-shift-{path}-{i}")),
                            crate::ui::elements::motion::glide(shift),
                            |row, y| row.top(px(y)),
                        )
                        .into_any_element()
                }

                // ── Drive item ─────────────────────────────────
                SidebarItem::Drive { drive, is_expanded } => {
                    let path = drive.path.clone();
                    let actions = oxyde_lib::platform::platform().volumes().actions(drive);
                    let is_remote = drive.drive_type == "remote";
                    let has_subs = expandable_drives.contains(&path);
                    let is_sel = sel
                        .as_deref()
                        .is_some_and(|selected| paths_match(selected, &path));
                    let is_exp = *is_expanded;
                    let sel_bg: Hsla = theme.selected;
                    let hov_bg: Hsla = if is_sel {
                        theme.selection_hover
                    } else {
                        theme.hover
                    };
                    let label = crate::ui::format::drive_name(drive, cx.i18n());

                    div()
                        .id(SharedString::from(format!("sb-drv-{}", path)))
                        .w_full()
                        .h(px(sidebar_item_height(item)))
                        .px_3()
                        .flex()
                        .items_center()
                        .relative()
                        .when(is_sel, |d| {
                            d.bg(sel_bg)
                                .child(crate::ui::components::sidebar::selection_outline(
                                    theme.accent,
                                ))
                        })
                        .hover(move |s| s.bg(hov_bg))
                        .when(show_tooltips, |d| {
                            d.shared_tooltip(
                                h.clone(),
                                HoverRegion::DirectoryTree,
                                format!("drive:{path}"),
                                cx,
                                Tooltip::for_drive(label.clone(), drive.clone()),
                            )
                        })
                        // Left click → select + navigate (single) / toggle (double)
                        .on_mouse_down(MouseButton::Left, {
                            let h = h.clone();
                            let p = path.clone();
                            move |e, _, cx| {
                                h.update(cx, |this, cx| {
                                    this.sidebar_selected_path = Some(p.clone());
                                    if e.click_count == 2 && has_subs {
                                        this.toggle_sidebar_path(p.clone(), cx);
                                    } else {
                                        let id = this.state.active_pane_id.clone();
                                        this.navigate_to(&id, p.clone(), cx);
                                    }
                                });
                            }
                        })
                        // Middle click → open in new tab
                        .on_mouse_down(MouseButton::Middle, {
                            let h = h.clone();
                            let p = path.clone();
                            move |_, _, cx| {
                                h.update(cx, |this, cx| {
                                    let id = this.state.active_pane_id.clone();
                                    this.add_tab(&id, p.clone(), false, cx);
                                });
                            }
                        })
                        // Right click → select + context menu
                        .on_mouse_down(MouseButton::Right, {
                            let h = h.clone();
                            let p = path.clone();
                            move |e, _, cx| {
                                let pos = e.position;
                                let items = super::menus::drive_menu_with_image(
                                    cx,
                                    h.clone(),
                                    p.clone(),
                                    actions,
                                    is_remote,
                                );
                                h.update(cx, |this, cx| {
                                    this.sidebar_selected_path = Some(p.clone());
                                    this.context_menus.clear();
                                    this.context_menus.push(ContextMenuInstance {
                                        shortcuts: false,
                                        native_bounds: None,
                                        position: pos,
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
                        // Chevron expand toggle
                        .child(super::folder_row::chevron(has_subs, is_exp, theme, {
                            let h = h.clone();
                            let p = path.clone();
                            move |_, cx| {
                                h.update(cx, |view, cx| view.toggle_sidebar_path(p.clone(), cx))
                            }
                        }))
                        // Drive icon + label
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
                                        .path(crate::ui::components::icons::drive_icon_path(drive))
                                        .size_4()
                                        .text_color(theme.text),
                                ),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(theme.text)
                                .child(label),
                        )
                        .external_file_drop(h.clone(), path.clone())
                        .drag_over::<FileDragData>({
                            let h = h.clone();
                            let tgt = path.clone();
                            move |style, data, _, cx| {
                                if h.update(cx, |this, cx| {
                                    this.note_drag_target(&data.paths, &tgt, cx)
                                }) {
                                    return style;
                                }
                                style.bg(theme.drag_hover)
                            }
                        })
                        .on_drop({
                            let h = h.clone();
                            let tgt = path.clone();
                            move |data: &FileDragData, _, cx| {
                                let paths = data.paths.clone();
                                h.update(cx, |this, cx| {
                                    this.execute_file_drop(paths.to_vec(), tgt.clone(), cx);
                                });
                            }
                        })
                        .when(has_subs && !is_exp, |row| opens_under_drag(row, &h, &path))
                        .into_any_element()
                }

                SidebarItem::Volume { volume } => {
                    let mounting = mounting_volume.as_deref() == Some(volume.id.as_str());
                    super::volume_row::render(item, volume, show_tooltips, mounting, h, theme, cx)
                }

                SidebarItem::Favorites { is_expanded } => super::favorite_row::render_header(
                    PlaceList::Favorites,
                    *is_expanded,
                    h,
                    theme,
                    cx,
                ),
                SidebarItem::PinnedGroup { is_expanded } => super::favorite_row::render_header(
                    PlaceList::Pinned,
                    *is_expanded,
                    h,
                    theme,
                    cx,
                ),

                SidebarItem::Favorite { item, missing } => {
                    let favorites = pinned_reorder
                        .as_ref()
                        .filter(|reorder| reorder.list == PlaceList::Favorites);
                    let row = super::favorite_row::FavoriteRow {
                        item,
                        missing: *missing,
                        index: i,
                        show_tooltips,
                        selected: sel
                            .as_deref()
                            .is_some_and(|selected| paths_match(selected, &item.path)),
                        moving: favorites.is_some_and(|reorder| reorder.path == item.path),
                        shift: if favorites.is_some() {
                            pinned_shifts.get(&item.path).copied().unwrap_or(0.0)
                        } else {
                            0.0
                        },
                    };
                    row.render(&h, theme, cx)
                }

                SidebarItem::Linux { is_expanded } => super::linux_row::render(
                    *is_expanded,
                    show_tooltips,
                    sel.as_deref(),
                    h,
                    theme,
                    cx,
                ),

                // ── Directory item ─────────────────────────────
                SidebarItem::Directory {
                    node,
                    depth,
                    is_expanded,
                } => {
                    let path = node.path.clone();
                    let is_sel = sel
                        .as_deref()
                        .is_some_and(|selected| paths_match(selected, &path));
                    let has_subs = node.has_subdirs;
                    let directory_menu: std::rc::Rc<dyn Fn(Point<Pixels>, &mut App)> =
                        std::rc::Rc::new({
                            let h = h.clone();
                            let p = path.clone();
                            move |pos, cx| {
                                let app = h.read(cx);
                                let marks = FolderMarks {
                                    pinned: app
                                        .places
                                        .pinned_items
                                        .iter()
                                        .any(|item| paths_match(&item.path, &p)),
                                    favorite: app.is_favorite(&p),
                                };
                                let items =
                                    directory_context_menu(cx.i18n(), h.clone(), p.clone(), marks);
                                h.update(cx, |this, cx| {
                                    this.sidebar_selected_path = Some(p.clone());
                                    this.context_menus.clear();
                                    this.context_menus.push(ContextMenuInstance {
                                        shortcuts: false,
                                        native_bounds: None,
                                        position: pos,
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
                        });
                    let is_exp = *is_expanded;
                    let row = super::folder_row::FolderRow {
                        path: &path,
                        name: &node.name,
                        depth: *depth,
                        expandable: has_subs,
                        expanded: *is_expanded,
                        selected: is_sel,
                        dimmed: node.is_hidden || node.is_system,
                        use_system_icons,
                        guides: guide_levels.get(i).cloned().unwrap_or_default(),
                        branch: branch_guides.get(&i).cloned().unwrap_or_default(),
                    };
                    row.render(SharedString::from(format!("sb-dir-{}", path)), theme, {
                        let h = h.clone();
                        let p = path.clone();
                        move |_, cx| {
                            h.update(cx, |view, cx| view.toggle_sidebar_path(p.clone(), cx))
                        }
                    })
                    .w_full()
                    .when(show_tooltips, |d| {
                        d.shared_tooltip(
                            h.clone(),
                            HoverRegion::DirectoryTree,
                            format!("directory:{path}"),
                            cx,
                            Tooltip::with_meta(node.name.clone(), path.clone()),
                        )
                    })
                    // Left click → select + navigate / toggle on double
                    .on_mouse_down(MouseButton::Left, {
                        let h = h.clone();
                        let p = path.clone();
                        move |e, _, cx| {
                            h.update(cx, |this, cx| {
                                this.sidebar_selected_path = Some(p.clone());
                                if e.click_count == 2 && has_subs {
                                    this.toggle_sidebar_path(p.clone(), cx);
                                } else {
                                    let id = this.state.active_pane_id.clone();
                                    this.navigate_to(&id, p.clone(), cx);
                                }
                            });
                        }
                    })
                    // Middle click → open in new tab
                    .on_mouse_down(MouseButton::Middle, {
                        let h = h.clone();
                        let p = path.clone();
                        move |_, _, cx| {
                            h.update(cx, |this, cx| {
                                let id = this.state.active_pane_id.clone();
                                this.add_tab(&id, p.clone(), false, cx);
                            });
                        }
                    })
                    // Right click → select + context menu, at the release where that
                    // button also drags.
                    .on_mouse_down(MouseButton::Right, {
                        let h = h.clone();
                        let p = path.clone();
                        let menu = directory_menu.clone();
                        move |e, _, cx| {
                            h.update(cx, |this, _| this.sidebar_selected_path = Some(p.clone()));
                            if !SECONDARY_DRAG {
                                menu(e.position, cx);
                            }
                        }
                    })
                    .when(SECONDARY_DRAG, |row| {
                        let menu = directory_menu.clone();
                        row.on_aux_click(move |e, _, cx| {
                            if e.is_right_click() {
                                menu(e.position(), cx);
                            }
                        })
                        .secondary_drag()
                    })
                    // Drag source
                    .on_drag(
                        FileDragData {
                            paths: std::rc::Rc::new(vec![path.clone()]),
                            source_pane_id: "sidebar".to_string(),
                            from_trash: false,
                        },
                        {
                            let drag_path = path.clone();
                            let h_drag = h.clone();
                            move |_, cursor_offset, window, cx| {
                                let app = h_drag.clone();
                                let paths = vec![drag_path.clone()];
                                cx.new(|cx| {
                                    FileDragPreview::new(
                                        paths,
                                        cursor_offset,
                                        true,
                                        false,
                                        app,
                                        window,
                                        cx,
                                    )
                                })
                            }
                        },
                    )
                    .external_drag_payload(crate::ui::app::outgoing_drag())
                    // Drag target
                    .external_file_drop(h.clone(), path.clone())
                    .drag_over::<FileDragData>({
                        let h = h.clone();
                        let tgt = path.clone();
                        let self_path = path.clone();
                        move |style, data, _, cx| {
                            if *data.paths == vec![self_path.clone()] {
                                return style;
                            }
                            if h.update(cx, |this, cx| this.note_drag_target(&data.paths, &tgt, cx))
                            {
                                return style;
                            }
                            style.bg(theme.drag_hover)
                        }
                    })
                    .on_drop({
                        let h = h.clone();
                        let tgt = path.clone();
                        let self_path = path.clone();
                        move |data: &FileDragData, _, cx| {
                            if *data.paths == vec![self_path.clone()] {
                                return;
                            }
                            let paths = data.paths.clone();
                            h.update(cx, |this, cx| {
                                this.execute_file_drop(paths.to_vec(), tgt.clone(), cx);
                            });
                        }
                    })
                    .when(has_subs && !is_exp, |row| opens_under_drag(row, &h, &path))
                    .into_any_element()
                }
            }
        })
        .collect::<Vec<_>>()
}
