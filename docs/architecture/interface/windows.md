# Menus, tooltips and prompts

| Platform | Menus and tooltips |
| --- | --- |
| Windows | Owned GPUI windows; a native failure falls back to in-window rendering without losing state |
| Wayland | Separate anchored windows |
| X11 | Drawn inside the window |

See also [main windows](main-windows.md) and [drag and drop](drag-and-drop.md).

## Entry points

| Surface | API |
| --- | --- |
| Ordinary tooltip | `NativeTooltipExt::native_tooltip`, never `.tooltip(...)` |
| File or tree hover | `components::tooltip::hover` ([previews](../content/previews.md)) |
| Interactive menu | `components::popup`, with factory, validity condition and close callback |
| Path suggestions | `popup::show_passive`: the field keeps focus |
| Secondary window | `components::tool_window` |
| Modal prompt | Fixed `DialogKind` of `app/dialog_windows`; never an overlay in the main window |

An identifier reuses its window; the factory rebuilds current state, and close reads the current spec.

## Placement and events

- `PopupAnchor::point`, `element`, `beside`. Measure at render; menus do not follow the cursor. Submenus touch the real row bounds and belong to the parent menu.
- Route actions with `popup::with_owner`; convert coordinates with `owner_point`, `owner_bounds`.
- Never forward the pointer with `Window::dispatch_event`, nor call it in `open_window`'s constructor.
- Win32 calls go through `Platform`, deferred, never during render or `Window::update`.
- Window menus of pinned folders and favorites share one popup (`PLACE_MENU_ID`), open on click or after a 250 ms rest (`popup::hover`) and only in an active window. A click keeps a hovered menu, a second closes it.

### Ownership

On Windows, Properties and dialogs stay above the main window without a taskbar entry; Advanced Search, Duplicates, Operations, their file list and the detached Viewer are independent. Linux does the same with `WindowKind::Floating`; Wayland cannot hide a taskbar entry. A window opened from a menu takes that menu's window as parent.

- A prompt names the window it is over, `WindowOptions::parent_window` (GPUI patch, [README](../../../vendor/gpui_linux/README.oxyde.md)). By default Linux parents to the window that has the keyboard: with another application in front there was none, and the question went behind the main window at the first click.
- On Windows, preparing a tooltip must not raise its owner (`SWP_NOOWNERZORDER`): a question may just have come in front.

### Kept menus on Windows

Creating a popup costs about 200 ms, so `show_kept` hides instead of destroying the place and context menus (one window per submenu depth, `popup/window/parking.rs`); `prepare_kept` creates the first ones ahead. A kept window is shown cloaked, measured, then revealed. Hidden, it runs no timer: the check that closes a menu with its family starts again when it shows. Elsewhere `show_kept` is `show`.

## Modal prompts

Real owned windows, fixed width, fitted height.

- Windows: `configure_fixed_dialog` disables the owner and centers without move or resize; `follow_fixed_dialog_owner` recenters. Closing goes through `request_fixed_close`.
- Linux: `WindowKind::Dialog` with `xdg_dialog_v1`; GPUI ignores the parent's input while the prompt exists.
- The question about [an item that fails](../files/operations.md#items-that-fail) has the same look but leaves its owner usable (`locks_owner`), as the conflicts do: the item may have to be freed there. So does the one about a volume [without enough room](../files/operations.md#free-space).
- The way back to it, from any application or window in front: a click on what says "Waiting for an answer" (`failed_items::show_question`). With the keyboard: Enter on the card of the main window, the "Answer" button in Operations. It restores a minimized main window, then gives the question the keyboard (`keep_question_active`).
- One press, one answer (`components/dialog.rs`): a held Enter, Space or Escape and the second click of a double-click never reach the prompt that follows. A held key in a field is an action: `Window::last_key_was_held`.
- A question that opens by itself takes the keyboard from whatever was being typed. Until 500 ms pass without a key, it ignores all but Tab and the arrows, Alt+F4 included, and each ignored key restarts the wait (`dialog_windows/shown.rs`). The mouse works at once.
- This wait covers an item that fails, conflicts found by a check that lasted or queued behind others, and a question given the keyboard by a notice that took it from another window; not a question brought back.
- Closing a window answers the question it last drew, never the one that took the first place since (`cancel_question`), and as its close button: a refused deletion goes on without its items (`FailedItemPrompt::closed`), the others stop.
- Alt+F4 closes any prompt as its close button does, although prompts stop every key: on Windows it always reaches the system ([GPUI patch](../../../vendor/gpui_windows/README.oxyde.md)), on Linux the compositor handles it. Held, it closes nothing more, neither the next question nor the main window behind.
- A prompt that locks its main window returns the keyboard, as it closes, to the question waiting over the same window (`dialog_windows/keyboard.rs`), except a prompt the user opened from the main window, such as a rename, and one another prompt follows. The system alone would give it to the main window.
- With no browsing window left, a file chooser having closed, the operations window shows the question over itself (`ask_over_operations`).
- The question before [continuing as administrator](../files/administrator.md) replaces the rename prompt, which comes back with its name if declined. `DialogKind::request` tells a question from the next one: each opens a window of its own over its main window.
- A prompt works with the fields of the main window it locks, whichever is active (`follow_scope`). Each main window can have its own name prompt (`DialogKind::slot`).
- Windows: a prompt that replaced another gives the foreground back to its owner itself (`windows_fixed_dialog::release`), as Windows would activate another application.

## Focus and closing

- Register rows with `popup::keyboard::item`, same callback as the click. Arrows, Home, End, Enter, Space, Tab and Esc work.
- A keyboard-opened menu starts on its first row, a single-choice list on its checked one, a pointer-opened one on none.
- In-window menus take keys through `popup::keyboard::integrated`, and close when their window loses activation.
- Context menus show shortcuts only where the key does the same on the same target.
- Windows keeps activation in the owning form: a `WH_GETMESSAGE` hook redirects keys and wheel to the last menu. Closing the last menu frees it.
- An owner click closes descendants first. On Windows a left, middle or side press that closes a menu goes no further; a right press opens the next menu.
- Before destroying an owner, call `tool_window::close_transients`. Return focus only if the family stays active.

## Tooltips

- Passive transparent popups, without activation; clicks pass through; one GPUI shadow.
- Pointer tooltips follow at 12 px, flipped into the work area. Control tooltips sit 4 px under their element, as GTK.
- All use the menus' frame; a lone label wraps past 24 rem.
- No tooltip while its window has a menu open (`popup::covers_tooltips`); tooltips inside menus still show.
- Controls wait 500 ms, file and sidebar sessions 750 ms. The rail shares one session.
- Windows: a hidden surface is measured (`measure_hidden`), shown cloaked, then uncloaked. Hide by cloaking, never `SW_HIDE`.

### Geometry

`window_geometry.rs` remembers main windows, `app/tool_geometry.rs` secondary ones (`tool_window_placements`). Negative positions are kept, invalid ones bounded to screens, writes deferred 350 ms. Reset keeps them.

## Wayland

### Menus on Wayland

`popup/wayland.rs` translates placement into `xdg_positioner`.

- Compositors flip anchor and gravity, not offset (`flip_axis`); the anchor must stay in the parent.
- Changing side replaces the surface.
- The grab gives the keyboard; the compositor closes on outside click or app change.
- A grab leaves own surfaces clickable: the GPUI copy closes menus outside the target after the press.
- Only the last menu may grab, else fatal protocol error.
- Sway leaves the keyboard underneath: an interceptor forwards keys (`popup/window/forward.rs`).

### Tooltips

`hover/anchored.rs` opens an input-less `AnchoredPopup`, kept empty between items and closed with the session.

- The bubble empties after 80 ms without item, to avoid flicker.
- `Window::reposition_popup` (GPUI patch, [README](../../../vendor/gpui_linux/README.oxyde.md)) moves without redraw: redrawing limited Mutter to 20 fps.
- On a size change the old image stays until the compositor answers.
- Mutter closes a popup no longer touching its parent: shadow margins keep contact, and `native_window::sync` reopens.
