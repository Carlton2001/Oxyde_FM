use super::{OxydeApp, ToastKind};
use crate::ui::i18n::Message;
use gpui::*;

impl OxydeApp {
    /// Opens the system's format dialog for a drive whose actions offer `format`. The
    /// dialog confirms, unmounts and formats; the surveys then see the volume change.
    pub(crate) fn format_drive(&mut self, path: String, cx: &mut Context<Self>) {
        self.context_menus.clear();
        let volumes = oxyde_lib::platform::platform().volumes();
        let Some(drive) = self
            .places
            .drives
            .iter()
            .find(|drive| drive.path == path && volumes.actions(drive).format)
            .cloned()
        else {
            cx.notify();
            return;
        };
        cx.notify();
        cx.spawn(async move |this, cx| {
            let result = tokio::task::spawn_blocking(move || {
                oxyde_lib::platform::platform().volumes().format(&drive)
            })
            .await;
            let error = match result {
                Ok(Ok(())) => return,
                Ok(Err(error)) => error.to_string(),
                Err(error) => error.to_string(),
            };
            let _ = this.update(cx, |this, cx| {
                this.toast(ToastKind::Error, Message::FormatDriveFailed, error, 0, cx);
            });
        })
        .detach();
    }
}
