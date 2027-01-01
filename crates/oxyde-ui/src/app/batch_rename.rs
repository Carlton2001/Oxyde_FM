//! The batch rename window: rules on the left, unfolding in place, and the current and new
//! names on the right. The engine (`commands::batch_rename`) reads, names and renames off
//! the UI thread; the window only shows its last answer, and renames exactly that.
mod banner;
mod controls;
mod date_pattern;
mod differences;
mod fields;
mod keyboard;
mod labels;
mod library;
mod media;
mod menus;
mod names_list;
mod options;
mod publish;
mod render;
mod rules;
mod scroll;
mod sources;
mod state;
mod table;
mod template;
mod values;

use super::OxydeApp;
use crate::components::input::TextInput;
use crate::i18n::{I18nContext, Message};
use gpui::*;
use oxyde_fs::commands::batch_rename::{
    Action, Cache, Evaluation, Field, Progress, Recipe, Request, Step,
};
use std::cell::{Cell, RefCell};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

const ICON: &str = "icons/pencil.svg";
/// The key of the window's saved place: the prompt renaming one item has the same icon.
const PLACE: &str = "batch-rename";
/// Tall enough for a rule unfolded with every option of the batch under it.
const WIDTH: f32 = 1280.0;
const HEIGHT: f32 = 880.0;
/// Left around the window on a display too small for it.
const DISPLAY_MARGIN: f32 = 24.0;
const MIN_WIDTH: f32 = 640.0;
const MIN_HEIGHT: f32 = 420.0;

pub(super) struct BatchRenameWindow {
    owner: WeakEntity<OxydeApp>,
    window: AnyWindowHandle,
    focus: FocusHandle,

    // The batch.
    paths: Arc<Vec<PathBuf>>,
    /// The list holds entries of several folders: read once, not at each frame.
    several_folders: bool,
    excluded: HashSet<PathBuf>,
    checks: state::Checks,
    manual: HashMap<PathBuf, String>,
    number_duplicates: bool,
    recipe: Recipe,
    /// The saved recipe the rules come from.
    recipe_name: Option<String>,
    /// The name offered to save a recipe read from a file.
    proposed_name: String,

    // The last answer of the engine, or the bare list while there is none for it.
    request: Arc<Request>,
    evaluation: Arc<Evaluation>,
    cache: Arc<Cache>,
    progress: Arc<Progress>,
    /// The answer shown is behind the list or the rules.
    computing: bool,
    /// Only a name typed by hand is missing from that answer.
    correcting: bool,
    /// Renaming was asked meanwhile, and starts with the answer.
    rename_next: bool,
    refresh_task: Option<Task<()>>,
    adding: Option<(Arc<Progress>, Task<()>)>,
    /// Additions asked while one is read, in order.
    asked: VecDeque<(Vec<PathBuf>, sources::Depth)>,
    /// The batch being renamed.
    publishing: Option<Arc<Progress>>,
    banner: Option<banner::Banner>,

    // The rules.
    open: Option<usize>,
    templates: [Option<template::Template>; 2],
    /// The value whose options each template shows.
    shown_values: [usize; 2],
    inputs: HashMap<fields::Slot, Entity<TextInput>>,
    /// The fields of one file, shown beside their names in the menu.
    sample: (Option<PathBuf>, BTreeMap<Field, String>),
    sample_task: Option<Task<()>>,
    rules_hidden: bool,
    rules_width: Option<f32>,
    resizing_rules: bool,
    rules_grab: f32,
    naming: Option<Entity<TextInput>>,

    // The list.
    filter: state::Filter,
    visible: Vec<usize>,
    selected: HashSet<usize>,
    cursor: Option<usize>,
    anchor: usize,
    /// A row pressed in a selection, selected alone once released unless dragged.
    pressed: Option<usize>,
    editing: Option<fields::Correction>,
    /// The share of the names' width the current ones take.
    split: f32,
    resizing_split: bool,
    names: Rc<Cell<Bounds<Pixels>>>,
    steps_shown: bool,
    steps: Vec<Step>,
    steps_task: Option<Task<()>>,
    table_focus: FocusHandle,
    list_scroll: UniformListScrollHandle,

    // Presentation.
    menu: Option<menus::Menu>,
    menu_dismissed: Option<(SharedString, std::time::Instant)>,
    anchors: Rc<RefCell<HashMap<SharedString, Bounds<Pixels>>>>,
    footer_focus: [FocusHandle; 3],
    /// The banner's buttons: none has more.
    banner_focus: [FocusHandle; 2],
    /// The families of fields the user opened or closed in the menus.
    families: [Option<bool>; 4],
    scrollbar_origins: HashMap<String, Point<f32>>,
    grab_offset: f32,
    scroll_drag: Option<(String, f32, f32)>,
    viewport_width: f32,
    rem_px: f32,
    _subscriptions: Vec<Subscription>,
}

pub(crate) fn close_windows(cx: &mut App) -> bool {
    let mut closed = false;
    for handle in cx.windows() {
        if let Some(handle) = handle.downcast::<BatchRenameWindow>() {
            closed |= handle
                .update(cx, |this, window, cx| this.leave(window, cx))
                .is_ok();
        }
    }
    closed
}

/// What the active panel gives the window.
enum Offer {
    Paths(Vec<PathBuf>),
    /// Something selected cannot be renamed there.
    Refused,
}

impl OxydeApp {
    /// The active panel's selection, in the order it lists it.
    fn batch_offer(&self) -> Offer {
        let pane_id = &self.state.active_pane_id;
        let Some(tab) = self.state.find_pane(pane_id).map(|pane| pane.active_tab()) else {
            return Offer::Paths(Vec::new());
        };
        if tab.selected_paths.is_empty() {
            return Offer::Paths(Vec::new());
        }
        let local = |path: &String| {
            !path.contains("://")
                && !path.starts_with("::{")
                && oxyde_core::utils::path_text::decode(path).is_absolute()
        };
        let refused = tab.archive_root.is_some()
            || tab.path == "trash://"
            || tab
                .selected_paths
                .iter()
                .any(|path| !local(path) || self.is_read_only_location(pane_id, path));
        if refused {
            return Offer::Refused;
        }
        let listed = tab.filtered_files().iter().map(|file| &file.path);
        let mut paths: Vec<&String> = listed
            .filter(|path| tab.selected_paths.contains(*path))
            .collect();
        // Selected entries a column filter hides come after those shown.
        let shown: HashSet<&String> = paths.iter().copied().collect();
        let mut hidden: Vec<&String> = tab
            .selected_paths
            .iter()
            .filter(|path| !shown.contains(path))
            .collect();
        hidden.sort_by(|a, b| oxyde_core::utils::compare_natural(a, b));
        paths.extend(hidden);
        Offer::Paths(
            paths
                .into_iter()
                .map(|path| oxyde_core::utils::path_text::decode(path))
                .collect(),
        )
    }

    /// F2 and the pencil on several entries: nothing opens where none can be renamed.
    pub(super) fn batch_rename_selection(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Read once: it checks every selected path.
        let offer = self.batch_offer();
        if matches!(&offer, Offer::Paths(paths) if !paths.is_empty()) {
            self.open_with_offer(offer, window, cx);
        }
    }

    pub(crate) fn open_batch_rename(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let offer = self.batch_offer();
        self.open_with_offer(offer, window, cx);
    }

    fn open_with_offer(&mut self, offer: Offer, window: &mut Window, cx: &mut Context<Self>) {
        self.context_menus.clear();
        self.close_settings_list();
        cx.notify();
        let owner = cx.entity().downgrade();
        let rules_width = self.config.batch_rename_rules_width;
        let title = cx.i18n().text(Message::BatchHeading);
        let display = window.display(cx).map(|display| display.visible_bounds());
        // A new window draws before `open_window` returns, and its render reads the owner.
        cx.defer(move |cx| {
            if owner.upgrade().is_none() {
                return;
            }
            let mut windows = cx.windows().into_iter();
            if let Some(handle) = windows.find_map(|it| it.downcast::<BatchRenameWindow>()) {
                let _ = handle.update(cx, |this, window, cx| {
                    this.offer(offer, cx);
                    window.activate_window();
                });
                return;
            }
            let minimum = size(
                px(crate::scale::logical(MIN_WIDTH)),
                px(crate::scale::logical(MIN_HEIGHT)),
            );
            let bounds = first_bounds(display);
            let options = WindowOptions {
                app_id: Some(crate::APP_ID.into()),
                window_decorations: crate::window_decorations(),
                window_bounds: Some(super::tool_geometry::restore_sized(PLACE, bounds, cx)),
                window_min_size: Some(minimum),
                titlebar: Some(TitlebarOptions {
                    appears_transparent: true,
                    title: Some(title),
                    ..Default::default()
                }),
                ..Default::default()
            };
            let result = cx.open_window(options, move |window, cx| {
                cx.new(|cx| {
                    let mut this = BatchRenameWindow::new(owner, rules_width, window, cx);
                    this.offer(offer, cx);
                    this
                })
            });
            if let Err(error) = result {
                log::error!("Cannot open the batch rename window: {error}");
            }
        });
    }
}

/// Where the window first opens: centered on the main window's display, within it.
fn first_bounds(display: Option<Bounds<Pixels>>) -> Bounds<Pixels> {
    let logical = |length| px(crate::scale::logical(length));
    let wanted = size(logical(WIDTH), logical(HEIGHT));
    let Some(display) = display else {
        return Bounds::new(point(px(140.0), px(120.0)), wanted);
    };
    let room = display.size - size(px(2.0 * DISPLAY_MARGIN), px(2.0 * DISPLAY_MARGIN));
    Bounds::centered_at(display.center(), wanted.min(&room))
}

impl BatchRenameWindow {
    fn new(
        owner: WeakEntity<OxydeApp>,
        rules_width: Option<f32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        crate::components::tool_window::install_icon_as(PLACE, ICON, window);
        let closing = owner.clone();
        let this = cx.entity().downgrade();
        window.on_window_should_close(cx, move |window, cx| {
            let id = window.window_handle().window_id();
            if super::file_chooser::keeps_open_for_chooser(&closing, id, cx) {
                return false;
            }
            let _ = this.update(cx, |this, cx| {
                this.stop_reading();
                this.keep_draft(cx);
            });
            crate::components::tool_window::close_transients(window, cx);
            true
        });
        let mut subscriptions = vec![cx.observe_window_activation(window, |this, window, cx| {
            if window.is_window_active() {
                this.recheck(cx);
            }
        })];
        if let Some(main) = owner.upgrade() {
            subscriptions.push(
                cx.observe_release_in(&main, window, |this, _, window, cx| this.leave(window, cx)),
            );
        }
        // The rules of the window last closed come back; the list never does.
        let draft = owner.upgrade().and_then(|owner| {
            let config = &owner.read(cx).config;
            let mut draft = config.rename_draft.clone()?;
            let saved = |name: &String| config.rename_recipes.iter().any(|it| &it.name == name);
            draft.name = draft.name.filter(saved);
            Some(draft)
        });
        let recipe = draft
            .as_ref()
            .map_or_else(library::blank, |it| it.recipe.clone());
        let number_duplicates = draft.as_ref().is_some_and(|it| it.number_duplicates);
        let mut this = Self {
            owner,
            window: window.window_handle(),
            focus: cx.focus_handle(),
            paths: Default::default(),
            several_folders: false,
            excluded: Default::default(),
            checks: Default::default(),
            manual: Default::default(),
            number_duplicates,
            request: Arc::new(Request {
                paths: Default::default(),
                recipe: recipe.clone(),
                excluded: Default::default(),
                manual: Default::default(),
                number_duplicates: false,
                orientation: Default::default(),
                sample: None,
            }),
            recipe,
            recipe_name: draft.and_then(|draft| draft.name),
            proposed_name: String::new(),
            evaluation: Default::default(),
            cache: Default::default(),
            progress: Default::default(),
            computing: false,
            correcting: false,
            rename_next: false,
            refresh_task: None,
            adding: None,
            asked: Default::default(),
            publishing: None,
            banner: None,
            open: None,
            templates: [None, None],
            shown_values: [0, 0],
            inputs: Default::default(),
            sample: Default::default(),
            sample_task: None,
            rules_hidden: false,
            rules_width,
            resizing_rules: false,
            rules_grab: 0.0,
            naming: None,
            filter: state::Filter::All,
            visible: Vec::new(),
            selected: Default::default(),
            cursor: None,
            anchor: 0,
            pressed: None,
            editing: None,
            split: 0.45,
            resizing_split: false,
            names: Default::default(),
            steps_shown: false,
            steps: Vec::new(),
            steps_task: None,
            table_focus: cx.focus_handle(),
            list_scroll: UniformListScrollHandle::new(),
            menu: None,
            menu_dismissed: None,
            anchors: Default::default(),
            footer_focus: std::array::from_fn(|_| cx.focus_handle()),
            banner_focus: std::array::from_fn(|_| cx.focus_handle()),
            families: Default::default(),
            scrollbar_origins: Default::default(),
            grab_offset: 0.0,
            scroll_drag: None,
            viewport_width: 0.0,
            rem_px: 16.0,
            _subscriptions: subscriptions,
        };
        // One rule shows its settings at once; several show their list.
        let open = (this.recipe.rules.len() == 1).then_some(0);
        this.unfold(open, window, cx);
        this
    }

    /// Takes the panel's selection: an empty batch gets it at once, another asks first.
    fn offer(&mut self, offer: Offer, cx: &mut Context<Self>) {
        match offer {
            Offer::Refused => self.banner = Some(banner::Banner::Refused),
            Offer::Paths(paths) => {
                let known: HashSet<&PathBuf> = self.paths.iter().collect();
                let new: Vec<PathBuf> = paths
                    .into_iter()
                    .filter(|path| !known.contains(path))
                    .collect();
                if new.is_empty() || self.publishing.is_some() {
                    return;
                }
                if self.paths.is_empty() {
                    self.add(new, sources::Depth::Itself, cx);
                } else {
                    self.banner = Some(banner::Banner::Pending(new));
                }
            }
        }
        cx.notify();
    }

    /// Reading for a window that goes away would be wasted. A rename goes on.
    fn stop_reading(&mut self) {
        self.asked.clear();
        self.progress.cancel();
        if let Some((progress, _)) = &self.adding {
            progress.cancel();
        }
    }

    fn leave(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.stop_reading();
        self.keep_draft(cx);
        crate::components::tool_window::close_transients(window, cx);
        window.remove_window();
    }

    /// Closes as the close button does: not under the chooser the window asked for.
    fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let id = window.window_handle().window_id();
        if !super::file_chooser::keeps_open_for_chooser(&self.owner, id, cx) {
            self.leave(window, cx);
        }
    }

    /// Escape closes what is open above the window, then leaves the field being typed in,
    /// then closes the window: one press too many must not lose the rules.
    fn escape(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.menu.take().is_some() {
        } else if self.editing.take().is_some() {
            window.focus(&self.table_focus, cx);
        } else if std::mem::take(&mut self.rename_next) {
        } else if matches!(self.banner, Some(banner::Banner::Replace(_))) {
            self.keep_recipe(window, cx);
        } else if self.naming.is_some() {
            self.stop_naming(window, cx);
        } else if let Some(progress) = &self.publishing {
            progress.cancel();
        } else if self.banner.take().is_some() {
        } else if self.is_typing(window, cx) {
            window.focus(&self.focus, cx);
        } else {
            self.close(window, cx);
        }
        cx.notify();
    }

    fn is_typing(&self, window: &Window, cx: &App) -> bool {
        let mut inputs = self.inputs.values();
        inputs.any(|input| input.read(cx).focus_handle.is_focused(window))
    }

    fn template_of(action: &Action) -> Option<bool> {
        action.template()?;
        Some(matches!(action, Action::Replace { regex: true, .. }))
    }
}
