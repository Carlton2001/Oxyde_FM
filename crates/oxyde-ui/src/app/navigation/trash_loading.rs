use super::*;
use oxyde_platform_api::models::{FileEntry, TrashEntry};

enum Update {
    Batch(Vec<TrashEntry>, bool),
    Finished(Result<(), String>),
}

impl OxydeApp {
    pub(super) fn request_trash_files(
        &mut self,
        tab_id: String,
        request_id: u64,
        pane_width: f32,
        reset_scroll: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let target = Target {
            tab_id,
            request_id,
            pane_width,
            reset_scroll,
        };
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                // Bound queued data and stop the worker when this receiver is dropped.
                let (sender, receiver) = tokio::sync::mpsc::channel(2);
                tokio::task::spawn_blocking(move || {
                    let mut first = true;
                    let result = oxyde_fs::commands::ops::stream_trash_entries(&mut |batch| {
                        let replace = first;
                        first = false;
                        sender.blocking_send(Update::Batch(batch, replace)).is_ok()
                    });
                    let result = if let Err(error) = result {
                        log::warn!(
                            "Progressive trash listing failed, retrying complete listing: {error}"
                        );
                        oxyde_fs::commands::ops::list_trash_fallback()
                            .map_err(|error| error.to_string())
                            .map(|entries| {
                                let _ = sender.blocking_send(Update::Batch(entries, true));
                            })
                    } else {
                        result
                    };
                    let _ = sender.blocking_send(Update::Finished(result));
                });
                follow(&handle, &mut cx, target, receiver).await;
            }
        })
        .detach();
    }
}

/// The tab and listing request the items read are for.
struct Target {
    tab_id: String,
    request_id: u64,
    pane_width: f32,
    reset_scroll: bool,
}

/// Shows in the tab what the worker reads.
async fn follow(
    handle: &Entity<OxydeApp>,
    cx: &mut AsyncApp,
    target: Target,
    mut receiver: tokio::sync::mpsc::Receiver<Update>,
) {
    let Target {
        tab_id,
        request_id,
        pane_width,
        reset_scroll,
    } = target;
    // A first display shows the items as they come. A list already shown is replaced
    // at once: a part of it would drop the selected items not read yet.
    let mut held: Option<Vec<FileEntry>> = handle.update(cx, |this, _| {
        (!reset_scroll
            && this
                .tab_mut(&tab_id)
                .is_some_and(|tab| !tab.files.is_empty()))
        .then(Vec::new)
    });
    let started = std::time::Instant::now();
    let mut first = true;
    while let Some(mut update) = receiver.recv().await {
        let batch = match (&mut update, &mut held) {
            (Update::Batch(entries, replace), Some(held)) => {
                if *replace {
                    held.clear();
                }
                held.extend(std::mem::take(entries).into_iter().map(file_entry));
                let current = handle.update(cx, |this, _| {
                    this.pending_file_requests.get(&tab_id) == Some(&request_id)
                });
                if current {
                    continue;
                }
                break;
            }
            (Update::Batch(entries, replace), None) => Some((
                std::mem::take(entries)
                    .into_iter()
                    .map(file_entry)
                    .collect::<Vec<_>>(),
                *replace,
            )),
            (Update::Finished(Ok(())), held) => held.take().map(|files| (files, true)),
            (Update::Finished(Err(_)), _) => None,
        };
        if let Some((files, replace)) = batch {
            let update = if replace {
                crate::workspace::FileUpdate::Replace(files.into())
            } else {
                crate::workspace::FileUpdate::Append(files.into())
            };
            let owner = super::super::file_preparation::Owner::Listing {
                id: tab_id.clone(),
                path: "trash://".into(),
                request: request_id,
            };
            if !super::super::file_preparation::prepare(handle, cx, &owner, update).await {
                break;
            }
        }
        let keep_loading = handle.update(cx, |this, cx| {
            if this.pending_file_requests.get(&tab_id) != Some(&request_id) {
                return false;
            }
            let Some(tab) = this.tab_mut(&tab_id) else {
                return false;
            };
            if tab.path != "trash://" {
                return false;
            }
            match update {
                Update::Batch(_, _) => {
                    if first {
                        log::info!(target: "oxyde::trash_listing",
                            "stage=first_batch items={} elapsed_s={:.6}",
                            tab.files.len(), started.elapsed().as_secs_f64());
                        if reset_scroll {
                            tab.list_scroll = UniformListScrollHandle::new();
                        }
                        first = false;
                    }
                }
                Update::Finished(result) => {
                    match result {
                        Ok(()) => {
                            tab.load_status = crate::workspace::TabLoadStatus::Ready;
                            tab.reveal_pending_item(pane_width);
                        }
                        Err(error) => {
                            tab.clear_files();
                            tab.load_status = crate::errors::path_load_status(
                                &oxyde_core::models::CommandError::TrashError(error.clone()),
                            );
                            log::warn!("Cannot list trash: {error}");
                        }
                    }
                    this.pending_file_requests.remove(&tab_id);
                    cx.notify();
                    return false;
                }
            }
            cx.notify();
            true
        });
        if !keep_loading {
            break;
        }
    }
}

fn file_entry(entry: TrashEntry) -> FileEntry {
    FileEntry {
        native_kind: None,
        created: None,
        content_stamp: None,
        archive_path: None,
        archive_member: None,
        name: entry.name,
        path: entry.path,
        is_dir: entry.is_dir,
        size: entry.size,
        modified: entry.modified,
        original_path: Some(entry.original_path),
        deleted_time: Some(entry.deleted_time as i64),
        is_hidden: false,
        is_system: false,
        is_symlink: false,
        is_broken_link: false,
        is_junction: false,
        is_cloud_placeholder: false,
        cloud_status: None,
        is_calculated: true,
        folders_count: None,
        files_count: None,
        network_details: None,
        mode: None,
        duplicate: None,
    }
}

#[cfg(test)]
#[path = "tests/trash_refresh.rs"]
mod tests;
