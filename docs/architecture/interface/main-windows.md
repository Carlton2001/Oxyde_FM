# Main windows and tabs

Oxyde opens several main windows in one process (`app/main_windows/`), one `OxydeApp` entity as root of each.

## Window state

- `WindowFields` (workspace, sidebar, menus, inline editing, placement) are swapped onto the entity while GPUI updates that window (`App::observe_window_scope`, a GPUI patch); outside, the last active window's apply.
- Background work returns by tab or pane (`tab_mut`, `enter_window_of_tab`, `enter_window_of_pane`) or `return_to_window`. Sweeps use `for_each_main_window`, `workspaces`.
- Tab ids are unique in the process, pane ids are UUIDs. Operations, history, watchers, places and preferences are shared.

## Opening and moving tabs

A window opens from a launch without location (taskbar middle click, Win+E, New window), Move to new window, or a tab dragged out. A window's only tab stays when dropped in the void.

| Platform | Tab drag |
| --- | --- |
| Windows, X11 | The source keeps the pointer, finds the target by bounds (`tab_drag.rs`) and forwards moves and release |
| Wayland | Compositor drag with a private type (`ExternalDragPayload::Private`); a drag taken nowhere opens a new window |

- A ghost under the tab's name says what release does (`outside_tab_drop`).
- Windows: the ghost window is created at the lift, hidden, to avoid a mid-drag stall. The window entered comes forward without activation.
- Mutter raises no window mid-drag: the receiving window comes forward once the keyboard returns. Escape cancels, which detaches the tab too.
- A file chooser window takes no tab.

## Closing

- Closing a window that is not the last keeps operations running; its tabs join the recently closed tabs of the window taking over.
- Windows activates that window; Linux is left to choose, as asking would leave Mutter's busy pointer.
- A prompt, a chooser it asked for or permissions being applied keep it open.
- Closing the last window, Quit or update ends Oxyde. While a chooser is open, Oxyde stays for it and the operations, and updates wait (`update_waits_for`).

## Session

`AppConfig::session` (`main_windows/session.rs`) keeps each window's workspace and placement. Windows closed within a second of each other up to the last stay in it (`ClosingWindows`), as the desktop's Quit closes one by one. A duplicate window is skipped on restore.

## Startup failure

If the first window cannot open, Oxyde says why (`Platform::show_startup_error`) and ends; a panic before it does too (`UNOPENED` in `crates/oxyde/src/main.rs`).
