//! The folders holding duplicates, the busiest first. Unchecked, a folder is left out: a
//! group only stays by a copy it has elsewhere.
use super::Shell;
use crate::app::duplicate_tab::{is_ignored, Folder};
use crate::app::DragTarget;
use crate::components::scrollbar::{render_scrollbar, ScrollbarAxis};
use crate::components::tooltip::{NativeTooltipExt, Tooltip};
use crate::elements::checkbox::checkbox;
use crate::format::format_number;
use crate::i18n::{I18nContext, Message};
use crate::style::TabularFigures;
use crate::theme::{OxydeTheme, ThemeContext};
use gpui::prelude::*;
use gpui::*;
use std::collections::BTreeSet;

/// The rows shown without scrolling.
const ROWS: usize = 8;

/// How a folder of the tree stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Standing {
    /// Its copies count.
    Kept,
    /// Folders in it are left out.
    Partial,
    Ignored,
    /// Left out with one that holds it, and only taken back with that one.
    IgnoredAbove,
}

impl Standing {
    fn of(folder: &str, ignored: &BTreeSet<String>) -> Self {
        if ignored.contains(folder) {
            Self::Ignored
        } else if is_ignored(folder, ignored) {
            Self::IgnoredAbove
        } else if ignored
            .iter()
            .any(|inner| is_ignored(inner, &BTreeSet::from([folder.to_owned()])))
        {
            Self::Partial
        } else {
            Self::Kept
        }
    }
}

struct Row<'a> {
    folder: &'a Folder,
    standing: Standing,
    unfolded: bool,
    index: usize,
}

pub(super) fn render(shell: &Shell, cx: &App) -> AnyElement {
    let theme = *cx.theme();
    let view = shell.view;
    let (rows, shown) = (view.folder_rows.clone(), view.shown.clone());
    let count = rows.len();
    let row_height = crate::style::row_height();
    let viewport = count.min(ROWS) as f32 * row_height;
    if count == 0 {
        // Every file is in the searched folder itself.
        return shell
            .takes_keyboard(div())
            .flex_none()
            .h(crate::style::ROW_HEIGHT)
            .px(rems(1.0))
            .flex()
            .items_center()
            .bg(theme.surface)
            .text_size(rems(0.75))
            .text_color(theme.text_muted)
            .child(cx.i18n().text(Message::DuplicateNoFolders))
            .into_any_element();
    }
    let (handle, pane) = (shell.handle.clone(), shell.pane_id.to_owned());
    let list = uniform_list(shell.id("folder-rows"), count, move |range, _, cx| {
        let app = handle.read(cx);
        let Some(tab) = app.state.find_pane(&pane).map(|pane| pane.active_tab()) else {
            return Vec::new();
        };
        let Some(view) = tab.duplicate_groups() else {
            return Vec::new();
        };
        range
            .filter_map(|row| {
                let index = *rows.get(row)?;
                let folder = shown.folders.get(index)?;
                Some(render_row(
                    Row {
                        folder,
                        standing: Standing::of(&folder.path, view.ignored()),
                        unfolded: view.is_unfolded(folder),
                        index,
                    },
                    &pane,
                    &tab.id,
                    &handle,
                    cx,
                ))
            })
            .collect::<Vec<_>>()
    })
    .track_scroll(&view.folder_scroll)
    .size_full();
    let base = view.folder_scroll.0.borrow().base_handle.clone();
    let dragged_pane = shell.pane_id.to_owned();
    let dragging = matches!(&shell.app.drag_target,
        Some(DragTarget::DuplicatesV { pane_id, folders: true, .. }) if pane_id == shell.pane_id);
    shell
        .takes_keyboard(div())
        .relative()
        .flex_none()
        .h(px(viewport))
        .bg(theme.surface)
        .child(list)
        .child(
            div()
                .absolute()
                .top_0()
                .bottom_0()
                .right_0()
                .w(px(crate::components::scrollbar::track_width()))
                .child(render_scrollbar(
                    theme,
                    shell.handle.clone(),
                    ScrollbarAxis::Vertical,
                    viewport,
                    count as f32 * row_height,
                    -base.offset().y.as_f32(),
                    dragging,
                    format!("duplicate-folders-{}", shell.pane_id),
                    None,
                    base,
                    move |this, track_id, viewport_h, content_h, _| {
                        this.drag_target = Some(DragTarget::DuplicatesV {
                            pane_id: dragged_pane.clone(),
                            folders: true,
                            viewport_h,
                            content_h,
                            track_id,
                        });
                    },
                )),
        )
        .into_any_element()
}

fn render_row(
    row: Row,
    pane_id: &str,
    tab_id: &str,
    handle: &Entity<crate::app::OxydeApp>,
    cx: &App,
) -> AnyElement {
    let theme: OxydeTheme = *cx.theme();
    let Row {
        folder,
        standing,
        unfolded,
        index,
    } = row;
    let above = standing == Standing::IgnoredAbove;
    let left_out = above || standing == Standing::Ignored;
    let id = |part: &str| SharedString::from(format!("duplicate-folder-{part}-{pane_id}-{index}"));
    let (unfold, unfold_tab, unfold_path) =
        (handle.clone(), tab_id.to_owned(), folder.path.clone());
    let (ignore, ignore_tab, ignore_path) =
        (handle.clone(), tab_id.to_owned(), folder.path.clone());
    div()
        .id(id("row"))
        .h(crate::style::ROW_HEIGHT)
        .w_full()
        .pl(rems(0.5 + folder.depth as f32))
        .pr(rems(1.25))
        .flex()
        .items_center()
        .gap(rems(0.375))
        .text_size(rems(0.8125))
        .text_color(if left_out {
            theme.text_muted
        } else {
            theme.text
        })
        .when(!above, |row| {
            row.hover(move |style| style.bg(theme.hover)).on_mouse_down(
                MouseButton::Left,
                move |_, _, cx| {
                    ignore.update(cx, |this, cx| {
                        this.toggle_ignored_duplicates(&ignore_tab, &ignore_path, cx)
                    })
                },
            )
        })
        .child(
            div()
                .id(id("chevron"))
                .size(rems(1.5))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(rems(0.25))
                .when(folder.has_folders, |chevron| {
                    chevron
                        .hover(move |style| style.bg(theme.control_hover))
                        .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                            // The press stays on the chevron: the folder keeps its check.
                            cx.stop_propagation();
                            unfold.update(cx, |this, cx| {
                                window.focus(&this.regions.groups, cx);
                                this.toggle_duplicate_folder(&unfold_tab, &unfold_path, cx)
                            });
                        })
                        .child(
                            svg()
                                .path(if unfolded {
                                    "icons/chevron-down.svg"
                                } else {
                                    "icons/chevron-right.svg"
                                })
                                .size(rems(0.875))
                                .text_color(theme.text_muted),
                        )
                }),
        )
        .child(
            checkbox(
                theme,
                standing == Standing::Kept,
                standing == Standing::Partial,
            )
            .when(above, |check| check.opacity(0.5)),
        )
        .child(
            div()
                .id(id("name"))
                .min_w_0()
                .truncate()
                .fixed_tooltip(Tooltip::text(oxyde_core::utils::path_text::display(
                    &folder.path,
                )))
                .child(oxyde_core::utils::path_text::display(folder.name())),
        )
        .child(
            div()
                .flex_none()
                // The name's size: a smaller one would sit on another line.
                .text_color(theme.text_muted)
                .tabular_figures()
                .child(format_number(folder.groups as u64, cx.i18n().language())),
        )
        .into_any_element()
}

#[cfg(test)]
#[path = "tests/folders.rs"]
mod tests;
