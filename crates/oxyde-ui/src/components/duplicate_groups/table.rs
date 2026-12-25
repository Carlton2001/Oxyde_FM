//! The table of groups, a details list as the main window's: one row per group, sorted by
//! any column, whose Size and Date headers filter as in a folder.
use super::Shell;
use crate::app::duplicate_tab::{group_size_text, Group, GroupColumn, GroupWidths};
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

/// The widths a row lays its cells out with; a column left out takes none.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Columns {
    name: f32,
    copies: f32,
    size: f32,
    folder: f32,
    modified: f32,
}

impl Columns {
    /// Shares `viewport`. A narrow pane leaves out the folder first, which the copies
    /// below tell, then the date.
    fn new(viewport: f32, widths: GroupWidths) -> Self {
        let name_min = logical(180.0);
        let folder_min = logical(160.0);
        let (copies, size) = (logical(widths.copies), logical(widths.size));
        let mut modified = logical(widths.modified);
        let rest = (viewport - crate::style::details_horizontal_padding() - copies - size).max(0.0);
        if rest - modified < name_min {
            modified = 0.0;
        }
        let rest = rest - modified;
        let extra = rest - name_min - folder_min;
        let folder = if modified > 0.0 && extra >= 0.0 {
            folder_min + extra * 0.45
        } else {
            0.0
        };
        Self {
            name: (rest - folder).max(logical(80.0)),
            copies,
            size,
            folder,
            modified,
        }
    }

    fn total(&self) -> f32 {
        self.name + self.copies + self.size + self.folder + self.modified
    }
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
    let dragged_pane = shell.pane_id.to_owned();
    let dragging = matches!(&shell.app.drag_target,
        Some(DragTarget::DuplicatesV { pane_id, folders: false, .. }) if pane_id == shell.pane_id);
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
                .left(rem_pixels(rems(0.5)))
                .w(px(columns.total()))
                .top_0()
                .bottom_0()
                .flex()
                .flex_col()
                .child(render_headers(shell, columns, theme, cx))
                .child(rows),
        )
        .child(
            div()
                .absolute()
                .top(px(crate::style::column_header_height()))
                .bottom_0()
                .right_0()
                .w(px(crate::components::scrollbar::track_width()))
                .child(render_scrollbar(
                    theme,
                    shell.handle.clone(),
                    ScrollbarAxis::Vertical,
                    viewport_h,
                    content_h,
                    -base.offset().y.as_f32(),
                    dragging,
                    format!("duplicate-groups-{}", shell.pane_id),
                    None,
                    base,
                    move |this, track_id, viewport_h, content_h, _| {
                        this.drag_target = Some(DragTarget::DuplicatesV {
                            pane_id: dragged_pane.clone(),
                            folders: false,
                            viewport_h,
                            content_h,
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
        .children(
            cells
                .into_iter()
                .filter(|(_, _, width, _)| *width > 0.0)
                .map(|(column, message, width, filter)| {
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
                }),
        )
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
            Message::DuplicateSearchedFolder
        })
    } else {
        oxyde_core::utils::path_text::display(&group.folder).into()
    };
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
            cell(columns.size)
                .text_align(TextAlign::Right)
                .tabular_figures()
                .child(group_size_text(group.sizes, i18n)),
        )
        .when(columns.folder > 0.0, |row| {
            row.child(
                cell(columns.folder)
                    .id(id("folder"))
                    .text_ellipsis_middle()
                    .fixed_tooltip(Tooltip::text(folder.clone()))
                    .child(folder),
            )
        })
        .when(columns.modified > 0.0, |row| {
            row.child(
                cell(columns.modified)
                    .tabular_figures()
                    .child(format_date(group.modified, date_format(cx))),
            )
        })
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
