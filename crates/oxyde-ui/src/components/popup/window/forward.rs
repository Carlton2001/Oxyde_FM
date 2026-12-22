//! Sway leaves the keyboard on the window under a menu that grabs it, where Mutter and KWin give
//! it to the menu. The keys that window receives then go to its deepest menu, as they would:
//! only Ctrl, Alt, F2, Delete, F5 and the modifiers stay with the window, as a menu passes them.
use super::{depth, MenuWindow, Surfaces};
use gpui::*;

struct Forwarding;
impl Global for Forwarding {}

pub(super) fn install(cx: &mut App) {
    if cx.has_global::<Forwarding>() {
        return;
    }
    cx.set_global(Forwarding);
    cx.intercept_keystrokes(|event, window, cx| forward(&event.keystroke, window, cx))
        .detach();
}

fn forward(keystroke: &Keystroke, window: &mut Window, cx: &mut App) {
    let modifiers = keystroke.modifiers;
    if modifiers.control
        || modifiers.alt
        || matches!(
            keystroke.key.as_str(),
            "f2" | "delete" | "f5" | "shift" | "control" | "alt" | "platform" | "function"
        )
        || super::super::is_menu(window, cx)
    {
        return;
    }
    let Some(menu) = deepest(Window::window_handle(window).window_id(), cx) else {
        return;
    };
    cx.stop_propagation();
    let keystroke = keystroke.clone();
    // Once this window's dispatch is over: a row's action may update it. The menu's own view
    // stays free for the rows that read it.
    cx.defer(move |cx| {
        let _ = AnyWindowHandle::from(menu).update(cx, |_, window, cx| {
            window.dispatch_keystroke(keystroke, cx);
        });
    });
}

/// The innermost open menu that `owner` holds, through the menus between them.
fn deepest(owner: WindowId, cx: &mut App) -> Option<WindowHandle<MenuWindow>> {
    let state = cx.default_global::<Surfaces>();
    let held = |mut id: WindowId| {
        while let Some(parent) = state.logical_owners.get(&id) {
            if parent.window_id() == owner {
                return true;
            }
            id = parent.window_id();
        }
        false
    };
    let menus: Vec<_> = state
        .windows
        .values()
        .filter(|handle| held(handle.window_id()))
        .map(|&handle| (handle, depth(state, handle.window_id())))
        .collect();
    menus
        .into_iter()
        .filter(|(handle, _)| {
            handle
                .read(cx)
                .ok()
                .filter(|root| root.spec.interactive && !root.parked)
                .map(|root| root.spec.alive.clone())
                .is_some_and(|alive| alive(cx))
        })
        .max_by_key(|&(_, depth)| depth)
        .map(|(handle, _)| handle)
}
