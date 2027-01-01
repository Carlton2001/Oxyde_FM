//! The list, its selection and its refreshes: every edit asks the engine again, and the
//! answer of an older edit is dropped.
use super::media::read_media;
use super::sources::{find, Depth};
use super::{banner::Banner, BatchRenameWindow};
use crate::i18n::{I18nContext, Message};
use gpui::*;
use oxyde_fs::commands::batch_rename::{
    evaluate, explain, Evaluation, Progress, Recipe, Request, RowProblem, RowResult,
};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

/// Typing goes on this long before the names follow.
const SETTLE: Duration = Duration::from_millis(60);
/// How often the count of files read is shown again.
const TICK: Duration = Duration::from_millis(100);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Filter {
    All,
    Changed,
    Unchanged,
    Problems,
    Excluded,
    /// Names written with a fallback value.
    Fallback,
    /// Names with characters replaced.
    Adapted,
    Manual,
}

impl Filter {
    pub(super) const ALL: [Self; 8] = [
        Self::All,
        Self::Changed,
        Self::Unchanged,
        Self::Problems,
        Self::Excluded,
        Self::Fallback,
        Self::Adapted,
        Self::Manual,
    ];

    pub(super) fn label(self) -> Message {
        match self {
            Self::All => Message::BatchFilterAll,
            Self::Changed => Message::BatchFilterChanged,
            Self::Unchanged => Message::BatchFilterUnchanged,
            Self::Problems => Message::BatchFilterProblems,
            Self::Excluded => Message::BatchFilterExcluded,
            Self::Fallback => Message::BatchFilterFallback,
            Self::Adapted => Message::BatchFilterAdapted,
            Self::Manual => Message::BatchFilterManual,
        }
    }

    pub(super) fn shows(self, row: &RowResult) -> bool {
        match self {
            Self::All => true,
            Self::Changed => row.included && row.changed,
            Self::Unchanged => row.included && !row.changed && row.problem.is_none(),
            Self::Problems => row.included && row.problem.is_some(),
            Self::Excluded => !row.included,
            Self::Fallback => row.included && !row.substitutions.is_empty(),
            Self::Adapted => row.included && row.adapted,
            Self::Manual => row.manual,
        }
    }
}

/// What the checkboxes amount to, read when the list, its filter or a check changes: hashing
/// thousands of paths at each frame took longer than drawing them.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct Checks {
    /// Rows of the whole list that are checked.
    pub(super) included: usize,
    /// All the rows shown are checked.
    pub(super) checked: bool,
    /// Some of them only.
    pub(super) mixed: bool,
}

impl Checks {
    fn read(paths: &[PathBuf], excluded: &HashSet<PathBuf>, visible: &[usize]) -> Self {
        if excluded.is_empty() {
            return Self {
                included: paths.len(),
                checked: !visible.is_empty(),
                mixed: false,
            };
        }
        let rows: Vec<bool> = paths.iter().map(|path| !excluded.contains(path)).collect();
        let shown = visible
            .iter()
            .filter(|row| rows.get(**row) == Some(&true))
            .count();
        Self {
            included: rows.iter().filter(|included| **included).count(),
            checked: shown > 0 && shown == visible.len(),
            mixed: shown > 0 && shown < visible.len(),
        }
    }
}

fn several_folders(paths: &[PathBuf]) -> bool {
    let mut folders = paths.iter().map(|path| path.parent());
    let first = folders.next();
    first.is_some_and(|first| folders.any(|folder| folder != first))
}

/// The names as they are, while the engine has not answered for this list.
fn bare(paths: &[PathBuf]) -> Vec<RowResult> {
    let row = |path: &PathBuf| RowResult {
        name: path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned(),
        included: true,
        ..RowResult::default()
    };
    paths.iter().map(row).collect()
}

impl BatchRenameWindow {
    /// Adds entries, or the contents of folders, read off the UI thread.
    pub(super) fn add(&mut self, given: Vec<PathBuf>, depth: Depth, cx: &mut Context<Self>) {
        if self.publishing.is_some() || given.is_empty() {
            return;
        }
        // One at a time, each read against the list the one before it leaves.
        if self.adding.is_some() {
            self.asked.push_back((given, depth));
        } else {
            self.read_entries(given, depth, false, cx);
        }
        cx.notify();
    }

    /// `follows` an addition asked for before it, whose entries left out stay told.
    fn read_entries(
        &mut self,
        given: Vec<PathBuf>,
        depth: Depth,
        follows: bool,
        cx: &mut Context<Self>,
    ) {
        let progress = Arc::new(Progress::default());
        let listed = self.paths.clone();
        let owner = self.owner.upgrade();
        let shown = owner.map_or((false, false), |owner| {
            let owner = owner.read(cx);
            (owner.show_hidden, owner.show_system)
        });
        let task = cx.spawn({
            let progress = progress.clone();
            async move |this, cx| {
                let search = async move { find(given, depth, &listed, shown, &progress) };
                let found = cx.background_spawn(search).await;
                let _ = this.update(cx, |this, cx| {
                    this.adding = None;
                    if let Some(found) = found {
                        let first = this.paths.is_empty();
                        if !found.paths.is_empty() {
                            // They join at the end: a name being typed keeps its row.
                            let mut paths = this.paths.to_vec();
                            let mut rows = this.rows_kept(&vec![true; paths.len()]);
                            rows.extend(bare(&found.paths));
                            paths.extend(found.paths);
                            this.set_list(paths, rows, cx);
                        }
                        if first && !this.paths.is_empty() {
                            this.move_cursor(0, cx);
                        }
                        // Entries left out are told; the others are in the list.
                        let known = found.known > 0 && !first;
                        if !found.refused.is_empty() || known || found.hidden > 0 {
                            match &mut this.banner {
                                Some(Banner::Left {
                                    known,
                                    hidden,
                                    refused,
                                }) if follows => {
                                    *known += found.known;
                                    *hidden += found.hidden;
                                    refused.extend(found.refused);
                                }
                                banner => {
                                    *banner = Some(Banner::Left {
                                        known: found.known,
                                        hidden: found.hidden,
                                        refused: found.refused,
                                    });
                                }
                            }
                        }
                    }
                    if let Some((given, depth)) = this.asked.pop_front() {
                        this.read_entries(given, depth, true, cx);
                    }
                    cx.notify();
                });
            }
        });
        self.adding = Some((progress, task));
    }

    /// Takes rows out of the list; the files stay as they are.
    pub(super) fn remove(&mut self, rows: &[usize], cx: &mut Context<Self>) {
        if self.publishing.is_some() || rows.is_empty() {
            return;
        }
        let mut kept = vec![true; self.paths.len()];
        for row in rows {
            if let Some(path) = self.paths.get(*row) {
                kept[*row] = false;
                self.excluded.remove(path);
                self.manual.remove(path);
            }
        }
        self.editing = None;
        let next = rows.iter().min().copied().unwrap_or(0);
        let paths = self.paths.iter().zip(&kept).filter(|(_, kept)| **kept);
        let paths: Vec<PathBuf> = paths.map(|(path, _)| path.clone()).collect();
        let rows = self.rows_kept(&kept);
        self.set_list(paths, rows, cx);
        self.selected.clear();
        self.cursor = None;
        if !self.paths.is_empty() {
            let next = next.min(self.paths.len() - 1);
            self.move_cursor(next, cx);
        }
    }

    /// Moves rows together beside `target`: before it going up, after it going down.
    pub(super) fn move_rows(&mut self, rows: &[usize], target: usize, cx: &mut Context<Self>) {
        if self.publishing.is_some() || self.editing.is_some() {
            return;
        }
        let Some(order) = moved(self.paths.len(), rows, target) else {
            return;
        };
        let mut place = vec![0; order.len()];
        for (new, old) in order.iter().enumerate() {
            place[*old] = new;
        }
        let paths = order.iter().map(|old| self.paths[*old].clone()).collect();
        let shown = order
            .iter()
            .filter_map(|old| self.evaluation.rows.get(*old));
        let rows = shown
            .map(|row| RowResult {
                group: None,
                problem: match &row.problem {
                    Some(RowProblem::Duplicate(other)) => {
                        Some(RowProblem::Duplicate(place[*other]))
                    }
                    problem => problem.clone(),
                },
                ..row.clone()
            })
            .collect();
        self.selected = self.selected.iter().map(|row| place[*row]).collect();
        self.cursor = self.cursor.map(|row| place[row]);
        self.anchor = place.get(self.anchor).copied().unwrap_or(0);
        self.set_list(paths, rows, cx);
        if let Some(cursor) = self.cursor {
            self.reveal(cursor);
        }
    }

    pub(super) fn clear(&mut self, cx: &mut Context<Self>) {
        self.stop_reading();
        self.adding = None;
        self.excluded.clear();
        self.manual.clear();
        self.selected.clear();
        self.cursor = None;
        self.banner = None;
        self.editing = None;
        self.set_list(Vec::new(), Vec::new(), cx);
    }

    /// The rows shown that stay, until the engine answers for the new list.
    fn rows_kept(&self, kept: &[bool]) -> Vec<RowResult> {
        let rows = self.evaluation.rows.iter().zip(kept);
        rows.filter(|(_, kept)| **kept)
            .map(|(row, _)| RowResult {
                group: None,
                ..row.clone()
            })
            .collect()
    }

    pub(super) fn set_paths(&mut self, paths: Vec<PathBuf>) {
        self.several_folders = several_folders(&paths);
        self.paths = Arc::new(paths);
    }

    fn set_list(&mut self, paths: Vec<PathBuf>, rows: Vec<RowResult>, cx: &mut Context<Self>) {
        self.set_paths(paths);
        let mut shown = Evaluation::default();
        shown.rows = rows;
        self.evaluation = Arc::new(shown);
        self.show_rows();
        self.refresh(cx);
    }

    /// The rows the filter shows.
    pub(super) fn show_rows(&mut self) {
        let rows = self.evaluation.rows.iter().enumerate();
        // A row being corrected stays until its field closes.
        let edited = self.editing.as_ref().map(|correction| correction.row);
        let shown = rows.filter(|(index, row)| self.filter.shows(row) || edited == Some(*index));
        self.visible = shown.map(|(index, _)| index).collect();
        // The last rows of a filter may leave it: show the list rather than nothing.
        if self.visible.is_empty() && self.filter != Filter::All {
            self.filter = Filter::All;
            self.visible = (0..self.evaluation.rows.len()).collect();
        }
        self.read_checks();
    }

    fn read_checks(&mut self) {
        self.checks = Checks::read(&self.paths, &self.excluded, &self.visible);
    }

    pub(super) fn set_filter(&mut self, filter: Filter, cx: &mut Context<Self>) {
        self.filter = filter;
        self.show_rows();
        self.list_scroll.scroll_to_item(0, ScrollStrategy::Top);
        cx.notify();
    }

    fn orientation(cx: &App) -> [String; 3] {
        [
            Message::BatchLandscape,
            Message::BatchPortrait,
            Message::BatchSquare,
        ]
        .map(|message| cx.i18n().text(message).to_string())
    }

    /// Names the list again after an edit. What was read already is not read again.
    pub(super) fn refresh(&mut self, cx: &mut Context<Self>) {
        self.computing = true;
        self.correcting = false;
        self.rename_next = false;
        self.read_checks();
        if matches!(
            self.banner,
            Some(Banner::Extensions | Banner::Failed(_) | Banner::Reset(_) | Banner::Names { .. })
        ) {
            self.banner = None;
        }
        self.evaluate(cx);
        cx.notify();
    }

    /// Checks the names against their folders again: a name may have been taken or freed
    /// while another window was used. The names shown stay usable meanwhile.
    pub(super) fn recheck(&mut self, cx: &mut Context<Self>) {
        if !self.computing && self.publishing.is_none() && !self.paths.is_empty() {
            self.evaluate(cx);
        }
    }

    fn evaluate(&mut self, cx: &mut Context<Self>) {
        self.progress.cancel();
        let progress = Arc::new(Progress::default());
        self.progress = progress.clone();
        let request = Arc::new(Request {
            paths: self.paths.clone(),
            recipe: self.recipe.clone(),
            excluded: self.excluded.clone(),
            manual: self.manual.clone(),
            number_duplicates: self.number_duplicates,
            orientation: Self::orientation(cx),
            sample: None,
        });
        let cache = self.cache.clone();
        let window = self.window;
        self.refresh_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SETTLE).await;
            let ticking = cx.spawn({
                let this = this.clone();
                async move |cx| loop {
                    cx.background_executor().timer(TICK).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            });
            let work = {
                let request = request.clone();
                async move { evaluate(&request, &cache, &progress, &read_media) }
            };
            let evaluation = cx.background_spawn(work).await;
            drop(ticking);
            let Some(evaluation) = evaluation else {
                return;
            };
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.request = request;
                    this.evaluation = Arc::new(evaluation);
                    this.evaluated(window, cx);
                })
            });
        }));
    }

    fn evaluated(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.computing = false;
        self.correcting = false;
        self.show_rows();
        self.refresh_steps(cx);
        self.follow_proposal(window, cx);
        if std::mem::take(&mut self.rename_next) {
            self.submit(false, window, cx);
        }
        cx.notify();
    }

    /// How the rules made the cursor's name, while its panel is open.
    pub(super) fn refresh_steps(&mut self, cx: &mut Context<Self>) {
        let Some(row) = self.cursor.filter(|_| self.steps_shown) else {
            self.steps.clear();
            self.steps_task = None;
            return;
        };
        let (request, evaluation) = (self.request.clone(), self.evaluation.clone());
        let cache = self.cache.clone();
        self.steps_task = Some(cx.spawn(async move |this, cx| {
            let work = async move { explain(&request, &cache, &evaluation, row) };
            let steps = cx.background_spawn(work).await;
            let _ = this.update(cx, |this, cx| {
                this.steps = steps;
                cx.notify();
            });
        }));
    }

    /// Reads one file's fields, for the examples of the field menu.
    fn refresh_sample(&mut self, cx: &mut Context<Self>) {
        let Some(path) = self.cursor.and_then(|row| self.paths.get(row)).cloned() else {
            return;
        };
        if self.sample.0.as_ref() == Some(&path) {
            // A read for a row the cursor only passed would take its place.
            self.sample_task = None;
            return;
        }
        let cache = self.cache.clone();
        self.sample_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(TICK).await;
            let one = Request {
                paths: Arc::new(vec![path.clone()]),
                recipe: Recipe::new(Vec::new()),
                excluded: Default::default(),
                manual: Default::default(),
                number_duplicates: false,
                orientation: Default::default(),
                sample: Some(path.clone()),
            };
            let work = async move { evaluate(&one, &cache, &Progress::default(), &read_media) };
            let Some(evaluation) = cx.background_spawn(work).await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                this.sample = (Some(path), evaluation.sample);
                cx.notify();
            });
        }));
    }

    pub(super) fn is_included(&self, row: usize) -> bool {
        let path = self.paths.get(row);
        path.is_some_and(|path| !self.excluded.contains(path))
    }

    /// Checks or unchecks rows, with the files linked to them.
    pub(super) fn include(&mut self, rows: &[usize], included: bool, cx: &mut Context<Self>) {
        if self.publishing.is_some() {
            return;
        }
        let states = &self.evaluation.rows;
        let groups: std::collections::HashSet<usize> = rows
            .iter()
            .filter_map(|row| states.get(*row)?.group)
            .collect();
        let linked = states.iter().enumerate().filter(|(_, state)| {
            let group = state.group;
            group.is_some_and(|group| groups.contains(&group))
        });
        let linked: Vec<usize> = linked.map(|(row, _)| row).collect();
        for row in rows.iter().copied().chain(linked) {
            let Some(path) = self.paths.get(row) else {
                continue;
            };
            if included {
                self.excluded.remove(path);
            } else {
                self.excluded.insert(path.clone());
            }
        }
        self.refresh(cx);
    }

    /// The rows an action on `row` takes: the selection holding it, else it alone.
    pub(super) fn targets(&self, row: usize) -> Vec<usize> {
        if !self.selected.contains(&row) {
            return vec![row];
        }
        let mut rows: Vec<usize> = self.selected.iter().copied().collect();
        rows.sort_unstable();
        rows
    }

    /// Selects one row alone.
    pub(super) fn move_cursor(&mut self, row: usize, cx: &mut Context<Self>) {
        self.selected = [row].into();
        self.anchor = row;
        self.point_at(row, cx);
    }

    /// Moves the cursor without touching the selection.
    pub(super) fn point_at(&mut self, row: usize, cx: &mut Context<Self>) {
        self.cursor = Some(row);
        self.refresh_steps(cx);
        self.refresh_sample(cx);
        cx.notify();
    }

    /// Selects the rows shown from the anchor to `row`.
    pub(super) fn select_to(&mut self, row: usize, cx: &mut Context<Self>) {
        let place = |row| self.visible.iter().position(|shown| *shown == row);
        if let (Some(from), Some(to)) = (place(self.anchor), place(row)) {
            let range = from.min(to)..=from.max(to);
            self.selected = self.visible[range].iter().copied().collect();
        } else {
            self.selected = [row].into();
        }
        self.point_at(row, cx);
    }

    pub(super) fn reveal(&self, row: usize) {
        if let Some(place) = self.visible.iter().position(|shown| *shown == row) {
            self.list_scroll
                .scroll_to_item(place, ScrollStrategy::Nearest);
        }
    }

    pub(super) fn count(&self, filter: Filter) -> usize {
        let rows = self.evaluation.rows.iter();
        rows.filter(|row| filter.shows(row)).count()
    }

    /// The names shown can be published as they are.
    pub(super) fn ready(&self) -> bool {
        !self.computing
            && self.adding.is_none()
            && self.publishing.is_none()
            && !self.evaluation.changes.is_empty()
    }

    /// Shows the first row to correct, or unfolds the rule at fault.
    pub(super) fn go_to_problem(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let faulty = self.evaluation.recipe_error.as_ref();
        if let Some(rule) = faulty.and_then(|error| error.rule()) {
            self.rules_hidden = false;
            self.unfold(Some(rule), window, cx);
            return;
        }
        let first = |row: &RowResult| Filter::Problems.shows(row);
        let Some(row) = self.evaluation.rows.iter().position(first) else {
            return;
        };
        if !self.visible.contains(&row) {
            self.set_filter(Filter::All, cx);
        }
        self.move_cursor(row, cx);
        self.reveal(row);
        window.focus(&self.table_focus, cx);
    }
}

/// The list's order once `rows` move together beside `target`, as the former place of
/// each row; `None` when nothing moves.
pub(super) fn moved(count: usize, rows: &[usize], target: usize) -> Option<Vec<usize>> {
    let mut rows: Vec<usize> = rows.iter().copied().filter(|row| *row < count).collect();
    rows.sort_unstable();
    rows.dedup();
    let last = *rows.last()?;
    if target >= count || rows.contains(&target) {
        return None;
    }
    let mut order: Vec<usize> = (0..count)
        .filter(|row| rows.binary_search(row).is_err())
        .collect();
    let at = order.iter().position(|row| *row == target)?;
    let at = match target > last {
        true => at + 1,
        false => at,
    };
    order.splice(at..at, rows);
    (order != (0..count).collect::<Vec<_>>()).then_some(order)
}

#[cfg(test)]
#[path = "tests/state.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/additions.rs"]
mod addition_tests;
