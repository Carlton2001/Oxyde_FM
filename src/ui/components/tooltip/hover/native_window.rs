//! Windows prototype: reuse one passive native surface for image/PDF tooltips.
use super::Sessions;
use crate::ui::components::tooltip::Tooltip;
use gpui::*;
use raw_window_handle::HasWindowHandle;
use std::{
    collections::{HashMap, HashSet},
    time::Duration,
};

#[derive(Default)]
struct NativeWindows {
    windows: HashMap<WindowId, (WindowHandle<NativeTooltip>, Task<()>)>,
    pending: HashSet<WindowId>,
    ordinary: HashMap<WindowId, AnyView>,
    /// Windows whose surface could not be created, and when: they draw their tooltips
    /// themselves for a while, then try again, as a failure may pass.
    failed: HashMap<WindowId, std::time::Instant>,
    cleanup: Option<Subscription>,
}
impl Global for NativeWindows {}

/// How long a window without a surface waits before trying to create one again.
const SURFACE_RETRY: Duration = Duration::from_secs(30);

impl NativeWindows {
    fn has_failed(&self, id: &WindowId) -> bool {
        self.failed
            .get(id)
            .is_some_and(|since| since.elapsed() < SURFACE_RETRY)
    }
}

pub(in crate::ui::components::tooltip) fn is_surface(window: &Window, cx: &App) -> bool {
    let id = window.window_handle().window_id();
    cx.try_global::<NativeWindows>().is_some_and(|state| {
        state
            .windows
            .values()
            .any(|entry| entry.0.window_id() == id)
    })
}

fn set_native(view: &AnyView, native: bool, cx: &mut App) {
    if let Ok(view) = view.clone().downcast::<Tooltip>() {
        view.update(cx, |tooltip, cx| {
            tooltip.native_presentation = native;
            cx.notify();
        });
    }
}

pub(in crate::ui::components::tooltip) fn proxy(
    view: AnyView,
    parent: AnyWindowHandle,
    cx: &mut App,
) -> AnyView {
    let id = parent.window_id();
    #[cfg(not(target_os = "windows"))]
    if !super::anchored::available() {
        return view;
    }
    if cx.default_global::<NativeWindows>().has_failed(&id) {
        return view;
    }
    let lease = view.entity_id();
    cx.new(|cx| {
        cx.on_release(move |_, cx| {
            let state = cx.default_global::<NativeWindows>();
            if state
                .ordinary
                .get(&id)
                .is_some_and(|view| view.entity_id() == lease)
            {
                state.ordinary.remove(&id);
                hide(id, cx);
            }
        })
        .detach();
        TooltipProxy { view }
    })
    .into()
}

struct TooltipProxy {
    view: AnyView,
}
impl Render for TooltipProxy {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let id = Window::window_handle(window).window_id();
        if cx.default_global::<NativeWindows>().has_failed(&id) {
            return self.view.clone().into_any_element();
        }
        let view = self.view.clone();
        canvas(
            |_, _, _| (),
            move |_, _, window, cx| {
                let id = Window::window_handle(window).window_id();
                cx.default_global::<NativeWindows>()
                    .ordinary
                    .insert(id, view.clone());
                present(&view, window, cx);
                window.on_mouse_event(|_: &MouseMoveEvent, phase, window, cx| {
                    if phase == DispatchPhase::Bubble {
                        sync(window, cx);
                    }
                });
            },
        )
        .w(px(1.0))
        .h(px(1.0))
        .into_any_element()
    }
}

pub(super) struct NativeTooltip {
    view: Option<AnyView>,
    measured: Option<Size<Pixels>>,
    #[cfg(target_os = "windows")]
    scale: f32,
    #[cfg(not(target_os = "windows"))]
    placement: super::anchored::Placement,
}

#[cfg(not(target_os = "windows"))]
fn fixed_bounds(view: &AnyView, cx: &App) -> Option<Bounds<Pixels>> {
    view.clone()
        .downcast::<Tooltip>()
        .ok()?
        .read(cx)
        .fixed_bounds
        .as_ref()
        .map(|bounds| bounds.get())
}

fn valid_size(measured: Option<Size<Pixels>>) -> Option<Size<Pixels>> {
    measured.filter(|size| {
        size.width.as_f32().is_finite()
            && size.height.as_f32().is_finite()
            && size.width > px(0.0)
            && size.height > px(0.0)
    })
}

#[cfg(any(not(target_os = "windows"), test))]
fn visible_size(measured: Option<Size<Pixels>>, rem: Pixels) -> Size<Pixels> {
    valid_size(measured).unwrap_or_else(|| size(rem * 26.5, rem * 8.0))
}

pub(super) fn close_for(id: WindowId, cx: &mut App) {
    let state = cx.default_global::<NativeWindows>();
    state.pending.remove(&id);
    state.ordinary.remove(&id);
    let entry = state.windows.remove(&id);
    if let Some((handle, task)) = entry {
        drop(task);
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

pub(super) fn close_windows(cx: &mut App) {
    let entries = std::mem::take(&mut cx.default_global::<NativeWindows>().windows);
    for (_, (handle, task)) in entries {
        drop(task);
        let _ = handle.update(cx, |_, window, _| window.remove_window());
    }
}

#[cfg(not(target_os = "windows"))]
fn place(root: &NativeTooltip, window: &mut Window, cx: &App) {
    if let Some(view) = &root.view {
        let measured = visible_size(root.measured, window.rem_size());
        root.placement
            .apply(fixed_bounds(view, cx), measured, window);
    }
}

#[cfg(target_os = "windows")]
fn place(root: &NativeTooltip, window: &mut Window, cx: &App) {
    if let Ok(raw) = HasWindowHandle::window_handle(window) {
        // Shown only once its content is measured: placing a guessed size, then the real one,
        // made the tooltip jump, above its element for instance when the guess did not fit below.
        let Some(measured) = root.view.as_ref().and(valid_size(root.measured)) else {
            let _ = oxyde_lib::platform::platform().place_hover_window(
                raw.as_raw(),
                None,
                window.scale_factor(),
            );
            return;
        };
        let anchor = root
            .view
            .as_ref()
            .and_then(|view| view.clone().downcast::<Tooltip>().ok())
            .and_then(|view| view.read(cx).fixed_bounds.clone());
        // Centered under its element, as GTK places tooltips: the anchor narrows or widens to
        // the visible frame around the element's center. The placement flips it above only
        // when the work area ends below.
        let frame_width = measured.width - window.rem_size() * 4.0;
        let anchor = anchor.map(|bounds| {
            let bounds = bounds.get();
            let width = frame_width.max(px(1.0));
            (
                (bounds.center().x - width / 2.0).as_f32(),
                bounds.top().as_f32(),
                width.as_f32(),
                bounds.size.height.as_f32(),
            )
        });
        let _ = oxyde_lib::platform::platform().set_popup_anchor(
            raw.as_raw(),
            anchor,
            false,
            false,
            false,
        );
        let size = Some((
            measured.width.as_f32(),
            measured.height.as_f32(),
            (window.rem_size() * 2.0).as_f32(),
        ));
        if let Err(error) = oxyde_lib::platform::platform().place_hover_window(
            raw.as_raw(),
            size,
            window.scale_factor(),
        ) {
            log::warn!("Cannot place hover window: {error}");
        }
    }
}

/// Called by pointer events and content publication, never by a movement timer.
pub(super) fn sync(parent: &mut Window, cx: &mut App) {
    let id = Window::window_handle(parent).window_id();
    let handle = cx
        .default_global::<NativeWindows>()
        .windows
        .get(&id)
        .map(|entry| entry.0);
    let Some(handle) = handle else {
        return;
    };
    let session = cx
        .default_global::<Sessions>()
        .windows
        .get(&id)
        .map(|session| (session.scope.clone(), session.tooltip.clone()));
    let view =
        session.and_then(|(scope, view)| scope.filter(|scope| scope.valid(parent, cx)).and(view));
    let ordinary = cx
        .default_global::<NativeWindows>()
        .ordinary
        .get(&id)
        .cloned();
    let active = family_active(parent, cx);
    let view = if active && parent.is_window_hovered() {
        ordinary.or(view)
    } else {
        None
    };
    let rem = parent.rem_size();
    #[cfg(not(target_os = "windows"))]
    {
        // The compositor may dismiss this surface, and one anchored differently cannot be
        // moved to its new anchor: open another.
        if let Some(view) = &view {
            let wanted = super::anchored::shape(fixed_bounds(view, cx), rem * 2.0);
            if handle.read(cx).ok().map(|root| root.placement.shape) != Some(wanted) {
                hide(id, cx);
                present(view, parent, cx);
                return;
            }
        }
    }
    #[cfg(not(target_os = "windows"))]
    let pointer = parent.mouse_position();
    let (clear_frames, measure) = handle
        .update(cx, |root, window, cx| {
            #[cfg(not(target_os = "windows"))]
            root.placement.pointer.set(pointer);
            let mut cleared = false;
            let mut measure = false;
            if root.view.as_ref().map(|view| view.entity_id())
                != view.as_ref().map(|view| view.entity_id())
            {
                if let Some(old) = root.view.take() {
                    set_native(&old, false, cx);
                } else if cfg!(target_os = "windows") {
                    // Hidden: the previous size must not place the new content.
                    root.measured = None;
                    measure = view.is_some();
                }
                root.view = view;
                cleared = root.view.is_none();
                if let Some(view) = &root.view {
                    set_native(view, true, cx);
                }
                cx.notify();
                window.refresh();
            }
            if window.rem_size() != rem {
                window.set_rem_size(rem);
                window.refresh();
            }
            place(root, window, cx);
            (cleared, measure)
        })
        .unwrap_or((false, false));
    if clear_frames {
        clear_hidden_frames(handle, cx);
    }
    if measure {
        measure_hidden(handle, cx);
    }
}

/// A hidden HWND receives no WM_PAINT: lay its content out once so `MeasuredContent` publishes
/// the size before the first show. The frame is presented when the window appears.
fn measure_hidden(handle: WindowHandle<NativeTooltip>, cx: &mut App) {
    cx.defer(move |cx| {
        let _ = AnyWindowHandle::from(handle).update(cx, |view, window, cx| {
            let waiting = view.downcast::<NativeTooltip>().is_ok_and(|root| {
                let root = root.read(cx);
                root.view.is_some() && root.measured.is_none()
            });
            if waiting {
                window.draw(cx).clear(cx);
            }
        });
    });
}

pub(super) fn follow_pointer(
    region: &super::HoverRegion,
    bounds: Bounds<Pixels>,
    parent: &mut Window,
    cx: &mut App,
) {
    let id = Window::window_handle(parent).window_id();
    let owns_session = cx
        .default_global::<Sessions>()
        .windows
        .get(&id)
        .is_some_and(|session| {
            session
                .scope
                .as_ref()
                .is_some_and(|scope| &scope.region == region)
        });
    if !owns_session {
        return;
    }
    if bounds.contains(&parent.mouse_position()) {
        sync(parent, cx);
    } else {
        super::clear(parent, cx);
    }
}

/// Where the system puts the pointer in `parent`'s client area.
fn live_pointer(parent: &Window) -> Option<Point<Pixels>> {
    let raw = HasWindowHandle::window_handle(parent).ok()?;
    let [x, y] = oxyde_lib::platform::platform().cursor_client_position(raw.as_raw())?;
    let scale = parent.scale_factor().max(0.1);
    Some(point(px(x as f32 / scale), px(y as f32 / scale)))
}

/// The live pointer no longer matches the last position GPUI received.
fn strayed(live: Point<Pixels>, parent: &Window) -> bool {
    let known = parent.mouse_position();
    let tolerance = parent.rem_size();
    !parent.is_window_hovered()
        || (live.x - known.x).abs() > tolerance
        || (live.y - known.y).abs() > tolerance
}

/// The pointer strayed, or left the source of an anchored tooltip.
fn pointer_left(view: &AnyView, live: Point<Pixels>, parent: &Window, cx: &App) -> bool {
    let anchor = view
        .clone()
        .downcast::<Tooltip>()
        .ok()
        .and_then(|view| view.read(cx).fixed_bounds.clone());
    anchor.is_some_and(|bounds| !bounds.get().contains(&live)) || strayed(live, parent)
}

/// Between two items of a session. Wayland has no hidden popup, and opening one costs
/// several frames, so the surface stays open and empty until the session ends.
pub(super) fn blank(id: WindowId, cx: &mut App) {
    #[cfg(target_os = "windows")]
    hide(id, cx);
    #[cfg(not(target_os = "windows"))]
    {
        let handle = cx
            .default_global::<NativeWindows>()
            .windows
            .get(&id)
            .map(|entry| entry.0);
        if let Some(handle) = handle {
            let cleared = handle
                .update(cx, |root, _, cx| {
                    let view = root.view.take();
                    if let Some(view) = &view {
                        set_native(view, false, cx);
                        cx.notify();
                    }
                    view.is_some()
                })
                .unwrap_or(false);
            if cleared {
                clear_hidden_frames(handle, cx);
            }
        }
    }
}

#[cfg(not(target_os = "windows"))]
pub(super) fn hide(id: WindowId, cx: &mut App) {
    let state = cx.default_global::<NativeWindows>();
    state.pending.remove(&id);
    if let Some((handle, task)) = state.windows.remove(&id) {
        drop(task);
        let _ = handle.update(cx, |root, window, cx| {
            if let Some(view) = root.view.take() {
                set_native(&view, false, cx);
            }
            window.remove_window();
        });
    }
}

#[cfg(target_os = "windows")]
pub(super) fn hide(id: WindowId, cx: &mut App) {
    let handle = cx
        .default_global::<NativeWindows>()
        .windows
        .get(&id)
        .map(|entry| entry.0);
    if let Some(handle) = handle {
        let cleared = handle
            .update(cx, |root, window, cx| {
                let cleared = root.view.is_some();
                if let Some(view) = root.view.take() {
                    set_native(&view, false, cx);
                }
                if let Ok(handle) = window.window_handle() {
                    let _ = oxyde_lib::platform::platform().place_hover_window(
                        handle.as_raw(),
                        None,
                        root.scale,
                    );
                }
                cleared
            })
            .unwrap_or(false);
        if cleared {
            clear_hidden_frames(handle, cx);
        }
    }
}

fn clear_hidden_frames(handle: WindowHandle<NativeTooltip>, cx: &mut App) {
    // Hidden HWNDs receive no WM_PAINT. Both GPUI frame buffers can retain
    // image elements, preview entities and the video cancellation owner.
    // Use the untyped handle so drawing can borrow the root entity again.
    cx.defer(move |cx| {
        let _ = AnyWindowHandle::from(handle).update(cx, |view, window, cx| {
            let hidden = view
                .downcast::<NativeTooltip>()
                .is_ok_and(|root| root.read(cx).view.is_none());
            if hidden {
                window.refresh();
                window.draw(cx).clear(cx);
                window.draw(cx).clear(cx);
            }
        });
    });
}

/// Whether the tooltip's window looks active (see `scope::active`). A menu never takes
/// activation: its form's stands for it, else its tooltips would be cleared at every check.
fn family_active(parent: &Window, cx: &mut App) -> bool {
    super::scope::active(parent, cx)
        || crate::ui::components::popup::owner(parent, cx).is_some_and(|owner| {
            owner
                .update(cx, |_, window, _| window.is_window_activated())
                .unwrap_or(false)
        })
}

fn dismiss_invalid_session(parent: &mut Window, cx: &mut App) {
    let id = Window::window_handle(parent).window_id();
    let (scope, shared, pending) = cx
        .default_global::<Sessions>()
        .windows
        .get(&id)
        .map(|session| {
            (
                session.scope.clone(),
                session.scope.is_some() || session.tooltip.is_some() || session.task.is_some(),
                session.tooltip.is_none() && session.task.is_some(),
            )
        })
        .unwrap_or_default();
    let view = cx
        .default_global::<NativeWindows>()
        .ordinary
        .get(&id)
        .cloned();
    let ordinary = view.is_some();
    // Once cleared, the idle timer must not refresh the owner every 100 ms.
    if !shared && !ordinary {
        return;
    }
    // Leaving through a window edge or a non-client area may deliver no move.
    if let Some(live) = live_pointer(parent) {
        if view.is_some_and(|view| pointer_left(&view, live, parent, cx)) {
            cx.default_global::<NativeWindows>().ordinary.remove(&id);
            // A shared session started on the item entered (a rail entry after a menu
            // button) keeps its delay while the pointer is still where GPUI saw it last:
            // the surface shows that session's tooltip, or stays blank until it does.
            if !strayed(live, parent) && scope.as_ref().is_some_and(|scope| scope.holds(parent, cx))
            {
                sync(parent, cx);
            } else {
                super::clear(parent, cx);
            }
            return;
        }
        // The rail lies against the window edge, which the pointer may cross unreported.
        let rail = scope
            .as_ref()
            .is_some_and(|scope| scope.region == super::HoverRegion::Rail);
        if !ordinary && rail && strayed(live, parent) {
            super::clear(parent, cx);
            return;
        }
    }
    if !parent.is_window_hovered()
        || (!ordinary && !scope.is_some_and(|scope| scope.holds(parent, cx)))
    {
        // Hiding alone leaves Sessions.tooltip and its decoder alive.
        cx.default_global::<NativeWindows>().ordinary.remove(&id);
        super::clear(parent, cx);
        return;
    }
    if !family_active(parent, cx) {
        cx.default_global::<NativeWindows>().ordinary.remove(&id);
        // A tooltip still in its delay waits for the window to be active again.
        if pending {
            hide(id, cx);
            parent.refresh();
        } else {
            super::clear(parent, cx);
        }
    }
}

pub(super) fn present(view: &AnyView, parent: &mut Window, cx: &mut App) -> bool {
    #[cfg(target_os = "windows")]
    let _ = view;
    #[cfg(not(target_os = "windows"))]
    if !super::anchored::available() {
        return false;
    }
    // Opening means a new surface here, not showing a hidden one.
    #[cfg(not(target_os = "windows"))]
    if !family_active(parent, cx) || !parent.is_window_hovered() {
        return !cx
            .default_global::<NativeWindows>()
            .has_failed(&Window::window_handle(parent).window_id());
    }
    #[cfg(not(target_os = "windows"))]
    let (fixed, pointer) = (fixed_bounds(view, cx), parent.mouse_position());
    let id = Window::window_handle(parent).window_id();
    let state = cx.default_global::<NativeWindows>();
    if state.has_failed(&id) {
        return false;
    }
    if state.windows.contains_key(&id) {
        let parent = Window::window_handle(parent);
        cx.defer(move |cx| {
            let _ = parent.update(cx, |_, window, cx| sync(window, cx));
        });
        return true;
    }
    if !state.pending.insert(id) {
        return true;
    }
    if state.cleanup.is_none() {
        let cleanup = cx.on_window_closed(|cx, id| {
            let entry = cx.default_global::<NativeWindows>().windows.remove(&id);
            cx.default_global::<NativeWindows>().pending.remove(&id);
            cx.default_global::<NativeWindows>().failed.remove(&id);
            cx.default_global::<NativeWindows>().ordinary.remove(&id);
            if let Some((handle, _)) = entry {
                let _ = handle.update(cx, |_, window, _| window.remove_window());
            }
        });
        cx.default_global::<NativeWindows>().cleanup = Some(cleanup);
    }
    #[cfg(target_os = "windows")]
    let owner = parent.window_handle().ok().map(|handle| handle.as_raw());
    let parent_handle = Window::window_handle(parent);
    let rem = parent.rem_size();
    #[cfg(target_os = "windows")]
    let scale = parent.scale_factor();
    cx.defer(move |cx| {
        if !cx.default_global::<NativeWindows>().pending.contains(&id) {
            return;
        }
        let result = (|| -> Result<WindowHandle<NativeTooltip>, String> {
            parent_handle
                .update(cx, |_, _, _| ())
                .map_err(|error| error.to_string())?;
            #[cfg(target_os = "windows")]
            let origin = parent_handle
                .update(cx, |_, parent, _| parent.bounds().origin)
                .map_err(|error| error.to_string())?;
            #[cfg(target_os = "windows")]
            let owner = owner.ok_or_else(|| "Missing hover owner".to_string())?;
            #[cfg(target_os = "windows")]
            let (kind, bounds) = (
                WindowKind::PopUp,
                Bounds::new(origin, size(px(424.0), px(544.0))),
            );
            #[cfg(not(target_os = "windows"))]
            let (kind, bounds) = (
                WindowKind::AnchoredPopup(super::anchored::options(
                    parent_handle,
                    fixed,
                    pointer,
                    rem * 2.0,
                )),
                Bounds::new(Point::default(), visible_size(None, rem)),
            );
            let handle = cx
                .open_window(
                    WindowOptions {
                        app_id: Some(crate::ui::APP_ID.into()),
                        kind,
                        titlebar: None,
                        focus: false,
                        show: cfg!(not(target_os = "windows")),
                        window_background: WindowBackgroundAppearance::Transparent,
                        is_resizable: false,
                        is_minimizable: false,
                        is_movable: false,
                        window_bounds: Some(WindowBounds::Windowed(bounds)),
                        ..Default::default()
                    },
                    |window, cx| {
                        window.set_rem_size(rem);
                        // Clicks and the pointer go through to the window beneath.
                        #[cfg(not(target_os = "windows"))]
                        window.set_input_region(Some(&[]));
                        cx.new(|_| NativeTooltip {
                            view: None,
                            measured: None,
                            #[cfg(target_os = "windows")]
                            scale,
                            #[cfg(not(target_os = "windows"))]
                            placement: super::anchored::Placement::new(
                                super::anchored::shape(fixed, rem * 2.0),
                                pointer,
                                rem * 2.0,
                            ),
                        })
                    },
                )
                .map_err(|error| error.to_string())?;
            #[cfg(target_os = "windows")]
            {
                let configured = handle
                    .update(cx, |_, window, _| {
                        let raw = HasWindowHandle::window_handle(window)
                            .map_err(|error| error.to_string())?;
                        oxyde_lib::platform::platform().configure_hover_window(raw.as_raw(), owner)
                    })
                    .map_err(|error| error.to_string())?;
                if let Err(error) = configured {
                    let _ = handle.update(cx, |_, window, _| window.remove_window());
                    return Err(error);
                }
            }
            Ok(handle)
        })();
        cx.default_global::<NativeWindows>().pending.remove(&id);
        match result {
            Ok(handle) => {
                // Only invalidate a hidden/left/deactivated session here. Movement,
                // content and measured-size changes are event-driven.
                let task = cx.spawn(async move |cx| loop {
                    cx.background_executor()
                        .timer(Duration::from_millis(100))
                        .await;
                    let alive = cx.update(|cx| {
                        parent_handle
                            .update(cx, |_, parent, cx| dismiss_invalid_session(parent, cx))
                            .is_ok()
                    });
                    if !alive {
                        break;
                    }
                });
                cx.default_global::<NativeWindows>()
                    .windows
                    .insert(id, (handle, task));
                let _ = parent_handle.update(cx, |_, parent, cx| sync(parent, cx));
            }
            Err(error) => {
                log::warn!("Native hover preview unavailable: {error}");
                cx.default_global::<NativeWindows>()
                    .failed
                    .insert(id, std::time::Instant::now());
                let _ = parent_handle.update(cx, |_, window, _| window.refresh());
            }
        }
    });
    true
}

impl Render for NativeTooltip {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let content = match &self.view {
            Some(view) => view.clone().into_any_element(),
            None => div().into_any_element(),
        };
        MeasuredContent {
            content,
            owner: cx.entity(),
            // Reserve transparent space for the same soft shadow as internal
            // tooltips. The native DWM decoration remains disabled.
            inset: if self.view.is_some() {
                window.rem_size() * 2.0
            } else {
                px(0.0)
            },
        }
    }
}

struct MeasuredContent {
    content: AnyElement,
    owner: Entity<NativeTooltip>,
    inset: Pixels,
}
impl Element for MeasuredContent {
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
        let content_size = self
            .content
            .layout_as_root(AvailableSpace::min_size(), window, cx);
        let measured = size(
            content_size.width + self.inset * 2.0,
            content_size.height + self.inset * 2.0,
        );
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
        self.content
            .prepaint_at(point(self.inset, self.inset), window, cx);
        // Before this frame is presented, which would otherwise cut the new content at the
        // size of the previous one.
        #[cfg(not(target_os = "windows"))]
        {
            let root = self.owner.read(cx);
            if let Some(view) = root
                .view
                .as_ref()
                .filter(|_| measured.width > px(0.0) && measured.height > px(0.0))
            {
                root.placement
                    .apply(fixed_bounds(view, cx), *measured, window);
            }
        }
        if measured.width > px(0.0)
            && measured.height > px(0.0)
            && self.owner.read(cx).measured != Some(*measured)
        {
            let owner = self.owner.clone();
            let measured = *measured;
            let handle = Window::window_handle(window);
            cx.defer(move |cx| {
                owner.update(cx, |root, _| root.measured = Some(measured));
                let _ = handle.update(cx, |_, window, cx| {
                    let root = owner.read(cx);
                    place(root, window, cx);
                });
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

#[cfg(test)]
#[path = "../tests/native_dimensions.rs"]
mod tests;

#[cfg(all(test, target_os = "windows"))]
#[path = "../tests/native_lifetimes.rs"]
mod lifetime_tests;
