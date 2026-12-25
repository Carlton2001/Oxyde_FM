//! Selects what a paste, a drop, a compression or an extraction created in the folder
//! a tab shows, as Explorer and Nautilus do. The tabs and their selection are noted when
//! the operations are queued; once the last of them ends, each tab still showing its
//! folder with the same selection gets the items its next listing has.
use super::OxydeApp;
use gpui::Context;
use oxyde_core::utils::path_text::encode;
use oxyde_fs::systems::file_ops::{FileOpType, FileOperationManager, ItemOutcome};
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// The operations started together (one per archive extracted) and what they created.
struct Group {
    remaining: usize,
    /// Each tab showing a destination folder then: its id, folder and selection.
    tabs: Vec<(String, String, HashSet<String>)>,
    /// What was created, by the folder its operation was asked to create it in.
    created: Vec<(PathBuf, OsString)>,
    clear_filters: bool,
}

#[derive(Default)]
pub(crate) struct CreatedSelections {
    groups: HashMap<u64, Group>,
    /// The group of each queued operation and the folder it creates in.
    operations: HashMap<String, (u64, PathBuf)>,
    next_group: u64,
}

impl OxydeApp {
    /// Notes the tabs of the current window showing one of `folders` before `count`
    /// operations create items there; the active pane's alone when it shows one. None
    /// when no tab does.
    pub(super) fn track_created_items(
        &mut self,
        folders: &[&Path],
        count: usize,
        clear_filters: bool,
    ) -> Option<u64> {
        let active = self.state.active_pane_id.clone();
        let mut tabs = Vec::new();
        self.state.layout.visit_panes(&mut |pane| {
            let tab = pane.active_tab();
            if folders.iter().any(|folder| Path::new(&tab.path) == *folder) {
                tabs.push((
                    pane.id == active,
                    (
                        tab.id.clone(),
                        tab.path.clone(),
                        (*tab.selected_paths).clone(),
                    ),
                ));
            }
        });
        if tabs.iter().any(|(active, _)| *active) {
            tabs.retain(|(active, _)| *active);
        }
        if tabs.is_empty() || count == 0 {
            return None;
        }
        let selections = &mut self.created_selections;
        let group = selections.next_group;
        selections.next_group += 1;
        selections.groups.insert(
            group,
            Group {
                remaining: count,
                tabs: tabs.into_iter().map(|(_, tab)| tab).collect(),
                created: Vec::new(),
                clear_filters,
            },
        );
        Some(group)
    }

    /// Ties the queued operation `op_id`, creating its items in `folder`, to `group`.
    pub(super) fn bind_created_items(&mut self, group: Option<u64>, op_id: &str, folder: &Path) {
        if let Some(group) = group {
            self.created_selections
                .operations
                .insert(op_id.to_owned(), (group, folder.to_path_buf()));
        }
    }

    /// Whether the end of `op_id` selects what it created: worth reading it then.
    pub(super) fn tracks_created_items(&self, op_id: &str) -> bool {
        self.created_selections.operations.contains_key(op_id)
    }

    /// A retried operation (an archive unlocked) takes the place of `op_id` in its group.
    pub(super) fn take_created_items_binding(&mut self, op_id: &str) -> Option<(u64, PathBuf)> {
        self.created_selections.operations.remove(op_id)
    }

    pub(super) fn restore_created_items_binding(
        &mut self,
        op_id: &str,
        binding: Option<(u64, PathBuf)>,
    ) {
        if let Some(binding) = binding {
            self.created_selections
                .operations
                .insert(op_id.to_owned(), binding);
        }
    }

    /// `op_id` ended, having created `created` (nothing when it failed or was stopped).
    /// The group's last operation hands what they all created to their tabs.
    pub(super) fn created_items_ended(
        &mut self,
        op_id: &str,
        created: Vec<PathBuf>,
        cx: &mut Context<Self>,
    ) {
        let selections = &mut self.created_selections;
        let Some((id, folder)) = selections.operations.remove(op_id) else {
            return;
        };
        let Some(group) = selections.groups.get_mut(&id) else {
            return;
        };
        group.created.extend(
            created
                .iter()
                .filter_map(|path| Some((folder.clone(), path.file_name()?.to_owned()))),
        );
        group.remaining = group.remaining.saturating_sub(1);
        if group.remaining > 0 {
            return;
        }
        let Some(group) = selections.groups.remove(&id) else {
            return;
        };
        if group.created.is_empty() {
            return;
        }
        let mut waiting = false;
        for (tab_id, tab_folder, selection) in group.tabs {
            let names: Vec<OsString> = group
                .created
                .iter()
                .filter(|(folder, _)| folder.as_path() == Path::new(&tab_folder))
                .map(|(_, name)| name.clone())
                .collect();
            if names.is_empty() {
                continue;
            }
            for state in self.workspaces_mut() {
                let Some(tab) = state.find_tab_mut(&tab_id) else {
                    continue;
                };
                if Path::new(&tab.path) == Path::new(&tab_folder)
                    && *tab.selected_paths == selection
                {
                    tab.pending_created_items = Some(crate::workspace::CreatedItems {
                        folder: tab_folder.clone(),
                        names: names.clone(),
                        clear_filters: group.clear_filters,
                        stamp: tab.selected_paths.stamp(),
                        selected: false,
                    });
                    // A watcher often listed them before the end was seen: they are
                    // selected now, and scrolled to with the listing asked for below.
                    tab.select_created_items();
                    waiting = true;
                }
                break;
            }
        }
        // A completed operation has just asked for listings; a failed last one has not.
        if waiting && created.is_empty() {
            self.refresh_all_tabs(cx);
        }
    }
}

/// What `op_id` created: the archive or the extracted folder it published, or each
/// item copied or moved, under the name a conflict gave it. Blocking: it reads every
/// source of a large copy.
pub(super) fn created_paths(operations: &FileOperationManager, op_id: &str) -> Vec<PathBuf> {
    let Some(detail) = operations.operation_detail(op_id) else {
        return Vec::new();
    };
    match detail.op_type {
        FileOpType::Compress | FileOpType::Extract => detail.destination.into_iter().collect(),
        FileOpType::Copy | FileOpType::Move => {
            let items = transferred_items(operations, op_id, detail.destination.as_deref());
            items.into_iter().map(|(_, created)| created).collect()
        }
        _ => Vec::new(),
    }
}

/// The items `op_id` moved, from and to, as listings write their paths. Blocking.
pub(super) fn moved_items(operations: &FileOperationManager, op_id: &str) -> Vec<(String, String)> {
    let Some(detail) = operations
        .operation_detail(op_id)
        .filter(|detail| detail.op_type == FileOpType::Move)
    else {
        return Vec::new();
    };
    transferred_items(operations, op_id, detail.destination.as_deref())
        .iter()
        .map(|(from, to)| (encode(from), encode(to)))
        .collect()
}

/// Each item `op_id` copied or moved to `destination`, and what it created there.
fn transferred_items(
    operations: &FileOperationManager,
    op_id: &str,
    destination: Option<&Path>,
) -> Vec<(PathBuf, PathBuf)> {
    let (Some(items), Some(states)) = (
        operations.operation_items(op_id),
        operations.operation_item_states(op_id),
    ) else {
        return Vec::new();
    };
    items
        .sources
        .iter()
        .zip(states.outcomes)
        .filter(|(_, outcome)| *outcome == ItemOutcome::Completed)
        .filter_map(|(source, _)| {
            let created = match items.destinations.get(source) {
                Some(created) => created.clone(),
                None => destination?.join(source.file_name()?),
            };
            Some((source.clone(), created))
        })
        .collect()
}
