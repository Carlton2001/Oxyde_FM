use super::confirmation::SHOWN_NAMES;
use super::deletion_policy::{deletion_of, Deletion};
use super::*;
use crate::app::administered::AdministeredWork;
use crate::app::duplicate_tab::CopiesToKeep;
use oxyde_platform_api::models::FileEntry;
use std::collections::HashSet;

/// Longest wait for the volumes to tell whether a deletion would be permanent.
const POLICY_CHECK_DELAY: std::time::Duration = std::time::Duration::from_secs(5);

/// Paths and shown names of the trash items an action applies to.
fn trash_targets(
    files: &[FileEntry],
    selected: &HashSet<String>,
    all: bool,
) -> (Vec<String>, Vec<String>) {
    files
        .iter()
        .filter(|file| all || selected.contains(&file.path))
        .map(|file| {
            (
                file.path.clone(),
                oxyde_core::utils::path_text::display(&file.name),
            )
        })
        .unzip()
}

/// Emptying the whole trash always asks, as the system does; purging a selection
/// follows the preference, like a permanent delete elsewhere.
fn purge_needs_confirmation(all: bool, confirm_delete: bool) -> bool {
    all || confirm_delete
}

fn display_name(path: &str) -> String {
    std::path::Path::new(path)
        .file_name()
        .map(|name| oxyde_core::utils::path_text::display(&name.to_string_lossy()))
        .unwrap_or_else(|| path.to_string())
}

impl OxydeApp {
    fn prompt_delete(
        &mut self,
        target: DeleteTarget,
        paths: Vec<String>,
        copies: Option<CopiesToKeep>,
        names: Vec<String>,
        count: u64,
        permanent_prompt: bool,
        cx: &mut Context<Self>,
    ) {
        self.pending_trash_delete = Some(PendingDelete {
            target,
            paths,
            copies,
            names,
            count,
            permanent_prompt,
            focus: cx.focus_handle(),
            confirm_focus: cx.focus_handle(),
        });
        cx.notify();
    }

    /// The prompt closes; once confirmed, what it asked about runs.
    pub(in crate::app) fn answer_delete(&mut self, confirm: bool, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_trash_delete.take().filter(|_| confirm) else {
            return;
        };
        match pending.target {
            DeleteTarget::Files { permanent, .. } => {
                self.queue_deletion(pending.paths, permanent, pending.copies, cx)
            }
            DeleteTarget::TrashItems { .. } => self.run_trash_action(false, pending.paths, cx),
            DeleteTarget::WholeTrash => self.empty_trash_confirmed(pending.paths, cx),
        }
    }

    /// Ask before emptying every volume's trash from its Properties. `paths` are the `count`
    /// items where the system names them.
    pub(super) fn prompt_empty_trash(
        &mut self,
        count: u64,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if self.pending_trash_delete.is_none() {
            self.prompt_delete(
                DeleteTarget::WholeTrash,
                paths,
                None,
                Vec::new(),
                count,
                true,
                cx,
            );
        }
    }

    pub(crate) fn execute_trash_action(
        &mut self,
        restore: bool,
        all: bool,
        cx: &mut Context<Self>,
    ) {
        if self.trash_busy || self.pending_trash_delete.is_some() {
            return;
        }
        let Some(pane) = self.state.find_pane(&self.state.active_pane_id) else {
            return;
        };
        let tab = pane.active_tab();
        if tab.path != "trash://" {
            return;
        }
        // « All » names the whole trash; a selection is only what the filters show.
        let listed = if all {
            tab.files.as_slice()
        } else {
            tab.filtered_files()
        };
        let (paths, names) = trash_targets(listed, &tab.selected_paths, all);
        if paths.is_empty() {
            return;
        }
        if !restore && purge_needs_confirmation(all, self.config.confirm_delete) {
            let count = paths.len() as u64;
            self.prompt_delete(
                DeleteTarget::TrashItems { all },
                paths,
                None,
                names,
                count,
                true,
                cx,
            );
            return;
        }
        self.run_trash_action(restore, paths, cx);
    }

    /// Items are back, but not with the rights their folder gives.
    pub(in crate::app) fn tell_rights_left(
        &mut self,
        items: &[std::path::PathBuf],
        cx: &mut Context<Self>,
    ) {
        self.report_paths(Message::RestoreRightsLeft, items);
        cx.notify();
    }

    /// Restore or purge trash items; a purge has been confirmed when the preference asks.
    pub(super) fn run_trash_action(
        &mut self,
        restore: bool,
        paths: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if self.trash_busy || paths.is_empty() {
            return;
        }
        let count = paths.len();
        let window = self.reporting_window();
        self.trash_busy = true;
        cx.notify();
        cx.spawn(async move |this, cx| {
            let runtime = tokio::runtime::Handle::current();
            let mut result = tokio::task::spawn_blocking(move || {
                runtime.block_on(async move {
                    if restore {
                        oxyde_fs::commands::ops::restore_items_report(paths)
                            .await
                            .map(Some)
                    } else {
                        oxyde_fs::commands::ops::purge_recycle_bin(paths)
                            .await
                            .map(|_| None)
                    }
                })
            })
            .await;
            let to_move = match &mut result {
                Ok(Ok(Some(report))) => std::mem::take(&mut report.to_move),
                _ => Vec::new(),
            };
            let _ = this.update(cx, |this, cx| {
                this.trash_busy = false;
                let closed = match &mut result {
                    Ok(Ok(Some(report))) if this.offers_administrator() => {
                        std::mem::take(&mut report.closed)
                    }
                    _ => Vec::new(),
                };
                let rights: Vec<std::path::PathBuf> = match &mut result {
                    Ok(Ok(Some(report))) => {
                        let rights = std::mem::take(&mut report.rights);
                        rights.into_iter().map(Into::into).collect()
                    }
                    _ => Vec::new(),
                };
                if !rights.is_empty() {
                    this.reporting_from(window, |this| this.tell_rights_left(&rights, cx));
                }
                let count = count - to_move.len() - closed.len() - rights.len();
                let mut unrestored = None;
                let error = match result {
                    Ok(Ok(Some(report))) => {
                        // What an administrator is asked for has not failed yet.
                        let asked: HashSet<_> = closed
                            .iter()
                            .map(|item| item.original_path().to_string_lossy().into_owned())
                            .collect();
                        let failures = report.failures.into_iter();
                        let left = failures.filter(|(path, _)| !asked.contains(path));
                        let left = Unrestored::new(report.restored.len(), false, left);
                        unrestored = (left.failed > 0).then_some(left);
                        None
                    }
                    Ok(Ok(None)) => None,
                    Ok(Err(error)) => Some(error.to_string()),
                    Err(error) => Some(error.to_string()),
                };
                if let Some(left) = unrestored {
                    this.reporting_from(window, |this| this.report_notice(left.notice(), None));
                } else if let Some(error) = error {
                    this.toast(ToastKind::Error, Message::ToastFailed, error, 0, cx);
                } else if count > 0 {
                    this.toast(
                        ToastKind::Success,
                        if restore {
                            Message::ToastRestored
                        } else {
                            Message::ToastPurged
                        },
                        String::new(),
                        count,
                        cx,
                    );
                }
                this.refresh_all_tabs(cx);
                if !to_move.is_empty() {
                    this.reporting_from(window, |this| this.move_back(to_move, cx));
                }
                if !closed.is_empty() {
                    let work = AdministeredWork::Restore { items: closed };
                    this.ask_administrator(work, window, cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    pub fn on_action_supprimer(
        &mut self,
        _: &Supprimer,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.shift_delete = window.modifiers().shift;
        self.execute_supprimer(cx);
    }

    pub fn execute_supprimer(&mut self, cx: &mut Context<Self>) {
        if self.trash_delete_check_pending || self.pending_trash_delete.is_some() {
            return;
        }
        if self
            .state
            .find_pane(&self.state.active_pane_id)
            .is_some_and(|pane| pane.active_tab().path == "trash://")
        {
            self.execute_trash_action(false, false, cx);
            return;
        }
        let pane_id = self.state.active_pane_id.clone();
        if let Some(pane) = self.state.layout.find_pane(&pane_id) {
            let paths = pane.active_tab().actionable_selection();
            if paths.is_empty() {
                return;
            }
            let copies = CopiesToKeep::of(pane.active_tab());
            if paths
                .iter()
                .any(|path| self.refuses_changes(&pane_id, path) && !self.only_deletes(path))
            {
                return;
            }
            let shift = self.shift_delete;
            let confirm = self.config.confirm_delete;
            let administrator = self.offers_administrator();
            self.trash_delete_check_pending = true;
            cx.spawn(async move |this, cx| {
                let snapshot = paths.clone();
                // Where nothing can be recycled, ask for the permanent deletion at
                // once rather than failing to recycle and asking again.
                // A volume that does not answer must not hold every later deletion: past the
                // delay the Recycle Bin is tried, and the Shell warns if it deletes for good.
                let deletion = if shift {
                    Deletion::Permanent
                } else {
                    use futures::FutureExt;
                    let check =
                        tokio::task::spawn_blocking(move || deletion_of(&snapshot, administrator));
                    let delay = cx.background_executor().timer(POLICY_CHECK_DELAY);
                    futures::select_biased! {
                        deletion = check.fuse() => deletion.unwrap_or(Deletion::Recycled),
                        _ = delay.fuse() => {
                            log::warn!("Recycle Bin policy check timed out; trying the Recycle Bin");
                            Deletion::Recycled
                        }
                    }
                };
                let permanent = deletion != Deletion::Recycled;
                // Without confirmation, only Shift may destroy unasked.
                let asked = confirm || (permanent && !shift);
                // Queuing checks the last copies by itself. Nothing refused is asked about.
                if let Some(copies) = copies.as_ref().filter(|_| asked) {
                    let check = this.update(cx, |this, _| this.last_copy_check(copies, &paths));
                    let refusal = match check {
                        Ok(check) => check.refusal(&paths, cx).await,
                        Err(_) => return,
                    };
                    if let Some(refusal) = refusal {
                        let _ = this.update(cx, |this, cx| {
                            this.trash_delete_check_pending = false;
                            this.report_refusal(refusal, 0, cx);
                        });
                        return;
                    }
                }
                let _ = this.update(cx, |this, cx| {
                    this.trash_delete_check_pending = false;
                    if this.pending_trash_delete.is_some() {
                        return;
                    }
                    if !asked {
                        this.queue_deletion(paths, shift, copies, cx);
                        return;
                    }
                    let names = paths.iter().take(SHOWN_NAMES).map(|path| display_name(path)).collect();
                    let count = paths.len() as u64;
                    let target = DeleteTarget::Files {
                        permanent,
                        administered: deletion == Deletion::Administered,
                    };
                    this.prompt_delete(target, paths, copies, names, count, permanent, cx);
                });
            }).detach();
        }
    }

    /// Once [`Self::queue_deletion`] has checked what `copies` must keep, which is checked
    /// again before anything is deleted.
    pub(in crate::app) fn queue_trash_delete(
        &mut self,
        paths: Vec<String>,
        permanent: bool,
        copies: Option<CopiesToKeep>,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let kept = copies
            .as_ref()
            .map(|copies| (copies.clone(), paths.clone()));
        let mut op = oxyde_fs::systems::file_ops::FileOperation::new(
            if permanent {
                oxyde_fs::systems::file_ops::FileOpType::Delete
            } else {
                oxyde_fs::systems::file_ops::FileOpType::Trash
            },
            paths.into_iter().map(std::path::PathBuf::from).collect(),
            None,
            None,
        )
        .asking_about_failures();
        if !self.offers_administrator() {
            op = op.with_the_users_rights();
        }
        if let Some((copies, paths)) = kept {
            let check = copies.check_again(&paths, &op, &self.file_ops, &self.history);
            op = op.checked_before_effects(check);
        }
        let released = self.suspend_viewers_for_deletion(&op.id, &op.sources, cx);
        self.trash_delete_check_pending = true;
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let runtime = tokio::runtime::Handle::current();
                released.await;
                handle.update(&mut cx, |this, cx| {
                    this.trash_delete_check_pending = false;
                    op.archive_qualities = this.archive_qualities();
                    op.set_turbo(this.config.default_turbo_mode);
                    let id = this
                        .file_ops
                        .queue_operation_on(&runtime, this.history.clone(), op);
                    if let Some(copies) = copies {
                        this.copies_to_keep.insert(id.clone(), copies);
                    }
                    this.watch_file_operation(id, cx);
                });
            }
        })
        .detach();
    }
}

#[cfg(test)]
#[path = "actions/tests/purge.rs"]
mod tests;
