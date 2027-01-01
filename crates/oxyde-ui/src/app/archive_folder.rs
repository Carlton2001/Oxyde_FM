//! A folder created inside an archive rebuilds the whole archive: it runs as an operation,
//! shown with its progress and Cancel like a copy, then the folder is renamed in place.
use super::{OxydeApp, ToastKind};
use crate::i18n::{FluentArgs, I18nContext, Message};
use gpui::*;

/// Stands for the number in the numbered name, replaced for each attempt.
const NUMBER: &str = "\u{E000}";

impl OxydeApp {
    /// Creates a folder in `folder`, a folder of an archive shown by tab `tab_id`.
    pub(super) fn queue_archive_folder(
        &mut self,
        tab_id: String,
        folder: String,
        cx: &mut Context<Self>,
    ) {
        let i18n = cx.i18n();
        let first = i18n.text(Message::NewFolderName).to_string();
        let mut args = FluentArgs::new();
        args.set("number", NUMBER);
        let numbered = i18n
            .text_with_args(Message::NewFolderNumbered, &args)
            .replace(['\u{2068}', '\u{2069}'], "");
        let parent = oxyde_core::utils::path_text::decode(&folder);
        let mut operation = oxyde_fs::systems::file_ops::FileOperation::new_archive_folder(
            parent.clone(),
            move |index| {
                if index == 0 {
                    first.clone()
                } else {
                    numbered.replace(NUMBER, &index.to_string())
                }
            },
        );
        operation.compression_quality = self.archive_quality_for_path(&parent);
        operation.archive_qualities = self.archive_qualities();
        operation.set_turbo(self.config.default_turbo_mode);
        // As `queue_archive_operation`: the runtime is reached from a spawned task.
        cx.spawn(async move |this, cx| {
            let runtime = tokio::runtime::Handle::current();
            let _ = this.update(cx, |this, cx| {
                let id =
                    this.file_ops
                        .queue_operation_on(&runtime, this.history.clone(), operation);
                this.archive_folders.insert(id.clone(), (tab_id, folder));
                this.watch_file_operation(id, cx);
            });
        })
        .detach();
    }

    /// Starts renaming the folder operation `op_id` created.
    pub(super) fn archive_folder_created(&mut self, op_id: &str, cx: &mut Context<Self>) {
        let Some((tab_id, _)) = self.archive_folders.remove(op_id) else {
            return;
        };
        if let Some(created) = self
            .file_ops
            .operation_detail(op_id)
            .and_then(|detail| detail.destination)
        {
            self.queue_created_item_rename(
                tab_id,
                oxyde_core::utils::path_text::encode(&created),
                true,
                cx,
            );
        }
    }

    /// Reports the failure of the folder operation `op_id` as the creation of a folder:
    /// a missing password is asked, then the folder created again. False for other operations.
    pub(super) fn archive_folder_failed(
        &mut self,
        op_id: &str,
        error: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some((tab_id, folder)) = self.archive_folders.remove(op_id) else {
            return false;
        };
        if self.archive_recovery_notice(error, cx) {
            return true;
        }
        let archive = super::archive_password::archive_of(&folder);
        if !self.ask_archive_password(
            &archive,
            error,
            move |this, cx| this.queue_archive_folder(tab_id, folder, cx),
            cx,
        ) {
            self.toast(
                ToastKind::Error,
                Message::ToastFailed,
                error.to_string(),
                0,
                cx,
            );
        }
        true
    }

    /// Forgets the folder operation `op_id`, cancelled.
    pub(super) fn archive_folder_cancelled(&mut self, op_id: &str) {
        self.archive_folders.remove(op_id);
    }
}
