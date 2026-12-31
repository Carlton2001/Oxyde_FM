use super::cloud_status::status_glyph;
use super::label_area::LabelArea;
use super::presentation::{
    action_target_border, file_type_display, network_category, selection_checkbox, size_histogram,
    size_loading,
};
use super::row_content::{RowContent, CELL_PADDING, ROW_ICON};
use crate::app::results::ResultFolders;
use crate::app::{
    may_take_files, FileDragData, FileDragPreview, FileDropTargetExt, OxydeApp, ProgramDropExt,
};
use crate::components::icons::{file_glyph, render_file_icon};
use crate::components::tooltip::hover::SharedTooltipExt;
use crate::components::tooltip::NativeTooltipExt;
use crate::components::tooltip::Tooltip;
use crate::elements::painted::{painted, Line, ListFonts};
use crate::format::{format_date, format_size};
use crate::i18n::{I18nContext, Message};
use crate::scale::logical;
use crate::style::HIDDEN_OPACITY;
use crate::theme::OxydeTheme;
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::FileEntry;

/// GPUI's own line height, in font sizes.
const SIZE_LINE_HEIGHT: f32 = std::f32::consts::GOLDEN_RATIO;

pub(super) struct DetailsRowParams<'a> {
    pub(super) file: &'a FileEntry,
    pub(super) path: String,
    pub(super) is_dir: bool,
    pub(super) is_selected: bool,
    /// The entry Rename and F2 act on within the selection: the only outlined row.
    pub(super) is_action_target: bool,
    /// In a search, where each entry is from the folder searched.
    pub(super) folders: Option<&'a ResultFolders>,
    pub(super) has_subdirectories: bool,
    pub(super) p_id: String,
    pub(super) h: Entity<OxydeApp>,
    pub(super) editing_view: Option<Entity<crate::components::input::TextInput>>,
    pub(super) rename_error: Option<SharedString>,
    pub(super) rename_shake_id: u64,
    /// Selected entries the list shows, in display order: what a drag carries.
    pub(super) selection: &'a std::rc::Rc<Vec<String>>,
    pub(super) theme: OxydeTheme,
    pub(super) fonts: ListFonts,
    pub(super) histogram_total: u64,
    pub(super) total_w: f32,
    pub(super) name_w: f32,
    pub(super) location_w: f32,
    pub(super) type_w: f32,
    pub(super) size_w: f32,
    pub(super) permissions_w: f32,
    pub(super) date_w: f32,
    pub(super) active_deleted_width: f32,
    pub(super) is_active_pane: bool,
    pub(super) show_media_previews: bool,
    pub(super) show_checkboxes: bool,
    pub(super) use_system_icons: bool,
    pub(super) search_results: bool,
    pub(super) network_panel: bool,
    pub(super) calculating_sizes: bool,
    pub(super) provisional_size: bool,
    pub(super) size_flash: Option<std::time::Instant>,
    pub(super) trash_panel: bool,
    pub(super) programs: &'a crate::app::ProgramRows,
    pub(super) language: crate::i18n::Language,
}

pub(super) fn render_details_row(params: DetailsRowParams<'_>, cx: &mut App) -> AnyElement {
    let DetailsRowParams {
        file,
        path,
        is_dir,
        is_selected,
        is_action_target,
        folders,
        has_subdirectories,
        p_id,
        h,
        editing_view,
        rename_error,
        rename_shake_id,
        selection,
        theme,
        fonts,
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
        programs,
        language,
    } = params;
    let archive = file.archive_format();
    let can_browse = is_dir || archive.is_some() || file.needs_mount_for_browsing();
    let can_drop = is_dir || archive.is_some_and(|format| format.writable());
    let is_dimmed = file.is_hidden || file.is_system;
    let shade = |color: Hsla| {
        if is_dimmed {
            color.opacity(HIDDEN_OPACITY)
        } else {
            color
        }
    };
    let area = LabelArea::default();
    let file_name = crate::format::entry_name(file, cx.i18n());
    let icon = crate::components::icons::entry_icon(file);
    let loading = !network_panel
        && calculating_sizes
        && crate::workspace::measurable_folder(file)
        && !file.is_calculated;
    let line = |text: String, color: Hsla| Line::new(text, rems(0.75), color);
    let muted = shade(theme.text_muted);
    let mut columns = Vec::with_capacity(6);
    if network_panel {
        let details = file.network_details.as_ref();
        let category = network_category(file, cx.i18n());
        let workgroup = details.map(|d| d.workgroup.clone()).unwrap_or_default();
        let location = details.map(|d| d.location.clone()).unwrap_or_default();
        columns.extend(
            super::headers::network_columns(
                (type_w, category),
                (size_w, workgroup),
                (date_w, location),
            )
            .into_iter()
            .map(|(_, (width, value))| (width, Some(line(value, theme.text_muted)))),
        );
    }
    if location_w > 0.0 {
        let location = match folders {
            // The end of the path often tells the entries apart.
            Some(folders) => line(folders.of(&path, cx.i18n()), theme.text_muted).cut_middle(),
            None => line(super::presentation::parent_folder(file), theme.text_muted),
        };
        columns.push((location_w, Some(location)));
    }
    // An element over or behind the size cell, laid out past the cells before it.
    let size_cell = |cell: Div| {
        let before = [name_w, location_w, type_w];
        div()
            .absolute()
            .inset_0()
            .flex()
            .children(
                before
                    .into_iter()
                    .filter(|width| *width > 0.0)
                    .map(|width| div().w(px(width)).flex_none()),
            )
            .child(
                cell.w(px(size_w))
                    .flex_none()
                    .h_full()
                    .flex()
                    .flex_col()
                    .justify_center(),
            )
    };
    if !network_panel {
        let kind = line(file_type_display(file, cx.i18n()), muted);
        let size = if provisional_size {
            let size = format_size(file.size, is_dir, file.is_calculated, language);
            line(size, shade(theme.accent))
        } else if is_dir && file.is_calculated && file.size == 0 {
            line(cx.i18n().text(Message::FolderSizeEmpty).to_string(), muted)
        } else {
            let size = format_size(file.size, is_dir, file.is_calculated, language);
            line(size, muted)
        };
        let number = |line: Line| line.tabular().align(TextAlign::Right);
        columns.push((type_w, Some(kind)));
        columns.push((size_w, (!loading).then(|| number(size))));
        if permissions_w > 0.0 {
            let mode = file
                .mode
                .map(|mode| line(crate::format::permissions::octal(mode), muted));
            columns.push((permissions_w, mode.map(number)));
        }
        let modified = format_date(file.modified, crate::format::date_format(cx));
        columns.push((date_w, Some(line(modified, muted).tabular())));
    }
    if trash_panel {
        let deleted = file
            .deleted_time
            .and_then(|date| u64::try_from(date).ok())
            .map(|date| format_date(date, crate::format::date_format(cx)))
            .map(|date| line(date, theme.text_muted).tabular());
        columns.push((logical(active_deleted_width), deleted));
    }
    let flash = size_flash
        .filter(|_| !network_panel)
        .and_then(|started| glow(&path, started, shade(theme.accent)))
        .map(|glow| size_cell(div().child(glow)));
    let named = editing_view.is_none();
    let content = RowContent {
        name_width: name_w,
        checkbox: show_checkboxes,
        icon: (!use_system_icons).then(|| file_glyph(&path, icon, &theme).shaded(shade)),
        name: named.then(|| Line::new(file_name.clone(), rems(0.8125), shade(theme.text))),
        status: file
            .cloud_status
            .filter(|_| named)
            .map(|status| status_glyph(status, &theme).shaded(shade)),
        chevron: (has_subdirectories && named).then(|| shade(theme.text.opacity(0.5))),
        columns,
    };
    let content = painted(fonts, {
        let area = area.clone();
        move |row, painting| content.place(row, &area, painting)
    });
    div()
        .id(SharedString::from(format!("file-row-{}", path)))
        .relative()
        // Selected rows leave a thin gap above and below, so a multiple
        // selection reads as separate items instead of one block.
        .when(is_selected, |d| {
            d.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(rems(0.0625))
                    .bottom(rems(0.0625))
                    .bg(theme.selected),
            )
        })
        .when(histogram_total > 0, |d| {
            d.child(size_histogram(file.size, histogram_total, theme.size_bar))
        })
        // Drawn above the size bar so the outline stays visible.
        .when(is_action_target, |d| {
            d.child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(rems(0.0625))
                    .bottom(rems(0.0625))
                    .border(crate::style::CARD_BORDER)
                    .border_color(action_target_border(&theme, is_active_pane)),
            )
        })
        .flex()
        .items_center()
        .h(px(crate::style::row_height()))
        .w(px(total_w))
        .bg(if is_active_pane {
            theme.active_background
        } else {
            theme.background
        })
        .when(programs.is_over(&path), |row| row.bg(theme.drag_hover))
        .when(!is_selected, |s| s.hover(|s| s.bg(theme.hover)))
        .file_tooltip(
            h.clone(),
            p_id.clone(),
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
            let p = path.clone();
            let h_inner_inner = h.clone();
            let p_id_cap = p_id.clone();
            let area = area.clone();
            move |e, _, cx| {
                cx.stop_propagation();
                let multi = e.modifiers.control;
                let shift = e.modifiers.shift;
                h_inner_inner.update(cx, |this, cx| {
                    this.activate_pane(&p_id_cap, cx);
                    area.note_press(e, this);
                    this.begin_item_press(&p_id_cap, e);
                    // If file is already part of a multi-selection and no modifier
                    // is held, preserve the selection so dragging all files works.
                    // on_click will narrow the selection if no drag happens.
                    let preserve = !multi
                        && !shift
                        && this
                            .state
                            .find_pane(&p_id_cap)
                            .map(|pane| {
                                let sel = &pane.active_tab().selected_paths;
                                sel.len() > 1 && sel.contains(&p)
                            })
                            .unwrap_or(false);
                    if !preserve {
                        this.toggle_selection(&p_id_cap, p.clone(), multi, shift, cx);
                    }
                });
                if e.click_count == 2 && !e.modifiers.control && !e.modifiers.shift {
                    h_inner_inner.update(cx, |this, cx| {
                        this.open_file_item(&p_id_cap, p.clone(), is_dir, cx)
                    });
                }
            }
        })
        .on_click({
            let h = h.clone();
            let p = path.clone();
            let p_id_cap = p_id.clone();
            let area = area.clone();
            move |event, window, cx| {
                h.update(cx, |this, cx| {
                    if area.name_clicked(event) {
                        this.handle_slow_rename_click(p.clone(), is_dir, event, window, cx);
                    }
                    this.finish_item_selection_click(&p_id_cap, &p, event, cx);
                });
            }
        })
        .on_mouse_down(MouseButton::Middle, {
            let p = path.clone();
            let h_inner_inner = h.clone();
            let p_id_cap = p_id.clone();
            move |_, _, cx| {
                cx.stop_propagation();
                if can_browse {
                    h_inner_inner.update(cx, |v, cx| {
                        v.open_directory_item(&p_id_cap, p.clone(), true, cx)
                    });
                }
            }
        })
        .map(|row| super::item_menu::item_menu(row, &h, &p_id, &path, is_dir))
        .on_drag(
            {
                let drag_paths = if is_selected && !selection.is_empty() {
                    selection.clone()
                } else {
                    std::rc::Rc::new(vec![path.clone()])
                };
                FileDragData {
                    paths: drag_paths,
                    source_pane_id: p_id.clone(),
                    from_trash: trash_panel,
                }
            },
            {
                let drag_paths = if is_selected && !selection.is_empty() {
                    selection.clone()
                } else {
                    std::rc::Rc::new(vec![path.clone()])
                };
                let h_drag = h.clone();
                move |data: &FileDragData, cursor_offset, window, cx| {
                    let app = h_drag.clone();
                    let paths = drag_paths.to_vec();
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
        .when(can_drop, |row| {
            let h_drop = h.clone();
            let target_path = path.clone();
            row.external_file_drop(h.clone(), path.clone())
                .drag_over::<FileDragData>({
                    let h_over = h.clone();
                    let tgt = path.clone();
                    move |style, data, _, cx| {
                        if h_over
                            .update(cx, |this, cx| this.note_drag_target(&data.paths, &tgt, cx))
                        {
                            return style;
                        }
                        style.bg(theme.drag_hover)
                    }
                })
                .on_drop(move |data: &FileDragData, _, cx| {
                    let paths = data.paths.clone();
                    let target = target_path.clone();
                    h_drop.update(cx, |this, cx| {
                        this.execute_file_drop(paths.to_vec(), target, cx);
                    });
                })
        })
        .children(flash)
        .child(content)
        // Laid out as the painted parts of the cell are, which leave these their places.
        .when(
            show_checkboxes || use_system_icons || editing_view.is_some(),
            |row| {
                row.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(name_w))
                        .h_full()
                        .flex()
                        .items_center()
                        .when(is_dimmed, |d| d.opacity(HIDDEN_OPACITY))
                        .when(show_checkboxes, |cell| {
                            cell.child(div().ml(CELL_PADDING).flex_none().child(
                                selection_checkbox(
                                    is_selected,
                                    path.clone(),
                                    p_id.clone(),
                                    h.clone(),
                                    theme,
                                ),
                            ))
                        })
                        .when(use_system_icons || editing_view.is_some(), |cell| {
                            cell.child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .h_full()
                                    .px(CELL_PADDING)
                                    .flex()
                                    .items_center()
                                    .gap(CELL_PADDING)
                                    .child(div().flex_none().w(ROW_ICON).when(
                                        use_system_icons,
                                        |place| {
                                            place.child(render_file_icon(
                                                path.clone(),
                                                icon,
                                                ROW_ICON,
                                                &theme,
                                                true,
                                                false,
                                            ))
                                        },
                                    ))
                                    .when_some(editing_view, |cell, editing_view| {
                                        cell.child(rename_field(
                                            &path,
                                            editing_view,
                                            rename_error,
                                            rename_shake_id,
                                            &theme,
                                        ))
                                    }),
                            )
                        }),
                )
            },
        )
        .when(loading, |row| {
            row.child(size_cell(
                div()
                    .px(CELL_PADDING)
                    .when(is_dimmed, |d| d.opacity(HIDDEN_OPACITY))
                    .child(size_loading(&path, theme.accent)),
            ))
        })
        // The name alone, so that a drop beside it goes to the folder shown.
        .when(
            !trash_panel && !network_panel && may_take_files(file),
            |row| {
                row.child(
                    div()
                        .absolute()
                        .top_0()
                        .left_0()
                        .w(px(name_w))
                        .h_full()
                        .program_drop(
                            h.clone(),
                            path.clone(),
                            file_name.into(),
                            programs.takes(&path),
                        ),
                )
            },
        )
        .into_any_element()
}

/// The field of a name being changed, over its cell.
fn rename_field(
    path: &str,
    editing_view: Entity<crate::components::input::TextInput>,
    rename_error: Option<SharedString>,
    rename_shake_id: u64,
    theme: &OxydeTheme,
) -> AnyElement {
    let has_error = rename_error.is_some();
    let field = div()
        .id(SharedString::from(format!("inline-rename-{path}")))
        .flex_1()
        .min_w_0()
        .h_full()
        .flex()
        .items_center()
        .when_some(rename_error, |field, error| {
            field
                .fixed_tooltip(Tooltip::text(error))
                .border(rems(0.0625))
                .border_color(theme.error)
                .rounded_sm()
        })
        .child(editing_view.into_any_element());
    if !has_error {
        return field.into_any_element();
    }
    field
        .with_animation(
            SharedString::from(format!("rename-shake-{rename_shake_id}")),
            Animation::new(std::time::Duration::from_millis(300)),
            |field, delta| {
                let amplitude = (1.0 - delta) * logical(8.0);
                let offset = (delta * std::f32::consts::PI * 6.0).sin() * amplitude;
                field.relative().left(px(offset))
            },
        )
        .into_any_element()
}

/// The glow behind a folder size that has just been found.
fn glow(path: &str, started: std::time::Instant, color: Hsla) -> Option<impl IntoElement> {
    let duration = crate::workspace::SIZE_FLASH_DURATION;
    // Virtualized rows must not flash later when scrolled into view.
    if started.elapsed() >= duration {
        return None;
    }
    let glow = div().h(rems(0.75 * SIZE_LINE_HEIGHT)).with_animation(
        SharedString::from(format!("size-flash-{path}-{started:?}")),
        Animation::new(duration),
        move |cell, progress| {
            // GPUI also supplies the final frame immediately for reduced motion.
            let fade = if progress >= 1.0 {
                0.0
            } else {
                (1.0 - started.elapsed().as_secs_f32() / duration.as_secs_f32()).clamp(0.0, 1.0)
            };
            cell.bg(color.opacity(0.24 * fade * fade))
        },
    );
    Some(glow)
}
