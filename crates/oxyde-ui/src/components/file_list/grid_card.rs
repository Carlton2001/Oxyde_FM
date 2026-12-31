use super::card_body::{self, CardBody};
use super::cells::Slot;
use super::label_area::LabelArea;
use super::presentation::{action_target_border, selection_checkbox};
use crate::app::{
    may_take_files, FileDragData, FileDragPreview, FileDropTargetExt, OxydeApp, ProgramDropExt,
};
use crate::components::tooltip::hover::SharedTooltipExt;
use crate::components::tooltip::Tooltip;
use crate::elements::painted::ListFonts;
use crate::scale::rem_pixels;
use crate::style::{CardLayout, CARD_BORDER, CARD_MARGIN};
use crate::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::FileEntry;

pub(super) struct GridCardParams<'a> {
    pub(super) file: &'a FileEntry,
    /// In a search, the folder of the entry from the one searched.
    pub(super) found_in: Option<String>,
    pub(super) path: String,
    pub(super) name: String,
    pub(super) is_dir: bool,
    pub(super) has_subdirectories: bool,
    pub(super) is_selected: bool,
    /// The entry Rename and F2 act on within the selection: the only outlined card.
    pub(super) is_action_target: bool,
    pub(super) h: Entity<OxydeApp>,
    /// The view that draws the list.
    pub(super) list_view: EntityId,
    pub(super) pid: String,
    pub(super) paths: std::rc::Rc<Vec<String>>,
    pub(super) icon: crate::components::icons::IconType,
    pub(super) editing_view: Option<Entity<crate::components::input::TextInput>>,
    pub(super) has_rename_error: bool,
    pub(super) theme: OxydeTheme,
    pub(super) fonts: ListFonts,
    pub(super) calculating_sizes: bool,
    pub(super) provisional_size: bool,
    pub(super) histogram_total: u64,
    pub(super) slot: Slot,
    pub(super) active: bool,
    pub(super) show_media_previews: bool,
    pub(super) search_results: bool,
    /// The pane lists the trash: a drag from it moves items out instead of copying.
    pub(super) trash_panel: bool,
    pub(super) programs: &'a crate::app::ProgramRows,
    pub(super) show_grid_thumbnails: bool,
    pub(super) use_system_icons: bool,
    pub(super) show_checkboxes: bool,
    pub(super) layout: CardLayout,
    /// The card is under the pointer or selected alone: a grid card shows its whole name.
    pub(super) expanded: bool,
}

pub(super) fn render_grid_card(params: GridCardParams<'_>, cx: &mut App) -> Stateful<Div> {
    let GridCardParams {
        file,
        found_in,
        path,
        list_view,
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
        fonts,
        calculating_sizes,
        provisional_size,
        histogram_total,
        slot,
        active,
        show_media_previews,
        search_results,
        trash_panel,
        programs,
        show_grid_thumbnails,
        use_system_icons,
        show_checkboxes,
        layout,
        expanded,
    } = params;
    let grid = matches!(layout, CardLayout::Grid(_));
    let margins = 2.0 * rem_pixels(CARD_MARGIN).as_f32();
    let card_size = size(px(slot.width - margins), px(slot.height - margins));
    let label = SharedString::from(name.clone());
    let pane_fill = if active {
        theme.active_background
    } else {
        theme.background
    };
    let border = if has_rename_error {
        theme.error
    } else if is_action_target {
        action_target_border(&theme, active)
    } else {
        theme.border.opacity(0.0)
    };
    let archive = file.archive_format();
    let can_browse = is_dir || archive.is_some() || file.needs_mount_for_browsing();
    let can_drop = is_dir || archive.is_some_and(|format| format.writable());
    let loading_size =
        calculating_sizes && crate::workspace::measurable_folder(file) && !file.is_calculated;
    let area = LabelArea::default();
    let mut card = div()
        .id(SharedString::from(format!("file-card-{path}")))
        .relative()
        .when(histogram_total > 0, |d| {
            d.child(
                crate::elements::rounded_fill::rounded_fill(
                    (file.size as f64 / histogram_total as f64) as f32,
                    rems(0.3125),
                    theme.size_bar,
                )
                .absolute()
                .left(rems(0.0625))
                .right(rems(0.0625))
                .top(rems(0.0625))
                .bottom(rems(0.0625)),
            )
        })
        // The selection rectangle hits the same body: see `GridGeometry::card_span`.
        .w(card_size.width)
        .h(card_size.height)
        .m(CARD_MARGIN)
        .rounded_md()
        .border(CARD_BORDER)
        .border_color(border)
        .bg(if programs.is_over(&path) {
            theme.drag_hover
        } else if is_selected {
            theme.selected
        } else {
            pane_fill
        })
        .group("file-grid-card")
        .relative()
        .when(!is_selected, |d| d.hover(|d| d.bg(theme.hover)))
        .file_tooltip(
            h.clone(),
            pid.clone(),
            path.clone(),
            Tooltip::item_revision(file, provisional_size),
            cx,
            Tooltip::for_item(
                file.clone(),
                search_results,
                show_media_previews,
                provisional_size,
            ),
        )
        .on_mouse_down(MouseButton::Left, {
            let path = path.clone();
            let h = h.clone();
            let pid = pid.clone();
            let area = area.clone();
            move |e, _, cx| {
                cx.stop_propagation();
                let path = path.clone();
                let is_dir = is_dir;
                h.update(cx, |this, cx| {
                    this.activate_pane(&pid, cx);
                    area.note_press(e, this);
                    this.begin_item_press(&pid, e);
                    let preserve_multi_selection = !e.modifiers.control
                        && !e.modifiers.shift
                        && this.state.find_pane(&pid).is_some_and(|pane| {
                            let selection = &pane.active_tab().selected_paths;
                            selection.len() > 1 && selection.contains(&path)
                        });
                    if !preserve_multi_selection {
                        this.toggle_selection(
                            &pid,
                            path.clone(),
                            e.modifiers.control,
                            e.modifiers.shift,
                            cx,
                        );
                    }
                    if e.click_count == 2 && !e.modifiers.control && !e.modifiers.shift {
                        this.open_file_item(&pid, path, is_dir, cx);
                    }
                });
            }
        })
        .on_click({
            let h = h.clone();
            let path = path.clone();
            let pid = pid.clone();
            let area = area.clone();
            move |event, window, cx| {
                h.update(cx, |this, cx| {
                    if area.name_clicked(event) {
                        this.handle_slow_rename_click(path.clone(), is_dir, event, window, cx);
                    }
                    this.finish_item_selection_click(&pid, &path, event, cx);
                });
            }
        })
        .on_mouse_down(MouseButton::Middle, {
            let h = h.clone();
            let pid = pid.clone();
            let path = path.clone();
            move |_, _, cx| {
                cx.stop_propagation();
                if can_browse {
                    h.update(cx, |this, cx| {
                        this.open_directory_item(&pid, path.clone(), true, cx)
                    });
                }
            }
        })
        .map(|card| super::item_menu::item_menu(card, &h, &pid, &path, is_dir))
        .on_drag(
            FileDragData {
                paths: paths.clone(),
                source_pane_id: pid.clone(),
                from_trash: trash_panel,
            },
            {
                let h = h.clone();
                move |data: &FileDragData, cursor_offset, window, cx| {
                    let app = h.clone();
                    let paths = paths.to_vec();
                    let from_trash = data.from_trash;
                    cx.new(|cx| {
                        FileDragPreview::new(
                            paths,
                            cursor_offset,
                            is_dir,
                            from_trash,
                            app,
                            window,
                            cx,
                        )
                    })
                }
            },
        )
        .external_drag_payload(crate::app::outgoing_drag(h.clone()))
        .when(grid, |card| {
            card.child(hover_tracker(&h, list_view, &pid, &path))
        });
    let body = CardBody {
        file,
        found_in,
        path: path.clone(),
        name,
        is_dir,
        has_subdirectories,
        is_selected,
        h: h.clone(),
        pid: pid.clone(),
        icon,
        editing_view,
        theme,
        fonts,
        area,
        loading_size,
        provisional_size,
        show_grid_thumbnails,
        use_system_icons,
        show_checkboxes,
        expanded,
        border,
        // A hovered card's fill replaces its own; the overlay lays it over the pane's.
        fill: if programs.is_over(&path) {
            theme.drag_hover
        } else if is_selected {
            theme.selected
        } else if expanded {
            theme.hover
        } else {
            pane_fill
        },
        pane_fill,
    };
    card = if slot.picture {
        card_body::picture(card, body, card_size)
    } else if grid {
        card_body::grid(card, body, layout, cx)
    } else {
        card_body::tile(card, body, layout, cx)
    };
    if can_drop {
        card = card
            .external_file_drop(h.clone(), path.clone())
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
                    let target = target.clone();
                    h.update(cx, |this, cx| {
                        this.execute_file_drop(paths.to_vec(), target, cx);
                    });
                }
            });
    } else if !trash_panel && may_take_files(file) {
        card = card.program_drop(h.clone(), path.clone(), label, programs.takes(&path));
    }
    card.when(grid && show_checkboxes, |d| {
        d.child(
            div()
                .absolute()
                .top(card_body::GRID_CARD_CONTROL_INSET)
                .left(card_body::GRID_CARD_CONTROL_INSET)
                .when(!is_selected, |d| {
                    d.opacity(0.0)
                        .group_hover("file-grid-card", |s| s.opacity(1.0))
                })
                .child(selection_checkbox(
                    is_selected,
                    path.clone(),
                    pid.clone(),
                    h.clone(),
                    theme,
                )),
        )
    })
}

/// Notes the card under the pointer, whose whole name then shows. GPUI keeps one hover
/// listener per element and the card's own holds its tooltip.
fn hover_tracker(
    h: &Entity<OxydeApp>,
    list_view: EntityId,
    pane_id: &str,
    path: &str,
) -> Stateful<Div> {
    let (h, pane_id, path) = (h.clone(), pane_id.to_string(), path.to_string());
    div()
        .id(SharedString::from(format!("file-card-hover-{path}")))
        .absolute()
        .inset_0()
        .on_hover(move |hovered, _, cx| {
            if h.update(cx, |this, _| {
                this.set_hovered_card(&pane_id, &path, *hovered)
            }) {
                cx.notify(list_view);
            }
        })
}
