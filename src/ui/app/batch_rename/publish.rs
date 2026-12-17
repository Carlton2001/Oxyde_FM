//! Renames what the list shows. The main window owns the batch: it goes on, and its
//! panels follow, whether or not this window is still there.
use super::banner::Banner;
use super::BatchRenameWindow;
use crate::ui::app::{OxydeApp, ToastKind};
use crate::ui::i18n::Message;
use gpui::*;
use oxyde_lib::commands::batch_rename::{execute, Change, Failure, Progress, Registered};
use oxyde_lib::utils::path_text;
use std::path::PathBuf;
use std::sync::Arc;

impl BatchRenameWindow {
    /// Renames, once a change of extension is confirmed. A name still being typed counts:
    /// it is checked with the others first.
    pub(super) fn submit(&mut self, confirmed: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.keep_name(true, window, cx);
        if self.correcting {
            self.rename_next = true;
            return;
        }
        if !self.ready() {
            return;
        }
        let extensions = self.evaluation.rows.iter();
        let extensions = extensions.filter(|row| row.changed && row.extension_changed);
        if !confirmed && extensions.count() > 0 {
            self.banner = Some(Banner::Extensions);
            cx.notify();
            return;
        }
        let changes = self.evaluation.changes.clone();
        let progress = Arc::new(Progress::default());
        self.menu = None;
        self.banner = None;
        self.publishing = Some(progress.clone());
        // Names being checked again would replace those being renamed.
        self.progress.cancel();
        self.refresh_task = None;
        let (this, handle) = (cx.entity().downgrade(), window.window_handle());
        let published = self.owner.update(cx, |owner, cx| {
            owner.publish_batch(changes, progress, this, handle, cx)
        });
        if published.is_err() {
            self.publishing = None;
        }
        self.show_publishing(cx);
        cx.notify();
    }

    /// Counts the entries renamed while the batch runs.
    fn show_publishing(&self, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| loop {
            cx.background_executor()
                .timer(std::time::Duration::from_millis(100))
                .await;
            let running = this.update(cx, |this, cx| {
                cx.notify();
                this.publishing.is_some()
            });
            if !running.unwrap_or(false) {
                break;
            }
        })
        .detach();
    }

    /// Nothing more is renamed, and the names of before are put back where possible.
    fn failed(&mut self, failure: &Failure, cx: &mut Context<Self>) {
        self.publishing = None;
        // Entries that kept their new name are listed under it.
        let left: std::collections::HashMap<&PathBuf, &PathBuf> =
            failure.left.iter().map(|(from, to)| (from, to)).collect();
        if !left.is_empty() {
            let paths = self.paths.iter();
            let paths: Vec<PathBuf> = paths
                .map(|path| left.get(path).copied().unwrap_or(path).clone())
                .collect();
            for (from, to) in &failure.left {
                self.manual.remove(from);
                if self.excluded.remove(from) {
                    self.excluded.insert(to.clone());
                }
            }
            self.paths = Arc::new(paths);
        }
        // What was read may be what changed.
        self.cache.clear();
        self.refresh(cx);
        self.banner = Some(Banner::Failed(super::banner::Report::new(failure)));
        cx.notify();
    }
}

impl OxydeApp {
    fn publish_batch(
        &mut self,
        changes: Vec<Change>,
        progress: Arc<Progress>,
        view: WeakEntity<BatchRenameWindow>,
        handle: AnyWindowHandle,
        cx: &mut Context<Self>,
    ) {
        let history = self.history.clone();
        // Counted from now on: closing Oxyde asks first, then waits for the batch.
        let registered = Registered::new(&progress);
        cx.spawn(async move |app, cx| {
            let encode = |path: &std::path::Path| path_text::encode(path).to_string();
            let renames: Vec<(String, String)> = changes
                .iter()
                .map(|change| {
                    let (from, to) = change.paths();
                    (encode(from), encode(to))
                })
                .collect();
            let work = async move {
                let result = execute(changes, &history, &progress);
                drop(registered);
                result
            };
            let result = cx.background_spawn(work).await;
            let _ = app.update(cx, |app, cx| {
                let left: Vec<(String, String)>;
                let applied = match &result {
                    Ok(()) => &renames,
                    Err(failure) => {
                        let pairs = failure.left.iter();
                        left = pairs.map(|(from, to)| (encode(from), encode(to))).collect();
                        &left
                    }
                };
                app.follow_batch(applied, cx);
                if result.is_ok() {
                    app.batch_renamed(renames.len(), cx);
                }
            });
            let shown = handle.update(cx, |_, window, cx| {
                view.update(cx, |view, cx| match &result {
                    Ok(()) => {
                        view.publishing = None;
                        view.leave(window, cx);
                    }
                    Err(failure) => view.failed(failure, cx),
                })
                .is_ok()
            });
            // The window is gone: the panels' one tells what happened.
            if let (Err(failure), false) = (&result, shown.unwrap_or(false)) {
                let detail = super::banner::Report::new(failure).text();
                let _ = app.update(cx, |app, cx| {
                    app.toast(ToastKind::Error, Message::ToastFailed, detail, 0, cx)
                });
            }
        })
        .detach();
    }

    /// Entries renamed stay selected under their new names, in every tab.
    fn follow_batch(&mut self, renames: &[(String, String)], cx: &mut Context<Self>) {
        if renames.is_empty() {
            return;
        }
        for state in self.workspaces_mut() {
            state.layout.visit_panes_mut(&mut |pane| {
                let active = pane.active_tab_index;
                for (index, tab) in pane.tabs.iter_mut().enumerate() {
                    let mut first = None;
                    for (from, to) in renames {
                        if tab.follow_renamed_item(from, to) && first.is_none() {
                            first = Some(to);
                        }
                    }
                    if let Some(first) = first.filter(|_| index == active) {
                        let parent = std::path::Path::new(first).parent();
                        if parent == Some(std::path::Path::new(&tab.path)) {
                            tab.pending_rename_reveal = Some(first.clone());
                        }
                    }
                }
            });
        }
        self.reconcile_watchers(cx);
        self.refresh_all_tabs(cx);
        cx.notify();
    }
}
