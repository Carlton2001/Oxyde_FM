use super::*;
use crate::app::main_windows::OutsideTabDrop;
use crate::components::tabs::{TabDragPreview, TabDragShownElsewhere};
use crate::i18n::Message;
use crate::theme::ThemeContext;
use gpui::prelude::*;

#[derive(Default)]
struct GhostWindow {
    token: Option<EntityId>,
    handle: Option<WindowHandle<Ghost>>,
    /// It shows a tab, not files.
    tab: bool,
    /// The tab's ghost, opened as the tab is lifted, waits hidden while a strip holds
    /// the tab: opening a window costs frames, which would stop the tab mid-drag.
    hidden: bool,
    /// The files' ghost gives way to the target's own label of the drop (the taskbar).
    aside: bool,
}
impl Global for GhostWindow {}

/// What the ghost carries.
enum Content {
    Files {
        paths: Vec<String>,
        is_dir: bool,
    },
    /// A tab, held by the pointer where it took it.
    Tab {
        preview: TabDragPreview,
        grip: Point<Pixels>,
    },
}

struct Ghost {
    app: WeakEntity<OxydeApp>,
    content: Content,
    measured: Option<Size<Pixels>>,
    native: bool,
    /// What the last render showed, so pointer moves alone do not render again.
    shown: Option<Shown>,
    _subscription: Subscription,
}

/// What the ghost shows besides its items.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Shown {
    /// The drag's copy, new tab, unavailable, link, secondary and Ctrl+Shift states, and
    /// the program it is over, told apart by its name's hash.
    Files(bool, bool, bool, bool, bool, bool, u64),
    /// What releasing the tab would do, outside its window.
    Tab(Option<OutsideTabDrop>),
}

pub(super) fn shown(app: &OxydeApp) -> Shown {
    let native = app
        .file_drag_session
        .as_ref()
        .filter(|session| session.native);
    let blocked = app
        .file_drag_session
        .as_ref()
        .is_some_and(|session| session.outside && !session.ready);
    Shown::Files(
        native.map_or(app.drag_copy_mode, |session| {
            session.effect == FileDropEffect::Copy
        }),
        native.is_none() && app.drag_new_tab,
        blocked
            || native.is_some_and(|session| session.effect == FileDropEffect::None)
            || (native.is_none() && app.drag_target_refused),
        native.is_some_and(|session| session.effect == FileDropEffect::Link),
        app.drag_secondary,
        native.is_none() && app.drag_modifier_link,
        app.dragged_program().map_or(0, |name| {
            let mut hasher = std::collections::hash_map::DefaultHasher::new();
            std::hash::Hash::hash(name, &mut hasher);
            std::hash::Hasher::finish(&hasher)
        }),
    )
}

impl Ghost {
    fn current(&self, cx: &App) -> Shown {
        let app = self.app.upgrade();
        match self.content {
            Content::Tab { .. } => Shown::Tab(app.and_then(|app| app.read(cx).tab_drag_action)),
            Content::Files { .. } => app.map_or(
                Shown::Files(false, false, true, false, false, false, 0),
                |app| shown(app.read(cx)),
            ),
        }
    }
}

pub(super) fn is_open(cx: &App) -> bool {
    cx.try_global::<GhostWindow>()
        .is_some_and(|state| state.handle.is_some())
}

/// Whether a tab's ghost is open or opening, shown or not.
pub(super) fn shows_tab(cx: &App) -> bool {
    cx.try_global::<GhostWindow>()
        .is_some_and(|state| state.tab && state.token.is_some())
}

fn is_hidden(cx: &App) -> bool {
    cx.try_global::<GhostWindow>()
        .is_some_and(|state| state.hidden || state.aside)
}

/// Hides the files' ghost while the target labels the action itself, as the taskbar
/// does; the next placement once it no longer does shows it again.
pub(super) fn set_aside(aside: bool, cx: &mut App) {
    let state = cx.default_global::<GhostWindow>();
    if state.aside == aside {
        return;
    }
    state.aside = aside;
    if let Some(handle) = state.handle.filter(|_| aside) {
        let _ = handle.update(cx, |_, window, _| {
            if let Ok(raw) = HasWindowHandle::window_handle(window) {
                if let Err(error) = platform().hide_drag_window(raw.as_raw()) {
                    log::warn!("Cannot hide drag ghost: {error}");
                }
            }
        });
    }
}

/// Hides the tab's ghost, kept for when the tab leaves the strips again; GPUI draws the
/// tab meanwhile. Returns whether that drawing comes back.
pub(super) fn hide_tab(cx: &mut App) -> bool {
    let state = cx.default_global::<GhostWindow>();
    if !state.tab || state.hidden {
        return false;
    }
    state.hidden = true;
    if let Some(handle) = state.handle {
        let _ = handle.update(cx, |_, window, _| {
            if let Ok(raw) = HasWindowHandle::window_handle(window) {
                if let Err(error) = platform().hide_drag_window(raw.as_raw()) {
                    log::warn!("Cannot hide drag ghost: {error}");
                }
            }
        });
    }
    std::mem::take(&mut cx.default_global::<TabDragShownElsewhere>().0)
}

/// Shows the tab's ghost, opened hidden, showing `state`. Returns whether it takes over
/// from GPUI's drawing at once, already measured; otherwise it does once measured.
pub(super) fn show_tab(state: Shown, parent: &Window, cx: &mut App) -> bool {
    cx.default_global::<GhostWindow>().hidden = false;
    sync(true, state, parent, cx);
    let measured = cx
        .default_global::<GhostWindow>()
        .handle
        .and_then(|handle| handle.read(cx).ok())
        .is_some_and(|ghost| ghost.measured.is_some());
    measured && !std::mem::replace(&mut cx.default_global::<TabDragShownElsewhere>().0, true)
}

/// Closes the ghost if it shows a tab.
pub(super) fn close_tab(cx: &mut App) {
    if cx
        .try_global::<GhostWindow>()
        .is_some_and(|state| state.tab)
    {
        close(cx);
    }
}

pub(super) fn close(cx: &mut App) {
    cx.default_global::<TabDragShownElsewhere>().0 = false;
    let state = cx.default_global::<GhostWindow>();
    state.token = None;
    state.tab = false;
    state.hidden = false;
    state.aside = false;
    if let Some(handle) = state.handle.take() {
        let _ = handle.update(cx, |_, window, _| {
            if let Ok(raw) = HasWindowHandle::window_handle(window) {
                if let Err(error) = platform().dismiss_drag_window(raw.as_raw()) {
                    log::warn!("Cannot dismiss drag ghost: {error}");
                }
            }
        });
        // Closing a native window can synchronously enter GPUI. Defer it.
        cx.defer(move |cx| {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        });
    }
}

pub(super) fn open(
    token: EntityId,
    paths: Vec<String>,
    is_dir: bool,
    app: WeakEntity<OxydeApp>,
    parent: &Window,
    cx: &mut App,
) {
    open_with(token, None, (paths, is_dir), app, parent, cx);
}

/// Opens the ghost of the tab `preview` shows, held at `grip`, for off the tab strips:
/// GPUI draws it in its window only, under the window's edge, then not at all outside.
/// A `hidden` one waits for [`show_tab`].
pub(super) fn open_tab(
    preview: TabDragPreview,
    grip: Point<Pixels>,
    hidden: bool,
    app: WeakEntity<OxydeApp>,
    parent: &Window,
    cx: &mut App,
) {
    let Some(token) = app.upgrade().map(|app| app.entity_id()) else {
        return;
    };
    open_with(
        token,
        Some((preview, grip)),
        Default::default(),
        app,
        parent,
        cx,
    );
    let state = cx.default_global::<GhostWindow>();
    state.tab = true;
    state.hidden = hidden;
}

fn open_with(
    token: EntityId,
    tab: Option<(TabDragPreview, Point<Pixels>)>,
    (paths, is_dir): (Vec<String>, bool),
    app: WeakEntity<OxydeApp>,
    parent: &Window,
    cx: &mut App,
) {
    close(cx);
    cx.default_global::<GhostWindow>().token = Some(token);
    let topmost = tab.is_some();
    let owner = HasWindowHandle::window_handle(parent)
        .ok()
        .map(|raw| raw.as_raw());
    let origin = parent.bounds().origin;
    let rem = parent.rem_size();
    let parent = Window::window_handle(parent);
    cx.defer(move |cx| {
        if cx.default_global::<GhostWindow>().token != Some(token) {
            return;
        }
        let Some(owner) = owner else {
            return;
        };
        let Some(entity) = app.upgrade() else {
            return;
        };
        let result = cx.open_window(
            WindowOptions {
                app_id: Some(crate::APP_ID.into()),
                kind: WindowKind::PopUp,
                titlebar: None,
                focus: false,
                show: false,
                window_background: WindowBackgroundAppearance::Transparent,
                is_resizable: false,
                is_minimizable: false,
                is_movable: false,
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    origin,
                    size(rem * 28.0, rem * 5.0),
                ))),
                ..Default::default()
            },
            |window, cx| {
                window.set_rem_size(rem);
                let content = match tab {
                    Some((preview, grip)) => Content::Tab { preview, grip },
                    None => Content::Files { paths, is_dir },
                };
                cx.new(|cx| Ghost {
                    app,
                    content,
                    measured: None,
                    native: topmost,
                    shown: None,
                    _subscription: cx.observe(&entity, |ghost: &mut Ghost, _, cx| {
                        if ghost.shown != Some(ghost.current(cx)) {
                            cx.notify();
                        }
                    }),
                })
            },
        );
        match result {
            Ok(handle) => {
                let configured = handle
                    .update(cx, |_, window, _| {
                        let raw = HasWindowHandle::window_handle(window)
                            .map_err(|error| error.to_string())?;
                        platform().configure_hover_window(raw.as_raw(), owner)
                    })
                    .ok()
                    .and_then(Result::err);
                if let Some(error) = configured {
                    log::warn!("Cannot configure drag ghost: {error}");
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                } else {
                    cx.default_global::<GhostWindow>().handle = Some(handle);
                    // The window's own drawing of the tab gives way to this one.
                    let state = if topmost {
                        Shown::Tab(entity.read(cx).tab_drag_action)
                    } else {
                        shown(entity.read(cx))
                    };
                    let _ = parent.update(cx, |_, window, cx| {
                        window.refresh();
                        sync(topmost, state, window, cx);
                    });
                }
            }
            Err(error) => log::warn!("Cannot create native drag ghost: {error}"),
        }
    });
}

/// Places the ghost, rendering it again only when `state` differs from what it shows.
pub(super) fn sync(native: bool, state: Shown, parent: &Window, cx: &mut App) {
    let Some(handle) = cx.default_global::<GhostWindow>().handle else {
        return;
    };
    let hidden = is_hidden(cx);
    let rem = parent.rem_size();
    let _ = handle.update(cx, |ghost, window, cx| {
        ghost.native = native;
        if window.rem_size() != rem {
            window.set_rem_size(rem);
            cx.notify();
        }
        if !hidden {
            place(ghost, window);
        }
        if ghost.shown != Some(state) {
            cx.notify();
        }
    });
}

/// Transparent margin around the ghost for its shadow, as native tooltips reserve.
fn shadow_inset(window: &Window) -> Pixels {
    window.rem_size() * 2.0
}

fn place(ghost: &Ghost, window: &Window) {
    if let (Some(measured), Ok(raw)) = (ghost.measured, HasWindowHandle::window_handle(window)) {
        let grip = match &ghost.content {
            Content::Tab { grip, .. } => Some([grip.x.as_f32(), grip.y.as_f32()]),
            Content::Files { .. } => None,
        };
        let _ = platform().place_drag_window(
            raw.as_raw(),
            [measured.width.as_f32(), measured.height.as_f32()],
            shadow_inset(window).as_f32(),
            window.scale_factor(),
            ghost.native,
            grip,
        );
    }
}

impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let shown = self.current(cx);
        self.shown = Some(shown);
        let content = match &self.content {
            Content::Files { paths, is_dir } => {
                let Shown::Files(copy, new_tab, unavailable, link, secondary, keys, _) = shown
                else {
                    unreachable!("a files ghost shows the state of files")
                };
                let program = self
                    .app
                    .upgrade()
                    .and_then(|app| app.read(cx).dragged_program().map(str::to_owned));
                super::super::ghost_content(
                    paths,
                    *is_dir,
                    copy,
                    new_tab,
                    unavailable,
                    link,
                    secondary,
                    Some((keys, crate::app::new_link::all_linkable(paths))),
                    program,
                    cx,
                )
                .font_weight(FontWeight::NORMAL)
                .text_color(cx.theme().text)
                .into_any_element()
            }
            Content::Tab { preview, .. } => {
                let action = match shown {
                    Shown::Tab(action) => action,
                    Shown::Files(..) => None,
                };
                tab_content(preview, action, cx)
            }
        };
        MeasuredGhost {
            content,
            owner: cx.entity(),
        }
    }
}

/// The tab as it looks in its strip, held where it was taken: outside its window, what
/// releasing it would do shows under its name, the box growing down.
fn tab_content(preview: &TabDragPreview, action: Option<OutsideTabDrop>, cx: &App) -> AnyElement {
    let action = action.map(|action| match action {
        OutsideTabDrop::Join(_) => (Message::DragTabJoinWindow, true),
        OutsideTabDrop::NewWindow => (Message::MoveTabToNewWindow, true),
        OutsideTabDrop::Stay => (Message::DragUnavailable, false),
    });
    super::super::tab_ghost(preview, action, cx)
}

struct MeasuredGhost {
    content: AnyElement,
    owner: Entity<Ghost>,
}
impl Element for MeasuredGhost {
    type RequestLayoutState = Size<Pixels>;
    type PrepaintState = ();
    fn id(&self) -> Option<ElementId> {
        None
    }
    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }
    fn request_layout(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, Size<Pixels>) {
        let inset = shadow_inset(window) * 2.0;
        let content = self
            .content
            .layout_as_root(AvailableSpace::min_size(), window, cx);
        let measured = size(content.width + inset, content.height + inset);
        let style = Style {
            size: size(measured.width.into(), measured.height.into()),
            ..Default::default()
        };
        (window.request_layout(style, [], cx), measured)
    }
    fn prepaint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        measured: &mut Size<Pixels>,
        window: &mut Window,
        cx: &mut App,
    ) {
        let inset = shadow_inset(window);
        self.content.prepaint_at(point(inset, inset), window, cx);
        if self.owner.read(cx).measured != Some(*measured) {
            let owner = self.owner.clone();
            let measured = *measured;
            let handle = Window::window_handle(window);
            cx.defer(move |cx| {
                let hidden = is_hidden(cx);
                let tab = handle
                    .update(cx, |_, window, cx| {
                        owner.update(cx, |ghost, _| {
                            ghost.measured = Some(measured);
                            if hidden {
                                return None;
                            }
                            place(ghost, window);
                            matches!(ghost.content, Content::Tab { .. }).then(|| ghost.app.clone())
                        })
                    })
                    .ok()
                    .flatten();
                // Placed, a tab's ghost takes over from the drawing in its window, which
                // stays until then rather than leave nothing under the pointer.
                let current = cx
                    .try_global::<GhostWindow>()
                    .and_then(|state| state.handle)
                    .is_some_and(|current| current.window_id() == handle.window_id());
                if let Some(app) = tab.filter(|_| current) {
                    if !std::mem::replace(&mut cx.default_global::<TabDragShownElsewhere>().0, true)
                    {
                        let _ = app.update(cx, |_, cx| cx.notify());
                    }
                }
            });
        }
    }
    fn paint(
        &mut self,
        _: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        _: Bounds<Pixels>,
        _: &mut Size<Pixels>,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.content.paint(window, cx);
    }
}
