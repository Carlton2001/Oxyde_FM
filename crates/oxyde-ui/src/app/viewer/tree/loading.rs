//! Background reads of the Viewer's tree. Each read publishes only into the tree
//! of the file it was started for.
use super::{
    archive_levels, subtree_totals, ArchiveInfo, Contents, Count, Failure, Folder, Level, Listing,
    Toggle, Totals, Tree, READ_PER_FOLDER,
};
use crate::app::viewer::{content::Content, Viewer};
use crate::workspace::{SortColumn, SortDirection};
use gpui::*;
use oxyde_platform_api::models::FileEntry;
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::atomic::{AtomicBool, Ordering},
};

pub(super) fn row_height() -> Pixels {
    crate::scale::rem_pixels(super::render::ROW_HEIGHT)
}

/// The archive holding the tree, for a navigable archive or a folder inside one.
/// A nested archive is a plain member: it has no tree.
fn archive_of(file: &FileEntry) -> Option<PathBuf> {
    if file.is_navigable_archive() {
        return Some(PathBuf::from(&file.path));
    }
    file.archive_path
        .as_ref()
        .filter(|_| file.is_dir)
        .map(|archive| archive.to_path_buf())
}

/// Whether the Viewer shows `file` as a tree.
pub(in crate::app::viewer) fn has_tree(file: &FileEntry) -> bool {
    (file.is_dir && !crate::platform::platform().is_remote_uri(&file.path))
        || archive_of(file).is_some()
}

fn read_local(path: &str, listing: Listing) -> Result<Folder, Failure> {
    let (entries, complete) = oxyde_archive::commands::io::list_local_dir_bounded(
        path,
        listing.show_hidden,
        listing.show_system,
        READ_PER_FOLDER,
    )
    .map_err(|error| {
        log::warn!("Viewer could not list {path}: {error}");
        Failure::Unreadable
    })?;
    let mut entries = entries;
    crate::workspace::resolve_native_kinds(&mut entries);
    Ok(Folder::new(entries, complete, listing.sort))
}

/// Whether each folder holds entries, and folders: opened one by one, up to a
/// thousand, after its level shows.
fn read_contents(
    folders: Vec<String>,
    listing: Listing,
    cancelled: &AtomicBool,
) -> Vec<(String, Contents)> {
    let mut contents = Vec::new();
    for path in folders {
        if cancelled.load(Ordering::Relaxed) {
            break;
        }
        let (entries, subfolders) = oxyde_archive::commands::io::visible_contents(
            &path,
            listing.show_hidden,
            listing.show_system,
        );
        contents.push((
            path,
            Contents {
                entries,
                subfolders,
            },
        ));
    }
    contents
}

struct Indexed {
    levels: HashMap<String, Folder>,
    info: ArchiveInfo,
    totals: oxyde_archive::commands::io::ContentTotals,
}

fn read_archive(
    archive: PathBuf,
    root: &str,
    listing: Listing,
    cancelled: &AtomicBool,
) -> Result<Indexed, Failure> {
    let entries = oxyde_archive::commands::archive::index_archive_for_preview(&archive, cancelled)
        .map_err(|error| {
            if oxyde_core::models::error::ArchivePasswordFailure::from_message(&error.to_string())
                .is_some()
            {
                Failure::Locked
            } else {
                log::warn!("Viewer could not index {}: {error}", archive.display());
                Failure::Unreadable
            }
        })?;
    let mut entries = entries;
    crate::workspace::resolve_native_kinds(&mut entries);
    let extracted = entries
        .iter()
        .filter(|entry| !entry.is_dir)
        .fold(0u64, |sum, entry| sum.saturating_add(entry.size));
    let levels: HashMap<String, Folder> = archive_levels(&archive, entries)
        .into_iter()
        .map(|(path, entries)| (path, Folder::new(entries, true, listing.sort)))
        .collect();
    let totals = subtree_totals(root, levels.iter());
    // The compression share describes the archive file, so only at its root.
    let whole = root == archive.to_string_lossy();
    let volumes = oxyde_core::utils::archive_volumes::is_rar_volume_set(&archive);
    let packed = (whole && !volumes)
        .then(|| {
            std::fs::metadata(&archive)
                .ok()
                .map(|metadata| metadata.len())
        })
        .flatten();
    // The check of a split RAR is this same index, which has just succeeded.
    let password = !volumes
        && oxyde_archive::commands::archive::verify_archive_password(&archive).is_err_and(
            |error| {
                oxyde_core::models::error::ArchivePasswordFailure::from_message(&error.to_string())
                    .is_some()
            },
        );
    Ok(Indexed {
        levels,
        info: ArchiveInfo {
            extracted,
            packed,
            password,
        },
        totals,
    })
}

impl Viewer {
    fn tree_mut(&mut self, generation: u64) -> Option<&mut Tree> {
        match &mut self.content {
            Content::Tree(tree) if self.generation == generation => Some(tree),
            _ => None,
        }
    }

    pub(in crate::app::viewer) fn load_tree(&mut self, file: &FileEntry, cx: &mut Context<Self>) {
        let tree = Tree::new(file.path.clone(), self.source.listing);
        let cancelled = tree.cancelled.clone();
        let listing = tree.listing;
        let root = tree.root.clone();
        self.replace_content(Content::Tree(tree), cx);
        let generation = self.generation;
        let Some(archive) = archive_of(file) else {
            self.count_tree(root.clone(), cx);
            self.read_tree_level(root, cx);
            return;
        };
        let work = self
            .load_work(move || Ok::<_, String>(read_archive(archive, &root, listing, &cancelled)));
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let result = match result {
                    Ok((indexed, _completion)) => indexed,
                    Err(_) => Err(Failure::Unreadable),
                };
                this.publish_index(generation, listing.sort, result, cx);
            });
        })
        .detach();
    }

    /// Shows an archive's index, sorted by `sort` as it was read.
    fn publish_index(
        &mut self,
        generation: u64,
        sort: (SortColumn, SortDirection),
        result: Result<Indexed, Failure>,
        cx: &mut Context<Self>,
    ) {
        let Some(tree) = self.tree_mut(generation) else {
            return;
        };
        match result {
            Ok(indexed) => {
                for (path, folder) in &indexed.levels {
                    tree.contents.insert(
                        path.clone(),
                        Contents {
                            entries: folder.total > 0,
                            subfolders: folder.folders > 0,
                        },
                    );
                }
                tree.levels = indexed
                    .levels
                    .into_iter()
                    .map(|(path, folder)| (path, Level::Ready(folder)))
                    .collect();
                if !tree.levels.contains_key(&tree.root) {
                    tree.levels
                        .insert(tree.root.clone(), Level::Failed(Failure::Unreadable));
                }
                tree.archive = Some(indexed.info);
                tree.totals = Some(Totals {
                    content: indexed.totals,
                    count: Count::Done,
                });
            }
            Err(failure) => {
                tree.levels
                    .insert(tree.root.clone(), Level::Failed(failure));
            }
        }
        tree.refresh(row_height());
        // The pane's order may have changed while the archive was indexed.
        tree.listing.sort = sort;
        self.sync_tree_listing(cx);
        cx.notify();
    }

    /// Counts the whole local tree on its own thread, publishing partial totals;
    /// dropping the tree stops it.
    fn count_tree(&mut self, root: String, cx: &mut Context<Self>) {
        let generation = self.generation;
        let Some(tree) = self.tree_mut(generation) else {
            return;
        };
        let (listing, cancelled) = (tree.listing, tree.cancelled.clone());
        tree.totals = Some(Totals {
            content: Default::default(),
            count: Count::Running,
        });
        let (sender, mut receiver) = futures::channel::mpsc::unbounded();
        let spawned = std::thread::Builder::new()
            .name("viewer-tree-count".into())
            .spawn(move || {
                let report = sender.clone();
                let complete = oxyde_archive::commands::io::walk_contents(
                    &root,
                    listing.show_hidden,
                    listing.show_system,
                    super::COUNT_LIMIT,
                    super::COUNT_TIME,
                    &cancelled,
                    &mut |totals| {
                        let _ = report.unbounded_send((*totals, Count::Running));
                    },
                );
                let _ = sender.unbounded_send((
                    Default::default(),
                    if complete { Count::Done } else { Count::Capped },
                ));
            });
        if let Err(error) = spawned {
            // No count running: show none rather than one that never ends.
            log::warn!("Viewer could not count the tree: {error}");
            if let Some(tree) = self.tree_mut(generation) {
                tree.totals = None;
            }
            return;
        }
        cx.spawn(async move |this, cx| {
            use futures::StreamExt;
            while let Some((content, count)) = receiver.next().await {
                let updated = this.update(cx, |this, cx| {
                    let Some(tree) = this.tree_mut(generation) else {
                        return false;
                    };
                    let totals = tree.totals.get_or_insert(Totals { content, count });
                    // The final message only carries the outcome.
                    if count == Count::Running {
                        totals.content = content;
                    }
                    totals.count = count;
                    cx.notify();
                    true
                });
                if !matches!(updated, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
    }

    fn read_tree_level(&mut self, path: String, cx: &mut Context<Self>) {
        let generation = self.generation;
        let Some(tree) = self.tree_mut(generation) else {
            return;
        };
        let (listing, cancelled) = (tree.listing, tree.cancelled.clone());
        let target = path.clone();
        let work = self.load_work(move || {
            // Left before its turn in the queue: the files selected since wait for it.
            if cancelled.load(Ordering::Relaxed) {
                return Err("Viewer tree no longer shown");
            }
            Ok(read_local(&target, listing))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(tree) = this.tree_mut(generation) else {
                    return;
                };
                let mut folders = Vec::new();
                let level = match result {
                    Ok((Ok(folder), _completion)) => {
                        folders = folder
                            .shown()
                            .iter()
                            .filter(|entry| entry.is_dir)
                            .map(|entry| entry.path.clone())
                            .collect();
                        // The pane's order may have changed during the read.
                        if listing.sort == tree.listing.sort {
                            Level::Ready(folder)
                        } else {
                            Level::Ready(folder.resorted(tree.listing.sort))
                        }
                    }
                    Ok((Err(failure), _)) => Level::Failed(failure),
                    Err(_) => Level::Failed(Failure::Unreadable),
                };
                tree.levels.insert(path, level);
                tree.refresh(row_height());
                cx.notify();
                // The level shows first; its folders' chevrons follow.
                if !folders.is_empty() {
                    this.read_tree_contents(folders, cx);
                }
            });
        })
        .detach();
    }

    fn read_tree_contents(&mut self, folders: Vec<String>, cx: &mut Context<Self>) {
        let generation = self.generation;
        let Some(tree) = self.tree_mut(generation) else {
            return;
        };
        let (listing, cancelled) = (tree.listing, tree.cancelled.clone());
        let work =
            self.load_work(move || Ok::<_, String>(read_contents(folders, listing, &cancelled)));
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(tree) = this.tree_mut(generation) else {
                    return;
                };
                // A visibility change read the tree again meanwhile: these counts are stale.
                if (tree.listing.show_hidden, tree.listing.show_system)
                    != (listing.show_hidden, listing.show_system)
                {
                    return;
                }
                if let Ok((contents, _completion)) = result {
                    tree.contents.extend(contents);
                    tree.refresh(row_height());
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Follows the source pane's listing choices: a new order re-sorts the open
    /// levels in the background, a visibility change reads the tree again.
    pub(in crate::app::viewer) fn sync_tree_listing(&mut self, cx: &mut Context<Self>) {
        let listing = self.source.listing;
        let generation = self.generation;
        let Some(tree) = self.tree_mut(generation) else {
            return;
        };
        if tree.listing == listing {
            return;
        }
        if (tree.listing.show_hidden, tree.listing.show_system)
            != (listing.show_hidden, listing.show_system)
        {
            self.load_current(cx);
            return;
        }
        tree.listing.sort = listing.sort;
        let sort = listing.sort;
        let levels: Vec<(String, Vec<std::sync::Arc<FileEntry>>)> = tree
            .levels
            .iter()
            .filter_map(|(path, level)| match level {
                Level::Ready(folder) if folder.complete => {
                    Some((path.clone(), folder.entries.clone()))
                }
                _ => None,
            })
            .collect();
        let work = cx.background_executor().spawn(async move {
            levels
                .into_iter()
                .map(|(path, entries)| {
                    let entries = entries
                        .into_iter()
                        .map(std::sync::Arc::unwrap_or_clone)
                        .collect();
                    (path, Folder::new(entries, true, sort))
                })
                .collect::<Vec<_>>()
        });
        cx.spawn(async move |this, cx| {
            let sorted = work.await;
            let _ = this.update(cx, |this, cx| {
                let Some(tree) = this.tree_mut(generation) else {
                    return;
                };
                if tree.listing.sort != sort {
                    return;
                }
                for (path, folder) in sorted {
                    if let Some(level @ Level::Ready(_)) = tree.levels.get_mut(&path) {
                        *level = Level::Ready(folder);
                    }
                }
                tree.refresh(row_height());
                cx.notify();
            });
        })
        .detach();
    }

    pub(super) fn toggle_tree_folder(&mut self, path: String, cx: &mut Context<Self>) {
        let generation = self.generation;
        let Some(tree) = self.tree_mut(generation) else {
            return;
        };
        match tree.toggle(&path) {
            Toggle::Refused => return,
            Toggle::Changed => tree.refresh(row_height()),
            Toggle::Load => {
                tree.refresh(row_height());
                self.read_tree_level(path, cx);
            }
        }
        cx.notify();
    }

    /// A double-click selects the item alone in the source pane, inside its folder;
    /// the Viewer then follows that selection.
    pub(super) fn reveal_tree_item(&mut self, path: String, cx: &mut Context<Self>) {
        let (tab, Some(owner)) = (self.source.tab.clone(), self.owner.upgrade()) else {
            return;
        };
        owner.update(cx, |app, cx| app.reveal_in_tab(&tab, path, cx));
    }

    /// The row counting hidden entries opens their folder in the source pane.
    pub(super) fn open_tree_folder(&mut self, path: String, cx: &mut Context<Self>) {
        let (tab, Some(owner)) = (self.source.tab.clone(), self.owner.upgrade()) else {
            return;
        };
        owner.update(cx, |app, cx| app.open_in_tab(&tab, path, cx));
    }
}

#[cfg(test)]
#[path = "tests/loading.rs"]
mod tests;
