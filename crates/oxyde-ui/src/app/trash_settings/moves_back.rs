//! What a rename cannot bring back from the trash: a move does, with its progress and its
//! conflicts. One dialog asks about all of them, whatever their folders.
use crate::app::{OxydeApp, PendingFileOperation, PendingTarget, ToastKind};
use crate::i18n::Message;
use gpui::{Context, WindowId};
use oxyde_core::models::CommandError;
use oxyde_fs::commands::ops::{check_conflicts, ItemToMove};
use oxyde_platform_api::models::ConflictEntry;
use std::collections::{BTreeMap, HashMap};

/// The items that go to each folder.
pub(in crate::app) type Folders = BTreeMap<String, Vec<String>>;

impl OxydeApp {
    pub(super) fn move_back(&mut self, items: Vec<ItemToMove>, cx: &mut Context<Self>) {
        let mut folders = Folders::new();
        for item in items {
            folders.entry(item.folder).or_default().push(item.content);
        }
        let origin = self.reporting_window();
        let asked = std::time::Instant::now();
        cx.spawn(async move |this, cx| {
            let runtime = tokio::runtime::Handle::current();
            let checking = runtime.clone();
            let checked = tokio::task::spawn_blocking(move || {
                sorted(folders, |paths, folder| {
                    checking.block_on(check_conflicts(paths, folder))
                })
            });
            let checked = checked.await.unwrap_or_default();
            let _ = this.update(cx, |this, cx| {
                this.reporting_from(origin, |this| {
                    if let Some(error) = checked.failure {
                        let error = error.to_string();
                        this.toast(ToastKind::Error, Message::PrepareFailed, error, 0, cx);
                    }
                    for (folder, paths) in checked.free {
                        this.queue_file_operation(
                            paths,
                            folder,
                            true,
                            None,
                            runtime.clone(),
                            None,
                            cx,
                        );
                    }
                    if let Some(taken) = checked.taken {
                        let pending = PendingFileOperation::moves_back(taken, runtime, origin);
                        this.ask_about_conflicts(pending, asked);
                    }
                    cx.notify();
                })
            });
        })
        .detach();
    }
}

impl PendingFileOperation {
    fn moves_back(taken: Taken, runtime: tokio::runtime::Handle, window: Option<WindowId>) -> Self {
        Self {
            paths: taken.paths,
            target: PendingTarget::Folders(taken.folders),
            is_move: true,
            conflicts: taken.conflicts,
            dialog: Default::default(),
            runtime,
            staging: None,
            window,
            id: 0,
            opens_by_itself: false,
        }
    }
}

impl PendingTarget {
    /// The operations `paths` need, one for each folder.
    pub(in crate::app) fn sorted(self, paths: Vec<String>) -> Folders {
        match self {
            Self::Folder(folder) => Folders::from([(folder, paths)]),
            Self::Folders(mut folders) => {
                let mut sorted = Folders::new();
                for path in paths {
                    if let Some(folder) = folders.remove(&path) {
                        sorted.entry(folder).or_default().push(path);
                    }
                }
                sorted
            }
        }
    }
}

#[derive(Default)]
struct Checked {
    /// The folders where no name is taken.
    free: Folders,
    taken: Option<Taken>,
    /// The first folder that could not be looked at keeps none of the others waiting.
    failure: Option<CommandError>,
}

#[derive(Default)]
struct Taken {
    /// In the order of the selection, which numbers the items of one name.
    paths: Vec<String>,
    folders: HashMap<String, String>,
    conflicts: Vec<ConflictEntry>,
}

fn sorted(
    folders: Folders,
    mut conflicts: impl FnMut(Vec<String>, String) -> Result<Vec<ConflictEntry>, CommandError>,
) -> Checked {
    let mut checked = Checked::default();
    for (folder, paths) in folders {
        match conflicts(paths.clone(), folder.clone()) {
            Ok(found) if found.is_empty() => {
                checked.free.insert(folder, paths);
            }
            Ok(found) => {
                let taken = checked.taken.get_or_insert_default();
                taken.conflicts.extend(found);
                taken.paths.extend(paths.iter().cloned());
                let paths = paths.into_iter().map(|path| (path, folder.clone()));
                taken.folders.extend(paths);
            }
            Err(error) => {
                checked.failure.get_or_insert(error);
            }
        }
    }
    checked
}

#[cfg(test)]
#[path = "moves_back/tests/folders.rs"]
mod tests;
