//! The window an application gets, through the desktop portal or a Windows dialog, to
//! choose files or folders to open, or where to save. It is a main window in chooser
//! mode (`window.rs`): the sidebar and one pane without tabs, with the main window's
//! file list, menus, clipboard, renaming and drags, and below them this form, which
//! holds what the application asks (the name to save under, its type filters and
//! choices) and the buttons. It answers the application once: with what was chosen,
//! the type filter shown and the answers to its choices, or nothing when the user
//! cancels. Oxyde asks it for itself too (`own_request.rs`).
mod additions;
mod browse;
mod choices;
mod content_types;
mod footer;
mod menus;
mod network;
mod options;
mod overwrite;
mod own_request;
mod save;
mod scroll;
mod setting;
mod types;
mod window;

pub(crate) use own_request::{keeps_open_for_chooser, keeps_open_for_own_chooser};
pub(crate) use window::ChooserMode;

use super::OxydeApp;
use crate::platform::{
    FileChooserAnswer, FileChooserExtras, FileChooserParent, FileChooserPurpose,
    FileChooserRequest, FileTypeFilter,
};
use crate::workspace::admission::Admission;
use futures::channel::oneshot;
use gpui::*;
use oxyde_platform_api::models::FileEntry;
use std::collections::HashMap;
use std::path::PathBuf;

const ICON: &str = "icons/folder-open.svg";

/// The form below a chooser's entries, and the request it answers.
pub struct ChooserForm {
    owner: WeakEntity<OxydeApp>,
    answer: Option<oneshot::Sender<Option<FileChooserAnswer>>>,
    /// The application's label for the button that accepts.
    accept_label: Option<SharedString>,
    /// Opening, saving one file or saving several.
    purpose: FileChooserPurpose,
    /// Folders are chosen instead of files.
    directory: bool,
    /// The application's type filters and the one shown.
    filters: Vec<FileTypeFilter>,
    type_filter: Option<usize>,
    /// The extension a name saved without one takes, when the application leaves it
    /// to the dialog.
    default_extension: Option<String>,
    /// The application's questions beside the files, as answered so far.
    choices: Vec<choices::Choice>,
    /// The footer's menu that is open.
    menu: Option<menus::FooterMenu>,
    menu_scroll: UniformListScrollHandle,
    /// Width of each menu's button, the narrowest its list may be.
    menu_trigger_widths: std::rc::Rc<std::cell::RefCell<HashMap<SharedString, Pixels>>>,
    /// The name to save under, when saving one file.
    name: save::Name,
    /// The prompt asking before files are replaced, and what its Replace answers.
    overwrite: Option<(WindowHandle<overwrite::OverwritePrompt>, Vec<PathBuf>)>,
    /// What the request lets the list show, the window's tab holding it.
    admission: Admission,
    /// MIME types already read, for filters that name them, and the batches being read.
    type_cache: content_types::TypeCache,
    typing: Option<Task<()>>,
    options: options::Options,
    footer: footer::Footer,
    /// What only some applications ask (`additions.rs`), the text fields they add, the
    /// way to accept chosen in the button's menu, and whether the user did anything yet.
    extras: FileChooserExtras,
    fields: Vec<additions::Field>,
    accept_item: Option<String>,
    interacted: bool,
    /// The chooser's window, and the keyboard stop of its entries.
    window_handle: AnyWindowHandle,
    entries: FocusHandle,
    /// The application's window, which takes the foreground back on the answer.
    parent: Option<FileChooserParent>,
    /// The form's scrollbar or a menu's thumb being dragged.
    scroll_drag: Option<scroll::ScrollDrag>,
    scrollbar_origins: HashMap<String, Point<f32>>,
    grab_offset: f32,
    _withdrawal: Task<()>,
}

impl crate::components::scrollbar::ScrollbarState for ChooserForm {
    fn scrollbar_origins(&mut self) -> &mut HashMap<String, Point<f32>> {
        &mut self.scrollbar_origins
    }
    fn set_grab_offset(&mut self, offset: f32) {
        self.grab_offset = offset;
    }
}

/// The window's title when the application gives none.
fn default_title(purpose: &FileChooserPurpose, directory: bool) -> crate::i18n::Message {
    use crate::i18n::Message;
    match purpose {
        FileChooserPurpose::Save { .. } => Message::FileChooserSaveTitle,
        FileChooserPurpose::SaveFiles { .. } => Message::FileChooserSaveFilesTitle,
        FileChooserPurpose::Open if directory => Message::FileChooserFolderTitle,
        FileChooserPurpose::Open => Message::FileChooserTitle,
    }
}

/// What the form reads of its window: the folder open and the entries selected, in
/// the list's order.
#[derive(Default)]
struct Browsed {
    folder: String,
    selected: Vec<FileEntry>,
}

impl ChooserForm {
    fn new(
        owner: WeakEntity<OxydeApp>,
        request: FileChooserRequest,
        admission: Admission,
        options: options::Options,
        entries: FocusHandle,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let FileChooserRequest {
            purpose,
            title: _,
            accept_label,
            multiple: _,
            directory,
            filters,
            current_filter,
            current_folder: _,
            default_extension,
            choices,
            extras,
            parent,
            answer,
            withdrawn,
            shown: _,
        } = request;
        // The application withdrew its request: the window goes, unanswered.
        let withdrawal = cx.spawn_in(window, async move |this, cx| {
            if withdrawn.await.is_ok() {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.close_overwrite(cx);
                    this.remember(cx);
                    this.close_window(window, cx);
                });
            }
        });
        let proposed = match &purpose {
            FileChooserPurpose::Save { name } => Some(name.clone()),
            _ => None,
        };
        let mut this = Self {
            owner,
            answer: Some(answer),
            accept_label: accept_label
                .filter(|label| !label.is_empty())
                .map(SharedString::from),
            purpose,
            directory,
            admission,
            type_cache: Default::default(),
            typing: None,
            filters,
            type_filter: current_filter,
            default_extension,
            choices: choices
                .into_iter()
                .map(|choice| choices::Choice::new(choice, cx.focus_handle()))
                .collect(),
            menu: None,
            menu_scroll: UniformListScrollHandle::new(),
            menu_trigger_widths: Default::default(),
            name: Default::default(),
            overwrite: None,
            options,
            footer: footer::Footer::new(cx),
            fields: extras
                .fields
                .iter()
                .map(|field| additions::Field::new(field, window, cx))
                .collect(),
            accept_item: extras.accept_menu.as_ref().map(|menu| menu.initial.clone()),
            interacted: false,
            window_handle: window.window_handle(),
            entries,
            parent,
            extras,
            scroll_drag: None,
            scrollbar_origins: Default::default(),
            grab_offset: 0.0,
            _withdrawal: withdrawal,
        };
        // Saving, the keyboard starts in the name, as other file choosers have it.
        if let Some(name) = proposed {
            this.open_name(name, window, cx);
        }
        this
    }

    /// The folder open in the window and the entries selected there.
    fn browsed(&self, cx: &App) -> Browsed {
        self.browsed_up_to(usize::MAX, cx)
    }

    /// [`Self::browsed`] with the first `most` entries selected.
    fn browsed_up_to(&self, most: usize, cx: &App) -> Browsed {
        let Some(owner) = self.owner.upgrade() else {
            return Browsed::default();
        };
        let app = owner.read(cx);
        let Some(state) = app.window_state(self.window_handle.window_id()) else {
            return Browsed::default();
        };
        let Some(pane) = state.find_pane(&state.active_pane_id) else {
            return Browsed::default();
        };
        let tab = pane.active_tab();
        Browsed {
            folder: tab.path.clone(),
            selected: tab
                .filtered_files()
                .iter()
                .filter(|entry| tab.selected_paths.contains(&entry.path))
                .take(most.min(tab.selected_paths.len()))
                .cloned()
                .collect(),
        }
    }

    /// Opens `folder` in the window, as the navigation bar does.
    fn show_folder(&self, folder: String, cx: &mut App) {
        let window = self.window_handle.window_id();
        let _ = self.owner.update(cx, |app, cx| {
            let previous = app.current_window;
            if app.enter_window(window) {
                let pane = app.state.active_pane_id.clone();
                app.navigate_to(&pane, folder, cx);
            }
            app.return_to_window(previous);
        });
    }

    /// Answers the application, once, with the type filter shown, its choices and fields.
    fn send(&mut self, chosen: Option<Vec<PathBuf>>, cx: &App) {
        let Some(answer) = self.answer.take() else {
            return;
        };
        log::info!("file chooser answered: {chosen:?}");
        let filter = self.type_filter;
        let mut choices = self.choice_answers();
        choices.extend(self.addition_answers(cx));
        let _ = answer.send(chosen.map(|paths| FileChooserAnswer {
            paths,
            filter,
            choices,
        }));
    }

    /// Keeps the view, the sort, the sidebar's width and this folder for the next window.
    fn remember(&mut self, cx: &mut App) {
        let window = self.window_handle.window_id();
        let Some(owner) = self.owner.upgrade() else {
            return;
        };
        let layout = owner.read(cx).chooser_layout(window);
        if let Some((folder, (view, gallery), sort, direction, sidebar)) = layout {
            // A place listed by address would connect again as the next window opens, and
            // the trash or a server's address is no folder to choose in.
            if !network::is_network_location(&folder) && !folder.contains("://") {
                self.options.folder = Some(folder.clone());
            }
            self.options.view = view;
            self.options.gallery = gallery;
            self.options.sort = sort;
            self.options.direction = direction;
            self.options.sidebar = Some(sidebar);
        }
        let options = self.options.to_value();
        owner.update(cx, |owner, cx| {
            if owner.config.file_chooser_options != options {
                owner.config.file_chooser_options = options;
                owner.save_preferences(cx);
            }
        });
    }

    /// Answers and closes, unless the window must stay (`may_close`).
    fn finish(
        &mut self,
        chosen: Option<Vec<PathBuf>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.may_close(cx) {
            return;
        }
        self.close_overwrite(cx);
        // An application naming itself finds the folder it last chose in, as on Windows.
        if let (Some(client), Some(_)) = (self.extras.client.clone(), &chosen) {
            let folder = self.browsed(cx).folder;
            self.options.remember_client(&client, &folder);
        }
        self.send(chosen, cx);
        self.remember(cx);
        self.return_foreground();
        self.close_window(window, cx);
    }

    /// Closed by the desktop rather than its buttons: the user cancels. False when the
    /// window must stay (`may_close`).
    fn dismissed(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !self.may_close(cx) {
            return false;
        }
        self.close_overwrite(cx);
        self.send(None, cx);
        self.remember(cx);
        self.return_foreground();
        self.forget_window(window, cx);
        true
    }

    /// Whether the window may close now, as a browsing window may: a prompt it owns
    /// comes forward instead, and so do a chooser it asked for and Properties applying
    /// permissions, which the system would destroy with their owner half-way.
    fn may_close(&self, cx: &mut App) -> bool {
        let id = self.window_handle.window_id();
        !super::dialog_windows::activate_owned_dialog(id, cx)
            && !keeps_open_for_chooser(&self.owner, id, cx)
            && super::properties::close_properties_windows_of(id, cx)
    }

    /// The window went without Oxyde closing it, destroyed with the window that owned
    /// it: the application gets no answer, as on a cancel.
    pub(crate) fn abandon(&mut self, cx: &mut App) {
        self.close_overwrite(cx);
        self.send(None, cx);
        self.remember(cx);
    }

    /// The window goes, and with it its fields.
    fn close_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.forget_window(window, cx);
        window.remove_window();
    }

    fn forget_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        crate::components::tool_window::close_transients(window, cx);
        let id = self.window_handle.window_id();
        // Withdrawn by the application, it goes whatever it owns.
        let _ = super::properties::close_properties_windows_of(id, cx);
        let _ = self.owner.update(cx, |owner, cx| {
            owner.forget_main_window(id);
            owner.reconcile_watchers(cx);
        });
        // Before the window goes, which would end an Oxyde left without another one.
        if let Some(owner) = self.owner.upgrade() {
            crate::components::operations::keep_operations_shown(&owner, cx);
        }
    }

    /// Before the window hides, which would otherwise leave the foreground to whatever
    /// window Windows picks while the application's own is still disabled.
    fn return_foreground(&self) {
        if let Some(parent) = &self.parent {
            crate::platform::platform().return_foreground(parent);
        }
    }
}
