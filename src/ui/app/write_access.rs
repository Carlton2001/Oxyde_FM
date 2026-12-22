//! Subfolders of a listed folder whose permissions refuse the user's writes, and entries
//! the user may not remove, asked after the listing so that a large folder shows without
//! waiting for them.
use super::OxydeApp;
use gpui::*;
use std::collections::HashSet;

impl OxydeApp {
    pub(super) fn request_denied_subfolders(
        &mut self,
        tab_id: String,
        request: u64,
        folder: String,
        subfolders: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        // A server's shares take no paste until asked, nor when the question fails.
        if oxyde_archive::commands::io::is_network_server(&folder) {
            if let Some(tab) = self.tab_mut(&tab_id).filter(|tab| tab.path == folder) {
                tab.denied_subfolders = std::sync::Arc::new(subfolders.iter().cloned().collect());
            }
        }
        if folder.contains("://") {
            return;
        }
        self.write_access_requests.insert(tab_id.clone(), request);
        cx.spawn(async move |this, cx| {
            let listed = folder.clone();
            let Ok((denied, undeletable)) = tokio::task::spawn_blocking(move || {
                let platform = crate::ui::platform::platform();
                let folder = std::path::Path::new(&listed);
                let denied = if subfolders.is_empty() {
                    Vec::new()
                } else {
                    platform.denied_subfolders(folder, subfolders)
                };
                (
                    denied.into_iter().collect::<HashSet<_>>(),
                    platform
                        .undeletable_entries(folder)
                        .into_iter()
                        .collect::<HashSet<_>>(),
                )
            })
            .await
            else {
                let _ = this.update(cx, |this, _| {
                    if this.write_access_requests.get(&tab_id) == Some(&request) {
                        this.write_access_requests.remove(&tab_id);
                    }
                });
                return;
            };
            let _ = this.update(cx, |this, cx| {
                // A later listing of the tab answers for itself.
                if this.write_access_requests.get(&tab_id) != Some(&request) {
                    return;
                }
                this.write_access_requests.remove(&tab_id);
                // A tab gone elsewhere meanwhile keeps nothing; drops read it on their next move.
                if let Some(tab) = this.tab_mut(&tab_id).filter(|tab| tab.path == folder) {
                    let changed = tab.undeletable_entries.as_ref() != &undeletable;
                    tab.denied_subfolders = std::sync::Arc::new(denied);
                    tab.undeletable_entries = std::sync::Arc::new(undeletable);
                    // The toolbar reflects the selection's actions.
                    if changed {
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }
}
