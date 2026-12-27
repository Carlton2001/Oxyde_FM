//! Kept menus: once closed, their window stays hidden instead of being destroyed, and shows
//! again without the delay of creating a window, as the tooltips' surface does. Windows hides a
//! popup window and shows it again where asked; a Wayland popup cannot outlive its grab.
use super::{close_for, restore, watch, Key, MenuWindow, Surfaces};
use gpui::*;
use raw_window_handle::HasWindowHandle;

pub(super) const SUPPORTED: bool = cfg!(target_os = "windows");

/// How a kept menu is asked for: shown, or only created hidden ahead of its first opening.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Keep {
    Show,
    Prepare,
}

/// Whether preparing the window of `key` waits: it exists, or another window is being created.
/// Each creation holds the UI thread for a while: one per frame.
pub(super) fn waits(key: &Key, cx: &mut App) -> bool {
    let state = cx.default_global::<Surfaces>();
    state.windows.contains_key(key) || state.parked.contains_key(key) || !state.pending.is_empty()
}

/// Files a window created ahead of its first opening among the parked ones, then lets its
/// window draw again: the next one to prepare waits for this one, one creation per frame.
pub(super) fn store(key: Key, handle: WindowHandle<MenuWindow>, cx: &mut App) {
    let parent = handle
        .update(cx, |root, _, _| {
            root.parked = true;
            root.spec.parent
        })
        .ok();
    cx.default_global::<Surfaces>().parked.insert(key, handle);
    if let Some(parent) = parent {
        let _ = parent.update(cx, |_, window, _| window.refresh());
    }
}

/// The window of `id` in `parent` once created, open or parked: what a kept menu's
/// submenu is prepared from.
pub(crate) fn created(
    parent: AnyWindowHandle,
    id: SharedString,
    cx: &App,
) -> Option<AnyWindowHandle> {
    let state = cx.try_global::<Surfaces>()?;
    let key = (parent.window_id(), id);
    state
        .windows
        .get(&key)
        .or_else(|| state.parked.get(&key))
        .map(|handle| (*handle).into())
}

/// Destroys the kept window of `key` when it was created for another owner.
#[cfg(target_os = "windows")]
pub(super) fn release_reowned(key: &Key, owner: raw_window_handle::RawWindowHandle, cx: &mut App) {
    let state = cx.default_global::<Surfaces>();
    let Some(handle) = state
        .windows
        .get(key)
        .or_else(|| state.parked.get(key))
        .copied()
    else {
        return;
    };
    if handle
        .read(cx)
        .is_ok_and(|root| root.spec.raw_parent == owner)
    {
        return;
    }
    let state = cx.default_global::<Surfaces>();
    state.windows.remove(key);
    state.parked.remove(key);
    let _ = handle.update(cx, |_, window, cx| {
        close_for(window, cx);
        crate::components::tooltip::hover::close_for(window, cx);
        window.remove_window();
    });
}

/// Hides a closed kept menu, giving back the focus and closing what it opened.
pub(super) fn park(root: &Entity<MenuWindow>, window: &mut Window, cx: &mut App) {
    if root.read(cx).parked {
        return;
    }
    let spec = root.read(cx).spec.clone();
    let id = Window::window_handle(window).window_id();
    let state = cx.default_global::<Surfaces>();
    if let Some(handle) = state
        .windows
        .get(&spec.key)
        .copied()
        .filter(|handle| handle.window_id() == id)
    {
        state.windows.remove(&spec.key);
        state.parked.insert(spec.key.clone(), handle);
    }
    crate::components::tooltip::hover::close_for(window, cx);
    close_for(window, cx);
    // Shown again, it starts with no row selected, as a new menu.
    super::super::keyboard::remove(id, cx);
    restore(&spec, cx);
    root.update(cx, |root, _| {
        root.parked = true;
        // Measured again when shown: its next contents may differ.
        root.measured = None;
    });
    if let Ok(raw) = HasWindowHandle::window_handle(window) {
        let _ = crate::platform::platform().place_hover_window(
            raw.as_raw(),
            None,
            window.scale_factor(),
        );
    }
}

/// Moves the parked window of `key` back among the open ones; [`wake`] then shows it.
pub(super) fn unpark(key: &Key, cx: &mut App) {
    let state = cx.default_global::<Surfaces>();
    if let Some(handle) = state.parked.remove(key) {
        state.windows.insert(key.clone(), handle);
    }
}

/// Readies a window leaving the parked ones: it shows once its new contents are measured.
pub(super) fn wake(root: &mut MenuWindow, window: &mut Window, cx: &mut Context<MenuWindow>) {
    if !root.parked {
        return;
    }
    root.parked = false;
    root.measured = None;
    root._watcher = watch(Window::window_handle(window), cx);
    // Hidden, it would paint nothing: it shows once its first frame is measured.
    if let Ok(raw) = HasWindowHandle::window_handle(window) {
        let _ = crate::platform::platform().ready_hover_window(raw.as_raw());
    }
    if root.spec.interactive {
        window.focus(&root.focus, cx);
    }
    window.refresh();
}

/// Destroys the parked windows of a closed window, and a parked window closed itself.
pub(super) fn forget(id: WindowId, cx: &mut App) {
    let state = cx.default_global::<Surfaces>();
    let keys: Vec<_> = state
        .parked
        .iter()
        .filter(|(key, handle)| key.0 == id || handle.window_id() == id)
        .map(|(key, _)| key.clone())
        .collect();
    let handles: Vec<_> = keys
        .into_iter()
        .filter_map(|key| state.parked.remove(&key))
        .collect();
    for handle in handles {
        if handle.window_id() != id {
            let _ = handle.update(cx, |_, window, _| window.remove_window());
        }
    }
}
