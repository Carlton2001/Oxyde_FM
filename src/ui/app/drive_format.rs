use super::{OxydeApp, ToastKind};
use crate::ui::i18n::Message;
use gpui::*;
use oxyde_lib::models::DriveInfo;

impl OxydeApp {
    /// Opens the system's format dialog for a mounted drive whose actions offer `format`.
    pub(crate) fn format_drive(&mut self, path: String, cx: &mut Context<Self>) {
        let volumes = oxyde_lib::platform::platform().volumes();
        let drive = self
            .places
            .drives
            .iter()
            .find(|drive| drive.path == path && volumes.actions(drive).format)
            .cloned();
        self.start_format(drive, cx);
    }

    /// Opens the system's format dialog for an unmounted volume of the sidebar.
    pub(crate) fn format_unmounted_volume(&mut self, id: String, cx: &mut Context<Self>) {
        let volumes = oxyde_lib::platform::platform().volumes();
        let drive = self
            .places
            .unmounted_volumes
            .iter()
            .find(|volume| volume.id == id)
            .map(oxyde_lib::platform::UnmountedVolume::as_drive)
            .filter(|drive| volumes.actions(drive).format);
        self.start_format(drive, cx);
    }

    /// The dialog confirms, unmounts and formats; the surveys then see the volume change.
    fn start_format(&mut self, drive: Option<DriveInfo>, cx: &mut Context<Self>) {
        self.context_menus.clear();
        cx.notify();
        let Some(drive) = drive else {
            return;
        };
        let window = self.current_main_window();
        cx.spawn(async move |this, cx| {
            let owner = window
                .and_then(|window| window.update(cx, |_, window, _| native_owner(window)).ok())
                .flatten();
            let result = tokio::task::spawn_blocking(move || {
                oxyde_lib::platform::platform()
                    .volumes()
                    .format(&drive, owner)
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

/// The window the system's dialog sits over, where the system parents it (Windows).
fn native_owner(window: &Window) -> Option<u64> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(handle.hwnd.get() as u64),
        _ => None,
    }
}
