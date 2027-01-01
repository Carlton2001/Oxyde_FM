//! The items of the selected operation, as the main window's details list: loaded
//! with their metadata in the background, filtered by path and sorted by column off
//! the UI thread, a double click showing an item in its folder.
mod icons;
pub(super) mod outcome;
mod table;

use super::OperationsPanelView;
use crate::components::icons::IconType;
use crate::components::input::{InputAppearance, TextInput, TextInputOptions};
use crate::workspace::SortDirection;
use gpui::*;
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager, ItemOutcome, OperationDetail};
use oxyde_platform_api::models::FileEntry;
use std::cmp::Ordering;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// How often a running operation's outcomes are read again: each read walks every
/// item under the lock its workers publish their progress with.
const STATES_INTERVAL: std::time::Duration = std::time::Duration::from_millis(500);
/// How often a sort by state follows a running operation's outcomes.
const STATE_SORT_INTERVAL: std::time::Duration = std::time::Duration::from_secs(1);

#[cfg(test)]
#[path = "items/tests/arrange.rs"]
mod arrange_tests;

pub(super) struct Item {
    path: PathBuf,
    name: String,
    /// `name` in lowercase, which the rows sort by first.
    name_key: String,
    parent: String,
    /// `parent` in lowercase, which the location column sorts by.
    parent_key: String,
    search: String,
    /// The item on disk when it was listed; None once gone.
    entry: Option<FileEntry>,
    icon: (String, IconType),
    extension: String,
}

impl Item {
    /// `shared_folder`: every item comes from one folder, which the filter then
    /// leaves out, as no row shows it.
    fn new(path: &Path, entry: Option<FileEntry>, shared_folder: bool) -> Self {
        let full = path.to_string_lossy();
        let name = path
            .file_name()
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| full.to_string());
        let parent = path
            .parent()
            .map(|parent| parent.to_string_lossy().into_owned())
            .unwrap_or_default();
        Self {
            icon: icons::icon(entry.as_ref(), path),
            extension: Path::new(&name)
                .extension()
                .map(|extension| extension.to_string_lossy().to_lowercase())
                .unwrap_or_default(),
            path: path.to_path_buf(),
            name_key: name.to_lowercase(),
            parent_key: parent.to_lowercase(),
            parent,
            search: if shared_folder {
                name.to_lowercase()
            } else {
                full.to_lowercase()
            },
            name,
            entry,
        }
    }

    fn is_dir(&self) -> bool {
        self.entry.as_ref().is_some_and(|entry| entry.is_dir)
    }

    fn size(&self) -> u64 {
        self.entry.as_ref().map_or(0, |entry| entry.size)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Column {
    Name,
    Location,
    Type,
    Size,
    State,
}

/// The outcome of each item, by its position among the operation's sources, and
/// how many are in each state, both read off the UI thread.
#[derive(Clone, Default)]
pub(super) struct States {
    pub(super) outcomes: Arc<Vec<ItemOutcome>>,
    pub(super) counts: [usize; outcome::OUTCOMES.len()],
    /// The operation had ended when they were read: they no longer change.
    settled: bool,
}

impl States {
    fn read(manager: &FileOperationManager, id: &str) -> Option<Self> {
        let states = manager.operation_item_states(id)?;
        Some(Self {
            counts: outcome::tally(&states.outcomes),
            outcomes: Arc::new(states.outcomes),
            settled: states.settled,
        })
    }
}

/// The rows to show, in order: those whose path (or name, when they share a folder)
/// holds `query`, sorted by `column`. `outcomes` follow the rows' order.
pub(super) fn arrange(
    rows: &[Item],
    query: &str,
    column: Column,
    direction: SortDirection,
    outcomes: &[ItemOutcome],
) -> Vec<usize> {
    // As `compare_names` of the file engine, without making both names again at each comparison.
    let names = |a: &Item, b: &Item| {
        use oxyde_core::utils::compare_natural;
        compare_natural(&a.name_key, &b.name_key)
            .then_with(|| compare_natural(&a.name, &b.name))
            .then_with(|| a.path.cmp(&b.path))
    };
    let mut shown: Vec<usize> = rows
        .iter()
        .enumerate()
        .filter(|(_, item)| query.is_empty() || item.search.contains(query))
        .map(|(index, _)| index)
        .collect();
    shown.sort_by(|&left, &right| {
        let (a, b) = (&rows[left], &rows[right]);
        let order = match column {
            Column::Name => Ordering::Equal,
            Column::Location => oxyde_core::utils::compare_natural(&a.parent_key, &b.parent_key),
            // Folders before files, as the type column of the file list.
            Column::Type => b
                .is_dir()
                .cmp(&a.is_dir())
                .then_with(|| a.extension.cmp(&b.extension)),
            Column::Size => a.size().cmp(&b.size()),
            Column::State => outcome::rank(outcomes.get(left).copied())
                .cmp(&outcome::rank(outcomes.get(right).copied())),
        }
        .then_with(|| names(a, b));
        match direction {
            SortDirection::Ascending => order,
            SortDirection::Descending => order.reverse(),
        }
    });
    shown
}

/// Where a copied or moved `source` went in `folder`: under the name the operation
/// planned for it (a copy into its own folder is renamed), else under its own.
/// The planned path is the engine's, often verbatim (`\\?\`): only its name is
/// kept, so the main window finds the item under the folder it lists.
fn moved_to(
    destinations: &HashMap<PathBuf, PathBuf>,
    folder: &Path,
    source: &Path,
) -> Option<PathBuf> {
    let name = destinations
        .get(source)
        .and_then(|planned| planned.file_name())
        .or_else(|| source.file_name())?;
    Some(folder.join(name))
}

/// Metadata column widths, in the file list's units.
#[derive(Clone, Copy, Default)]
struct Widths {
    file_type: f32,
    size: f32,
    state: f32,
}

pub(super) struct Items {
    /// The operation these rows belong to.
    pub(super) operation: Option<String>,
    kind: Option<FileOpType>,
    destination: Option<PathBuf>,
    /// Where each item went, renamed or not, as the operation planned it.
    destinations: Arc<HashMap<PathBuf, PathBuf>>,
    /// The folder every item comes from; without one, a Location column names each.
    origin: Option<PathBuf>,
    rows: Arc<Vec<Item>>,
    pub(super) states: States,
    shown: Arc<Vec<usize>>,
    query: String,
    sort: Column,
    direction: SortDirection,
    pub(super) list: UniformListScrollHandle,
    loading: bool,
    load_task: Option<Task<()>>,
    /// The operation had ended when its rows were read: they no longer change.
    settled: bool,
    /// When the State column last sorted rows of a running operation.
    arranged_at: Option<std::time::Instant>,
    states_task: Option<Task<()>>,
    /// When the outcomes were last read.
    states_at: Option<std::time::Instant>,
    /// Raised when the rows being read are no longer wanted: their thread stops early.
    load_cancelled: Arc<std::sync::atomic::AtomicBool>,
    arrange_task: Option<Task<()>>,
    /// The selected row, as an index into `rows`.
    selected: Option<usize>,
    pub(super) input: Option<Entity<TextInput>>,
    /// Bumped when rows load, so the columns are measured again.
    revision: u64,
    measured: Option<(u32, crate::i18n::Language, u64)>,
    widths: Widths,
    /// The list's width at the last layout, which the columns share.
    pane_width: std::rc::Rc<std::cell::Cell<f32>>,
}

impl Default for Items {
    fn default() -> Self {
        Self {
            operation: None,
            kind: None,
            destination: None,
            destinations: Arc::default(),
            origin: None,
            rows: Arc::default(),
            states: States::default(),
            shown: Arc::default(),
            query: String::new(),
            sort: Column::Name,
            direction: SortDirection::Ascending,
            list: UniformListScrollHandle::new(),
            loading: false,
            load_task: None,
            settled: false,
            arranged_at: None,
            states_task: None,
            states_at: None,
            load_cancelled: Arc::default(),
            arrange_task: None,
            selected: None,
            input: None,
            revision: 0,
            measured: None,
            widths: Widths::default(),
            pane_width: Default::default(),
        }
    }
}

/// A closed window stops the rows it was still reading.
impl Drop for Items {
    fn drop(&mut self) {
        self.load_cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }
}

impl OperationsPanelView {
    /// A filter field for this window; the view outlives the windows it shows in.
    pub(super) fn attach_items_input(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let weak = cx.entity().downgrade();
        let input = cx.new(|cx| {
            TextInput::new(
                cx,
                "",
                String::new(),
                move |value, _, cx| {
                    let _ = weak.update(cx, |this, cx| {
                        this.items.query = value.to_lowercase();
                        this.arrange_items(true, cx);
                    });
                },
                |_, _| {},
                |window, cx| {
                    crate::components::tool_window::close_transients(window, cx);
                    window.remove_window();
                },
                |_, _, _, _, _| {},
                TextInputOptions {
                    appearance: InputAppearance::Embedded,
                    clearable: true,
                    search: true,
                    ..Default::default()
                },
                window,
            )
        });
        // The window's Tab follows GPUI's order, which reaches a field through its handle.
        let _ = input.read(cx).focus_handle.clone().tab_stop(true);
        self.items.query.clear();
        self.items.input = Some(input);
    }

    /// Lists `operation`'s items again when another operation is selected.
    /// Once the operation ends, its rows are read again: moved items show their size
    /// and type where they went. Meanwhile its outcomes are read again at intervals,
    /// which a sort by state follows.
    pub(super) fn follow_items(&mut self, operation: &OperationDetail, cx: &mut Context<Self>) {
        let ended = super::is_final(&operation.status);
        if self.items.operation.as_deref() != Some(operation.id.as_str()) {
            self.load_items(operation, true, cx);
            return;
        }
        if self.items.loading {
            return;
        }
        if ended && !self.items.settled {
            self.load_items(operation, false, cx);
        } else if !self.items.states.settled
            && self.items.states_task.is_none()
            && (ended
                || self
                    .items
                    .states_at
                    .is_none_or(|at| at.elapsed() >= STATES_INTERVAL))
        {
            self.refresh_states(cx);
        }
    }

    fn manager(&self, cx: &App) -> Option<Arc<FileOperationManager>> {
        self.app.upgrade().map(|app| app.read(cx).file_ops.clone())
    }

    /// Reads `operation`'s rows; `fresh` when it was just chosen, which also clears the
    /// selection and the scroll.
    fn load_items(&mut self, operation: &OperationDetail, fresh: bool, cx: &mut Context<Self>) {
        let Some(manager) = self.manager(cx) else {
            return;
        };
        let items = &mut self.items;
        items.settled = super::is_final(&operation.status);
        items.operation = Some(operation.id.clone());
        items.kind = Some(operation.op_type.clone());
        items.destination = operation.destination.clone();
        items.origin = operation.source_parent.clone();
        if fresh {
            items.rows = Arc::default();
            items.states = States::default();
            items.shown = Arc::default();
            items.destinations = Arc::default();
            items.selected = None;
            items.list = UniformListScrollHandle::new();
        }
        items.loading = true;
        items.arrange_task = None;
        items.states_task = None;
        items
            .load_cancelled
            .store(true, std::sync::atomic::Ordering::Relaxed);
        let cancelled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        items.load_cancelled = cancelled.clone();
        let id = operation.id.clone();
        // Moved and copied items are found at their destination once their source is gone.
        let destination = matches!(operation.op_type, FileOpType::Copy | FileOpType::Move)
            .then(|| operation.destination.clone())
            .flatten();
        let shared_folder = operation.source_parent.is_some();
        let (query, sort, direction) = (items.query.clone(), items.sort, items.direction);
        let launched = query.clone();
        items.load_task = Some(cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move {
                    let listed = manager.operation_items(&id)?;
                    let destinations = Arc::new(listed.destinations);
                    let rows: Vec<Item> = listed
                        .sources
                        .iter()
                        // Another operation chosen: its disk reads stop here.
                        .take_while(|_| !cancelled.load(std::sync::atomic::Ordering::Relaxed))
                        .map(|source| {
                            let moved = destination
                                .as_ref()
                                .and_then(|folder| moved_to(&destinations, folder, source));
                            Item::new(
                                source,
                                icons::resolve_entry(source, moved.as_deref()).ok(),
                                shared_folder,
                            )
                        })
                        .collect();
                    // Read after the disk reads, which can be long, so they are current.
                    let states = States::read(&manager, &id).unwrap_or_default();
                    let shown = arrange(&rows, &query, sort, direction, &states.outcomes);
                    Some((Arc::new(rows), Arc::new(shown), destinations, states))
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.items.loading = false;
                // The operation was removed meanwhile: the selection moves on.
                let Some((rows, shown, destinations, states)) = loaded else {
                    cx.notify();
                    return;
                };
                this.items.rows = rows;
                this.items.shown = shown;
                this.items.destinations = destinations;
                this.items.states = states;
                this.items.states_at = Some(std::time::Instant::now());
                this.items.revision += 1;
                // A filter or a sort typed while loading was not applied to these rows.
                if (&this.items.query, this.items.sort, this.items.direction)
                    != (&launched, sort, direction)
                {
                    this.arrange_items(true, cx);
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    /// Reads the outcomes of the listed operation again, off the UI thread.
    fn refresh_states(&mut self, cx: &mut Context<Self>) {
        let (Some(id), Some(manager)) = (self.items.operation.clone(), self.manager(cx)) else {
            return;
        };
        self.items.states_at = Some(std::time::Instant::now());
        self.items.states_task = Some(cx.spawn(async move |this, cx| {
            let read = id.clone();
            let states = cx
                .background_executor()
                .spawn(async move { States::read(&manager, &read) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.items.states_task = None;
                let Some(states) =
                    states.filter(|_| this.items.operation.as_deref() == Some(id.as_str()))
                else {
                    return;
                };
                this.items.states = states;
                if this.items.sort == Column::State
                    && this.items.arrange_task.is_none()
                    && this
                        .items
                        .arranged_at
                        .is_none_or(|at| at.elapsed() >= STATE_SORT_INTERVAL)
                {
                    this.items.arranged_at = Some(std::time::Instant::now());
                    this.arrange_items(false, cx);
                }
                cx.notify();
            });
        }));
    }

    /// Filters and sorts the loaded rows again, off the UI thread.
    /// `to_top` when the user changed the filter or the order, not when outcomes moved.
    fn arrange_items(&mut self, to_top: bool, cx: &mut Context<Self>) {
        let rows = self.items.rows.clone();
        let (query, sort, direction) = (
            self.items.query.clone(),
            self.items.sort,
            self.items.direction,
        );
        let outcomes = self.items.states.outcomes.clone();
        self.items.arrange_task = Some(cx.spawn(async move |this, cx| {
            let shown = cx
                .background_executor()
                .spawn(async move { Arc::new(arrange(&rows, &query, sort, direction, &outcomes)) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.items.shown = shown;
                this.items.arrange_task = None;
                if to_top {
                    this.items.list.scroll_to_item(0, ScrollStrategy::Top);
                }
                cx.notify();
            });
        }));
    }

    /// A header press: sorts by its column, or reverses the order when it already does.
    fn sort_items(&mut self, column: Column, cx: &mut Context<Self>) {
        if self.items.sort == column {
            self.items.direction = match self.items.direction {
                SortDirection::Ascending => SortDirection::Descending,
                SortDirection::Descending => SortDirection::Ascending,
            };
        } else {
            self.items.sort = column;
            self.items.direction = SortDirection::Ascending;
        }
        self.arrange_items(true, cx);
        cx.notify();
    }

    /// A double click: the item where it is now, selected in its folder in the main
    /// window. A moved or copied item is looked for at its destination first, a
    /// compressed one in its archive; a deleted one leaves its former folder to open.
    fn reveal_item(&mut self, row: usize, cx: &mut Context<Self>) {
        let Some(item) = self.items.rows.get(row) else {
            return;
        };
        let source = item.path.clone();
        let mut candidates = Vec::new();
        match (&self.items.kind, &self.items.destination) {
            (Some(FileOpType::Copy | FileOpType::Move), Some(folder)) => {
                candidates.extend(moved_to(&self.items.destinations, folder, &source));
            }
            (Some(FileOpType::Compress), Some(archive)) => candidates.push(archive.clone()),
            _ => {}
        }
        candidates.push(source.clone());
        let extracted = matches!(self.items.kind, Some(FileOpType::Extract))
            .then(|| self.items.destination.clone())
            .flatten();
        cx.spawn(async move |this, cx| {
            let target = cx
                .background_executor()
                .spawn(async move {
                    if let Some(folder) = extracted.filter(|folder| folder.is_dir()) {
                        return Some((folder, None));
                    }
                    candidates
                        .into_iter()
                        .find(|path| path.symlink_metadata().is_ok())
                        .and_then(|path| Some((path.parent()?.to_path_buf(), Some(path))))
                        .or_else(|| {
                            source
                                .parent()
                                .filter(|folder| folder.is_dir())
                                .map(|folder| (folder.to_path_buf(), None))
                        })
                })
                .await;
            if let Some((folder, item)) = target {
                let _ = this.update(cx, |this, cx| this.show_in_main_window(folder, item, cx));
            }
        })
        .detach();
    }
}
