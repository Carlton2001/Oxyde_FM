//! The group whose copies are listed is followed on the disks: once another program takes
//! or changes one of them, the tab says so, and a group left without copies gives way to
//! that explanation instead of the next group. The other groups are only read again with
//! everything found (`check_duplicates`).
use super::super::drive_watchers::DirectoryChanges;
use super::groups::Listing;
use super::last_copy::is_leaving;
use super::view::GroupsView;
use super::{OxydeApp, TabState};
use gpui::Context;
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation};
use oxyde_search::commands::duplicates::{is_unchanged, FoundFile, Loss};
use std::collections::{BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Folders watched at most for one group: some files are copied in thousands of folders,
/// and Windows gives each watcher a thread.
const MOST_FOLDERS: usize = 32;

/// What the selected group lost since it is selected, other than by Oxyde's own operations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LostFiles {
    /// The group's name, for once it is gone.
    pub(crate) name: String,
    pub(crate) files: Vec<(String, Loss)>,
    /// These losses left the group without copies: it is no longer in the table.
    over: bool,
    /// The row it had there.
    pub(super) row: usize,
}

#[cfg(test)]
impl LostFiles {
    pub(crate) fn told(files: impl IntoIterator<Item = (String, Loss)>) -> Self {
        Self {
            name: String::new(),
            files: files.into_iter().collect(),
            over: false,
            row: 0,
        }
    }
}

impl GroupsView {
    /// Takes `listing`, read again from the disks, in place of what was listed. Of the files
    /// `lost` since the search, those of the selected group are to be told, unless they are
    /// `ours`: Oxyde deleted, moved or renamed them.
    pub(super) fn take_listing(
        &mut self,
        listing: Listing,
        lost: &HashMap<String, Loss>,
        ours: impl Fn(&str) -> bool,
    ) {
        let before = std::mem::replace(&mut self.listing, Arc::new(listing));
        let told = self.lost.take();
        let Some(id) = self.selected else {
            return;
        };
        let mut told = told.unwrap_or_else(|| LostFiles {
            name: String::new(),
            files: Vec::new(),
            over: false,
            row: 0,
        });
        // Back in its place, a file is not lost any more.
        told.files.retain_mut(|(path, loss)| {
            let now = lost.get(path);
            *loss = now.copied().unwrap_or(*loss);
            now.is_some()
        });
        let known = told.files.len();
        if let Some(group) = before.group(id) {
            told.name.clone_from(&group.name);
            for file in before.files(group) {
                if let Some(loss) = lost.get(&file.path).filter(|_| !ours(&file.path)) {
                    if told.files.iter().all(|(path, _)| *path != file.path) {
                        told.files.push((file.path.clone(), *loss));
                    }
                }
            }
        }
        let gone = self.listing.group(id).is_none();
        told.over = gone && (told.over || told.files.len() > known);
        // Oxyde itself took the last copies: the next group follows, as after any deletion.
        if !told.files.is_empty() && (told.over || !gone) {
            self.lost = Some(told);
        }
    }

    /// What the selected group lost, while it still has copies.
    pub(crate) fn lost_copies(&self) -> Option<&LostFiles> {
        self.lost.as_ref().filter(|lost| !lost.over)
    }

    /// The group selected until it was left without copies.
    pub(crate) fn lost_group(&self) -> Option<&LostFiles> {
        self.lost.as_ref().filter(|lost| lost.over)
    }

    pub(super) fn lost_group_mut(&mut self) -> Option<&mut LostFiles> {
        self.lost.as_mut().filter(|lost| lost.over)
    }

    /// The folders of the copies listed.
    fn consulted_folders(&self) -> BTreeSet<String> {
        let Some(group) = self.selected_group() else {
            return BTreeSet::new();
        };
        let mut folders = BTreeSet::new();
        for file in self.shown.listing.files(group) {
            if folders.len() == MOST_FOLDERS {
                break;
            }
            if let Some(folder) = Path::new(&file.path).parent() {
                folders.insert(folder.to_string_lossy().into_owned());
            }
        }
        folders
    }
}

impl TabState {
    /// The folders a duplicates tab needs watched.
    pub(crate) fn consulted_folders(&self) -> BTreeSet<String> {
        self.duplicate_groups()
            .map(GroupsView::consulted_folders)
            .unwrap_or_default()
    }
}

/// The files and folders `operations` delete or move.
pub(super) fn taken_by(operations: impl IntoIterator<Item = FileOperation>) -> HashSet<PathBuf> {
    operations
        .into_iter()
        .filter(|op| {
            matches!(
                op.op_type,
                FileOpType::Delete | FileOpType::Trash | FileOpType::Move
            )
        })
        .flat_map(|op| op.sources)
        .collect()
}

impl OxydeApp {
    /// On each turn of the watchers' task: a group just opened gets its folders watched, and
    /// its files read, since one may be gone since the search; one whose folders are among
    /// those `changed` has them read again.
    pub(in crate::app) fn follow_consulted_groups(
        &mut self,
        changed: &HashMap<String, DirectoryChanges>,
        cx: &mut Context<Self>,
    ) {
        if self.ejecting_drive {
            return;
        }
        let mut opened = false;
        let mut reads = Vec::new();
        for state in self.workspaces_mut() {
            state.layout.visit_panes_mut(&mut |pane| {
                for tab in &mut pane.tabs {
                    let Some(view) = tab.duplicate_groups_mut() else {
                        continue;
                    };
                    let another = match (&view.opened, &view.followed) {
                        (Some((id, listing)), Some((followed, read))) => {
                            id != followed || !Arc::ptr_eq(listing, read)
                        }
                        (opened, followed) => opened.is_some() != followed.is_some(),
                    };
                    let touched = !changed.is_empty()
                        && view.consulted_folders().iter().any(|folder| {
                            changed
                                .get(folder)
                                .is_some_and(DirectoryChanges::is_listing)
                        });
                    opened |= another;
                    view.unread |= another || touched;
                    view.followed.clone_from(&view.opened);
                    if view.unread && !view.reading && view.opened.is_some() {
                        view.unread = false;
                        view.reading = true;
                        reads.push(tab.id.clone());
                    }
                }
            });
        }
        if opened {
            self.reconcile_watchers(cx);
        }
        for id in reads {
            self.read_consulted_group(id, cx);
        }
    }

    /// Reads the files of the group listed, off the UI thread; everything found is read
    /// again only once one of them is no copy any more.
    fn read_consulted_group(&mut self, id: String, cx: &mut Context<Self>) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let Some(results) = self.tab_mut(&id).and_then(|tab| tab.duplicates.as_mut()) else {
            return;
        };
        let by_size = results.options.by_size;
        let files: Vec<FoundFile> = results
            .view
            .opened
            .as_ref()
            .and_then(|(group, listing)| {
                let group = listing.group(*group)?;
                Some(listing.files(group).filter_map(FoundFile::of).collect())
            })
            .unwrap_or_default();
        cx.spawn(async move |_, cx| {
            let unchanged =
                tokio::task::spawn_blocking(move || is_unchanged(&files, by_size)).await;
            handle.update(cx, |this, cx| {
                if let Some(view) = this.tab_mut(&id).and_then(|tab| tab.duplicates.as_mut()) {
                    view.view.reading = false;
                }
                if matches!(unchanged, Ok(false)) {
                    this.check_duplicates(&id, cx);
                }
            });
        })
        .detach();
    }

    /// Whether Oxyde itself took the file at a path from the results of `tab_id`: deleted or
    /// moved this session, itself or with its folder, or renamed there.
    pub(super) fn taken_here(&mut self, tab_id: &str) -> impl Fn(&str) -> bool {
        let taken = taken_by(self.file_ops.list_operations());
        let renamed = self
            .tab_mut(tab_id)
            .and_then(|tab| tab.duplicates.as_ref())
            .map(|results| results.renamed.clone())
            .unwrap_or_default();
        move |path| renamed.contains(path) || is_leaving(path, &taken)
    }
}

#[cfg(test)]
#[path = "tests/consulted.rs"]
mod tests;
