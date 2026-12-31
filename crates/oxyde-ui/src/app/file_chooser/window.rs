//! A file chooser's window: a main window in chooser mode. It shows one tab, without a
//! tab strip, on the folder the application suggests, else where it last chose, its
//! default folder, the last one or home; the sidebar beside it and the form
//! (`ChooserForm`) below. The main window's list, menus and keys work there, but a file
//! opened is chosen, Enter and Escape answer, and Tab goes on to the form. The window
//! saves nothing with the session and takes no tab from elsewhere.
use super::options::Options;
use super::{default_title, ChooserForm, ICON};
use crate::app::main_windows::WindowFields;
use crate::app::OxydeApp;
use crate::components::dropdown::{DropdownItem, IconName};
use crate::platform::{
    FileChooserExtras, FileChooserParent, FileChooserPurpose, FileChooserRequest,
};
use crate::workspace::admission::Admission;
use crate::workspace::sidebar::ChooserPlaces;
use crate::workspace::{SortColumn, SortDirection, TabState, ViewMode, WorkspaceState};
use gpui::*;
use oxyde_platform_api::models::QuickAccessItem;
use std::sync::Arc;

/// What a file chooser's window holds beside its workspace (`WindowFields::chooser`).
pub(crate) struct ChooserMode {
    pub(super) form: Entity<ChooserForm>,
    title: SharedString,
    /// The folder the user was last seen in: another one means they looked around.
    seen_folder: Option<String>,
    /// The listing and the selection last seen, by address and stamp.
    listed: usize,
    selection: u64,
    /// Several entries may be chosen.
    multiple: bool,
    /// The application asks for hidden files, whatever the main windows show.
    show_hidden: bool,
    /// The file selected alone whose name the form took last, when saving one file.
    named: Option<String>,
    /// The window of Oxyde whose action asked for this chooser, which stays open until
    /// it answers (`OxydeApp::chooser_asked_by`); None for another application.
    asked_by: Option<WindowId>,
}

impl ChooserMode {
    pub(crate) fn form(&self) -> Entity<ChooserForm> {
        self.form.clone()
    }

    pub(crate) fn asked_by(&self) -> Option<WindowId> {
        self.asked_by
    }
}

/// The narrowest window that keeps the sidebar, its edge and the pane's columns, at the
/// baseline scale.
const MIN_WIDTH: f32 = 851.0;
const MIN_HEIGHT: f32 = 420.0;

/// The folder the window opens on: the application's, else where it last chose, its
/// default, the last one, home. One that cannot be listed falls back home, as a tab
/// restored from the session does.
fn initial_folder(request: &FileChooserRequest, options: &Options) -> String {
    [
        request
            .current_folder
            .as_ref()
            .map(|folder| oxyde_core::utils::path_text::encode(folder)),
        request
            .extras
            .client
            .as_deref()
            .and_then(|client| options.client_folder(client)),
        request
            .extras
            .default_folder
            .as_ref()
            .map(|folder| oxyde_core::utils::path_text::encode(folder)),
        options.folder.clone(),
        dirs::home_dir().map(|home| home.to_string_lossy().into_owned()),
    ]
    .into_iter()
    .flatten()
    .next()
    .unwrap_or_else(|| {
        if cfg!(target_os = "windows") {
            r"C:\".into()
        } else {
            "/".into()
        }
    })
}

/// The places the sidebar shows as the application asks: its own folders, named by
/// their folder, before the home folder or after the pinned ones, and the user's pinned
/// places unless it hides them.
fn chooser_places(extras: &FileChooserExtras) -> ChooserPlaces {
    let added = |first: bool| {
        extras
            .places
            .iter()
            .filter(|place| place.first == first)
            .map(|place| QuickAccessItem {
                name: place
                    .path
                    .file_name()
                    .map(|name| name.to_string_lossy().into_owned())
                    .unwrap_or_else(|| place.path.to_string_lossy().into_owned()),
                path: place.path.to_string_lossy().into_owned(),
            })
            .collect()
    };
    ChooserPlaces {
        hide_pinned: extras.hide_pinned,
        first: added(true),
        last: added(false),
    }
}

/// Takes the items labeled `denied` out of a menu, and the separators that would then
/// open it, close it or follow another; a menu without them stays as it is.
fn without_labels(items: &mut Vec<DropdownItem>, denied: &[impl AsRef<str>]) {
    let denied_item = |item: &DropdownItem| denied.iter().any(|label| item.label == label.as_ref());
    if !items.iter().any(denied_item) {
        return;
    }
    items.retain(|item| !denied_item(item));
    let separator = |item: &DropdownItem| matches!(item.icon, Some(IconName::Separator));
    let mut previous_separator = true;
    items.retain(|item| {
        let keep = !(separator(item) && previous_separator);
        previous_separator = separator(item);
        keep
    });
    if items.last().is_some_and(separator) {
        items.pop();
    }
}

/// The application's window, as GPUI parents a window to another process's.
fn foreign_window(parent: FileChooserParent) -> Option<ForeignWindow> {
    match parent {
        FileChooserParent::X11(id) => Some(ForeignWindow::X11(id)),
        FileChooserParent::Wayland(handle) => Some(ForeignWindow::Wayland(handle)),
        #[cfg(target_os = "windows")]
        FileChooserParent::Windows(_) => None,
    }
}

/// On Windows the application's window owns the chooser once it exists: it stays
/// above it, as the system's dialog does, and shares its taskbar button.
#[cfg(target_os = "windows")]
fn own_by(parent: Option<FileChooserParent>, window: &Window) {
    use raw_window_handle::{HasWindowHandle, RawWindowHandle, Win32WindowHandle};
    let owner = match parent {
        Some(FileChooserParent::Windows(owner)) => std::num::NonZeroIsize::new(owner),
        _ => None,
    };
    if let (Some(owner), Ok(handle)) = (owner, HasWindowHandle::window_handle(window)) {
        let owner = RawWindowHandle::Win32(Win32WindowHandle::new(owner));
        if let Err(error) = crate::platform::platform().set_window_owner(handle.as_raw(), owner) {
            log::warn!("Cannot place the file chooser over the application's window: {error}");
        }
    }
    // Opened hidden, the window shows here, owned: above the application's window even
    // without the foreground, which it takes when the application asking lets it.
    window.activate_window();
}

#[cfg(not(target_os = "windows"))]
fn own_by(_parent: Option<FileChooserParent>, _window: &Window) {}

impl OxydeApp {
    /// Opens a window for an application's request, where the last one ended.
    pub(crate) fn open_file_chooser(
        &mut self,
        request: FileChooserRequest,
        cx: &mut Context<Self>,
    ) {
        self.open_chooser_window(request, None, cx);
    }

    /// `asked_by`: the window of Oxyde asking for itself, which the chooser stays above.
    pub(super) fn open_chooser_window(
        &mut self,
        mut request: FileChooserRequest,
        asked_by: Option<WindowId>,
        cx: &mut Context<Self>,
    ) {
        // Started for the chooser, Oxyde has not surveyed its places yet: the sidebar
        // fills as they come.
        self.follow_places(cx);
        let app = cx.entity();
        let options = Options::from_value(self.config.file_chooser_options.as_ref());
        let folder = initial_folder(&request, &options);
        let sidebar_width = options.sidebar.unwrap_or(self.sidebar_width);
        let rem_size = self.ui_rem_size();
        self.sync_grid_size();
        let foreign_parent = request.parent.clone().and_then(foreign_window);
        let parent = request.parent.clone();
        // Wayland and X11 parent the window at creation; Windows owns it by `parent`.
        #[cfg(target_os = "linux")]
        let kind = if asked_by.is_some() {
            WindowKind::Floating
        } else {
            WindowKind::Normal
        };
        // GPUI draws a new window before open_window returns, and its render reads the
        // app: the window opens once this update of the app has ended.
        cx.defer(move |cx| {
            // Withdrawn, or given to the system's file chooser while Oxyde was busy.
            if !matches!(request.withdrawn.try_recv(), Ok(None)) {
                log::info!("file chooser request given up before its window opened");
                return;
            }
            let shown = request.shown.take();
            let title: SharedString = Some(request.title.clone())
                .filter(|title| !title.is_empty())
                .map(SharedString::from)
                .unwrap_or_else(|| {
                    crate::i18n::I18nContext::i18n(cx)
                        .text(default_title(&request.purpose, request.directory))
                });
            let logical = crate::scale::logical;
            let default = Bounds::new(
                point(px(200.0), px(160.0)),
                size(px(logical(1040.0)), px(logical(640.0))),
            );
            let opened = cx.open_window(
                WindowOptions {
                    app_id: Some(crate::APP_ID.into()),
                    window_decorations: crate::window_decorations(),
                    window_bounds: Some(crate::app::tool_geometry::restore(ICON, default, cx)),
                    window_min_size: Some(size(px(logical(MIN_WIDTH)), px(logical(MIN_HEIGHT)))),
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(title.clone()),
                        ..Default::default()
                    }),
                    // Over the application's window and modal to it, where the desktop places
                    // it; the saved position only serves an independent window.
                    foreign_parent,
                    #[cfg(target_os = "linux")]
                    kind,
                    // On Windows it shows once owned (`own_by`): shown before, it would
                    // stay under the application's window without the foreground.
                    show: !cfg!(target_os = "windows"),
                    ..Default::default()
                },
                move |window, cx| {
                    window.set_rem_size(px(rem_size as f32));
                    crate::components::tool_window::install_icon(ICON, window);
                    own_by(parent, window);
                    let saving = matches!(request.purpose, FileChooserPurpose::Save { .. });
                    let multiple = request.multiple;
                    let show_hidden = request.extras.show_hidden;
                    let places = chooser_places(&request.extras);
                    let admission = Admission {
                        folders_only: request.directory,
                        types: request
                            .current_filter
                            .and_then(|position| request.filters.get(position))
                            .cloned(),
                        content_types: Default::default(),
                    };
                    let mut tab = TabState::new(crate::workspace::new_tab_id(), folder);
                    tab.restored = true;
                    tab.view_mode = options.view;
                    tab.gallery = options.gallery;
                    tab.sort_column = options.sort;
                    tab.sort_direction = options.direction;
                    tab.admission = Some(Arc::new(admission.clone()));
                    let mut state = WorkspaceState::with_tab(tab);
                    state.chooser_places = Some(Arc::new(places));
                    let mut fields = WindowFields::new(state, sidebar_width, false, None, cx);
                    let entries = fields.focus_handle.clone();
                    let form = cx.new(|cx| {
                        ChooserForm::new(
                            app.downgrade(),
                            request,
                            admission,
                            options,
                            entries.clone(),
                            window,
                            cx,
                        )
                    });
                    fields.chooser = Some(Box::new(ChooserMode {
                        form: form.clone(),
                        title,
                        seen_folder: None,
                        listed: 0,
                        selection: 0,
                        multiple,
                        show_hidden,
                        named: None,
                        asked_by,
                    }));
                    app.update(cx, |this, cx| {
                        this.observe_main_window(window, Some(fields), true, cx)
                    });
                    // Closed by the desktop rather than its buttons: the user cancels.
                    let closing = form.downgrade();
                    window.on_window_should_close(cx, move |window, cx| {
                        closing
                            .update(cx, |form, cx| form.dismissed(window, cx))
                            .unwrap_or(true)
                    });
                    #[cfg(target_os = "windows")]
                    let drag_owner = app.clone();
                    window.on_next_frame(move |window, cx| {
                        #[cfg(target_os = "windows")]
                        OxydeApp::install_file_drag(&drag_owner, window, cx);
                        // Saving, the name has the keyboard.
                        if !saving {
                            window.focus(&entries, cx);
                        }
                    });
                    app.clone()
                },
            );
            match opened {
                Ok(_) => {
                    if let Some(shown) = shown {
                        let _ = shown.send(());
                    }
                }
                // The request drops with the window: the system's file chooser answers.
                Err(error) => log::error!("Cannot open the file chooser: {error}"),
            }
        });
    }

    /// Takes out of the menus open in a file chooser what opens tabs, which it does not
    /// show, selecting several entries where one is chosen, and the separators left
    /// around them; run before the menus render.
    pub(crate) fn prune_chooser_menus(&mut self, cx: &App) {
        use crate::i18n::{I18nContext, Message};
        let Some(chooser) = self.chooser.as_ref() else {
            return;
        };
        if self.context_menus.is_empty() {
            return;
        }
        let i18n = cx.i18n();
        let single = (!chooser.multiple)
            .then_some([Message::SelectAll, Message::InvertSelection])
            .into_iter()
            .flatten();
        let denied: Vec<_> = [
            Message::OpenNewTab,
            Message::NewTab,
            Message::DuplicateTab,
            Message::MoveTabToNewWindow,
            Message::CloseTab,
            Message::ReopenClosedTab,
        ]
        .into_iter()
        .chain(single)
        .map(|message| i18n.text(message))
        .collect();
        for menu in &mut self.context_menus {
            let crate::app::ContextMenuContent::Items(items) = &mut menu.content else {
                continue;
            };
            without_labels(items, &denied);
        }
    }

    /// Whether the current window lists hidden files: as set, or because the file
    /// chooser shown asks for them.
    pub(crate) fn lists_hidden(&self) -> bool {
        self.show_hidden
            || self
                .chooser
                .as_ref()
                .is_some_and(|chooser| chooser.show_hidden)
    }

    /// The form of the current window, when it is a file chooser's.
    pub(crate) fn chooser_form(&self) -> Option<Entity<ChooserForm>> {
        self.chooser.as_ref().map(|chooser| chooser.form.clone())
    }

    /// Runs `apply` on the current window's form once this update has ended, in its
    /// window.
    fn defer_form(
        &self,
        cx: &mut Context<Self>,
        apply: impl FnOnce(&mut ChooserForm, &mut Window, &mut Context<ChooserForm>) + 'static,
    ) {
        let Some(form) = self.chooser_form() else {
            return;
        };
        cx.defer(move |cx| {
            let handle = form.read(cx).window_handle;
            let _ = handle.update(cx, |_, window, cx| {
                form.update(cx, |form, cx| apply(form, window, cx))
            });
        });
    }

    /// The header in place of the title bar: the application's title, and the close
    /// button, which cancels.
    pub(crate) fn render_chooser_header(
        &self,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let chooser = self.chooser.as_ref()?;
        let form = chooser.form.downgrade();
        Some(
            crate::components::tool_window::header(
                ICON,
                chooser.title.clone(),
                window,
                true,
                cx,
                move |window, cx| {
                    let _ = form.update(cx, |form, cx| form.finish(None, window, cx));
                },
            )
            .into_any_element(),
        )
    }

    /// What the form follows of its window at each frame: the user moving to another
    /// folder, a new listing, whose files' MIME types a filter may need, and the
    /// selection, held to one entry unless the application takes several, whose file
    /// selected alone gives a save its name, as in GTK.
    pub(crate) fn follow_chooser(&mut self, cx: &mut Context<Self>) {
        let Some(chooser) = self.chooser.as_mut() else {
            return;
        };
        let pane_id = self.state.active_pane_id.clone();
        let Some(pane) = self.state.find_pane_mut(&pane_id) else {
            return;
        };
        let tab = pane.active_tab_mut();
        let moved = chooser
            .seen_folder
            .as_ref()
            .is_some_and(|seen| *seen != tab.path);
        if moved || chooser.seen_folder.is_none() {
            chooser.seen_folder = Some(tab.path.clone());
        }
        let listed = (Arc::as_ptr(&tab.files) as usize != chooser.listed).then(|| {
            chooser.listed = Arc::as_ptr(&tab.files) as usize;
            tab.files.clone()
        });
        let mut named = None;
        if tab.selected_paths.stamp() != chooser.selection {
            if !chooser.multiple && tab.selected_paths.len() > 1 {
                let kept = tab
                    .keyboard_cursor
                    .clone()
                    .filter(|path| tab.selected_paths.contains(path))
                    .or_else(|| tab.selected_paths.iter().next().cloned());
                tab.selected_paths = kept.into_iter().collect();
            }
            chooser.selection = tab.selected_paths.stamp();
            let file = match tab.selected_paths.len() {
                1 => tab.selected_paths.iter().next().filter(|path| {
                    tab.files
                        .iter()
                        .any(|entry| &entry.path == *path && !entry.is_dir)
                }),
                _ => None,
            };
            if let Some(path) = file.filter(|path| chooser.named.as_ref() != Some(*path)) {
                chooser.named = Some(path.clone());
                named = Some(path.clone());
            }
        }
        if moved || named.is_some() || listed.is_some() {
            self.defer_form(cx, move |form, _, cx| {
                if moved {
                    form.note_interaction(cx);
                }
                if let Some(path) = named {
                    form.take_name(&path, cx);
                }
                if let Some(files) = listed {
                    form.listed(files, cx);
                }
            });
        }
    }

    /// Something pressed among the folders and entries: the user looks around, and the
    /// keyboard leaves the form for the entries, unless the press focused a field there.
    pub(crate) fn chooser_pressed(&self, cx: &mut Context<Self>) {
        self.defer_form(cx, |form, window, cx| {
            form.note_interaction(cx);
            form.leave_form(window, cx);
        });
    }

    /// The keys a chooser takes from the entries: Enter opens or chooses, Escape
    /// cancels, Tab goes on to the form, and those of tabs and panes do nothing.
    pub(crate) fn chooser_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.chooser.is_none() || !self.file_keyboard_enabled(window) {
            return false;
        }
        let key = &event.keystroke;
        let m = key.modifiers;
        if m.platform || m.function {
            return false;
        }
        let handled = match (key.key.as_str(), m.control, m.alt, m.shift) {
            ("enter", false, false, false) => {
                self.defer_form(cx, |form, window, cx| form.activate(window, cx));
                true
            }
            // Escape ends a quick search before the chooser.
            ("escape", false, false, false)
                if self.context_menus.is_empty()
                    && self.pinned_rail_open.is_none()
                    && !self.shows_quick_search() =>
            {
                // Held, it already answered the question about replacing a file.
                if !event.is_held {
                    self.defer_form(cx, |form, window, cx| form.finish(None, window, cx));
                }
                true
            }
            ("tab", false, false, back) => {
                self.defer_form(cx, move |form, window, cx| {
                    form.focus_from_entries(back, window, cx)
                });
                true
            }
            // No tab, pane, window, settings, shortcuts or Viewer panel here.
            ("n" | "t" | "w" | ",", true, false, false)
            | ("f1" | "f3", false, false, false)
            | ("enter", true, false, false)
            | ("enter", false, false, true)
            | ("t", true, false, true)
            | ("pageup" | "pagedown", true, false, true)
            | ("tab" | "pageup" | "pagedown", true, false, _)
            | ("v", false, true, false) => true,
            _ => false,
        };
        self.defer_form(cx, |form, _, cx| form.note_interaction(cx));
        handled
    }

    /// An entry opened in a chooser that its window does not enter: a file, an archive
    /// or a disk image is chosen. False outside a chooser or for a folder.
    pub(crate) fn chooser_opens(
        &mut self,
        path: &str,
        is_dir: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.chooser.is_none() || is_dir {
            return false;
        }
        let path = path.to_owned();
        self.defer_form(cx, move |form, window, cx| form.open_file(path, window, cx));
        true
    }

    /// A path typed in a chooser's navigation bar, which the form resolves; true when it
    /// takes it. The address of a server or share opens as anywhere, and the folder
    /// shown again changes nothing.
    pub(crate) fn chooser_typed(
        &mut self,
        typed: &str,
        shown: &str,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.chooser.is_none()
            || typed.is_empty()
            || super::network::is_network_location(typed)
            || crate::paths::paths_match(typed, shown)
        {
            return false;
        }
        // Checked once: Enter again waits for the answer.
        self.breadcrumb_validation_task = Some(Task::ready(()));
        let typed = typed.to_owned();
        self.defer_form(cx, move |form, window, cx| {
            form.submit_typed(typed, window, cx)
        });
        true
    }

    /// The form's answer to a typed path: the bar closes, or refuses it.
    pub(super) fn end_chooser_typing(
        &mut self,
        window: WindowId,
        accepted: bool,
        cx: &mut Context<Self>,
    ) {
        let previous = self.current_window;
        if self.enter_window(window) {
            self.breadcrumb_validation_task = None;
            if accepted {
                self.cancel_breadcrumb_edit(cx);
            } else {
                self.reject_breadcrumb_text(cx);
            }
        }
        self.return_to_window(previous);
    }

    /// The folder, view (and whether its grid is a gallery), sort and sidebar width of the chooser's window `window`.
    pub(super) fn chooser_layout(
        &self,
        window: WindowId,
    ) -> Option<(String, (ViewMode, bool), SortColumn, SortDirection, f32)> {
        let state = self.window_state(window)?;
        let tab = state.find_pane(&state.active_pane_id)?.active_tab();
        Some((
            tab.path.clone(),
            (tab.view_mode, tab.gallery),
            tab.sort_column,
            tab.sort_direction,
            self.window_sidebar_width(window)?,
        ))
    }

    /// What the chooser's window `window` lets its list show, applied off the UI thread.
    pub(super) fn set_chooser_admission(
        &mut self,
        window: WindowId,
        admission: Arc<Admission>,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = self.window_state(window).and_then(|state| {
            state
                .find_pane(&state.active_pane_id)
                .map(|pane| pane.active_tab().id.clone())
        }) else {
            return;
        };
        let previous = self.current_window;
        if let Some(tab) = self.tab_mut(&id) {
            tab.admission = Some(admission);
            self.prepare_current_tab(id, cx);
        }
        self.return_to_window(previous);
    }
}

#[cfg(test)]
#[path = "tests/window.rs"]
mod tests;
