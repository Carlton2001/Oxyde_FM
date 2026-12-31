use crate::app::{DragTarget, OxydeApp, ToutSelectionner};
use crate::scale::{logical, rem_pixels};

use gpui::*;

/// Height of the band near each edge where rectangle selection starts scrolling.
const AUTOSCROLL_EDGE: f32 = 30.0;
/// Scroll speed per pixel of depth into the band, per second (GTK adds the depth each frame).
pub(crate) const AUTOSCROLL_RATE: f32 = 60.0;
/// Depth beyond which the speed stops growing.
const AUTOSCROLL_MAX_DEPTH: f32 = 150.0;

/// How deep the pointer is in the band along the list's top (negative) or bottom
/// (positive) edge, up to the depth beyond which the speed stops growing; zero
/// between the bands.
pub(crate) fn autoscroll_depth(y: f32, top: f32, bottom: f32) -> f32 {
    let edge = logical(AUTOSCROLL_EDGE);
    let depth = if y < top + edge {
        y - (top + edge)
    } else if y > bottom - edge {
        y - (bottom - edge)
    } else {
        0.0
    };
    depth.clamp(
        -logical(AUTOSCROLL_MAX_DEPTH),
        logical(AUTOSCROLL_MAX_DEPTH),
    )
}

impl OxydeApp {
    pub fn on_action_tout_selectionner(
        &mut self,
        _: &ToutSelectionner,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.execute_tout_selectionner(cx);
    }

    pub fn execute_tout_selectionner(&mut self, cx: &mut Context<Self>) {
        let pane_id = self.state.active_pane_id.clone();
        self.select_all(&pane_id, cx);
    }

    /// Moves the keyboard cursor with an arrow, Home, End, Page Up or Page Down: it
    /// selects the entry reached, Shift extends the selection to it, Ctrl moves the
    /// cursor alone and keeps the selection, Ctrl and Shift add the range to it.
    pub(super) fn move_file_selection(
        &mut self,
        key: &str,
        modifiers: Modifiers,
        cx: &mut Context<Self>,
    ) {
        use crate::date_groups::{display_rows, DisplayRow};
        let pane_id = self.state.active_pane_id.clone();
        let width = self
            .list_bounds
            .get(&pane_id)
            .map_or(self.list_width, |bounds| bounds.size.width);
        let Some(pane) = self.state.find_pane(&pane_id) else {
            return;
        };
        let tab = pane.active_tab();
        if tab.view_mode.cards().is_none() && matches!(key, "left" | "right") {
            return;
        }
        let columns = tab.card_columns(width);
        let gallery = tab.gallery_layout(Some(width));
        // The details view's rows are those it draws, already laid out.
        let rows = if tab.view_mode.cards().is_none() {
            tab.presentation(None, 1).rows.clone()
        } else {
            std::sync::Arc::new(display_rows(
                tab.filtered_files(),
                tab.grouping(),
                &tab.collapsed_groups,
                columns,
            ))
        };
        let file_rows: Vec<_> = rows
            .iter()
            .filter_map(|row| match row {
                DisplayRow::Files(indices) => Some(indices.as_slice()),
                _ => None,
            })
            .collect();
        let current = tab
            .keyboard_cursor
            .as_ref()
            .filter(|path| tab.cursor_detached || tab.selected_paths.contains(*path))
            .or(tab
                .selection_anchor
                .as_ref()
                .filter(|path| tab.selected_paths.contains(*path)))
            .and_then(|path| tab.position_of(path))
            .or_else(|| {
                file_rows
                    .iter()
                    .flat_map(|row| row.iter())
                    .copied()
                    .find(|index| {
                        tab.selected_paths
                            .contains(&tab.filtered_files()[*index].path)
                    })
            });
        let step = |current| match &gallery {
            Some(gallery) => gallery.step(current, key, viewport_height(tab)),
            None if is_jump(key) => jump_target(&file_rows, current, key, page_rows(tab)),
            None => arrow_target(&file_rows, current, key),
        };
        // The cursor in a folded group: the arrow goes to the nearest file shown in the
        // way it points, not back to the first file.
        let hidden = current.filter(|index| !file_rows.iter().any(|row| row.contains(index)));
        let target = match hidden {
            Some(hidden) => {
                let unfolded = display_rows(
                    tab.filtered_files(),
                    tab.grouping(),
                    &Default::default(),
                    columns,
                );
                let order: Vec<usize> = unfolded
                    .iter()
                    .filter_map(|row| match row {
                        DisplayRow::Files(indices) => Some(indices.iter().copied()),
                        _ => None,
                    })
                    .flatten()
                    .collect();
                let shown: std::collections::HashSet<usize> = file_rows
                    .iter()
                    .flat_map(|row| row.iter())
                    .copied()
                    .collect();
                let forward = matches!(key, "down" | "right" | "end" | "pagedown");
                let nearest = nearest_shown(&order, &shown, hidden, forward);
                if is_jump(key) {
                    step(nearest)
                } else {
                    nearest.or_else(|| step(None))
                }
            }
            None => step(current),
        };
        let Some(index) = target else {
            return;
        };
        let path = tab.filtered_files()[index].path.clone();
        if modifiers.control && !modifiers.shift {
            if let Some(pane) = self.state.find_pane_mut(&pane_id) {
                let tab = pane.active_tab_mut();
                tab.keyboard_cursor = Some(path);
                tab.cursor_detached = true;
            }
            cx.notify();
        } else {
            self.toggle_selection(&pane_id, path, modifiers.control, modifiers.shift, cx);
        }
        if let Some(pane) = self.state.find_pane(&pane_id) {
            scroll_row_into_view(pane.active_tab(), &rows, index);
        }
    }

    /// Ctrl+Space: selects the cursor's entry, or takes it out of the selection, and
    /// keeps the cursor there.
    pub(super) fn toggle_cursor_selection(&mut self, cx: &mut Context<Self>) {
        let pane_id = self.state.active_pane_id.clone();
        let Some(cursor) = self.state.find_pane(&pane_id).and_then(|pane| {
            let tab = pane.active_tab();
            tab.keyboard_cursor
                .clone()
                .filter(|cursor| tab.filtered_files().iter().any(|file| &file.path == cursor))
        }) else {
            return;
        };
        self.toggle_selection(&pane_id, cursor, true, false, cx);
        if let Some(pane) = self.state.find_pane_mut(&pane_id) {
            pane.active_tab_mut().cursor_detached = true;
        }
    }

    /// The Viewer skips media by selecting it alone in its source pane.
    pub(crate) fn select_viewer_file(
        &mut self,
        tab_id: &str,
        path: String,
        cx: &mut Context<Self>,
    ) {
        use crate::date_groups::display_rows;
        if !self.enter_window_of_tab(tab_id) {
            return;
        }
        let mut pane_id = None;
        self.state.layout.visit_panes(&mut |pane| {
            if pane.active_tab().id == tab_id {
                pane_id = Some(pane.id.clone());
            }
        });
        let Some(pane_id) = pane_id else {
            return;
        };
        self.toggle_selection(&pane_id, path.clone(), false, false, cx);
        let width = self
            .list_bounds
            .get(&pane_id)
            .map_or(self.list_width, |bounds| bounds.size.width);
        if let Some(pane) = self.state.find_pane(&pane_id) {
            let tab = pane.active_tab();
            let Some(index) = tab
                .filtered_files()
                .iter()
                .position(|file| file.path == path)
            else {
                return;
            };
            let columns = tab.card_columns(width);
            tab.gallery_layout(Some(width));
            let rows = display_rows(
                tab.filtered_files(),
                tab.grouping(),
                &tab.collapsed_groups,
                columns,
            );
            scroll_row_into_view(tab, &rows, index);
        }
    }

    pub fn handle_selection_drag(
        &mut self,
        pane_id: String,
        current_pos: Point<Pixels>,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.state.find_pane_mut(&pane_id) {
            let tab = pane.active_tab_mut();
            let bounds = self.list_bounds.get(&pane_id).cloned().unwrap_or(Bounds {
                origin: Point { x: 0.0, y: 0.0 },
                size: Size {
                    width: logical(1000.0),
                    height: logical(800.0),
                },
            });
            let scroll_y = tab.list_scroll.0.borrow().base_handle.offset().y.as_f32();
            let cards = tab.view_mode.cards();
            let grid_mode = cards.is_some();
            // The width the grid lays its cards out with, so the cells match its own.
            let pane_width = self
                .pane_sizes
                .get(&pane_id)
                .map_or(self.list_width, |size| size.width)
                .max(1.0);
            let grid = crate::style::GridGeometry::for_viewport(
                cards.unwrap_or(crate::style::CardLayout::Tiles),
                pane_width,
                crate::components::scrollbar::track_width(),
            );
            let grid_columns = grid.columns;
            let gallery = tab.gallery_layout(Some(pane_width));
            // The list's own rows, already built for its rendering; the grid's columns
            // follow another width, which would push the list's out of their cache.
            let presentation;
            let built;
            let rows: &[crate::date_groups::DisplayRow] = if grid_mode && gallery.is_none() {
                built = crate::date_groups::display_rows(
                    tab.filtered_files(),
                    tab.grouping(),
                    &tab.collapsed_groups,
                    grid_columns,
                );
                &built
            } else {
                presentation = tab.presentation(None, 1);
                &presentation.rows
            };

            // --- Auto-scroll, modelled on GTK list views (Nautilus) ---
            // Starts inside an edge band and grows linearly with the pointer's depth
            // into it, integrated over elapsed time so the speed ignores the frame
            // rate and extra mouse-move updates.
            let header = if grid_mode {
                0.0
            } else {
                crate::style::column_header_height()
            };
            let list_top = bounds.origin.y + header;
            let list_bottom = bounds.origin.y + bounds.size.height;
            let mut new_scroll_y = scroll_y;
            let mut scrolled = false;

            let depth = autoscroll_depth(current_pos.y.as_f32(), list_top, list_bottom);
            let now = std::time::Instant::now();
            if depth == 0.0 {
                self.selection_autoscroll_at = None;
            } else {
                let elapsed = self
                    .selection_autoscroll_at
                    .replace(now)
                    .map_or(1.0 / 60.0, |last| {
                        now.duration_since(last).as_secs_f32().min(0.1)
                    });
                new_scroll_y -= depth * AUTOSCROLL_RATE * elapsed;
                // A still pointer sends no events: a ticker keeps redrawing, and each
                // redraw runs this step again, until the pointer leaves the band.
                if self.selection_autoscroll_task.is_none() {
                    let task_window = self.current_window;
                    self.selection_autoscroll_task = Some(cx.spawn(async move |this, cx| loop {
                        cx.background_executor()
                            .timer(std::time::Duration::from_millis(16))
                            .await;
                        let keep = this.update(cx, |this, cx| {
                            if !this.return_to_window(task_window) {
                                return false;
                            }
                            let active = this.selection_autoscroll_at.is_some()
                                && matches!(
                                    this.drag_target,
                                    Some(DragTarget::SelectionRectangle { .. })
                                );
                            if active {
                                cx.notify();
                            } else {
                                this.selection_autoscroll_task = None;
                            }
                            active
                        });
                        if !matches!(keep, Ok(true)) {
                            break;
                        }
                    }));
                }
            }

            if new_scroll_y != scroll_y {
                let visible_list_h = if grid_mode {
                    bounds.size.height.max(1.0)
                } else {
                    (bounds.size.height - crate::style::column_header_height()).max(1.0)
                };
                let trailing_height = crate::style::row_height();
                let content = gallery.as_ref().map_or_else(
                    || crate::date_groups::content_height(rows, cards),
                    |gallery| gallery.height,
                );
                let content_h = (content + trailing_height).max(1.0);
                let max_scroll = (content_h - visible_list_h).max(0.0);

                new_scroll_y = new_scroll_y.clamp(-max_scroll, 0.0);
                if new_scroll_y != scroll_y {
                    tab.list_scroll
                        .0
                        .borrow()
                        .base_handle
                        .set_offset(Point::new(px(0.0), px(new_scroll_y)));
                    scrolled = true;
                }
            }
            let scroll_y = new_scroll_y;
            // Covers autoscroll and wheel scrolling alike.
            let scroll_delta = scroll_y
                - self
                    .selection_scroll_y
                    .replace(scroll_y)
                    .unwrap_or(scroll_y);

            // --- Selection Logic ---
            if let Some(DragTarget::SelectionRectangle {
                start_pos,
                modifiers,
                initial_selection,
                covered,
                ..
            }) = &mut self.drag_target
            {
                // The start point is in window coordinates: keep it on the content it was pressed on.
                start_pos.y += px(scroll_delta);
                let start_pos = *start_pos;
                let modifiers = *modifiers;
                let initial_selection_cap = initial_selection.clone();

                let files = tab.filtered_files();
                let rect_left = start_pos.x.as_f32().min(current_pos.x.as_f32());
                let rect_right = start_pos.x.as_f32().max(current_pos.x.as_f32());
                let rect_top = start_pos.y.as_f32().min(current_pos.y.as_f32());
                let rect_bottom = start_pos.y.as_f32().max(current_pos.y.as_f32());
                // The grid's rows start inside its padding (left) and the list's (top),
                // and each card body sits within its margin: hit what is painted.
                let card_margin = rem_pixels(crate::style::CARD_MARGIN).as_f32();
                let rows_left = bounds.origin.x + logical(8.0);
                let mut top = bounds.origin.y
                    + scroll_y
                    + if grid_mode {
                        logical(4.0)
                    } else {
                        crate::style::column_header_height()
                    };
                let mut current_rect = match &gallery {
                    Some(gallery) => gallery.meeting(
                        rect_left - rows_left,
                        rect_right - rows_left,
                        rect_top - top,
                        rect_bottom - top,
                    ),
                    None => Vec::new(),
                };
                let lines = if gallery.is_some() { &[] } else { rows };
                for row in lines {
                    let height = crate::date_groups::row_height(row, cards);
                    if let crate::date_groups::DisplayRow::Files(indices) = row {
                        let (body_top, body_bottom) = if grid_mode {
                            (top + card_margin, top + height - card_margin)
                        } else {
                            (top, top + height)
                        };
                        for (column, index) in indices.iter().enumerate() {
                            let (left, right) = grid.card_span(column);
                            if body_top < rect_bottom
                                && body_bottom > rect_top
                                && (!grid_mode
                                    || (rows_left + left < rect_right
                                        && rows_left + right > rect_left))
                            {
                                current_rect.push(*index);
                            }
                        }
                    }
                    top += height;
                }
                // Most movements stay within the same rows: the selection is the same.
                if covered.as_deref() != Some(current_rect.as_slice()) {
                    let current_rect_paths = current_rect
                        .iter()
                        .map(|index| files[*index].path.clone())
                        .collect();
                    tab.selected_paths =
                        rectangle_selection(&initial_selection_cap, current_rect_paths, modifiers)
                            .into();
                    *covered = Some(current_rect.into());
                }
                if !modifiers.control && !modifiers.shift {
                    tab.selection_anchor = None;
                }
            }

            if scrolled {
                cx.notify();
            }
        }
    }

    pub fn toggle_selection(
        &mut self,
        pane_id: &str,
        path: String,
        multi: bool,
        shift: bool,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab = pane.active_tab_mut();
            tab.keyboard_cursor = Some(path.clone());
            tab.cursor_detached = false;
            if shift {
                let rows = crate::date_groups::display_rows(
                    tab.filtered_files(),
                    tab.grouping(),
                    &tab.collapsed_groups,
                    1,
                );
                let filtered: Vec<_> = crate::date_groups::visible_indices(&rows)
                    .into_iter()
                    .map(|index| &tab.filtered_files()[index])
                    .collect();
                let anchor_idx = tab
                    .selection_anchor
                    .as_ref()
                    .and_then(|a| filtered.iter().position(|f| &f.path == a));
                let target_idx = filtered.iter().position(|f| f.path == path);

                if let (Some(start_idx), Some(end_idx)) = (anchor_idx, target_idx) {
                    let range_start = start_idx.min(end_idx);
                    let range_end = start_idx.max(end_idx);

                    let paths_to_add: Vec<String> = filtered[range_start..=range_end]
                        .iter()
                        .map(|f| f.path.clone())
                        .collect();

                    if !multi {
                        tab.selected_paths.clear();
                    }
                    for p in paths_to_add {
                        tab.selected_paths.insert(p);
                    }
                } else {
                    if !multi {
                        tab.selected_paths.clear();
                    }
                    tab.selected_paths.insert(path.clone());
                    tab.selection_anchor = Some(path);
                }
            } else if multi {
                if tab.selected_paths.contains(&path) {
                    tab.selected_paths.remove(&path);
                } else {
                    tab.selected_paths.insert(path.clone());
                    tab.selection_anchor = Some(path);
                }
            } else {
                tab.selected_paths.clear();
                tab.selected_paths.insert(path.clone());
                tab.selection_anchor = Some(path);
            }
            cx.notify();
        }
    }

    /// A right click selects an unselected entry alone. On a selected one it keeps the
    /// selection and makes that entry the one Rename and F2 act on.
    pub(crate) fn select_for_context_menu(
        &mut self,
        pane_id: &str,
        path: &str,
        cx: &mut Context<Self>,
    ) {
        let Some(pane) = self.state.find_pane_mut(pane_id) else {
            return;
        };
        let tab = pane.active_tab_mut();
        if !tab.selected_paths.contains(path) {
            self.toggle_selection(pane_id, path.to_owned(), false, false, cx);
        } else if tab.keyboard_cursor.as_deref() != Some(path) {
            tab.keyboard_cursor = Some(path.to_owned());
            cx.notify();
        }
    }

    pub(crate) fn all_files_selected(&self, pane_id: &str) -> bool {
        self.state.find_pane(pane_id).is_some_and(|pane| {
            let tab = pane.active_tab();
            // Read at each render of the header: the list's snapshot already counts it.
            let files = tab.filtered_files();
            !files.is_empty() && tab.selection_snapshot().shown.len() == files.len()
        })
    }

    pub(crate) fn deselect_all(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab = pane.active_tab_mut();
            tab.selected_paths.clear();
            tab.selection_anchor = None;
            tab.keyboard_cursor = None;
            cx.notify();
        }
    }

    pub fn select_all(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab = pane.active_tab_mut();
            // Of duplicates, a copy of each has to stay.
            if tab.is_duplicates() {
                return;
            }
            tab.selected_paths.clear();
            let all_paths: Vec<String> = tab
                .filtered_files()
                .iter()
                .map(|f| f.path.clone())
                .collect();
            for path in all_paths {
                tab.selected_paths.insert(path);
            }
            cx.notify();
        }
    }

    /// Selects the entries shown that were not selected, and only them: like Select
    /// all, entries hidden by a filter leave the selection.
    pub(crate) fn invert_selection(&mut self, pane_id: &str, cx: &mut Context<Self>) {
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab = pane.active_tab_mut();
            if tab.is_duplicates() {
                return;
            }
            let inverted = tab
                .filtered_files()
                .iter()
                .filter(|file| !tab.selected_paths.contains(&file.path))
                .map(|file| file.path.clone())
                .collect();
            tab.selected_paths = inverted;
            tab.selection_anchor = None;
            tab.keyboard_cursor = None;
            cx.notify();
        }
    }
}

/// What a selection rectangle selects: what it covers, added to the selection before
/// it with Shift, toggled against it with Ctrl. The file chooser shares it.
impl OxydeApp {
    /// What a rectangle starting now adds to: the selection when Ctrl or Shift is
    /// held, nothing otherwise, so a plain click copies no selection.
    pub(crate) fn rectangle_initial_selection(
        &self,
        pane_id: &str,
        modifiers: Modifiers,
    ) -> std::sync::Arc<std::collections::HashSet<String>> {
        if !modifiers.control && !modifiers.shift {
            return Default::default();
        }
        std::sync::Arc::new(
            self.state
                .find_pane(pane_id)
                .map(|pane| (*pane.active_tab().selected_paths).clone())
                .unwrap_or_default(),
        )
    }
}

pub(crate) fn rectangle_selection<T: Clone + Eq + std::hash::Hash>(
    initial: &std::collections::HashSet<T>,
    covered: std::collections::HashSet<T>,
    modifiers: Modifiers,
) -> std::collections::HashSet<T> {
    if modifiers.control {
        initial.symmetric_difference(&covered).cloned().collect()
    } else if modifiers.shift {
        initial.union(&covered).cloned().collect()
    } else {
        covered
    }
}

/// Scrolls the least distance that shows the row, or the card of the gallery, holding `index`.
pub(super) fn scroll_row_into_view(
    tab: &crate::workspace::TabState,
    rows: &[crate::date_groups::DisplayRow],
    index: usize,
) {
    if let Some((top, height)) = tab.extent(rows, index) {
        let handle = &tab.list_scroll.0.borrow().base_handle;
        let offset = handle.offset();
        let viewport = handle.bounds().size.height.as_f32().max(1.0);
        let visible_top = -offset.y.as_f32();
        let target = if top < visible_top {
            top
        } else if top + height > visible_top + viewport {
            (top + height - viewport).max(0.0)
        } else {
            visible_top
        };
        handle.set_offset(point(offset.x, px(-target)));
    }
}

#[cfg(test)]
#[path = "selection/tests/rectangle.rs"]
mod rectangle_tests;

/// The file shown nearest to `hidden` in display `order`, after it when `forward`.
fn nearest_shown(
    order: &[usize],
    shown: &std::collections::HashSet<usize>,
    hidden: usize,
    forward: bool,
) -> Option<usize> {
    let position = order.iter().position(|index| *index == hidden)?;
    let found = if forward {
        order[position + 1..]
            .iter()
            .find(|index| shown.contains(index))
    } else {
        order[..position]
            .iter()
            .rev()
            .find(|index| shown.contains(index))
    };
    found.copied()
}

#[cfg(test)]
#[path = "selection/tests/arrows.rs"]
mod arrow_tests;

/// The row and column of `index` among the rows of files shown.
fn grid_position(rows: &[&[usize]], index: usize) -> Option<(usize, usize)> {
    rows.iter().enumerate().find_map(|(row, indices)| {
        indices
            .iter()
            .position(|i| *i == index)
            .map(|column| (row, column))
    })
}

fn is_jump(key: &str) -> bool {
    matches!(key, "home" | "end" | "pageup" | "pagedown")
}

/// How many rows of files Page Up and Page Down move: those the list shows, less
/// one kept in view, as GTK and Explorer page.
fn page_rows(tab: &crate::workspace::TabState) -> usize {
    let row = crate::date_groups::row_height(
        &crate::date_groups::DisplayRow::Files(Vec::new()),
        tab.view_mode.cards(),
    );
    ((viewport_height(tab) / row.max(1.0)) as usize)
        .saturating_sub(1)
        .max(1)
}

fn viewport_height(tab: &crate::workspace::TabState) -> f32 {
    let list = tab.list_scroll.0.borrow().base_handle.bounds();
    list.size.height.as_f32()
}

/// Where Home and End go, the first and last entries shown, or Page Up and Page
/// Down, `page` rows of files up or down in the same column.
pub(super) fn jump_target(
    rows: &[&[usize]],
    current: Option<usize>,
    key: &str,
    page: usize,
) -> Option<usize> {
    let last = rows.len().checked_sub(1)?;
    match key {
        "home" => return rows[0].first().copied(),
        "end" => return rows[last].last().copied(),
        _ => {}
    }
    let (row, column) = current
        .and_then(|index| grid_position(rows, index))
        .unwrap_or((0, 0));
    let target = if key == "pageup" {
        row.saturating_sub(page)
    } else {
        (row + page).min(last)
    };
    Some(rows[target][column.min(rows[target].len() - 1)])
}

pub(super) fn arrow_target(rows: &[&[usize]], current: Option<usize>, key: &str) -> Option<usize> {
    let Some((row, column)) = current.and_then(|index| grid_position(rows, index)) else {
        return rows.first().and_then(|row| row.first()).copied();
    };
    let target_row = match key {
        "up" => row.saturating_sub(1),
        "down" => (row + 1).min(rows.len() - 1),
        _ => row,
    };
    let target_column = match key {
        "left" => column.saturating_sub(1),
        "right" => column + 1,
        _ => column,
    }
    .min(rows[target_row].len() - 1);
    Some(rows[target_row][target_column])
}

#[cfg(test)]
mod keyboard_tests {
    use super::arrow_target;

    #[test]
    fn arrows_follow_visible_rows_and_clamp_partial_grid_rows() {
        let rows: Vec<&[usize]> = vec![&[0, 1, 2], &[5, 6, 7], &[9]];
        assert_eq!(arrow_target(&rows, None, "down"), Some(0));
        assert_eq!(arrow_target(&rows, Some(1), "down"), Some(6));
        assert_eq!(arrow_target(&rows, Some(7), "down"), Some(9));
        assert_eq!(arrow_target(&rows, Some(5), "left"), Some(5));
        assert_eq!(arrow_target(&rows, Some(2), "right"), Some(2));
        assert_eq!(arrow_target(&rows, Some(0), "up"), Some(0));
        assert_eq!(arrow_target(&[], None, "down"), None);
    }
}
