//! A window-local tooltip session shared inside each hover region.
#[cfg(not(target_os = "windows"))]
mod anchored;
mod handover;
pub(super) mod native_window;
mod scope;

pub(crate) fn close_native_windows(cx: &mut App) {
    native_window::close_windows(cx);
}
use crate::app::OxydeApp;
use gpui::*;
pub(crate) use scope::HoverRegion;
use scope::Scope;
use std::{collections::HashMap, rc::Rc, time::Duration};

const SHOW_DELAY: Duration = Duration::from_millis(750);
const BRIDGE_DELAY: Duration = Duration::from_millis(300);
/// How long a due tooltip waits for its window to be active again, as when a menu that held
/// the keyboard closes and the compositor gives it back.
const ACTIVATION_GRACE: Duration = Duration::from_millis(1000);
/// Hiding at once would blink each time the pointer crosses the few pixels between two
/// cards. In empty space, the tooltip leaves this much later.
const GAP_DELAY: Duration = Duration::from_millis(150);
type Builder = Rc<dyn Fn(&mut Window, &mut App) -> AnyView>;

#[derive(Default)]
struct Timing {
    hovered: Option<String>,
    // A displayed session stays warm through a gap even while its view is hidden.
    warm: bool,
    revision: u64,
}

impl Timing {
    fn reset(&mut self) {
        self.revision += 1;
        self.hovered = None;
        self.warm = false;
    }
    fn enter(&mut self, key: String) -> bool {
        self.revision += 1;
        self.hovered = Some(key);
        self.warm
    }
    fn leave(&mut self, key: &str) -> bool {
        if self.hovered.as_deref() != Some(key) {
            return false;
        }
        self.revision += 1;
        self.hovered = None;
        true
    }
    fn show(&mut self, revision: u64, key: &str) -> bool {
        if self.revision != revision || self.hovered.as_deref() != Some(key) {
            return false;
        }
        self.warm = true;
        true
    }
    fn in_gap(&self, revision: u64) -> bool {
        self.revision == revision && self.hovered.is_none()
    }
    fn expire(&mut self, revision: u64) -> bool {
        if !self.in_gap(revision) {
            return false;
        }
        self.warm = false;
        true
    }
}

#[derive(Default)]
struct Session {
    scope: Option<Scope>,
    timing: Timing,
    tooltip: Option<AnyView>,
    /// The preview hidden by a gap between two items, for the next one to show dimmed
    /// while it loads. Dropped with the session, at the latest `BRIDGE_DELAY` later.
    ghost: Option<super::PreviewPixels>,
    task: Option<Task<()>>,
    /// What the hovered item looked like when its tooltip was built.
    revision: Option<(String, u64)>,
    /// The item changed under the pointer: its tooltip is built again at the next frame.
    refresh: Option<Builder>,
    /// The hovered item was built for the frame being drawn.
    drawn: bool,
}
impl Session {
    fn draw(&mut self, key: &str) {
        self.drawn |= self.timing.hovered.as_deref() == Some(key);
    }

    /// Once a frame is built, the hovered item it no longer holds: an element that goes away
    /// under the pointer never tells that the pointer left it.
    fn vanished(&mut self) -> Option<String> {
        let drawn = std::mem::take(&mut self.drawn);
        self.timing.hovered.clone().filter(|_| !drawn)
    }

    /// The tooltip to build again. A change during the delay before it shows stays noted until
    /// it does: what was prepared at the start of that delay is already out of date.
    fn due_refresh(&mut self) -> Option<Builder> {
        self.tooltip.as_ref()?;
        self.refresh.take()
    }

    /// Whether a tooltip shown is out of date.
    fn awaits_refresh(&self) -> bool {
        self.tooltip.is_some() && self.refresh.is_some()
    }

    fn clear(&mut self) {
        self.timing.reset();
        self.tooltip = None;
        self.ghost = None;
        self.scope = None;
        self.task = None;
        self.revision = None;
        self.refresh = None;
        self.drawn = false;
    }
}

#[derive(Default)]
struct Sessions {
    windows: HashMap<WindowId, Session>,
    cleanup: Option<Subscription>,
}
impl Global for Sessions {}

/// Whether tooltips of `window` are warm: one shows, or one just did and the pointer is
/// crossing to another item. What opens on a rest may then open at once, as they do.
pub(crate) fn warm(window: &Window, cx: &App) -> bool {
    cx.try_global::<Sessions>().is_some_and(|sessions| {
        sessions
            .windows
            .get(&window.window_handle().window_id())
            .is_some_and(|session| session.timing.warm)
    })
}

fn initialize(cx: &mut App) {
    if cx.default_global::<Sessions>().cleanup.is_none() {
        let subscription = cx.on_window_closed(|cx, id| {
            cx.default_global::<Sessions>().windows.remove(&id);
        });
        cx.default_global::<Sessions>().cleanup = Some(subscription);
    }
}

pub(crate) fn close_for(window: &mut Window, cx: &mut App) {
    dismiss(window, cx);
    native_window::close_for(window.window_handle().window_id(), cx);
}

pub(crate) fn dismiss(window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    native_window::hide(id, cx);
    let Some(session) = cx.default_global::<Sessions>().windows.get_mut(&id) else {
        return;
    };
    let shown = session.tooltip.is_some() || session.ghost.is_some();
    session.clear();
    // Each step of a scroll comes here: with no tooltip, nothing is to be drawn again.
    if shown {
        window.refresh();
    }
}

fn clear(window: &mut Window, cx: &mut App) {
    dismiss(window, cx);
}

fn hide_gap(revision: u64, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let hidden = cx
        .default_global::<Sessions>()
        .windows
        .get_mut(&id)
        .filter(|session| session.timing.in_gap(revision))
        .and_then(|session| session.tooltip.take());
    if let Some(view) = hidden {
        let ghost = handover::pixels(view, cx);
        if let Some(session) = cx.default_global::<Sessions>().windows.get_mut(&id) {
            session.ghost = ghost;
        }
        native_window::blank(id, cx);
        window.refresh();
    }
}

fn expire_bridge(revision: u64, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let expired = cx
        .default_global::<Sessions>()
        .windows
        .get_mut(&id)
        .is_some_and(|session| session.timing.expire(revision));
    if expired {
        // The native surface outlives the session: hide it and release its
        // retained frames too, even if no further pointer event arrives.
        clear(window, cx);
    }
}

fn publish_tooltip(view: AnyView, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let session = cx
        .default_global::<Sessions>()
        .windows
        .get_mut(&id)
        .unwrap();
    session.tooltip = Some(view);
    session.ghost = None;
    native_window::sync(window, cx);
    window.refresh();
}

fn hover(
    scope: Scope,
    key: String,
    builder: Builder,
    item_revision: Option<u64>,
    hovered: bool,
    window: &mut Window,
    cx: &mut App,
) {
    let id = window.window_handle().window_id();
    // An inactive window only defers the delay: see `ACTIVATION_GRACE`.
    if hovered && !scope.holds(window, cx) {
        clear(window, cx);
        return;
    }
    let menu_open = hovered && scope.menu_open(cx);
    let session = cx
        .default_global::<Sessions>()
        .windows
        .entry(id)
        .or_default();
    if hovered {
        if session.scope.as_ref().map(|s| &s.tag) != Some(&scope.tag) {
            session.clear();
        }
        session.scope = Some(scope.clone());
        session.task = None;
        session.revision = item_revision.map(|revision| (key.clone(), revision));
        session.refresh = None;
        let mut immediate = session.timing.enter(key.clone());
        if menu_open {
            // Shown at once, the tooltip then bridges to the next entry as any other.
            session.timing.warm = true;
            immediate = true;
        }
        let revision = session.timing.revision;
        if immediate && scope::active(window, cx) {
            let tooltip = builder(window, cx);
            handover::replace(scope, key, revision, tooltip, window, cx);
        } else {
            // Prepare during the initial hover delay, without publishing a
            // metadata-only bubble. The cancellable task owns the pending view.
            let tooltip = builder(window, cx);
            if let Ok(view) = tooltip.clone().downcast::<super::Tooltip>() {
                view.update(cx, |tooltip, cx| {
                    // Image/PDF assets are lazy: construction alone does not
                    // start their worker load. Fetch without waiting for it.
                    tooltip.ready_for_initial_display(cx);
                });
            }
            let deadline = std::time::Instant::now() + SHOW_DELAY + ACTIVATION_GRACE;
            let task = window.spawn(cx, async move |cx| {
                cx.background_executor().timer(SHOW_DELAY).await;
                loop {
                    let done = cx
                        .update(|window, cx| {
                            let current = cx
                                .default_global::<Sessions>()
                                .windows
                                .get(&id)
                                .is_some_and(|session| {
                                    session.timing.revision == revision
                                        && session.timing.hovered.as_deref() == Some(&key)
                                });
                            if !current {
                                return true;
                            }
                            if !scope.holds(window, cx) {
                                clear(window, cx);
                                return true;
                            }
                            if !scope::active(window, cx) {
                                if std::time::Instant::now() < deadline {
                                    return false;
                                }
                                clear(window, cx);
                                return true;
                            }
                            if let Ok(view) = tooltip.clone().downcast::<super::Tooltip>() {
                                if !view
                                    .update(cx, |tooltip, cx| tooltip.ready_for_initial_display(cx))
                                {
                                    return false;
                                }
                            }
                            let session = cx
                                .default_global::<Sessions>()
                                .windows
                                .get_mut(&id)
                                .unwrap();
                            if !session.timing.show(revision, &key) {
                                return true;
                            }
                            publish_tooltip(tooltip.clone(), window, cx);
                            true
                        })
                        .unwrap_or(true);
                    if done {
                        break;
                    }
                    cx.background_executor()
                        .timer(Duration::from_millis(16))
                        .await;
                }
            });
            cx.default_global::<Sessions>()
                .windows
                .get_mut(&id)
                .unwrap()
                .task = Some(task);
        }
    } else {
        leave(&scope, &key, window, cx);
    }
}

/// The pointer is no longer over `key`, or `key` is no longer there.
fn leave(scope: &Scope, key: &str, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let Some(session) = cx.default_global::<Sessions>().windows.get_mut(&id) else {
        return;
    };
    if session.scope.as_ref().map(|s| &s.tag) != Some(&scope.tag) || !session.timing.leave(key) {
        return;
    }
    session.task = None;
    if !session.timing.warm {
        session.clear();
        return;
    }
    let revision = session.timing.revision;
    let task = window.spawn(cx, async move |cx| {
        cx.background_executor().timer(GAP_DELAY).await;
        let _ = cx.update(|window, cx| hide_gap(revision, window, cx));
        cx.background_executor()
            .timer(BRIDGE_DELAY - GAP_DELAY)
            .await;
        let _ = cx.update(|window, cx| {
            expire_bridge(revision, window, cx);
        });
    });
    cx.default_global::<Sessions>()
        .windows
        .get_mut(&id)
        .unwrap()
        .task = Some(task);
    window.refresh();
}

/// Ends the hover of an item gone from `region` under the pointer.
fn leave_vanished(region: &HoverRegion, window: &mut Window, cx: &mut App) {
    let id = window.window_handle().window_id();
    let Some(session) = cx.default_global::<Sessions>().windows.get_mut(&id) else {
        return;
    };
    let Some(scope) = session.scope.clone().filter(|s| s.region == *region) else {
        return;
    };
    if let Some(key) = session.vanished() {
        // A frame being drawn cannot ask for the next one. The item that took the place may
        // be hovered by then, and keeps the session.
        window.defer(cx, move |window, cx| leave(&scope, &key, window, cx));
    }
}

pub(crate) trait SharedTooltipExt {
    fn shared_tooltip(
        self,
        owner: Entity<OxydeApp>,
        region: HoverRegion,
        key: String,
        cx: &mut App,
        builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self;
    /// `revision` changes with what the tooltip shows of the item: a change while it
    /// is shown builds it again.
    fn file_tooltip(
        self,
        owner: Entity<OxydeApp>,
        pane: String,
        key: String,
        revision: u64,
        cx: &mut App,
        builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self;
}

impl SharedTooltipExt for Stateful<Div> {
    fn file_tooltip(
        self,
        owner: Entity<OxydeApp>,
        pane: String,
        key: String,
        revision: u64,
        cx: &mut App,
        builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        let builder: Builder = Rc::new(builder);
        if note_revision(&key, revision, &builder, cx) {
            // The key is the item's path: its preview is read again too.
            super::invalidate_media_preview(&key, cx);
        }
        register(
            self,
            owner,
            HoverRegion::Files(pane),
            key,
            Some(revision),
            builder,
            cx,
        )
    }

    fn shared_tooltip(
        self,
        owner: Entity<OxydeApp>,
        region: HoverRegion,
        key: String,
        cx: &mut App,
        builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static,
    ) -> Self {
        register(self, owner, region, key, None, Rc::new(builder), cx)
    }
}

/// A hovered item drawn again with other contents asks its tooltip to follow;
/// `true` when it did.
fn note_revision(key: &str, revision: u64, builder: &Builder, cx: &mut App) -> bool {
    let mut changed = false;
    for session in cx.default_global::<Sessions>().windows.values_mut() {
        let Some((hovered, shown)) = &mut session.revision else {
            continue;
        };
        if hovered == key && *shown != revision && session.timing.hovered.as_deref() == Some(key) {
            *shown = revision;
            session.refresh = Some(builder.clone());
            changed = true;
        }
    }
    changed
}

fn register(
    element: Stateful<Div>,
    owner: Entity<OxydeApp>,
    region: HoverRegion,
    key: String,
    item_revision: Option<u64>,
    builder: Builder,
    cx: &mut App,
) -> Stateful<Div> {
    initialize(cx);
    for session in cx.default_global::<Sessions>().windows.values_mut() {
        let hovered = session.scope.as_ref();
        if hovered.is_some_and(|s| s.region == region && s.owner.entity_id() == owner.entity_id()) {
            session.draw(&key);
        }
    }
    let owner = owner.downgrade();
    element
        .on_hover(move |hovered, window, cx| {
            let Some(owner) = owner.upgrade() else {
                clear(window, cx);
                return;
            };
            let Some(scope) = Scope::new(&owner, &region, cx) else {
                return;
            };
            hover(
                scope.clone(),
                key.clone(),
                builder.clone(),
                item_revision,
                *hovered,
                window,
                cx,
            )
        })
        .on_mouse_down(MouseButton::Left, |_, window, cx| clear(window, cx))
        .on_mouse_down(MouseButton::Right, |_, window, cx| clear(window, cx))
}

/// Gaps hide the tooltip immediately while keeping the session warm briefly.
/// Leaving the list, navigation, scrolling or a context menu ends the session.
pub(crate) fn container(
    owner: Entity<OxydeApp>,
    pane: String,
    top: Pixels,
    bottom: Pixels,
    cx: &mut App,
) -> impl IntoElement {
    region_container(owner, HoverRegion::Files(pane), top, bottom, cx)
}

pub(crate) fn region_container(
    owner: Entity<OxydeApp>,
    region: HoverRegion,
    top: Pixels,
    bottom: Pixels,
    cx: &mut App,
) -> impl IntoElement {
    initialize(cx);
    let owner = owner.downgrade();
    let follow_region = region.clone();
    canvas(
        move |bounds, window, cx| {
            let Some(owner) = owner.upgrade() else {
                clear(window, cx);
                return;
            };
            let Some(scope) = Scope::new(&owner, &region, cx) else {
                return;
            };
            let id = window.window_handle().window_id();
            let session = cx
                .default_global::<Sessions>()
                .windows
                .entry(id)
                .or_default();
            let Some(active) = session.scope.clone() else {
                return;
            };
            // Another region's container also releases a session whose own
            // container disappeared, for example when the tree is collapsed.
            if !active.holds(window, cx) {
                clear(window, cx);
                return;
            }
            if !active.same_region(&scope) {
                return;
            }
            if active.tag != scope.tag || !bounds.contains(&window.mouse_position()) {
                clear(window, cx);
                return;
            }
            // The hovered item changed while its tooltip shows: build it again.
            let session = cx
                .default_global::<Sessions>()
                .windows
                .get_mut(&id)
                .unwrap();
            if let Some(builder) = session.due_refresh() {
                let (key, revision) = (session.timing.hovered.clone(), session.timing.revision);
                if let Some(key) = key {
                    let view = builder(window, cx);
                    handover::replace(active.clone(), key, revision, view, window, cx);
                }
            }
            let session = cx.default_global::<Sessions>().windows.get(&id).unwrap();
            if let Some(view) = session.tooltip.clone() {
                if native_window::present(&view, window, cx) {
                    return;
                }
                let tag = scope.tag.clone();
                window.set_tooltip(AnyTooltip {
                    view,
                    mouse_position: window.mouse_position(),
                    check_visible_and_update: Rc::new(move |_, window, cx| {
                        let valid = bounds.contains(&window.mouse_position())
                            && active.valid(window, cx)
                            && cx
                                .default_global::<Sessions>()
                                .windows
                                .get(&id)
                                .is_some_and(|session| {
                                    session.scope.as_ref().is_some_and(|scope| scope.tag == tag)
                                        && session.tooltip.is_some()
                                });
                        let still_current = cx
                            .default_global::<Sessions>()
                            .windows
                            .get(&id)
                            .is_some_and(|session| {
                                session.scope.as_ref().is_some_and(|scope| scope.tag == tag)
                            });
                        if !valid && still_current {
                            clear(window, cx);
                        }
                        valid
                    }),
                });
            }
        },
        move |bounds, _, window, cx| {
            // Every item of the region is built by now, wherever it stands in the tree.
            leave_vanished(&follow_region, window, cx);
            // A list builds its rows after the canvas above has read the session: what one
            // of them noted as changed is built again at the next frame.
            let id = window.window_handle().window_id();
            if cx
                .default_global::<Sessions>()
                .windows
                .get(&id)
                .is_some_and(Session::awaits_refresh)
            {
                crate::elements::redraw::at_next_frame(window);
            }
            let region = follow_region.clone();
            window.on_mouse_event(move |_: &MouseMoveEvent, phase, window, cx| {
                if phase == DispatchPhase::Bubble {
                    native_window::follow_pointer(&region, bounds, window, cx);
                }
            });
        },
    )
    .absolute()
    .left_0()
    .right_0()
    .top(top)
    .bottom(bottom)
}

#[cfg(test)]
#[path = "tests/hover_tests.rs"]
mod tests;
