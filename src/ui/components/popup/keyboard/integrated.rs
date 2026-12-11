//! A menu drawn inside its window, where no menu window can open (X11), takes the keys a
//! menu window would: the arrows, Home, End, Tab, Enter, Space, Left, Right and Escape
//! walk its rows, other plain keys go nowhere, and Ctrl, Alt, F2, Delete and F5 reach the
//! window. A field of the menu that holds the focus keeps its keys.
use super::{key_at, pointer_at, NavKey, Navigation, Navigations};
use gpui::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

thread_local! {
    /// The menu whose rows are being drawn.
    static CURRENT: RefCell<Option<NavKey>> = const { RefCell::new(None) };
    /// Menus no longer drawn, whose rows are forgotten.
    static RETIRED: RefCell<Vec<NavKey>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn current() -> Option<NavKey> {
    CURRENT.with(|current| current.borrow().clone())
}

fn within<R>(key: &NavKey, f: impl FnOnce() -> R) -> R {
    let outer = CURRENT.with(|current| current.replace(Some(key.clone())));
    let result = f();
    CURRENT.with(|current| *current.borrow_mut() = outer);
    result
}

/// Lives in the menu element's state, so as long as the menu is drawn.
struct Shown {
    key: NavKey,
    /// Holds the menu's fields, which keep their keys.
    focus: FocusHandle,
    /// Where it was drawn last.
    bounds: std::cell::Cell<Bounds<Pixels>>,
    /// Whether its window was active since it opened.
    was_active: std::cell::Cell<bool>,
}
impl Drop for Shown {
    fn drop(&mut self) {
        let key = self.key.clone();
        RETIRED.with(|retired| retired.borrow_mut().push(key));
    }
}

/// The menu each window drew last, on top of the others: it takes the keys.
#[derive(Default)]
struct Topmost(HashMap<WindowId, (Weak<Shown>, Close)>);
impl Global for Topmost {}

type Close = Rc<dyn Fn(&mut Window, &mut App)>;

struct Intercepting;
impl Global for Intercepting {}

/// Draws `child`, a menu that `close` closes, inside its window, its rows walked with the
/// keyboard as a menu window's. Inside another such menu, or in a menu window, it only
/// draws `child`.
pub(crate) fn integrated(
    id: impl Into<ElementId>,
    close: Close,
    child: impl IntoElement,
) -> Integrated {
    Integrated {
        id: id.into(),
        close,
        child: child.into_any_element(),
    }
}

pub(crate) struct Integrated {
    id: ElementId,
    close: Close,
    child: AnyElement,
}

fn nav_key(window: &Window, id: Option<&GlobalElementId>) -> NavKey {
    (window.window_handle().window_id(), id.cloned())
}

impl Element for Integrated {
    /// Whether it walks the rows: not inside another menu.
    type RequestLayoutState = bool;
    type PrepaintState = ();

    fn id(&self) -> Option<ElementId> {
        Some(self.id.clone())
    }

    fn source_location(&self) -> Option<&'static std::panic::Location<'static>> {
        None
    }

    fn request_layout(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        window: &mut Window,
        cx: &mut App,
    ) -> (LayoutId, bool) {
        if current().is_some() || super::super::is_menu(window, cx) {
            return (self.child.request_layout(window, cx), false);
        }
        let navigations = &mut cx.default_global::<Navigations>().0;
        for key in RETIRED.with(|retired| std::mem::take(&mut *retired.borrow_mut())) {
            navigations.remove(&key);
        }
        let key = nav_key(window, id);
        // A menu the keyboard opened starts on its first row, as a menu window.
        let keyboard = window.last_input_was_keyboard();
        navigations
            .entry(key.clone())
            .or_insert_with(|| Navigation {
                selected: keyboard.then_some(0),
                ..Default::default()
            })
            .rows
            .clear();
        let layout = within(&key, || self.child.request_layout(window, cx));
        (layout, true)
    }

    fn prepaint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        walked: &mut bool,
        window: &mut Window,
        cx: &mut App,
    ) {
        if !*walked {
            self.child.prepaint(window, cx);
            return;
        }
        let key = nav_key(window, id);
        let shown = match id {
            Some(id) => window.with_element_state(id, |shown: Option<Rc<Shown>>, _| {
                let shown = shown.unwrap_or_else(|| {
                    Rc::new(Shown {
                        key: key.clone(),
                        focus: cx.focus_handle(),
                        bounds: Default::default(),
                        was_active: Default::default(),
                    })
                });
                (shown.clone(), shown)
            }),
            None => return,
        };
        shown.bounds.set(bounds);
        // Another window taking the activation closes the menu, as a menu window's grab.
        if window.is_window_active() {
            shown.was_active.set(true);
        } else if shown.was_active.replace(false) {
            let close = self.close.clone();
            window.defer(cx, move |window, cx| close(window, cx));
        }
        window.set_focus_handle(&shown.focus, cx);
        // Lists draw their rows here.
        within(&key, || self.child.prepaint(window, cx));
        intercept(cx);
        cx.default_global::<Topmost>().0.insert(
            window.window_handle().window_id(),
            (Rc::downgrade(&shown), self.close.clone()),
        );
    }

    fn paint(
        &mut self,
        id: Option<&GlobalElementId>,
        _: Option<&InspectorElementId>,
        bounds: Bounds<Pixels>,
        walked: &mut bool,
        _: &mut (),
        window: &mut Window,
        cx: &mut App,
    ) {
        self.child.paint(window, cx);
        if !*walked {
            return;
        }
        let key = nav_key(window, id);
        // The pointer moving over the menu takes over from the keyboard's row.
        window.on_mouse_event(move |event: &MouseMoveEvent, phase, window, cx| {
            if phase == DispatchPhase::Bubble && bounds.contains(&event.position) {
                pointer_at(&key, window, cx);
            }
        });
    }
}

fn intercept(cx: &mut App) {
    if cx.has_global::<Intercepting>() {
        return;
    }
    cx.set_global(Intercepting);
    cx.intercept_keystrokes(|event, window, cx| take(&event.keystroke, window, cx))
        .detach();
}

/// Whether a menu drawn in this window is shown elsewhere than under the pointer.
pub(crate) fn shown_apart_from_pointer(window: &Window, cx: &App) -> bool {
    cx.try_global::<Topmost>()
        .and_then(|topmost| topmost.0.get(&window.window_handle().window_id()))
        .and_then(|(shown, _)| shown.upgrade())
        .is_some_and(|shown| !shown.bounds.get().contains(&window.mouse_position()))
}

fn take(keystroke: &Keystroke, window: &mut Window, cx: &mut App) {
    let Some((shown, close)) = cx
        .try_global::<Topmost>()
        .and_then(|topmost| topmost.0.get(&window.window_handle().window_id()))
        .and_then(|(shown, close)| Some((shown.upgrade()?, close.clone())))
    else {
        return;
    };
    let modifiers = keystroke.modifiers;
    let key = keystroke.key.as_str();
    if shown.focus.contains_focused(window, cx)
        || modifiers.control
        || modifiers.alt
        || matches!(
            key,
            "f2" | "delete" | "f5" | "shift" | "control" | "alt" | "platform" | "function"
        )
    {
        return;
    }
    cx.stop_propagation();
    if modifiers.platform || modifiers.function {
        return;
    }
    let key = match key {
        "tab" if modifiers.shift => "up",
        "tab" => "down",
        key => key,
    };
    // A row holding a value takes Left before it closes the menu.
    if key == "left" && key_at(&shown.key, "left", window, cx) {
        return;
    }
    if matches!(key, "escape" | "left") {
        close(window, cx);
        window.refresh();
        return;
    }
    key_at(&shown.key, key, window, cx);
}
