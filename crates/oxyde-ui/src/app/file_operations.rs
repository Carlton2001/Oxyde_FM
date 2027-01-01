use super::{Annuler, OxydeApp, PendingFileOperation, PendingTarget, Refaire, ToastKind};
use crate::i18n::{I18nContext, Message};
use gpui::*;
use oxyde_fs::commands::administered::Replay;

/// How long an operation started in a file chooser runs before its progress shows.
const CHOOSER_PROGRESS_DELAY: std::time::Duration = std::time::Duration::from_secs(1);

/// How long the conflicts of a transfer are looked for before it shows.
const CHECK_SHOWN_AFTER: std::time::Duration = std::time::Duration::from_millis(300);

/// Notices waiting behind the one shown.
const MAX_QUEUED_NOTICES: usize = 8;

/// What the Retry button of a failure's notice does again, tied to that notice.
#[derive(Clone)]
pub(crate) struct Retry {
    pub(crate) detail: String,
    pub(crate) work: RetriedWork,
    /// Where the files dropped by another program wait to be copied.
    pub(super) staging: Option<std::rc::Rc<crate::platform::DropStaging>>,
    /// The duplicates tab a deletion came from.
    pub(super) copies: Option<super::duplicate_tab::CopiesToKeep>,
}

#[derive(Clone)]
pub(crate) enum RetriedWork {
    /// What a deletion left behind.
    Deletion { paths: Vec<String>, permanent: bool },
    /// The items that failed, skipped or not given by a phone or a camera.
    Transfer(Box<oxyde_fs::systems::file_ops::FileOperation>),
}

impl OxydeApp {
    pub fn execute_undo(&mut self, cx: &mut Context<Self>) {
        if self.history_operation_in_progress {
            return;
        }
        // The disabled button tells why; the shortcut says it the same way.
        if let Some(block) = self.history.summary().undo_blocked {
            let message = match block {
                oxyde_fs::models::transaction::UndoBlock::Overwrite => {
                    Message::UndoOverwriteUnavailable
                }
                oxyde_fs::models::transaction::UndoBlock::Archive => {
                    Message::UndoArchiveUnavailable
                }
                oxyde_fs::models::transaction::UndoBlock::Portable => {
                    Message::UndoPortableUnavailable
                }
                oxyde_fs::models::transaction::UndoBlock::Closed => Message::UndoClosedUnavailable,
            };
            self.toast(ToastKind::Info, message, String::new(), 0, cx);
            cx.notify();
            return;
        }
        let history = self.history.clone();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let origin = self.reporting_window();
        self.history_operation_in_progress = true;
        cx.notify();
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let runtime = tokio::runtime::Handle::current();
                let result = tokio::task::spawn_blocking(move || {
                    runtime
                        .block_on(oxyde_fs::commands::ops::undo_last_action_report(&history))
                        .map_err(|error| {
                            super::administered::replayable(&history, Replay::Undo, error)
                        })
                })
                .await;
                handle.update(&mut cx, |this, cx| this.reporting_from(origin, |this| {
                    this.history_operation_in_progress = false;
                    let result = match this.ask_to_replay(result, Replay::Undo, origin, cx) {
                        Some(result) => result,
                        None => return,
                    };
                    if let Ok(Err(error)) = &result {
                        log::warn!("Undo failed: {error:?}");
                        let (message, detail) = crate::errors::undo_failure(error);
                        this.report_replay_failure(message, detail, cx);
                    } else if let Err(error) = &result {
                        this.toast(ToastKind::Error, Message::UndoFailed, format!("{error}"), 0, cx);
                    } else if let Ok(Ok(report)) = &result {
                        if !report.rights_left.is_empty() {
                            this.tell_rights_left(&report.rights_left, cx);
                        }
                        if !report.links_left.is_empty() {
                            this.tell_links_left(&report.links_left, cx);
                        }
                        if !report.retained.is_empty() {
                            this.report_paths(Message::UndoStagedOutputRetained, &report.retained);
                        } else if !report.left_in_trash.is_empty() {
                            this.report_paths(Message::UndoLeftInTrash, &report.left_in_trash);
                        } else if report.transaction.is_some() && report.rights_left.is_empty() && report.links_left.is_empty() {
                            this.toast(ToastKind::Success, Message::ToastUndo, String::new(), 0, cx);
                        }
                    }
                    let refresh_files = matches!(&result, Ok(Ok(report)) if report.transaction.is_some())
                        || matches!(&result, Ok(Err(oxyde_core::models::CommandError::TrashError(_))) | Err(_));
                    if refresh_files { this.refresh_all_tabs(cx); }
                    cx.notify();
                }));
            }
        })
        .detach();
    }

    /// An Undo or a Redo that left files in recovery locations lists them.
    pub(in crate::app) fn report_replay_failure(
        &mut self,
        message: Message,
        detail: String,
        cx: &mut Context<Self>,
    ) {
        if matches!(
            message,
            Message::UndoRecoveryIncomplete | Message::RedoMoveIncomplete
        ) {
            self.report_notice((message, detail), None);
            cx.notify();
        } else {
            self.toast(ToastKind::Error, message, detail, 0, cx);
        }
    }

    /// A notice listing `paths`, which the user is asked to look at.
    pub(in crate::app) fn report_paths(&mut self, message: Message, paths: &[std::path::PathBuf]) {
        let paths: Vec<_> = paths.iter().map(|path| path.to_string_lossy()).collect();
        self.report_notice((message, paths.join("\n")), None);
    }

    /// Undone, without some of the links Windows keeps for old programs: nothing to do.
    pub(in crate::app) fn tell_links_left(
        &mut self,
        links: &[std::path::PathBuf],
        cx: &mut Context<Self>,
    ) {
        let paths: Vec<_> = links.iter().map(|path| path.to_string_lossy()).collect();
        let paths = paths.join("\n");
        self.toast(ToastKind::Warning, Message::UndoLinksLeft, paths, 0, cx);
    }

    pub fn execute_redo(&mut self, cx: &mut Context<Self>) {
        if self.history_operation_in_progress {
            return;
        }
        let history = self.history.clone();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let origin = self.reporting_window();
        self.history_operation_in_progress = true;
        cx.notify();
        let operations = self.file_ops.clone();
        let turbo = self.config.default_turbo_mode;
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let runtime = tokio::runtime::Handle::current();
                // A copy made again shows in the operations panel, where it can be stopped.
                let (queued, shown) = futures::channel::oneshot::channel();
                let panel = oxyde_fs::systems::file_ops::RedoCopyPanel {
                    manager: operations.clone(),
                    runtime: runtime.clone(),
                    history: history.clone(),
                    turbo,
                    queued: std::sync::Mutex::new(Some(queued)),
                };
                let redo = tokio::task::spawn_blocking(move || {
                    runtime
                        .block_on(oxyde_fs::commands::ops::redo_last_action_shown(
                            &history, &panel,
                        ))
                        .map_err(|error| {
                            super::administered::replayable(&history, Replay::Redo, error)
                        })
                });
                let copy = shown.await.ok();
                if let Some(id) = &copy {
                    handle.update(&mut cx, |this, cx| {
                        this.reporting_from(origin, |this| {
                            this.watch_operation(id.clone(), true, cx)
                        })
                    });
                }
                let result = redo.await;
                // Stopped from the panel, which shows it: the entry stays to redo.
                let stopped = copy.as_ref().is_some_and(|id| {
                    operations.operation_progress(id).is_some_and(|progress| {
                        progress.status == oxyde_fs::systems::file_ops::OpStatus::Cancelled
                    })
                });
                handle.update(&mut cx, |this, cx| {
                    this.reporting_from(origin, |this| {
                        this.history_operation_in_progress = false;
                        let Some(result) = this.ask_to_replay(result, Replay::Redo, origin, cx)
                        else {
                            return;
                        };
                        if stopped {
                            log::info!("Redo copy cancelled");
                        } else if let Ok(Err(error)) = &result {
                            log::warn!("Redo failed: {error:?}");
                            let (message, detail) = crate::errors::redo_failure(error);
                            this.report_replay_failure(message, detail, cx);
                        } else if let Err(error) = &result {
                            this.toast(
                                ToastKind::Error,
                                Message::RedoFailed,
                                format!("{error}"),
                                0,
                                cx,
                            );
                        } else if matches!(result, Ok(Ok(Some(_)))) {
                            this.toast(
                                ToastKind::Success,
                                Message::ToastRedo,
                                String::new(),
                                0,
                                cx,
                            );
                        }
                        let refresh_files = matches!(&result, Ok(Ok(Some(_))))
                            || matches!(
                                &result,
                                Ok(Err(oxyde_core::models::CommandError::TrashError(_))) | Err(_)
                            );
                        if refresh_files {
                            this.refresh_all_tabs(cx);
                        }
                        cx.notify();
                    })
                });
            }
        })
        .detach();
    }

    pub fn on_action_annuler(&mut self, _: &Annuler, _: &mut Window, cx: &mut Context<Self>) {
        self.execute_undo(cx);
    }

    pub fn on_action_refaire(&mut self, _: &Refaire, _: &mut Window, cx: &mut Context<Self>) {
        self.execute_redo(cx);
    }

    pub fn execute_file_move(
        &mut self,
        paths: Vec<String>,
        target_dir: String,
        cx: &mut Context<Self>,
    ) {
        self.prepare_file_operation(paths, target_dir, true, None, cx);
    }

    pub fn execute_file_copy(
        &mut self,
        paths: Vec<String>,
        target_dir: String,
        cx: &mut Context<Self>,
    ) {
        self.prepare_file_operation(paths, target_dir, false, None, cx);
    }

    /// Writes streamed files to a staging folder off the UI thread, then copies
    /// them like any other files, with the usual conflicts, progress and undo.
    pub(crate) fn import_streamed_files(
        &mut self,
        files: crate::platform::StreamedFiles,
        target_dir: String,
        cx: &mut Context<Self>,
    ) {
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let origin = self.reporting_window();
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let extracted = tokio::task::spawn_blocking(move || files.extract()).await;
                handle.update(&mut cx, |this, cx| {
                    this.reporting_from(origin, |this| match extracted {
                        Ok(Ok((paths, staging))) => this.prepare_file_operation(
                            paths,
                            target_dir,
                            false,
                            Some(std::rc::Rc::new(staging)),
                            cx,
                        ),
                        Ok(Err(error)) => {
                            log::warn!("Streamed drop failed: {error}");
                            this.toast(ToastKind::Error, Message::PrepareFailed, error, 0, cx);
                        }
                        Err(error) => {
                            let error = error.to_string();
                            this.toast(ToastKind::Error, Message::PrepareFailed, error, 0, cx);
                        }
                    })
                });
            }
        })
        .detach();
    }

    pub(super) fn prepare_file_operation(
        &mut self,
        paths: Vec<String>,
        target_dir: String,
        is_move: bool,
        staging: Option<std::rc::Rc<crate::platform::DropStaging>>,
        cx: &mut Context<Self>,
    ) {
        use oxyde_fs::systems::file_ops::{FileOpType, FileOperation};
        // Menus and keys already refuse these; drops reach here directly.
        if paths.is_empty() || self.refuses_writes(&target_dir) {
            return;
        }
        if self.needs_administrator(&target_dir) && self.only_for_the_user(&paths) {
            let denied = cx.i18n().text(Message::SystemErrorAccessDenied).to_string();
            self.toast(ToastKind::Error, Message::PrepareFailed, denied, 0, cx);
            return;
        }
        // Nothing leaves a read-only location: a move from there is a copy.
        let is_move = is_move
            && !self.stays_in_archive(&paths, &target_dir)
            && !paths.iter().any(|path| {
                std::path::Path::new(path)
                    .parent()
                    .is_some_and(|parent| self.refuses_writes(&parent.to_string_lossy()))
            });
        let Some(handle) = self.handle.clone() else {
            return;
        };
        let origin = self.reporting_window();
        let asked = std::time::Instant::now();
        let operations = self.file_ops.clone();
        let turbo = self.config.default_turbo_mode;
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                // Kept to prepare again once an archive is unlocked.
                let requested = paths.clone();
                let mut check_paths = paths;
                let check_destination = target_dir.clone();
                let runtime = tokio::runtime::Handle::current();
                let checked = tokio::task::spawn_blocking(move || {
                    if is_move {
                        check_paths.retain(|source| {
                            !oxyde_fs::commands::ops::is_self_transfer(
                                std::path::Path::new(source),
                                std::path::Path::new(&check_destination),
                            )
                        });
                    }
                    let mut transfer = FileOperation::new(
                        if is_move {
                            FileOpType::Move
                        } else {
                            FileOpType::Copy
                        },
                        check_paths.iter().map(std::path::PathBuf::from).collect(),
                        Some(std::path::PathBuf::from(&check_destination)),
                        None,
                    );
                    transfer.set_turbo(turbo);
                    let response = operations.look_for_conflicts(
                        transfer,
                        check_paths.clone(),
                        check_destination,
                    )?;
                    Ok::<_, oxyde_core::models::CommandError>((check_paths, response))
                });
                // One that lasts shows with the operations.
                let delay = cx.background_executor().timer(CHECK_SHOWN_AFTER);
                let checked = match futures::future::select(checked, Box::pin(delay)).await {
                    futures::future::Either::Left((checked, _)) => checked,
                    futures::future::Either::Right((_, checking)) => {
                        handle.update(&mut cx, |_, cx| cx.notify());
                        checking.await
                    }
                };
                handle.update(&mut cx, |this, cx| {
                    this.reporting_from(origin, |this| match checked {
                        // Stopped by the user, or with nothing left to transfer.
                        Ok(Ok((_, None))) => cx.notify(),
                        Ok(Ok((paths, _))) if paths.is_empty() => {}
                        Ok(Ok((paths, Some(response)))) if !response.is_empty() => {
                            let pending = PendingFileOperation {
                                paths,
                                target: PendingTarget::Folder(target_dir),
                                is_move,
                                conflicts: response,
                                dialog: Default::default(),
                                runtime,
                                staging,
                                window: origin,
                                id: 0,
                                opens_by_itself: false,
                            };
                            this.ask_about_conflicts(pending, asked);
                            cx.notify();
                        }
                        Ok(Ok((paths, _))) => this.queue_file_operation(
                            paths, target_dir, is_move, None, runtime, staging, cx,
                        ),
                        Ok(Err(error)) => {
                            let error = format!("{error}");
                            // Looking for conflicts opens the archive: a refused password is asked here.
                            if !this.retry_preparation_with_password(
                                requested, target_dir, is_move, staging, &error, cx,
                            ) {
                                this.toast(ToastKind::Error, Message::PrepareFailed, error, 0, cx);
                            }
                            cx.notify();
                        }
                        Err(error) => {
                            let error = error.to_string();
                            this.toast(ToastKind::Error, Message::PrepareFailed, error, 0, cx);
                        }
                    })
                });
            }
        })
        .detach();
    }

    pub(super) fn queue_file_operation(
        &mut self,
        paths: Vec<String>,
        target_dir: String,
        is_move: bool,
        resolutions: Option<
            std::collections::HashMap<String, oxyde_platform_api::models::ConflictAction>,
        >,
        runtime: tokio::runtime::Handle,
        staging: Option<std::rc::Rc<crate::platform::DropStaging>>,
        cx: &mut Context<Self>,
    ) {
        use oxyde_fs::systems::file_ops::{FileOpType, FileOperation};
        let mut op = FileOperation::new(
            if is_move {
                FileOpType::Move
            } else {
                FileOpType::Copy
            },
            paths.into_iter().map(std::path::PathBuf::from).collect(),
            Some(std::path::PathBuf::from(&target_dir)),
            resolutions,
        )
        .asking_about_failures();
        op.compression_quality = self.archive_quality_for_path(op.destination.as_ref().unwrap());
        op.archive_qualities = self.archive_qualities();
        op.copy_name_suffix = cx.i18n().text(Message::CopyNameSuffix).to_string();
        op.set_turbo(self.config.default_turbo_mode);
        if !self.offers_administrator() {
            op = op.with_the_users_rights();
        }
        let folder = std::path::PathBuf::from(&target_dir);
        let created = self.track_created_items(&[&folder], 1, false);
        let op_id = self
            .file_ops
            .queue_operation_on(&runtime, self.history.clone(), op);
        self.bind_created_items(created, &op_id, &folder);
        if let Some(staging) = staging {
            self.drop_stagings.insert(op_id.clone(), staging);
        }
        self.watch_file_operation(op_id, cx);
    }

    pub(super) fn watch_file_operation(&mut self, op_id: String, cx: &mut Context<Self>) {
        self.watch_operation(op_id, false, cx);
    }

    /// `quiet`: whoever queued the operation reports its end, as a Redo does its copy.
    pub(super) fn watch_operation(&mut self, op_id: String, quiet: bool, cx: &mut Context<Self>) {
        use oxyde_core::models::error::FilesNotGiven;
        use oxyde_fs::systems::file_ops::{FileOpType, ItemOutcome, OpStatus};
        let operations = self.file_ops.clone();
        let Some(handle) = self.handle.clone() else {
            return;
        };
        // Started in a file chooser, which shows no progress: the operations window
        // opens once it lasts, as the Windows dialogs show the copy's.
        let origin = self.reporting_window();
        self.operation_windows.insert(op_id.clone(), origin);
        let mut shown = !self.is_open_chooser(origin);
        let started = std::time::Instant::now();
        cx.spawn(move |_, cx: &mut AsyncApp| {
            let mut cx = cx.clone();
            async move {
                let mut previous = None;
                loop {
                    // The end shows at once: what it created is selected as it appears.
                    let tick = cx
                        .background_executor()
                        .timer(std::time::Duration::from_millis(200));
                    futures::future::select(Box::pin(tick), Box::pin(operations.next_change()))
                        .await;
                    let Some(progress) = operations.operation_progress(&op_id) else {
                        handle.update(&mut cx, |app, cx| {
                            app.created_items_ended(&op_id, Vec::new(), cx);
                            app.resume_viewers_after_deletion(&op_id, true, cx)
                        });
                        break;
                    };
                    let changed = previous.as_ref() != Some(&progress);
                    if changed {
                        cx.update(|cx| {
                            crate::components::operations::sync_taskbar_progress(&operations, cx)
                        });
                    }
                    let op_type = progress.op_type.clone();
                    let status = progress.status.clone();
                    let asking = progress.asking;
                    let for_good = progress.deleted_for_good;
                    previous = Some(progress);
                    if quiet
                        && matches!(
                            status,
                            OpStatus::Completed | OpStatus::Cancelled | OpStatus::Error(_)
                        )
                    {
                        handle.update(&mut cx, |_, cx| cx.notify());
                        break;
                    }
                    match status {
                        OpStatus::Queued
                        | OpStatus::Calculating
                        | OpStatus::Running
                        | OpStatus::Paused => {
                            if !shown && started.elapsed() >= CHOOSER_PROGRESS_DELAY {
                                shown = true;
                                let (app, id) = (handle.clone(), op_id.clone());
                                cx.update(|cx| {
                                    crate::components::operations::open_operations_window(
                                        app,
                                        Some(id),
                                        cx,
                                    )
                                });
                            }
                            handle.update(&mut cx, |app, cx| {
                                app.follow_failed_item(&op_id, asking, cx);
                                if changed {
                                    cx.notify();
                                } else if let Some(panel) = &app.operations_panel_view {
                                    // Keep detailed progress/ETA polling in its own window;
                                    // an unchanged badge must not redraw directory panes.
                                    panel.update(cx, |_, cx| cx.notify());
                                }
                            });
                        }
                        OpStatus::Error(error) => {
                            // What a deletion left on disk is read off the UI thread:
                            // a share that stopped answering is what makes it fail.
                            // So are the thousands of files an unplugged phone did not give.
                            let (work, deleted) = {
                                let (op_type, error) = (op_type.clone(), error.clone());
                                let (operations, op_id) = (operations.clone(), op_id.clone());
                                tokio::task::spawn_blocking(move || {
                                    if let Some(transfer) = operations.left_out_retry(&op_id) {
                                        let transfer = RetriedWork::Transfer(Box::new(transfer));
                                        return (Some(transfer), 0);
                                    }
                                    let outcomes = operations
                                        .operation_item_outcomes(&op_id)
                                        .unwrap_or_default();
                                    let deleted = outcomes
                                        .values()
                                        .filter(|outcome| **outcome == ItemOutcome::Completed)
                                        .count();
                                    (delete_retry(outcomes, &op_type, &error), deleted)
                                })
                                .await
                                .unwrap_or_default()
                            };
                            // It went to its end without some items: the others are there.
                            let results = if FilesNotGiven::reported_by(&error) {
                                Some(
                                    transfer_results(
                                        &handle,
                                        &operations,
                                        &op_id,
                                        &op_type,
                                        &mut cx,
                                    )
                                    .await,
                                )
                            } else {
                                None
                            };
                            handle.update(&mut cx, |this, cx| {
                                this.reporting_from(origin, |this| {
                                    this.resume_viewers_after_deletion(&op_id, true, cx);
                                    log::warn!("File operation failed: {error}");
                                    if let Some(results) = results {
                                        this.show_transfer_results(&op_id, results, cx);
                                    } else {
                                        this.refresh_portable_tabs(cx);
                                    }
                                    if this.archive_folder_failed(&op_id, &error, cx) {
                                        cx.notify();
                                        return;
                                    }
                                    if this.retry_operation_with_password(&op_id, &error, cx) {
                                        return;
                                    }
                                    this.created_items_ended(&op_id, Vec::new(), cx);
                                    if let Some(refusal) =
                                        oxyde_core::models::error::LastCopyRefusal::from_message(
                                            &error,
                                        )
                                    {
                                        this.report_refusal(refusal, deleted, cx);
                                        return;
                                    }
                                    // The alert below reports the kept files; a toast would repeat it.
                                    let recovery =
                                        this.refresh_after_archive_recovery(&error, cx).is_some();
                                    let retry = work.map(|work| Retry {
                                        detail: error.clone(),
                                        work,
                                        staging: this.drop_stagings.get(&op_id).cloned(),
                                        copies: this.copies_to_keep.remove(&op_id),
                                    });
                                    this.report_notice(
                                        (
                                            if recovery {
                                                Message::ArchiveRecoveryNotice
                                            } else {
                                                Message::TransferFailed
                                            },
                                            error,
                                        ),
                                        retry,
                                    );
                                    this.tell_kept_unverified(&op_id);
                                    cx.notify();
                                })
                            });
                            break;
                        }
                        OpStatus::Completed => {
                            let results =
                                transfer_results(&handle, &operations, &op_id, &op_type, &mut cx)
                                    .await;
                            handle.update(&mut cx, |this, cx| {
                                this.reporting_from(origin, |this| {
                                    this.resume_viewers_after_deletion(&op_id, false, cx);
                                    this.show_transfer_results(&op_id, results, cx);
                                    let message = match op_type {
                                        FileOpType::Copy => Message::ToastCopyCompleted,
                                        FileOpType::Move => Message::ToastMoveCompleted,
                                        FileOpType::Trash if !for_good => {
                                            Message::ToastTrashCompleted
                                        }
                                        FileOpType::Trash | FileOpType::Delete => {
                                            Message::ToastDeleteCompleted
                                        }
                                        FileOpType::Compress => Message::ToastCompressCompleted,
                                        FileOpType::Extract => Message::ToastExtractCompleted,
                                        FileOpType::Format => Message::ToastFormatCompleted,
                                        // A new folder is renamed at once, without a notification.
                                        FileOpType::NewFolder => {
                                            this.archive_folder_created(&op_id, cx);
                                            cx.notify();
                                            return;
                                        }
                                    };
                                    this.toast(ToastKind::Success, message, String::new(), 0, cx);
                                    cx.notify();
                                })
                            });
                            break;
                        }
                        OpStatus::Cancelled => {
                            handle.update(&mut cx, |app, cx| {
                                app.created_items_ended(&op_id, Vec::new(), cx);
                                app.archive_folder_cancelled(&op_id);
                                app.refresh_portable_tabs(cx);
                                app.resume_viewers_after_deletion(&op_id, true, cx);
                                app.reporting_from(origin, |app| app.tell_kept_unverified(&op_id));
                                cx.notify();
                            });
                            break;
                        }
                    }
                }
                // Copied, failed or cancelled: the staged streamed files go, or wait for the
                // notice's Retry.
                handle.update(&mut cx, |this, cx| {
                    this.follow_failed_item(&op_id, false, cx);
                    this.drop_stagings.remove(&op_id);
                    this.copies_to_keep.remove(&op_id);
                    this.operation_windows.remove(&op_id);
                });
                cx.update(|cx| {
                    crate::components::operations::sync_taskbar_progress(&operations, cx)
                });
            }
        })
        .detach();
    }

    /// What `op_id`, stopped or failed, leaves from a damaged archive is told as a whole copy
    /// would be.
    fn tell_kept_unverified(&mut self, op_id: &str) {
        if let Some(kept) = self.file_ops.kept_unverified(op_id) {
            self.report_notice((Message::TransferFailed, kept.to_string()), None);
        }
    }

    /// The tabs show what `op_id` left in them, and select what it created.
    fn show_transfer_results(
        &mut self,
        op_id: &str,
        results: TransferResults,
        cx: &mut Context<Self>,
    ) {
        self.follow_in_results(&results.moved);
        self.refresh_all_tabs(cx);
        self.created_items_ended(op_id, results.created, cx);
        self.refresh_sidebars();
        self.reconcile_watchers(cx);
    }

    /// Queues the conflicts of an operation the user asked for at `asked`.
    pub(super) fn ask_about_conflicts(
        &mut self,
        pending: PendingFileOperation,
        asked: std::time::Instant,
    ) {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let opens_by_itself =
            asked.elapsed() > CHECK_SHOWN_AFTER || !self.pending_file_operations.is_empty();
        self.pending_file_operations
            .push_back(PendingFileOperation {
                id: NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                opens_by_itself,
                ..pending
            });
    }

    pub(crate) fn cancel_pending_file_operation(&mut self, cx: &mut Context<Self>) {
        self.pending_file_operations.pop_front();
        cx.notify();
    }

    pub(crate) fn apply_conflict_decisions(&mut self, cx: &mut Context<Self>) {
        let Some(pending) = self.pending_file_operations.pop_front() else {
            return;
        };
        self.reporting_from(pending.window, |this| this.apply_pending(pending, cx));
    }

    fn apply_pending(&mut self, pending: PendingFileOperation, cx: &mut Context<Self>) {
        let (paths, resolutions) = pending.dialog.decided(pending.paths, &pending.conflicts);
        if paths.is_empty() {
            self.toast(
                ToastKind::Info,
                Message::ToastTransferSkipped,
                String::new(),
                0,
                cx,
            );
            cx.notify();
            return;
        }
        for (folder, paths) in pending.target.sorted(paths) {
            self.queue_file_operation(
                paths,
                folder,
                pending.is_move,
                Some(resolutions.clone()),
                pending.runtime.clone(),
                pending.staging.clone(),
                cx,
            );
        }
        cx.notify();
    }
}

/// What an ended operation created, and what it moved, from and to.
#[derive(Default)]
struct TransferResults {
    created: Vec<std::path::PathBuf>,
    moved: Vec<(String, String)>,
}

/// Read off the UI thread: a large copy has many sources.
async fn transfer_results(
    handle: &Entity<OxydeApp>,
    operations: &std::sync::Arc<oxyde_fs::systems::file_ops::FileOperationManager>,
    op_id: &str,
    op_type: &oxyde_fs::systems::file_ops::FileOpType,
    cx: &mut AsyncApp,
) -> TransferResults {
    let (tracked, follows) = handle.update(cx, |this, _| {
        let follows =
            *op_type == oxyde_fs::systems::file_ops::FileOpType::Move && this.keeps_results();
        (this.tracks_created_items(op_id), follows)
    });
    if !tracked && !follows {
        return TransferResults::default();
    }
    let (operations, id) = (operations.clone(), op_id.to_owned());
    tokio::task::spawn_blocking(move || TransferResults {
        created: if tracked {
            super::created_selection::created_paths(&operations, &id)
        } else {
            Default::default()
        },
        moved: if follows {
            super::created_selection::moved_items(&operations, &id)
        } else {
            Default::default()
        },
    })
    .await
    .unwrap_or_default()
}

/// Selected items a Trash/Delete operation did not finish, still on disk. Blocking.
fn delete_retry(
    outcomes: std::collections::HashMap<
        std::path::PathBuf,
        oxyde_fs::systems::file_ops::ItemOutcome,
    >,
    op_type: &oxyde_fs::systems::file_ops::FileOpType,
    error: &str,
) -> Option<RetriedWork> {
    use oxyde_fs::systems::file_ops::{FileOpType, ItemOutcome};
    // It would be refused again, and its disk may not answer.
    if oxyde_core::models::error::LastCopyRefusal::from_message(error).is_some() {
        return None;
    }
    // Closing programs would not help: the mount stays until unmounted.
    if oxyde_core::models::error::MountNotEntered::from_message(error).is_some() {
        return None;
    }
    // Nor asking again for an administrator the system refuses.
    if matches!(
        crate::platform::AdministratorError::from_message(error),
        Some(crate::platform::AdministratorError::Refused(_))
    ) {
        return None;
    }
    let permanent = match op_type {
        FileOpType::Trash => false,
        FileOpType::Delete => true,
        _ => return None,
    };
    let mut paths: Vec<String> = outcomes
        .into_iter()
        // A broken link is still there to delete.
        .filter(|(path, outcome)| {
            *outcome != ItemOutcome::Completed
                && (std::fs::symlink_metadata(path).is_ok()
                    // Asking a phone that no longer answers would wait for nothing.
                    || crate::platform::platform().is_portable_path(&path.to_string_lossy()))
        })
        .map(|(path, _)| path.to_string_lossy().into_owned())
        .collect();
    paths.sort();
    (!paths.is_empty()).then_some(RetriedWork::Deletion { paths, permanent })
}

impl OxydeApp {
    /// Shows a failure's notice, or queues it behind the one shown so that neither it
    /// nor the shown one's retry is lost.
    pub(crate) fn report_notice(&mut self, notice: (Message, String), retry: Option<Retry>) {
        let window = self.reporting_window();
        if self.file_operation_notice.is_none() {
            self.file_operation_notice = Some(notice);
            self.notice_retry = retry;
            self.notice_window = window;
        } else if self.queued_notices.len() < MAX_QUEUED_NOTICES {
            self.queued_notices.push_back((notice, retry, window));
        } else {
            log::warn!(
                "Operation notice dropped, {MAX_QUEUED_NOTICES} already wait: {}",
                notice.1
            );
        }
    }

    pub(crate) fn retry_from_notice(&mut self, cx: &mut Context<Self>) {
        let retry = self.notice_retry.take();
        self.dismiss_notice();
        if let Some(Retry {
            work,
            staging,
            copies,
            ..
        }) = retry
        {
            match work {
                RetriedWork::Deletion { paths, permanent } => {
                    self.queue_deletion(paths, permanent, copies, cx)
                }
                RetriedWork::Transfer(operation) => {
                    self.requeue_operation(*operation, staging, None, cx)
                }
            }
        }
        cx.notify();
    }
}

#[cfg(test)]
#[path = "file_operations/tests/delete_retry.rs"]
mod delete_retry_tests;
