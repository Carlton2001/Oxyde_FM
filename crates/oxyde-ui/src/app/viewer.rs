mod audio;
mod autoscroll;
mod content;
mod content_render;
mod deletion;
mod display_options;
mod document;
mod fullscreen_controls;
mod image_copy;
mod image_interaction;
mod keys;
mod large_image;
mod markdown;
mod media;
mod media_bar;
mod media_labels;
mod media_overlay;
mod open_with_menu;
mod pdf;
mod portable;
mod render;
mod scrollbar;
mod text;
mod text_menu;
mod tree;
mod video_layout;
mod volume;
mod waiting;
mod window;
pub(crate) use image_copy::copyable_image;
pub(crate) use window::close_viewer_windows;

use super::OxydeApp;
use crate::held_videos::Held;
use crate::workspace::WorkspaceState;
use gpui::*;
use oxyde_platform_api::models::FileEntry;
use std::{collections::HashSet, sync::Arc};

/// Key of the Viewer that Space opens in a window of its own: no tab holds it, so no
/// pane shows it.
const WINDOW_VIEWER: &str = "viewer-window";

#[derive(Clone, Default)]
struct Source {
    tab: String,
    selected: Arc<HashSet<String>>,
    /// The tab's selection stamp `selected` was taken at.
    stamp: u64,
    /// Keyboard cursor, then anchor: the selected file the Viewer shows.
    focus: Option<String>,
    files: Arc<Vec<FileEntry>>,
    /// The pane's sort and visibility, read when a folder tree opens.
    listing: tree::Listing,
}

/// The shown file and the nearest media of the same kind on each side.
#[derive(Default)]
struct Resolved {
    file: Option<FileEntry>,
    previous: Option<String>,
    next: Option<String>,
    converted: bool,
    held: Option<Held>,
}

pub(crate) struct Viewer {
    owner: WeakEntity<OxydeApp>,
    /// The owning tab, or [`WINDOW_VIEWER`]; the Viewer never activates its pane.
    tab_id: String,
    source: Source,
    file: Option<FileEntry>,
    /// Whether its device may fail to convert it, which a file that does not open tells.
    converted: bool,
    /// Why the shown video waits to be read, until `asked`.
    held: Option<Held>,
    asked: bool,
    poster: Option<Arc<RenderImage>>,
    poster_loading: Option<Task<()>>,
    starting: Option<Task<()>>,
    /// Same-kind media around the file in the source pane, for skipping.
    neighbors: (Option<String>, Option<String>),
    autoscroll: autoscroll::AutoScroll,
    content: content::Content,
    markdown_rendered: bool,
    syntax_highlighting: bool,
    media_autoplay: bool,
    /// Bumped per opened file; stale loads never publish into a newer file.
    generation: u64,
    /// Generation of the image the Viewer currently wants, read by queued jobs.
    wanted: Arc<std::sync::atomic::AtomicU64>,
    loading: Option<Task<()>>,
    /// The copy of the shown file on the computer, for one of a phone.
    copy: Option<String>,
    copying: Option<portable::Copying>,
    jobs: deletion::Jobs,
    deletions: std::collections::HashMap<String, Vec<std::path::PathBuf>>,
    scroll: scrollbar::ListScroll,
    preparation: Option<Task<()>>,
    media: Option<media::MediaSession>,
    /// Position and pause state carried to the next player surface.
    resume: Option<(u64, bool)>,
    /// External opens in the current selection, including pending resolution.
    external_open_pauses: HashSet<String>,
    /// Progress bar track while seeking with the pointer.
    seeking: bool,
    seek_track: Bounds<Pixels>,
    volume: volume::Volume,
    native_media: bool,
    audio: bool,
    detached: bool,
    fullscreen_pending: bool,
    fullscreen_temporary: bool,
    image_view: image_interaction::ImageView,
    /// A copy of the shown image is being written: another one waits for a new request.
    copying_image: bool,
    fullscreen_controls: fullscreen_controls::Controls,
    overlay: media_overlay::Overlay,
    detached_window: Option<WindowHandle<window::ViewerWindow>>,
    blocked: bool,
    focus: FocusHandle,
    focus_pending: bool,
    /// The last frame offered to open the file in its application: Enter does it.
    open_offered: std::cell::Cell<bool>,
    text_menu: Option<text_menu::TextMenu>,
    open_with_menu: open_with_menu::OpenWithMenu,
    /// A document of Oxyde's own rather than a file: only its content is drawn.
    document: bool,
    _subscriptions: Vec<Subscription>,
}

/// The Viewer's image session holds a large worker budget; it is released
/// whenever no image is shown, so PDF sessions and players can start at once.
fn release_image_decoder(cx: &mut App) {
    cx.background_executor()
        .spawn(async { crate::platform::platform().release_viewer_images() })
        .detach();
}

impl OxydeApp {
    pub(crate) fn stop_viewers(&mut self, cx: &mut Context<Self>) {
        for viewer in self.viewers.values() {
            viewer.update(cx, |viewer, cx| {
                viewer.close_fullscreen_controls(cx);
                viewer.close_overlay(cx);
                viewer.media = None;
                viewer.preparation = None;
                viewer.loading = None;
                viewer.drop_poster(cx);
                viewer.replace_content(content::Content::None, cx);
            });
        }
        self.viewers.clear();
        release_image_decoder(cx);
    }

    pub(crate) fn viewer_open(&self) -> bool {
        self.state.viewer_tab_id().is_some()
    }

    /// The title-bar button opens the single Viewer or closes it.
    pub(crate) fn toggle_viewer(&mut self, cx: &mut Context<Self>) {
        let pane = self
            .state
            .viewer_tab_id()
            .and_then(|tab| self.state.pane_of_tab(&tab));
        match pane {
            Some(pane) => {
                self.close_tab(&pane, 0, cx);
                self.sync_viewers(cx);
                cx.notify();
            }
            None => self.open_viewer(cx),
        }
    }

    pub(crate) fn open_viewer(&mut self, cx: &mut Context<Self>) {
        if self.viewer_open() {
            return;
        }
        self.context_menus.clear();
        // A single Viewer: the one in a window of its own gives way to the docked one.
        self.close_viewer_window(cx);
        let source = self
            .state
            .find_pane(&self.state.active_pane_id)
            .and_then(|pane| self.viewers.get(&pane.active_tab().id))
            .map(|viewer| viewer.read(cx).source.clone())
            .unwrap_or_else(|| Source::capture(self, &Source::default()));
        let id = self.state.add_viewer();
        self.sync_viewers(cx);
        if let Some(viewer) = id.and_then(|id| self.viewers.get(&id)) {
            viewer.update(cx, |viewer, cx| viewer.set_source(source, cx));
        }
        self.reconcile_watchers(cx);
        self.save_workspace(cx);
        cx.notify();
    }

    pub(super) fn sync_viewers(&mut self, cx: &mut Context<Self>) {
        let mut ids = HashSet::new();
        for workspace in self.workspaces() {
            workspace.layout.visit_panes(&mut |pane| {
                ids.extend(
                    pane.tabs
                        .iter()
                        .filter(|tab| tab.is_viewer())
                        .map(|tab| tab.id.clone()),
                );
            });
        }
        self.viewers.retain(|id, viewer| {
            if ids.contains(id) || id == WINDOW_VIEWER {
                true
            } else {
                viewer.update(cx, |viewer, cx| {
                    viewer.close_fullscreen_controls(cx);
                    viewer.close_overlay(cx);
                    viewer.media = None;
                    viewer.loading = None;
                    // Closing frees the GPU textures of its image or PDF pages.
                    viewer.drop_poster(cx);
                    viewer.replace_content(content::Content::None, cx);
                    release_image_decoder(cx);
                    if let Some(handle) = viewer.detached_window.take() {
                        cx.defer(move |cx| {
                            let _ = handle.update(cx, |_, window, cx| {
                                crate::components::tool_window::close_transients(window, cx);
                                window.remove_window();
                            });
                        });
                    }
                });
                false
            }
        });
        if ids.iter().all(|id| self.viewers.contains_key(id)) {
            return;
        }
        for id in ids {
            if self.viewers.contains_key(&id) {
                continue;
            }
            let source = self
                .viewer_source_state(&id, "")
                .map(|state| Source::capture_in(self, state, &Source::default()))
                .unwrap_or_default();
            let viewer = self.new_viewer(id.clone(), source, cx);
            self.viewers.insert(id, viewer);
        }
    }

    /// The window whose selection the Viewer `id` follows; `None` when it keeps what it
    /// shows. The active window's selection goes to one Viewer: the one docked there,
    /// else the one in a window of its own, else the docked one of the window used
    /// last. Two Viewers showing the same file would play it twice.
    fn viewer_source_state(&self, id: &str, source_tab: &str) -> Option<&WorkspaceState> {
        let serving = self.state.viewer_tab_id().or_else(|| {
            if self.viewers.contains_key(WINDOW_VIEWER) {
                Some(WINDOW_VIEWER.into())
            } else {
                self.last_viewer_tab()
            }
        });
        if serving.is_none_or(|serving| serving == id) {
            return Some(&self.state);
        }
        // Each other one stays with its own window: its tab's, or the one it came from.
        let tab = if id == WINDOW_VIEWER { source_tab } else { id };
        self.workspaces()
            .skip(1)
            .find(|state| state.pane_of_tab(tab).is_some())
    }

    fn new_viewer(&self, id: String, source: Source, cx: &mut Context<Self>) -> Entity<Viewer> {
        let owner = cx.entity();
        let options = (
            self.config.viewer_markdown_rendered,
            self.config.viewer_syntax_highlighting,
            self.config.viewer_media_autoplay,
        );
        let deletions = self.viewer_deletions.clone();
        let viewer = cx.new(|cx| Viewer::with_deletions(owner, id, source, options, deletions, cx));
        let volume = self.config.media_volume;
        viewer.update(cx, |viewer, cx| viewer.sync_volume(volume, cx));
        viewer
    }

    /// Shows the Viewer in a window of its own, which follows the selection as the
    /// docked one does, without taking a pane. An open docked Viewer moves to that
    /// window instead; an open window comes forward.
    pub(crate) fn open_viewer_window(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let docked = self
            .state
            .viewer_tab_id()
            .and_then(|id| self.viewers.get(&id).cloned());
        let viewer = match docked.or_else(|| self.viewers.get(WINDOW_VIEWER).cloned()) {
            Some(viewer) => viewer,
            None => {
                let source = Source::capture(self, &Source::default());
                let viewer = self.new_viewer(WINDOW_VIEWER.into(), source, cx);
                self.viewers.insert(WINDOW_VIEWER.into(), viewer.clone());
                viewer
            }
        };
        viewer.update(cx, |viewer, cx| viewer.detach(window, cx));
    }

    fn close_viewer_window(&mut self, cx: &mut Context<Self>) {
        let Some(handle) = self
            .viewers
            .get(WINDOW_VIEWER)
            .and_then(|viewer| viewer.read(cx).detached_window)
        else {
            return;
        };
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, cx| {
                media_overlay::release_surface_overlays(window);
                crate::components::tool_window::close_transients(window, cx);
                window.remove_window();
            });
        });
    }

    /// The Viewer's own window closed: the Viewer goes with it, unless it opened again.
    fn forget_viewer_window(&mut self, cx: &mut Context<Self>) {
        if self
            .viewers
            .get(WINDOW_VIEWER)
            .is_none_or(|viewer| viewer.read(cx).detached)
        {
            return;
        }
        if let Some(viewer) = self.viewers.remove(WINDOW_VIEWER) {
            viewer.update(cx, |viewer, cx| {
                viewer.close_fullscreen_controls(cx);
                viewer.close_overlay(cx);
                viewer.media = None;
                viewer.loading = None;
                viewer.drop_poster(cx);
                viewer.replace_content(content::Content::None, cx);
            });
            release_image_decoder(cx);
        }
    }
}

impl Source {
    fn same_revision(&self, other: &Self) -> bool {
        self.tab == other.tab
            && Arc::ptr_eq(&self.selected, &other.selected)
            && self.focus == other.focus
            && Arc::ptr_eq(&self.files, &other.files)
    }
    /// A multiple selection shows its focused file, else the first in explorer order.
    fn resolve(&self) -> Resolved {
        if self.selected.is_empty() {
            return Resolved::default();
        }
        let index = self
            .focus
            .as_ref()
            .filter(|path| self.selected.contains(*path))
            .and_then(|path| self.files.iter().position(|file| &file.path == path))
            .or_else(|| {
                self.files
                    .iter()
                    .position(|file| self.selected.contains(&file.path))
            });
        let Some(index) = index else {
            return Resolved::default();
        };
        let file = self.files[index].clone();
        let kind = media_overlay::media_kind(&file);
        let same =
            |candidate: &&FileEntry| kind.is_some() && media_overlay::media_kind(candidate) == kind;
        let media = matches!(
            kind,
            Some(media_overlay::MediaKind::Image | media_overlay::MediaKind::Video)
        );
        let converted =
            media && crate::platform::platform().converts_media(std::path::Path::new(&file.path));
        let held = (kind == Some(media_overlay::MediaKind::Video))
            .then(|| crate::held_videos::held(&file.path, file.size))
            .flatten();
        Resolved {
            converted,
            held,
            previous: self.files[..index]
                .iter()
                .rev()
                .find(same)
                .map(|file| file.path.clone()),
            next: self.files[index + 1..]
                .iter()
                .find(same)
                .map(|file| file.path.clone()),
            file: Some(file),
        }
    }
    fn capture(owner: &OxydeApp, previous: &Source) -> Self {
        Self::capture_in(owner, &owner.state, previous)
    }

    /// The selection of the active explorer tab of `state`, one window's.
    fn capture_in(owner: &OxydeApp, state: &WorkspaceState, previous: &Source) -> Self {
        let from_tab = |tab: &crate::workspace::TabState| Self {
            tab: tab.id.clone(),
            // Comparing the sets is long with everything selected, at each notification
            // of the app: an unchanged stamp spares it.
            selected: if previous.stamp == tab.selected_paths.stamp()
                || (previous.tab == tab.id && *previous.selected == *tab.selected_paths)
            {
                previous.selected.clone()
            } else {
                Arc::new((*tab.selected_paths).clone())
            },
            stamp: tab.selected_paths.stamp(),
            focus: tab
                .keyboard_cursor
                .clone()
                .filter(|path| tab.selected_paths.contains(path))
                .or_else(|| tab.selection_anchor.clone()),
            files: tab.cached_filtered_files.clone(),
            listing: tree::Listing {
                show_hidden: owner.show_hidden,
                show_system: owner.show_system,
                sort: (tab.sort_column, tab.sort_direction),
            },
        };
        let mut tab = state
            .find_pane(&state.active_pane_id)
            .map(|pane| pane.active_tab())
            .filter(|tab| !tab.is_tool())
            .map(from_tab);
        if tab.is_none() {
            state.layout.visit_panes(&mut |pane| {
                if let Some(candidate) = pane
                    .tabs
                    .iter()
                    .find(|tab| tab.id == previous.tab && !tab.is_tool())
                {
                    tab = Some(from_tab(candidate));
                }
            });
        }
        if tab.is_none() {
            state.layout.visit_panes(&mut |pane| {
                if tab.is_none() && !pane.active_tab().is_tool() {
                    tab = Some(from_tab(pane.active_tab()));
                }
            });
        }
        tab.unwrap_or_default()
    }
}

impl Viewer {
    /// For the native window tests, which run on Windows.
    #[cfg(all(test, target_os = "windows"))]
    fn new(
        owner: Entity<OxydeApp>,
        tab_id: String,
        source: Source,
        options: (bool, bool, bool),
        cx: &mut Context<Self>,
    ) -> Self {
        Self::with_deletions(owner, tab_id, source, options, Default::default(), cx)
    }

    /// `deletions` are those running when the Viewer opens: their files stay closed.
    fn with_deletions(
        owner: Entity<OxydeApp>,
        tab_id: String,
        source: Source,
        options: (bool, bool, bool),
        deletions: std::collections::HashMap<String, Vec<std::path::PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let subscription = cx.observe(&owner, |this, owner, cx| {
            let app = owner.read(cx);
            let source = app
                .viewer_source_state(&this.tab_id, &this.source.tab)
                .map_or_else(
                    || this.source.clone(),
                    |state| Source::capture_in(app, state, &this.source),
                );
            let options = (
                app.config.viewer_markdown_rendered,
                app.config.viewer_syntax_highlighting,
                app.config.viewer_media_autoplay,
            );
            let volume = app.config.media_volume;
            this.blocked = !this.detached && app.dragging_tab.is_some();
            this.set_source(source, cx);
            this.sync_tree_listing(cx);
            this.sync_display_options(options.0, options.1, cx);
            this.media_autoplay = options.2;
            this.sync_volume(volume, cx);
            this.update_visibility();
            cx.notify();
        });
        // Process startup dominates a first image; pay it while the user selects.
        cx.background_executor()
            .spawn(async { crate::platform::platform().warm_viewer_images() })
            .detach();
        // The owner is being updated while it constructs this child. Read its
        // initial preferences at the call site, never through owner.read here.
        let mut this = Self::blank(&owner, tab_id, options, deletions, cx);
        this._subscriptions.push(subscription);
        this.set_source(source, cx);
        this
    }

    /// A Viewer showing nothing yet, following nothing.
    fn blank(
        owner: &Entity<OxydeApp>,
        tab_id: String,
        options: (bool, bool, bool),
        deletions: std::collections::HashMap<String, Vec<std::path::PathBuf>>,
        cx: &mut Context<Self>,
    ) -> Self {
        let (markdown_rendered, syntax_highlighting, media_autoplay) = options;
        Self {
            owner: owner.downgrade(),
            tab_id,
            source: Source::default(),
            file: None,
            converted: false,
            held: None,
            asked: false,
            poster: None,
            poster_loading: None,
            starting: None,
            neighbors: (None, None),
            autoscroll: Default::default(),
            content: content::Content::None,
            markdown_rendered,
            syntax_highlighting,
            media_autoplay,
            generation: 0,
            wanted: Default::default(),
            loading: None,
            copy: None,
            copying: None,
            jobs: Default::default(),
            deletions,
            scroll: Default::default(),
            preparation: None,
            media: None,
            resume: None,
            external_open_pauses: HashSet::new(),
            seeking: false,
            seek_track: Bounds::default(),
            volume: Default::default(),
            native_media: false,
            audio: false,
            detached: false,
            fullscreen_pending: false,
            fullscreen_temporary: false,
            image_view: Default::default(),
            copying_image: false,
            fullscreen_controls: Default::default(),
            overlay: Default::default(),
            detached_window: None,
            blocked: false,
            focus: cx.focus_handle(),
            focus_pending: false,
            open_offered: Default::default(),
            text_menu: None,
            open_with_menu: Default::default(),
            document: false,
            _subscriptions: Vec::new(),
        }
    }

    fn set_source(&mut self, source: Source, cx: &mut Context<Self>) {
        if self.source.same_revision(&source) {
            // Sort and visibility are not part of the selection's revision, nor is the
            // stamp of a selection that stayed the same.
            self.source.listing = source.listing;
            self.source.stamp = source.stamp;
            return;
        }
        self.external_open_pauses.clear();
        self.preparation = None;
        if source.selected.is_empty() || source.files.len() <= 1024 {
            let resolved = source.resolve();
            self.source = source;
            self.publish(resolved, cx);
            return;
        }
        // A large directory scan must not block selection or playback controls.
        if !self
            .file
            .as_ref()
            .is_some_and(|file| source.selected.contains(&file.path))
        {
            self.file = None;
            self.neighbors = (None, None);
            self.load_current(cx);
        }
        self.source = source.clone();
        let expected = source.clone();
        let work = cx
            .background_executor()
            .spawn(async move { source.resolve() });
        self.preparation = Some(cx.spawn(async move |this, cx| {
            let resolved = work.await;
            let _ = this.update(cx, |this, cx| {
                if !this.source.same_revision(&expected) {
                    return;
                }
                this.preparation = None;
                this.publish(resolved, cx);
                cx.notify();
            });
        }));
    }

    fn publish(&mut self, resolved: Resolved, cx: &mut Context<Self>) {
        let unchanged =
            self.file
                .as_ref()
                .zip(resolved.file.as_ref())
                .is_some_and(|(old, file)| {
                    old.path == file.path
                        && old.content_stamp == file.content_stamp
                        && old.modified == file.modified
                        && old.size == file.size
                });
        self.file = resolved.file;
        self.converted = resolved.converted;
        let freed = self.waits() && resolved.held.is_none();
        self.held = resolved.held;
        self.neighbors = (resolved.previous, resolved.next);
        if !unchanged || freed {
            self.asked = false;
            self.load_current(cx);
        }
    }

    /// Skips to the neighboring media of the same kind by selecting it in the
    /// source pane; the Viewer then follows that selection.
    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let target = if forward {
            &self.neighbors.1
        } else {
            &self.neighbors.0
        };
        let (Some(path), Some(owner)) = (target.clone(), self.owner.upgrade()) else {
            return;
        };
        let tab = self.source.tab.clone();
        owner.update(cx, |app, cx| app.select_viewer_file(&tab, path, cx));
    }

    fn load_current(&mut self, cx: &mut Context<Self>) {
        self.close_fullscreen_controls(cx);
        // Overlay popups survive skipping, so the pointer can rest on an arrow.
        self.image_view = Default::default();
        self.generation += 1;
        self.wanted
            .store(self.generation, std::sync::atomic::Ordering::Release);
        self.loading = None;
        self.copy = None;
        self.copying = None;
        self.replace_content(content::Content::None, cx);
        if !self.asked {
            self.drop_poster(cx);
        }
        self.media = None;
        self.resume = None;
        self.native_media = false;
        self.audio = false;
        let image = self.file.as_ref().is_some_and(|file| {
            !file.is_dir
                && file.archive_path.is_none()
                && crate::components::icons::get_preview_type(&file.name)
                    == crate::components::icons::PreviewType::Image
        });
        if !image {
            release_image_decoder(cx);
        }
        let Some(file) = self.file.as_ref() else {
            return;
        };
        if self.deletion_blocks(&file.path) {
            return;
        }
        if self.waits() {
            self.show_waiting(cx);
            return;
        }
        if portable::has_copy(file) {
            let file = file.clone();
            self.load_copy(&file, cx);
            return;
        }
        self.load_shown(cx);
    }

    /// Loads the file, or its copy, once it can be read.
    fn load_shown(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.file.as_ref() else {
            return;
        };
        if tree::has_tree(file) {
            let file = file.clone();
            self.load_tree(&file, cx);
            return;
        }
        if file.is_dir || file.archive_path.is_some() {
            return;
        }
        use crate::components::icons::{AUDIO_EXTENSIONS, VIDEO_EXTENSIONS};
        let extension = media_overlay::file_extension(&file.name);
        self.audio = AUDIO_EXTENSIONS.contains(extension.as_str())
            || file.native_kind
                == Some(oxyde_platform_api::models::file_entry::NativeFileKind::Audio);
        self.native_media = self.audio
            || VIDEO_EXTENSIONS.contains(extension.as_str())
            || matches!(
                file.native_kind,
                Some(
                    oxyde_platform_api::models::file_entry::NativeFileKind::Audio
                        | oxyde_platform_api::models::file_entry::NativeFileKind::Video
                )
            );
        if self.native_media {
            if self.external_open_pauses.contains(&file.path) {
                self.resume = Some((0, true));
            }
            if let Some(path) = self.readable_path().filter(|_| self.audio) {
                self.load_audio(path, cx);
            }
            return;
        }
        let mut file = file.clone();
        if let Some(copy) = &self.copy {
            file.path = copy.clone();
        }
        self.load_content(&file, cx);
    }

    /// Whether a click in the docked Viewer left it the keyboard, to select its text.
    pub(super) fn holds_keyboard(&self, window: &Window) -> bool {
        self.focus.is_focused(window)
    }

    /// Only a detached window gives the Viewer keyboard focus. Docked, the
    /// explorer pane stays active and keeps the keyboard.
    fn activate(&self, window: &mut Window, cx: &mut Context<Self>) {
        if self.detached {
            window.focus(&self.focus, cx);
        }
    }
}

#[cfg(test)]
#[path = "viewer/tests/selection.rs"]
mod tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "viewer/tests/native_viewer.rs"]
mod native_tests;
