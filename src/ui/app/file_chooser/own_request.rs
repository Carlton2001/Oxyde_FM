//! Oxyde's own requests: a folder chosen for one of its actions, as Extract To asks,
//! or a file, as the application chosen for Space. The window asking stays open until
//! the chooser answers: Windows would destroy the chooser with it, its owner, and the
//! action waiting for the answer would never hear of it.

use super::OxydeApp;
use futures::channel::oneshot;
use gpui::*;
use oxyde_lib::platform::{
    FileChooserParent, FileChooserPurpose, FileChooserRequest, FileTypeFilter,
};
use std::path::PathBuf;

/// Brings `chooser` forward; true when there is one.
fn bring_forward(chooser: Option<AnyWindowHandle>, cx: &mut App) -> bool {
    chooser.is_some_and(|chooser| {
        chooser
            .update(cx, |_, window, _| window.activate_window())
            .is_ok()
    })
}

/// Whether `window` stays open for the file chooser it asked Oxyde for, which then
/// comes forward.
pub(crate) fn keeps_open_for_chooser(
    app: &WeakEntity<OxydeApp>,
    window: WindowId,
    cx: &mut App,
) -> bool {
    let chooser = app
        .upgrade()
        .and_then(|app| app.read(cx).chooser_asked_by(window));
    bring_forward(chooser, cx)
}

/// Whether a file chooser Oxyde asked for itself is open, which then comes forward: the
/// last browsing window stays for it, as the tools that may have asked close with it.
pub(crate) fn keeps_open_for_own_chooser(app: &Entity<OxydeApp>, cx: &mut App) -> bool {
    let chooser = app.read(cx).own_chooser();
    bring_forward(chooser, cx)
}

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
        let choice = Choice {
            title,
            accept_label,
            start,
            directory: true,
            filters: Vec::new(),
            multiple: false,
            purpose: FileChooserPurpose::Open,
        };
        self.choose_one(choice, window, cx, chosen);
    }

    /// Opens the chooser on `start` for one file among `filters`, as
    /// [`Self::choose_folder`] does for a folder.
    pub(crate) fn choose_file(
        &mut self,
        title: String,
        accept_label: String,
        start: PathBuf,
        filters: Vec<FileTypeFilter>,
        window: &Window,
        cx: &mut Context<Self>,
        chosen: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        let choice = Choice {
            title,
            accept_label,
            start,
            directory: false,
            filters,
            multiple: false,
            purpose: FileChooserPurpose::Open,
        };
        self.choose_one(choice, window, cx, chosen);
    }

    /// Opens the chooser on `start` for several files, or several folders.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn choose_entries(
        &mut self,
        title: String,
        accept_label: String,
        start: PathBuf,
        directory: bool,
        window: &Window,
        cx: &mut Context<Self>,
        chosen: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Context<Self>) + 'static,
    ) {
        let choice = Choice {
            title,
            accept_label,
            start,
            directory,
            filters: Vec::new(),
            multiple: true,
            purpose: FileChooserPurpose::Open,
        };
        self.choose(choice, window, cx, chosen);
    }

    /// Opens the chooser on `start` for where to save a file first called `name`, which
    /// asks before one already there is replaced.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn choose_destination(
        &mut self,
        title: String,
        accept_label: String,
        start: PathBuf,
        name: String,
        window: &Window,
        cx: &mut Context<Self>,
        chosen: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        let choice = Choice {
            title,
            accept_label,
            start,
            directory: false,
            filters: Vec::new(),
            multiple: false,
            purpose: FileChooserPurpose::Save { name },
        };
        self.choose_one(choice, window, cx, chosen);
    }

    fn choose_one(
        &mut self,
        choice: Choice,
        window: &Window,
        cx: &mut Context<Self>,
        chosen: impl FnOnce(&mut Self, PathBuf, &mut Context<Self>) + 'static,
    ) {
        self.choose(choice, window, cx, |this, paths, cx| {
            if let Some(path) = paths.into_iter().next() {
                chosen(this, path, cx);
            }
        });
    }

    fn choose(
        &mut self,
        choice: Choice,
        window: &Window,
        cx: &mut Context<Self>,
        chosen: impl FnOnce(&mut Self, Vec<PathBuf>, &mut Context<Self>) + 'static,
    ) {
        let (answer, answered) = oneshot::channel();
        // Never withdrawn: the sender lives until the answer, as a dropped one would
        // leave the window unopened.
        let (withdraw, withdrawn) = oneshot::channel::<()>();
        let current_filter = (!choice.filters.is_empty()).then_some(0);
        let request = FileChooserRequest {
            purpose: choice.purpose,
            title: choice.title,
            accept_label: Some(choice.accept_label),
            multiple: choice.multiple,
            directory: choice.directory,
            filters: choice.filters,
            current_filter,
            current_folder: Some(choice.start),
            default_extension: None,
            choices: Vec::new(),
            extras: Default::default(),
            parent: main_window(window),
            answer,
            withdrawn,
            shown: None,
        };
        self.open_chooser_window(request, Some(window.window_handle().window_id()), cx);
        cx.spawn(async move |this, cx| {
            let answer = answered.await;
            drop(withdraw);
            let Some(answer) = answer.ok().flatten() else {
                return;
            };
            let _ = this.update(cx, |this, cx| chosen(this, answer.paths, cx));
        })
        .detach();
    }
}

/// What Oxyde asks its chooser for.
struct Choice {
    title: String,
    accept_label: String,
    start: PathBuf,
    directory: bool,
    filters: Vec<FileTypeFilter>,
    multiple: bool,
    purpose: FileChooserPurpose,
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
