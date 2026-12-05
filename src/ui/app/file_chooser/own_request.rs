//! Oxyde's own requests: a folder chosen for one of its actions, as Extract To asks.

use super::OxydeApp;
use futures::channel::oneshot;
use gpui::*;
use oxyde_lib::platform::{FileChooserParent, FileChooserPurpose, FileChooserRequest};
use std::path::PathBuf;

impl OxydeApp {
    /// Opens the chooser on `start` for one folder, above the main window. `chosen`
    /// runs with it once accepted; a cancel does nothing.
    pub(crate) fn choose_folder(
        &mut self,
        title: String,
        accept_label: String,
        start: PathBuf,
        window: &Window,
        cx: &mut Context<Self>,
        chosen: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        let (answer, answered) = oneshot::channel();
        // Never withdrawn: the sender lives until the answer, as a dropped one would
        // leave the window unopened.
        let (withdraw, withdrawn) = oneshot::channel::<()>();
        let request = FileChooserRequest {
            purpose: FileChooserPurpose::Open,
            title,
            accept_label: Some(accept_label),
            multiple: false,
            directory: true,
            filters: Vec::new(),
            current_filter: None,
            current_folder: Some(start),
            default_extension: None,
            choices: Vec::new(),
            extras: Default::default(),
            parent: main_window(window),
            answer,
            withdrawn,
            shown: None,
        };
        self.open_chooser_window(request, true, cx);
        cx.spawn(async move |this, cx| {
            let answer = answered.await;
            drop(withdraw);
            let Some(folder) = answer
                .ok()
                .flatten()
                .and_then(|answer| answer.paths.into_iter().next())
            else {
                return;
            };
            let _ = this.update(cx, |this, cx| chosen(this, folder, cx));
        })
        .detach();
    }
}

/// The main window, which owns the chooser on Windows.
#[cfg(target_os = "windows")]
fn main_window(window: &Window) -> Option<FileChooserParent> {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle};
    match HasWindowHandle::window_handle(window).ok()?.as_raw() {
        RawWindowHandle::Win32(handle) => Some(FileChooserParent::Windows(handle.hwnd.get())),
        _ => None,
    }
}

/// Linux parents the chooser at its creation instead.
#[cfg(not(target_os = "windows"))]
fn main_window(_window: &Window) -> Option<FileChooserParent> {
    None
}
