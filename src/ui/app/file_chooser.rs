//! The window an application gets, through the desktop portal, to choose files or
//! folders to open, or where to save. It browses real folders, and the network up to
//! them (`network.rs`), and answers the application once: with what was chosen, the
//! type filter shown and the answers to its choices, or nothing when the user cancels.
//! Oxyde asks it for itself too (`own_request.rs`).
//! Its pieces are copies of the main window's (navigation bar, columns, grid, status
//! bar, sidebar rows), adapted to choosing; the main window lends it its display
//! choices, shares its places and volumes as they change, and keeps its view, sort,
//! sidebar width and last folder for the next one.
mod additions;
mod arrange;
mod band;
mod browse;
mod choices;
mod content_types;
mod create;
mod crumbs;
mod details;
mod favorites;
mod filter;
mod footer;
mod grid;
mod keys;
mod location;
mod menus;
mod navbar;
mod network;
mod overwrite;
mod own_request;
mod render;
mod save;
mod scroll;
mod selection;
mod setting;
mod sidebar;
mod status;
mod tree;
mod types;

use super::OxydeApp;
use futures::channel::oneshot;
use gpui::*;
use oxyde_lib::models::{DriveInfo, FileEntry};
use oxyde_lib::platform::{
    FileChooserAnswer, FileChooserExtras, FileChooserParent, FileChooserPurpose,
    FileChooserRequest, FileTypeFilter, UnmountedVolume,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

const ICON: &str = "icons/folder-open.svg";
/// One tooltip session for the entries, as the main window's file list has.
const FILES_REGION: crate::ui::components::tooltip::hover::HoverRegion =
    crate::ui::components::tooltip::hover::HoverRegion::Controls("file-chooser-files");

/// A quick access folder the sidebar offers.
#[derive(Clone, PartialEq)]
struct Place {
    /// Empty for the home folder, which the sidebar names.
    label: String,
    path: String,
    home: bool,
    /// Added by the application, named by the folder's own name.
    added: bool,
    /// A favorite found missing at the main window's last check.
    missing: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Listing {
    Loading,
    Ready,
    /// What the main window says of a folder it cannot list.
    Failed(crate::ui::i18n::Message),
}

/// Baseline widths of the metadata columns, measured as the main window measures them.
#[derive(Clone, Copy, Default)]
struct ColumnWidths {
    file_type: f32,
    size: f32,
    date: f32,
    permissions: f32,
}

pub struct FileChooserWindow {
    owner: WeakEntity<OxydeApp>,
    answer: Option<oneshot::Sender<Option<FileChooserAnswer>>>,
    /// The application's title, and its label for the button that accepts.
    title: Option<SharedString>,
    accept_label: Option<SharedString>,
    /// Opening, saving one file or saving several.
    purpose: FileChooserPurpose,
    /// Several entries may be chosen; folders are chosen instead of files.
    multiple: bool,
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
    menu_trigger_widths:
        std::rc::Rc<std::cell::RefCell<std::collections::HashMap<SharedString, Pixels>>>,
    /// The name to save under, when saving one file.
    name: save::Name,
    /// The prompt asking before files are replaced, and what its Replace answers.
    overwrite: Option<(WindowHandle<overwrite::OverwritePrompt>, Vec<PathBuf>)>,
    /// What the request lets the list show.
    admission: arrange::Admission,
    /// MIME types already read, for filters that name them.
    type_cache: content_types::TypeCache,
    folder: String,
    back: Vec<String>,
    forward: Vec<String>,
    entries: Arc<Vec<FileEntry>>,
    /// The entries `column_values` were gathered from.
    measured_entries: std::sync::Weak<Vec<FileEntry>>,
    /// The entries the list shows, filtered and sorted, and how many are folders.
    shown: Arc<Vec<FileEntry>>,
    folders: usize,
    /// Type labels and sizes the metadata columns are measured from.
    column_values: Arc<(HashSet<String>, HashSet<(u64, bool, bool)>)>,
    column_revision: u64,
    column_widths: ColumnWidths,
    measured: Option<(
        u32,
        crate::ui::i18n::Language,
        crate::ui::format::DateFormat,
        u64,
    )>,
    /// Folders holding folders, which their row marks with a chevron.
    subfolders: HashMap<String, bool>,
    /// Set by F5: the next listing opens every subfolder again for its chevron. Other
    /// listings of the same folder open only the folders they do not know yet.
    recheck_subfolders: bool,
    /// Positions in `shown`.
    selection: selection::Selection,
    listing: Listing,
    /// The main sidebar's places, followed while the window is open.
    places: Places,
    /// The favorites unfolded, at first as in the main sidebar.
    favorites_expanded: bool,
    /// The volume being mounted from the sidebar.
    mounting_volume: Option<String>,
    options: arrange::Options,
    /// The sidebar's width at the baseline scale, and whether its edge is dragged.
    sidebar_width: f32,
    resizing_sidebar: bool,
    /// The window's width at the baseline scale, as last laid out.
    window_width: f32,
    show_hidden: bool,
    show_system: bool,
    show_permissions: bool,
    system_icons: bool,
    thumbnails: bool,
    media_previews: bool,
    /// The folder the tooltips were shown for: a new one dismisses them.
    tooltip_folder: String,
    filter: filter::Filter,
    location: location::Location,
    typed: super::type_select::TypeSelect,
    crumbs: crumbs::Crumbs,
    /// The details list; the grid scrolls its own handle.
    list: UniformListScrollHandle,
    grid_scroll: ScrollHandle,
    sidebar_scroll: ScrollHandle,
    sidebar_glide: crate::ui::components::sidebar::glide::Glide,
    tree: tree::Tree,
    /// The pane's width, as last laid out.
    pane_width: std::rc::Rc<std::cell::Cell<f32>>,
    scrollbar_origins: HashMap<String, Point<f32>>,
    grab_offset: f32,
    /// The new folder whose name is edited in place.
    rename: Option<create::Rename>,
    /// The folders to try in turn while the first one shown cannot be listed.
    initial_fallbacks: Vec<String>,
    /// A navigation closed the field that held the focus: the entries take it back.
    refocus: bool,
    /// The selection rectangle being drawn, and the entries' area it is measured in.
    band: Option<band::Band>,
    entries_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    /// The scrollbar being dragged.
    scroll_drag: Option<scroll::ScrollDrag>,
    /// The pointer beside the entries' scrollbar, and where its button to the start was.
    scroll_zone_hover: bool,
    scroll_top_anchor: std::cell::Cell<f32>,
    focus: FocusHandle,
    footer: footer::Footer,
    /// What only some applications ask (`additions.rs`), the text fields they add, the
    /// way to accept chosen in the button's menu, and whether the user did anything yet.
    extras: FileChooserExtras,
    fields: Vec<additions::Field>,
    accept_item: Option<String>,
    interacted: bool,
    /// This window, which a menu's own window reaches it by.
    window_handle: AnyWindowHandle,
    /// The application's window, which takes the foreground back on the answer.
    parent: Option<FileChooserParent>,
    listing_task: Option<Task<()>>,
    arrange_task: Option<Task<()>>,
    /// An arrangement runs in the background: the shown entries and selection are not final.
    arranging: bool,
    subfolder_task: Option<Task<()>>,
    /// Remote locations that list by their URI once connected, as the main window's.
    browsable: HashSet<String>,
    /// The connection the folder open waits for.
    connection: Option<Arc<std::sync::atomic::AtomicBool>>,
    _withdrawal: Task<()>,
    _owner_changes: Option<Subscription>,
}

impl crate::ui::components::scrollbar::ScrollbarState for FileChooserWindow {
    fn scrollbar_origins(&mut self) -> &mut HashMap<String, Point<f32>> {
        &mut self.scrollbar_origins
    }
    fn set_grab_offset(&mut self, offset: f32) {
        self.grab_offset = offset;
    }
}

/// Whether a file chooser waits for the user, which keeps Oxyde running.
pub(crate) fn is_open(cx: &App) -> bool {
    cx.windows()
        .iter()
        .any(|window| window.downcast::<FileChooserWindow>().is_some())
}

/// What the sidebar shows of the main one: its quick access folders a file can be in,
/// then the mounted drives and the volumes still to mount, then the network.
#[derive(Clone, Default, PartialEq)]
struct Places {
    /// The main window's favorites, under their own foldable entry.
    favorites: Vec<Place>,
    folders: Vec<Place>,
    drives: Vec<DriveInfo>,
    volumes: Vec<UnmountedVolume>,
    /// Where the main sidebar shows it, as Nautilus's chooser offers it; the trash holds
    /// nothing to open or save.
    network: Option<Place>,
}

impl Places {
    /// The main window's places, without its favorites and pinned folders when the
    /// application asks so, and with the application's own before or after them.
    fn of(app: &OxydeApp, extras: &FileChooserExtras) -> Self {
        // As in Nautilus, the home folder heads the bookmarks without being one of them.
        // Asked of the system once: this runs at each notification of the main window.
        static HOME: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
        let home = HOME
            .get_or_init(|| dirs::home_dir().map(|home| home.to_string_lossy().into_owned()))
            .clone()
            .map(|path| Place {
                label: String::new(),
                path,
                home: true,
                added: false,
                missing: false,
            });
        let favorites = &app.places.favorites;
        let favorites = favorites
            .items
            .iter()
            .filter(|_| !extras.hide_pinned)
            .map(|item| Place {
                label: item.name.clone(),
                path: item.path.clone(),
                home: false,
                added: false,
                missing: favorites.missing.contains(&item.path),
            });
        let pinned = app
            .places
            .pinned_items
            .iter()
            .filter(|_| !extras.hide_pinned)
            .filter(|item| std::path::Path::new(&item.path).is_absolute())
            .filter(|item| app.show_hidden || !item.name.starts_with('.'))
            .map(|item| Place {
                label: item.name.clone(),
                path: item.path.clone(),
                home: item.name.is_empty(),
                added: false,
                missing: false,
            });
        let added = |first: bool| {
            extras
                .places
                .iter()
                .filter(move |place| place.first == first)
                .map(|place| Place {
                    label: place
                        .path
                        .file_name()
                        .map(|name| name.to_string_lossy().into_owned())
                        .unwrap_or_else(|| place.path.to_string_lossy().into_owned()),
                    path: place.path.to_string_lossy().into_owned(),
                    home: false,
                    added: true,
                    missing: false,
                })
        };
        Self {
            favorites: favorites.collect(),
            folders: added(true)
                .chain(home)
                .chain(pinned)
                .chain(added(false))
                .collect(),
            drives: app
                .places
                .drives
                .iter()
                .filter(|drive| std::path::Path::new(&drive.path).is_absolute())
                .cloned()
                .collect(),
            volumes: app.places.unmounted_volumes.clone(),
            network: (app.show_network() && !extras.hide_pinned).then(|| Place {
                label: String::new(),
                path: network::NEIGHBORHOOD.to_owned(),
                home: false,
                added: false,
                missing: false,
            }),
        }
    }
}

/// What the window takes from the main one when it opens.
struct Lent {
    places: Places,
    favorites_expanded: bool,
    options: arrange::Options,
    sidebar_width: f32,
    show_hidden: bool,
    show_system: bool,
    show_permissions: bool,
    system_icons: bool,
    thumbnails: bool,
    media_previews: bool,
    /// The folders the main sidebar has listed, and whether it follows the path open.
    tree_nodes: HashMap<String, Vec<oxyde_lib::models::SidebarNode>>,
    follow_path: bool,
}

impl OxydeApp {
    /// Opens a window for an application's request, where the last one ended.
    pub(crate) fn open_file_chooser(
        &mut self,
        request: FileChooserRequest,
        cx: &mut Context<Self>,
    ) {
        self.open_chooser_window(request, false, cx);
    }

    /// `own`: Oxyde asks for itself, and the window stays above its main one.
    fn open_chooser_window(
        &mut self,
        mut request: FileChooserRequest,
        own: bool,
        cx: &mut Context<Self>,
    ) {
        // Started for the chooser, Oxyde has not surveyed its places yet: the sidebar
        // fills as they come.
        self.follow_places(cx);
        let owner = cx.entity().downgrade();
        let lent = Lent {
            places: Places::of(self, &request.extras),
            favorites_expanded: self.places.favorites.expanded,
            options: arrange::Options::from_value(self.config.file_chooser_options.as_ref()),
            sidebar_width: self.sidebar_width,
            show_hidden: self.show_hidden,
            show_system: self.show_system,
            show_permissions: self.show_permissions_column(),
            system_icons: cfg!(target_os = "windows") && self.use_system_icons(),
            thumbnails: self.show_grid_thumbnails,
            media_previews: self.show_media_previews,
            tree_nodes: self.places.sidebar_nodes.clone(),
            follow_path: self.follows_active_path(),
        };
        let rem_size = self.ui_rem_size();
        self.sync_grid_size();
        let foreign_parent = request.parent.clone().and_then(foreign_window);
        let parent = request.parent.clone();
        // Wayland and X11 parent the window at creation; Windows owns it by `parent`.
        #[cfg(target_os = "linux")]
        let kind = if own {
            WindowKind::Floating
        } else {
            WindowKind::Normal
        };
        #[cfg(not(target_os = "linux"))]
        let _ = own;
        // GPUI draws a new window before open_window returns, and its render reads the
        // owner: the window opens once this update of the owner has ended.
        cx.defer(move |cx| {
            // Withdrawn, or given to the system's file chooser while Oxyde was busy.
            if !matches!(request.withdrawn.try_recv(), Ok(None)) {
                log::info!("file chooser request given up before its window opened");
                return;
            }
            let shown = request.shown.take();
            let title = Some(request.title.clone())
                .filter(|title| !title.is_empty())
                .unwrap_or_else(|| {
                    crate::ui::i18n::I18nContext::i18n(cx)
                        .text(default_title(&request.purpose, request.directory))
                        .to_string()
                });
            let logical = crate::ui::scale::logical;
            let default = Bounds::new(
                point(px(200.0), px(160.0)),
                size(px(logical(1040.0)), px(logical(640.0))),
            );
            let opened = cx.open_window(
                WindowOptions {
                    app_id: Some(crate::ui::APP_ID.into()),
                    window_decorations: crate::ui::window_decorations(),
                    window_bounds: Some(super::tool_geometry::restore(ICON, default, cx)),
                    // The narrowest sidebar, its edge and the pane's minimum fit.
                    window_min_size: Some(size(
                        px(logical(arrange::SIDEBAR_MIN + 1.0 + arrange::PANE_MIN)),
                        px(logical(420.0)),
                    )),
                    titlebar: Some(TitlebarOptions {
                        appears_transparent: true,
                        title: Some(title.into()),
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
                    own_by(parent, window);
                    cx.new(|cx| FileChooserWindow::new(owner, request, lent, window, cx))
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
        if let Err(error) = oxyde_lib::platform::platform().set_window_owner(handle.as_raw(), owner)
        {
            log::warn!("Cannot place the file chooser over the application's window: {error}");
        }
    }
    // Opened hidden, the window shows here, owned: above the application's window even
    // without the foreground, which it takes when the application asking lets it.
    window.activate_window();
}

#[cfg(not(target_os = "windows"))]
fn own_by(_parent: Option<FileChooserParent>, _window: &Window) {}

/// The window's title when the application gives none.
fn default_title(purpose: &FileChooserPurpose, directory: bool) -> crate::ui::i18n::Message {
    use crate::ui::i18n::Message;
    match purpose {
        FileChooserPurpose::Save { .. } => Message::FileChooserSaveTitle,
        FileChooserPurpose::SaveFiles { .. } => Message::FileChooserSaveFilesTitle,
        FileChooserPurpose::Open if directory => Message::FileChooserFolderTitle,
        FileChooserPurpose::Open => Message::FileChooserTitle,
    }
}

impl FileChooserWindow {
    fn new(
        owner: WeakEntity<OxydeApp>,
        request: FileChooserRequest,
        lent: Lent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let FileChooserRequest {
            purpose,
            title,
            accept_label,
            multiple,
            directory,
            filters,
            current_filter,
            current_folder,
            default_extension,
            choices,
            extras,
            parent,
            answer,
            withdrawn,
            shown: _,
        } = request;
        let focus = cx.focus_handle();
        window.focus(&focus, cx);
        crate::ui::components::tool_window::install_icon(ICON, window);
        // Closed by the desktop rather than its buttons: the user cancels.
        let closing = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let _ = closing.update(cx, |this, cx| {
                this.close_overwrite(cx);
                this.send(None, cx);
                this.remember(cx);
                this.return_foreground();
            });
            crate::ui::components::tool_window::close_transients(window, cx);
            true
        });
        // The application withdrew its request: the window goes, unanswered.
        let withdrawal = cx.spawn_in(window, async move |this, cx| {
            if withdrawn.await.is_ok() {
                let _ = this.update_in(cx, |this, window, cx| {
                    this.close_overwrite(cx);
                    this.remember(cx);
                    crate::ui::components::tool_window::close_transients(window, cx);
                    window.remove_window();
                });
            }
        });
        // A volume mounted or plugged in, a folder pinned: the sidebar follows the main one.
        // A share's credentials asked for this window open over it.
        let owner_changes = owner.upgrade().map(|app| {
            cx.observe_in(&app, window, |this: &mut Self, app, window, cx| {
                let places = Places::of(app.read(cx), &this.extras);
                if places != this.places {
                    this.places = places;
                    this.load_drive_folders(cx);
                    cx.notify();
                }
                this.open_remote_login(&app, window, cx);
            })
        });
        cx.on_release(|this, cx| this.abandon_connection(cx))
            .detach();
        let sidebar_width = lent.options.sidebar.unwrap_or(lent.sidebar_width);
        // The application's folder, else where it last chose, its default, the last one.
        // The next ones stand in when a folder cannot be listed, such as an unplugged key's.
        let mut candidates: Vec<String> = [
            current_folder.map(|folder| oxyde_lib::utils::path_text::encode(&folder)),
            extras
                .client
                .as_deref()
                .and_then(|client| lent.options.client_folder(client)),
            extras
                .default_folder
                .as_ref()
                .map(|folder| oxyde_lib::utils::path_text::encode(folder)),
            lent.options.folder.clone(),
            dirs::home_dir().map(|home| home.to_string_lossy().into_owned()),
            Some(if cfg!(target_os = "windows") {
                r"C:\".into()
            } else {
                "/".into()
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        candidates.dedup();
        let folder = candidates.remove(0);
        let proposed = match &purpose {
            FileChooserPurpose::Save { name } => Some(name.clone()),
            _ => None,
        };
        let mut this = Self {
            owner,
            answer: Some(answer),
            title: Some(title)
                .filter(|title| !title.is_empty())
                .map(SharedString::from),
            accept_label: accept_label
                .filter(|label| !label.is_empty())
                .map(SharedString::from),
            purpose,
            multiple,
            directory,
            admission: arrange::Admission {
                folders_only: directory,
                types: current_filter
                    .and_then(|position| filters.get(position))
                    .cloned(),
                content_types: Default::default(),
            },
            type_cache: Default::default(),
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
            folder: String::new(),
            back: Vec::new(),
            forward: Vec::new(),
            entries: Arc::new(Vec::new()),
            measured_entries: std::sync::Weak::new(),
            shown: Arc::new(Vec::new()),
            folders: 0,
            column_values: Default::default(),
            column_revision: 0,
            column_widths: ColumnWidths::default(),
            measured: None,
            subfolders: HashMap::new(),
            recheck_subfolders: false,
            selection: Default::default(),
            listing: Listing::Loading,
            places: lent.places,
            favorites_expanded: lent.favorites_expanded,
            mounting_volume: None,
            options: lent.options,
            sidebar_width,
            resizing_sidebar: false,
            window_width: 0.0,
            show_hidden: lent.show_hidden || extras.show_hidden,
            show_system: lent.show_system || extras.show_hidden,
            show_permissions: lent.show_permissions,
            system_icons: lent.system_icons,
            thumbnails: lent.thumbnails,
            media_previews: lent.media_previews,
            tooltip_folder: String::new(),
            filter: Default::default(),
            location: Default::default(),
            typed: Default::default(),
            crumbs: Default::default(),
            list: UniformListScrollHandle::new(),
            grid_scroll: ScrollHandle::new(),
            sidebar_scroll: ScrollHandle::new(),
            sidebar_glide: Default::default(),
            tree: tree::Tree::new(lent.tree_nodes, lent.follow_path),
            pane_width: Default::default(),
            scrollbar_origins: Default::default(),
            grab_offset: 0.0,
            rename: None,
            refocus: false,
            band: None,
            entries_bounds: Default::default(),
            scroll_drag: None,
            scroll_zone_hover: false,
            scroll_top_anchor: Default::default(),
            focus,
            footer: footer::Footer::new(cx),
            fields: extras
                .fields
                .iter()
                .map(|field| additions::Field::new(field, window, cx))
                .collect(),
            accept_item: extras.accept_menu.as_ref().map(|menu| menu.initial.clone()),
            interacted: false,
            window_handle: window.window_handle(),
            parent,
            extras,
            listing_task: None,
            arrange_task: None,
            arranging: false,
            subfolder_task: None,
            browsable: HashSet::new(),
            connection: None,
            initial_fallbacks: candidates,
            _withdrawal: withdrawal,
            _owner_changes: owner_changes,
        };
        this.load_drive_folders(cx);
        this.show_folder(folder, cx);
        // Saving, the keyboard starts in the name, as other file choosers have it.
        if let Some(name) = proposed {
            this.open_name(name, window, cx);
        }
        this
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
    fn remember(&mut self, cx: &mut Context<Self>) {
        // A place listed by address would connect again as the next window opens.
        if !self.in_network() {
            self.options.folder = Some(self.folder.clone());
        }
        let options = self.options.to_value();
        let _ = self.owner.update(cx, |owner, cx| {
            if owner.config.file_chooser_options != options {
                owner.config.file_chooser_options = options;
                owner.save_preferences(cx);
            }
        });
    }

    /// Answers and closes.
    fn finish(
        &mut self,
        chosen: Option<Vec<PathBuf>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.close_overwrite(cx);
        // An application naming itself finds the folder it last chose in, as on Windows.
        if let (Some(client), Some(_)) = (&self.extras.client, &chosen) {
            self.options.remember_client(client, &self.folder);
        }
        self.send(chosen, cx);
        self.remember(cx);
        crate::ui::components::tool_window::close_transients(window, cx);
        self.return_foreground();
        window.remove_window();
    }

    /// Before the window hides, which would otherwise leave the foreground to whatever
    /// window Windows picks while the application's own is still disabled.
    fn return_foreground(&self) {
        if let Some(parent) = &self.parent {
            oxyde_lib::platform::platform().return_foreground(parent);
        }
    }

    /// The main window, which the shared tooltips follow; none while a crumb's menus
    /// are open or a selection rectangle is drawn, as none shows over the main window's menus.
    fn tooltip_owner(&self) -> Option<Entity<OxydeApp>> {
        self.owner.upgrade().filter(|_| {
            self.crumbs.menu.is_none() && self.crumbs.context.is_none() && !self.drawing_band()
        })
    }

    /// The entry at a position of the list.
    fn shown_entry(&self, position: usize) -> Option<&FileEntry> {
        self.shown.get(position)
    }
}
