//! The table of groups, a details list as the main window's: one row per group, sorted by
//! any column, whose Type, Size and Date headers filter as in a folder.
use super::Shell;
use crate::app::duplicate_tab::{
    group_size_text, group_types_text, Group, GroupColumn, GroupWidths,
};
use crate::app::{DragTarget, OxydeApp};
use crate::components::file_list::headers::{header_cell, HeaderFilter};
use crate::components::file_list::{badge, filter_summary};
use crate::components::icons::{entry_icon, render_file_icon};
use crate::components::scrollbar::{render_scrollbar, ScrollbarAxis};
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::focus_ring::keyboard_focused;
use crate::format::{date_format, format_date, format_number};
use crate::i18n::{I18nContext, Message};
use crate::scale::{logical, rem_pixels};
use crate::style::TabularFigures;
use crate::theme::{OxydeTheme, ThemeContext};
use crate::workspace::FilterColumn;
use gpui::prelude::*;
use gpui::*;
use oxyde_platform_api::models::DuplicateContent;

/// The widths a row lays its cells out with.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Columns {
    name: f32,
    copies: f32,
    file_type: f32,
    size: f32,
    folder: f32,
    modified: f32,
}

impl Columns {
    /// Shares `viewport`. The name and the folder take what the others leave, and keep a
    /// minimum: a pane too narrow for it scrolls sideways, as the file list.
    fn new(viewport: f32, widths: GroupWidths) -> Self {
        let (name_min, folder_min) = (logical(180.0), logical(160.0));
        let [copies, file_type, size, modified] = [
            widths.copies,
            widths.file_type,
            widths.size,
            widths.modified,
        ]
        .map(logical);
        let taken = copies + file_type + size + modified + name_min + folder_min;
        let extra = (viewport - crate::style::details_horizontal_padding() - taken).max(0.0);
        Self {
            name: name_min + extra * 0.55,
            copies,
            file_type,
            size,
            folder: folder_min + extra * 0.45,
            modified,
        }
    }

    fn total(&self) -> f32 {
        self.name + self.copies + self.file_type + self.size + self.folder + self.modified
    }

    fn content_width(&self) -> f32 {
        self.total() + crate::style::details_horizontal_padding()
    }
}

/// The width the table needs in a pane of `viewport`, larger when it scrolls sideways.
pub(crate) fn content_width(viewport: f32, widths: GroupWidths) -> f32 {
    Columns::new(viewport, widths).content_width()
}

pub(super) fn render(shell: &Shell, window: &Window, cx: &App) -> Div {
    let theme = *cx.theme();
    let view = shell.view;
    let pane_width = shell
        .app
        .pane_sizes
        .get(shell.pane_id)
        .map_or(shell.app.list_width, |size| size.width);
    let columns = Columns::new(pane_width, view.widths);
    let content_width = columns.content_width();
    // Room for the horizontal track, only when the columns overflow the pane.
    let track_h = if content_width > pane_width + 1.0 {
        crate::components::scrollbar::track_width()
    } else {
        0.0
    };
    let background = shell.background(&theme);
    let look = RowLook {
        columns,
        background,
        keyboard: shell.is_active_pane() && keyboard_focused(&shell.app.regions.groups, window),
        contents_known: shell.tab.searched_duplicate_contents(),
        system_icons: cfg!(target_os = "windows") && shell.app.use_system_icons(),
    };
    let count = view.shown.groups.len();
    let content_h = (count as f32 * crate::style::row_height()).max(1.0);
    let base = view.scroll.0.borrow().base_handle.clone();
    let measured = base.bounds().size.height.as_f32();
    let viewport_h = if measured > 0.0 { measured } else { content_h };
    let (handle, pane) = (shell.handle.clone(), shell.pane_id.to_owned());
    let shown = view.shown.clone();
    let rows = uniform_list(shell.id("rows"), count, move |range, _, cx| {
        range
            .filter_map(|row| {
                let group = shown.listing.groups.get(*shown.groups.get(row)?)?;
                Some(render_row(group, row, look, &pane, &handle, cx))
            })
            .collect::<Vec<_>>()
    })
    .track_scroll(&view.scroll)
    .w_full()
    .flex_1()
    .min_h_0();
    let (dragged_v, dragged_h) = (shell.pane_id.to_owned(), shell.pane_id.to_owned());
    let dragging_v = matches!(&shell.app.drag_target,
        Some(DragTarget::DuplicatesV { pane_id, .. }) if pane_id == shell.pane_id);
    let dragging_h = matches!(&shell.app.drag_target,
        Some(DragTarget::DuplicatesH { pane_id, .. }) if pane_id == shell.pane_id);
    let offset_x = view.scroll_h.offset().x;
    div()
        .relative()
        .min_h_0()
        .overflow_hidden()
        .bg(background)
        .on_scroll(|_, window, cx| crate::components::tooltip::hover::dismiss(window, cx))
        // The full-width strip owns the separator: the header cells only span the columns.
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(crate::style::COLUMN_HEADER_HEIGHT)
                .bg(theme.header)
                .border_b(rems(0.0625))
                .border_color(theme.border),
        )
        .child(
            div()
                .absolute()
                .left(offset_x + rem_pixels(rems(0.5)))
                .w(px(columns.total()))
                .top_0()
                .bottom(px(track_h))
                .flex()
                .flex_col()
                .child(render_headers(shell, columns, theme, cx))
                .child(rows),
        )
        .child(
            div()
                .absolute()
                .top(px(crate::style::column_header_height()))
                .bottom(px(track_h))
                .right_0()
                .w(px(crate::components::scrollbar::track_width()))
                .child(render_scrollbar(
                    theme,
                    shell.handle.clone(),
                    ScrollbarAxis::Vertical,
                    viewport_h,
                    content_h,
                    -base.offset().y.as_f32(),
                    dragging_v,
                    format!("duplicate-groups-{}", shell.pane_id),
                    None,
                    base,
                    move |this, track_id, viewport_h, content_h, _| {
                        this.drag_target = Some(DragTarget::DuplicatesV {
                            pane_id: dragged_v.clone(),
                            viewport_h,
                            content_h,
                            track_id,
                        });
                    },
                )),
        )
        .child(
            div()
                .absolute()
                .left_0()
                .bottom_0()
                .right(px(crate::components::scrollbar::track_width()))
                .h(px(track_h))
                .child(render_scrollbar(
                    theme,
                    shell.handle.clone(),
                    ScrollbarAxis::Horizontal,
                    pane_width,
                    content_width,
                    -offset_x.as_f32(),
                    dragging_h,
                    format!("duplicate-groups-{}", shell.pane_id),
                    None,
                    view.scroll_h.clone(),
                    move |this, track_id, viewport_w, content_w, _| {
                        this.drag_target = Some(DragTarget::DuplicatesH {
                            pane_id: dragged_h.clone(),
                            viewport_w,
                            content_w,
                            track_id,
                        });
                    },
                )),
        )
}

fn render_headers(shell: &Shell, columns: Columns, theme: OxydeTheme, cx: &App) -> Div {
    let i18n = cx.i18n();
    let flags = shell.tab.column_filter_flags();
    let format = date_format(cx);
    let hint = i18n.text(Message::FilterRightClick);
    let filter = |column: FilterColumn, active: bool| {
        let summary = active
            .then(|| filter_summary(shell.tab, column, i18n, format))
            .flatten();
        HeaderFilter {
            pane_id: shell.pane_id.to_owned(),
            column,
            active,
            tooltip: match summary {
                Some(summary) => format!("{summary}\n{hint}"),
                None => hint.to_string(),
            },
        }
    };
    let cells = [
        (GroupColumn::Name, Message::ColumnName, columns.name, None),
        (
            GroupColumn::Copies,
            Message::DuplicateColumnCopies,
            columns.copies,
            None,
        ),
        (
            GroupColumn::Type,
            Message::ColumnType,
            columns.file_type,
            Some(filter(FilterColumn::Type, flags.types)),
        ),
        (
            GroupColumn::Size,
            Message::ColumnSize,
            columns.size,
            Some(filter(FilterColumn::Size, flags.sizes)),
        ),
        (
            GroupColumn::Folder,
            Message::DuplicateCommonFolder,
            columns.folder,
            None,
        ),
        (
            GroupColumn::Modified,
            Message::ColumnModified,
            columns.modified,
            Some(filter(FilterColumn::Date, flags.dates)),
        ),
    ];
    div()
        .flex()
        .items_center()
        .h(crate::style::COLUMN_HEADER_HEIGHT)
        .text_color(theme.text_muted)
        .text_size(rems(0.75))
        .font_weight(crate::style::DEFAULT_FONT_WEIGHT)
        .flex_none()
        .children(cells.into_iter().map(|(column, message, width, filter)| {
            let (handle, tab_id) = (shell.handle.clone(), shell.tab.id.clone());
            header_cell(
                i18n.text(message).as_ref(),
                width,
                shell.view.column() == column,
                shell.view.direction(),
                filter,
                &theme,
                shell.handle.clone(),
                format!("duplicate-header-{}-{column:?}", shell.pane_id),
                move |_, _, cx| {
                    handle.update(cx, |this, cx| {
                        this.sort_duplicate_groups(&tab_id, column, cx)
                    })
                },
            )
        }))
}

/// What every row of the table shares.
#[derive(Clone, Copy)]
struct RowLook {
    columns: Columns,
    background: Hsla,
    /// The keyboard brought the focus here: the selected row is outlined.
    keyboard: bool,
    /// The search compared contents: that they are the same goes without saying.
    contents_known: bool,
    system_icons: bool,
}

fn render_row(
    group: &Group,
    row: usize,
    look: RowLook,
    pane_id: &str,
    handle: &Entity<OxydeApp>,
    cx: &App,
) -> AnyElement {
    let theme = *cx.theme();
    let i18n = cx.i18n();
    let app = handle.read(cx);
    let Some((tab, view)) = app
        .state
        .find_pane(pane_id)
        .map(|pane| pane.active_tab())
        .and_then(|tab| Some((tab, tab.duplicate_groups()?)))
    else {
        return div().into_any_element();
    };
    let columns = look.columns;
    let is_selected = view.selected == Some(group.id);
    let name = oxyde_core::utils::path_text::display(&group.name);
    let folder = if group.folder.is_empty() {
        i18n.text(if view.shown.listing.roots.several() {
            Message::DuplicateSeveralLocations
        } else {
            Message::ResultsSearchedFolder
        })
    } else {
        oxyde_core::utils::path_text::display(&group.folder).into()
    };
    let types = group_types_text(&group.types, i18n);
    let id = |part: &str| SharedString::from(format!("duplicate-group-{part}-{pane_id}-{row}"));
    let tag = if view.is_one_file(group) {
        Some(
            badge(i18n.text(Message::DuplicateSingleFile), theme)
                .id(id("one-file"))
                .fixed_tooltip(Tooltip::text(i18n.text(Message::DuplicateSingleFileHint)))
                .into_any_element(),
        )
    } else {
        match group.content {
            DuplicateContent::Different => Some(
                badge(i18n.text(Message::DuplicateDifferent), theme)
                    .text_color(theme.warning_text)
                    .into_any_element(),
            ),
            DuplicateContent::Identical if !look.contents_known => {
                Some(badge(i18n.text(Message::DuplicateIdentical), theme).into_any_element())
            }
            _ => None,
        }
    };
    let icon = view.shown.listing.files(group).next().map(|file| {
        render_file_icon(
            file.path.clone(),
            entry_icon(file),
            rems(1.0),
            &theme,
            look.system_icons,
            false,
        )
    });
    let cell = |width: f32| {
        div()
            .w(px(width))
            .flex_none()
            .px(rems(0.5))
            .text_color(theme.text_muted)
            .text_size(rems(0.75))
            .truncate()
    };
    let select = {
        let (handle, tab_id, group) = (handle.clone(), tab.id.clone(), group.id);
        move |_: &MouseDownEvent, _: &mut Window, cx: &mut App| {
            handle.update(cx, |this, cx| {
                this.select_duplicate_group(&tab_id, group, cx)
            })
        }
    };
    div()
        .id(id("row"))
        .relative()
        .h(px(crate::style::row_height()))
        .w(px(columns.total()))
        .flex()
        .items_center()
        .bg(if is_selected {
            theme.selected
        } else {
            look.background
        })
        .when(!is_selected, |row| row.hover(|row| row.bg(theme.hover)))
        .when(is_selected, |row| {
            row.child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .bottom_0()
                    .w(rems(0.1875))
                    .bg(theme.accent),
            )
        })
        .on_mouse_down(MouseButton::Left, select.clone())
        .on_mouse_down(MouseButton::Right, select)
        .child(
            div()
                .w(px(columns.name))
                .flex_none()
                .h_full()
                .px(rems(0.5))
                .flex()
                .items_center()
                .gap(rems(0.5))
                .overflow_hidden()
                .children(icon.map(|icon| div().flex_none().child(icon)))
                .child(
                    div()
                        .id(id("name"))
                        .min_w_0()
                        .truncate()
                        .text_color(theme.text)
                        .fixed_tooltip(Tooltip::text(name.clone()))
                        .child(name),
                )
                .children(tag),
        )
        .child(
            cell(columns.copies)
                .text_align(TextAlign::Right)
                .tabular_figures()
                .child(format_number(group.copies() as u64, i18n.language())),
        )
        .child(
            cell(columns.file_type)
                .id(id("types"))
                .when(group.types.len() > 1, |cell| {
                    cell.fixed_tooltip(Tooltip::text(types.clone()))
                })
                .child(types),
        )
        .child(
            cell(columns.size)
                .text_align(TextAlign::Right)
                .tabular_figures()
                .child(group_size_text(group.sizes, i18n)),
        )
        .child(
            cell(columns.folder)
                .id(id("folder"))
                .text_ellipsis_middle()
                .fixed_tooltip(Tooltip::text(folder.clone()))
                .child(folder),
        )
        .child(
            cell(columns.modified)
                .tabular_figures()
                .child(format_date(group.modified, date_format(cx))),
        )
        // Over the fill, so that it stays seen on the selected row.
        .when(is_selected && look.keyboard, |row| {
            row.child(
                div()
                    .absolute()
                    .size_full()
                    .top_0()
                    .left_0()
                    .border(crate::style::CARD_BORDER)
                    .border_color(theme.accent),
            )
        })
        .into_any_element()
}

#[cfg(test)]
#[path = "tests/table.rs"]
mod tests;
