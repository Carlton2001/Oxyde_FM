//! Opening a file of a phone or a camera: applications read paths, which it lacks, so
//! the file is first copied to the computer.
use super::*;
use oxyde_fs::commands::portable::{finish_opening, prepare_opening, OpenedCopy};
use oxyde_fs::systems::file_ops::{FileOpType, FileOperation, FileOperationManager, OpStatus};

impl OxydeApp {
    /// Copies the file `path` as an operation, which shows its progress and can be
    /// stopped, then opens the copy in its application. A second request meanwhile is
    /// the same one.
    pub(super) fn open_portable_file(&mut self, path: String, cx: &mut Context<Self>) {
        if !self.portable_openings.insert(path.clone()) {
            return;
        }
        let origin = self.reporting_window();
        cx.spawn(async move |this, cx| {
            let source = path.clone();
            let prepared = tokio::task::spawn_blocking(move || prepare_opening(&source)).await;
            let opened = match prepared {
                Ok(Ok(copy)) if copy.complete => Ok(Some(copy)),
                Ok(Ok(copy)) => {
                    let queued = this.update(cx, |this, cx| {
                        this.reporting_from(origin, |this| this.receive_opened(&path, &copy, cx))
                    });
                    match queued {
                        Ok((operations, id)) => received(&operations, &id, copy, cx).await,
                        Err(_) => return,
                    }
                }
                Ok(Err(error)) => Err(error.to_string()),
                Err(error) => Err(error.to_string()),
            };
            let _ = this.update(cx, |this, cx| {
                this.portable_openings.remove(&path);
                this.reporting_from(origin, |this| match opened {
                    Ok(Some(copy)) => {
                        let copy = oxyde_core::utils::path_text::encode(&copy.path);
                        this.open_external_item(copy, cx);
                    }
                    // Stopped from the operations panel.
                    Ok(None) => {}
                    Err(error) => {
                        log::warn!("Cannot open a file of a portable device: {error}");
                        this.report_notice((Message::TransferFailed, error), None);
                        cx.notify();
                    }
                });
            });
        })
        .detach();
    }

    /// Lists the phone folders shown again: nothing watches them, and an operation that
    /// failed or was stopped may have changed them.
    pub(super) fn refresh_portable_tabs(&mut self, cx: &mut Context<Self>) {
        self.for_each_main_window(cx, |this, cx| {
            let mut requests = Vec::new();
            this.state.layout.visit_panes(&mut |pane| {
                for (index, tab) in pane.tabs.iter().enumerate() {
                    if crate::platform::platform().is_portable_path(&tab.path) {
                        requests.push((pane.id.clone(), index, tab.path.clone()));
                    }
                }
            });
            for (pane_id, index, path) in requests {
                this.request_tab_files(&pane_id, index, path, false, cx);
            }
        });
    }

    fn receive_opened(
        &mut self,
        path: &str,
        copy: &OpenedCopy,
        cx: &mut Context<Self>,
    ) -> (std::sync::Arc<FileOperationManager>, String) {
        let mut operation = FileOperation::new(
            FileOpType::Copy,
            vec![path.into()],
            Some(copy.folder.clone()),
            None,
        )
        .unrecorded();
        operation.set_turbo(self.config.default_turbo_mode);
        let runtime = tokio::runtime::Handle::current();
        let id = self
            .file_ops
            .queue_operation_on(&runtime, self.history.clone(), operation);
        self.watch_operation(id.clone(), true, cx);
        (self.file_ops.clone(), id)
    }
}

/// Waits for the copy; None when it was stopped.
async fn received(
    operations: &FileOperationManager,
    id: &str,
    copy: OpenedCopy,
    cx: &mut AsyncApp,
) -> Result<Option<OpenedCopy>, String> {
    loop {
        match operations
            .operation_progress(id)
            .map(|progress| progress.status)
        {
            Some(OpStatus::Completed) => break,
            Some(OpStatus::Error(error)) => return Err(error),
            Some(OpStatus::Cancelled) | None => return Ok(None),
            Some(_) => {}
        }
        let tick = cx
            .background_executor()
            .timer(std::time::Duration::from_millis(200));
        futures::future::select(Box::pin(tick), Box::pin(operations.next_change())).await;
    }
    tokio::task::spawn_blocking(move || finish_opening(&copy).map(|()| Some(copy)))
        .await
        .map_err(|error| error.to_string())?
        .map_err(|error| error.to_string())
}
