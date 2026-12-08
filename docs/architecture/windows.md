# Menus, tooltips and secondary windows

On Windows, menus and tooltips use owned GPUI windows; a native failure must reactivate integrated rendering without losing business state. On Wayland they are also separate windows, but anchored (see [tooltips](#tooltips-on-wayland) and [menus](#menus-on-wayland)). X11 refuses these windows: menus and tooltips stay in integrated rendering there.

## Choosing the entry point

| Surface | API / rule |
| --- | --- |
| Ordinary tooltip | `NativeTooltipExt::native_tooltip`; no direct `.tooltip(...)` in views |
| File or tree hover | `components::tooltip::hover` sessions; [previews](previews.md) |
| Interactive menu | `components::popup` with factory, validity condition and close callback |
| Path suggestions | `popup::show_passive`; focus and keyboard stay in the field |
| Secondary window | `components::tool_window`; business state in the calling view |
| Modal prompt (rename, compression, network drive, Open With, confirmations, failure notices) | Fixed `DialogKind` from `app/dialog_windows`; `Modal`, never an overlay in the main window |

An identifier reuses the existing window; a pending request is replaced by the latest. The factory rebuilds current state, with no frozen business copy. On close, read the current spec rather than a callback captured at first opening.

## Placement and events

- `PopupAnchor::point` sets a local position, `element` anchors under a control and `beside` places a side menu. Measure bounds at render; menus do not follow the cursor after opening.
- Submenus use the real bounds of rows after scrolling, without the shadow, and touch their anchor. Their logical owner is the parent menu.
- The settings panel (`components/settings`) keeps its width, measured from the translated labels and their controls (`settings/measure.rs`); everything that would widen it, About included, is a submenu. Its submenus open beside the row that opened it, their first entry level with that row; they carry no title, the row already names them. They open on a click or once the pointer rests on their row, and a click never closes them. The collapsed rail's menus of pinned folders and of favorites open the same way from their buttons, one at a time (the favorites' also from their folded entry in the expanded sidebar, on a rest only); hovering opens them only while their window is active, as its tooltips show, so a pointer crossing it behind Properties or another tool window only highlights. They close once the pointer rests elsewhere on the rail or outside both the rail and the menu, unless a context menu opened from one of their entries holds it. The click that usually follows the hover keeps it (`pinned_rail_by_hover`, `pinned_rail_kept`, since the compositor's dismissal for that click arrives after the button saw it), a second click closes it. Resting is `popup::hover`: one intent at a time, 250 ms, cancelled by any move inside the submenu; resting on another row closes the open one, while moves heading right restart the delay so crossing rows on the way to a submenu keeps it.
- Route business actions with `popup::with_owner`. Convert coordinates and rectangles with `owner_point`/`owner_bounds`, DPI included. Scrollbars keep their owner and distinct identifiers per window.
- Do not forward the pointer by `Window::dispatch_event` to the source: its hit testing would make elements under the menu react. Call only the needed drag handlers after conversion; capture ends a drag outside the surface.
- Never call `Window::dispatch_event` in `App::open_window`'s constructor: the root is not installed. Initialize modifiers after return through the untyped handle.

Win32 calls go through `Platform`. Placement and activation that may call back into GPUI are deferred and grouped, never synchronous during a render or `Window::update`. Create near the owner to keep a consistent initial DPI.

### Owned windows

On Windows, Properties and dialogs (`set_window_owner`) stay above the main window, with no taskbar entry; Advanced Search, Duplicates, Operations, their file list and the detached Viewer are independent. Linux follows the same split: `WindowKind::Floating` sets the parent via `xdg_toplevel.set_parent`. Wayland cannot remove a window from the taskbar: that stays the desktop's choice. A window opened from a menu takes the menu's window as parent, the popup keeping the keyboard until it closes; one opened after the menu has closed and before the keyboard is back in its window, once an action's work ends, takes that window too.

### Menus on Wayland

`popup/wayland.rs` translates the placement rules above into `xdg_positioner`; the compositor flips or slides the menu, and its answer gives its position, hence `owner_point` and `row_bounds` (`Window::popup_offset`, added to the GPUI copy). Mutter and KWin flip anchor and gravity, not the offset, so `flip_axis` gets both sides of the anchor rectangle to keep the same gap once flipped. This rectangle must stay in the parent window: within a margin of its edge, a flipped menu's gap grows by at most that margin. An opening side does not change on an open surface: it is replaced. The first image is empty, since a surface needs a buffer before taking its content's size; only the visible frame receives the pointer, not shadow margins.

The interactive menu takes an `xdg_popup` grab, which gives it the keyboard with no hook: the compositor closes it on a click outside the application or an application change, and Oxyde learns of this from the window closing. Two rules differ from Win32:

- A grab leaves the application's surfaces clickable without closing the menu: the GPUI copy closes menus outside the target once the press is delivered, since that press may be the button toggling them.
- Only the last menu may take a grab, on pain of a fatal protocol error: opening a menu closes those it does not descend from.

`show_passive` has no grab: the keyboard stays with the field.

## Fixed modal prompts

Prompts are real owned windows, in the Properties template (`tool_window::header`, shared footer, fixed width, height fitted to content). `Platform::configure_fixed_dialog` disables the owner while they are visible and locks their position at its center, bounded to its work area, with no moving, resizing or minimizing. `follow_fixed_dialog_owner` recenters them when the main window moves. The owner is reenabled before hiding so Windows gives it back activation. Closing by title bar or Alt+F4 goes through `request_fixed_close`, which respects busy operations; on release, the owner's focus returns to `focus_handle` if it still pointed at the prompt.

On Linux, `WindowKind::Dialog` gets the same blocking: the `xdg_dialog_v1` protocol marks the prompt modal, and GPUI ignores the parent window's input while the prompt exists, also where the compositor does not know this protocol. Mutter attaches it to the parent, centers it and moves it along; otherwise the prompt stays movable.

## Focus and closing

Register actions through `popup::keyboard::item`, with the same callback as the click, excluding disabled rows. Keep arrows, home/end, Enter/Space, Tab/Shift+Tab and Esc; editors keep their handlers. Business shortcuts route to the source.

All `popup` surfaces keep Windows activation and native focus in their owning form, with no shadow change on opening. Interactive menus keep their logical GPUI focus; a `WH_GETMESSAGE` hook limited to the UI thread redirects keyboard messages to the form's last visible interactive menu, before GPUI accelerators translate. The same hook gives a wheel turned over a menu to that menu, which Windows would otherwise give the focused form beneath when inactive windows do not scroll. This covers selectors, context menus, settings, submenus and editable fields. Closing a submenu returns the keyboard to the previous menu; closing the last returns it to the form and frees the hook. `show_passive` reserves the keyboard for the source field. Closing asks for no native activation.

Return focus to the logical owner only if the family stays active. Keep new focus set by an action. An owner click closes descendants before its action; on Windows, a left, middle or side press in the form that closes an interactive menu goes no further, with its release, as Windows' own menus keep it (`windows_hover_window/pointer.rs`), while a right press goes on to open the menu of what it hits. An interactive menu also takes the pointer over the visible part of its shadow, unless another menu's frame lies there; the rest of its margin lets it through; changing application closes menus without reactivating Oxyde.

Before destroying an owner, close its descendants with `tool_window::close_transients`, first respecting any refusal from a busy dialog. `on_window_closed` stays a safety net. Suggestions cancel when their owner becomes inactive.

## Tooltips and geometry

Native tooltips are transparent, passive `PopUp` windows, with no activation or taskbar entry; clicks pass through. One GPUI shadow, with no DWM decoration, non-client frame or global topmost. Keep the prepaint origin given by the shadow margin.

The visible frame follows the pointer at 12 logical pixels on X/Y, flipped and bounded to the work area. A fixed tooltip (`fixed_tooltip`, for buttons and controls) is centered 4 logical pixels under its element, as GTK places them, and goes above only when the screen's work area ends below: being its own window, it may overflow Oxyde's. Integrated rendering (X11) keeps it inside the window instead. A transparent shadow margin adds no visible offset. On Windows, a hidden surface stays hidden until its new content is measured: `measure_hidden` lays it out (a hidden HWND gets no `WM_PAINT`), so the first placement, flip included, uses the real size and the tooltip appears in place, without jumping. It is then shown cloaked (`DWMWA_CLOAK`), sized and painted, then uncloaked, so its first visible frame is final; menus open the same way. A tooltip is hidden by cloaking, never `SW_HIDE`: DWM could otherwise compose a previous tooltip at its former place until the next one appeared.

Every tooltip draws the menus' frame (`presentation::frame`: menu surface and border, 0.5 rem corners). A lone label is set like the interface, 13 px at normal weight, and wraps past 24 rem; a title over details is medium, its details and shortcuts 12 px. Controls show theirs after GPUI's 500 ms; file, tree and sidebar hover sessions wait 750 ms, which prepares the preview. The rail's entries share one session (`HoverRegion::Rail`), as the expanded tree's. While tooltips are warm, entering the pinned folders' or the favorites' button opens its menu at once; while one of these menus is open, the sidebar entry reached next shows its tooltip at once. A session counts its window active as the backdrop does (`is_window_activated`, or its own menu open), so the keyboard a menu holds and gives back does not end it; where activation is not reported, a due tooltip waits up to a second for it.

`ui/window_geometry.rs` remembers the restorable position and maximized state, each main window's in the session; `app/tool_geometry.rs` manages secondary families via `AppConfig::tool_window_placements`. Keep negative positions, ignore minimization and bound invalid geometry to available screens. Writes defer by 350 ms; closing forces the last save. Resetting preferences keeps these positions.

### Tooltips on Wayland

An application does not place its windows there: `hover/anchored.rs` opens an `AnchoredPopup` (`xdg_popup`), an input-less surface whose frame the compositor keeps on screen. No hidden popup exists: the surface stays open and empty between items of a session and closes at its end, since opening another costs several frames. A compositor shows each frame, so the bubble empties only after 80 ms with no hovered item, otherwise it would flicker at each gap between files. Its shadow is the menus', stronger than on Windows, to stand out from desktop windows. The GPUI copy ([README](../../vendor/gpui_linux/README.oxyde.md)) adds `Window::reposition_popup`, which moves the surface without redrawing: with a redraw, Mutter 50 limited it to 20 frames per second.

When the size changes, between two file types for example, the image stays the previous item's until the compositor answers, then the next arrives at once at the right size. Measured content asks for this size before presenting (`MeasuredContent::prepaint`); GPUI does not draw while the answer is missing and validates no bare move until the image is on the surface, as the compositor would otherwise stretch the old one to the new format (`wp_viewport`).

Mutter closes a popup no longer touching its parent window. Shadow margins keep it in contact, whichever edge the pointer is on. It may also close it on its own: `native_window::sync` then opens another at the next movement.

## Main windows

Oxyde opens several main windows in one process, as Explorer does (`ui/app/main_windows/`). One `OxydeApp` entity is the root view of each. The fields of a window (`WindowFields`: workspace, sidebar, menus, inline editing, settings panel, placement) are moved onto it while GPUI updates that window, through `App::observe_window_scope`, a patch of `vendor/gpui`; outside any window, the last active one's are there. Work that ends off the UI thread comes back to its window by tab or pane (`tab_mut`, `enter_window_of_tab`, `enter_window_of_pane`) or by the window it started in (`return_to_window`); sweeps over every window use `for_each_main_window`, `workspaces` and `workspaces_mut`. Tab identifiers are unique in the process and pane identifiers are UUIDs, so a listing or a drag finds its tab in any window. Operations, history (Undo is global), watchers, places and preferences are shared.

A window opens from a launch naming no location (taskbar middle click, Win+E, the taskbar menu's New window task, the desktop entry's `new-window` action), from Move to new window in a tab's menu, or from a tab dragged out of its window. Released over another main window, the tab joins the drop target under the pointer, else its active pane; elsewhere a window opens there with it. A window's only tab stays when dropped in the void; dropped on another window, its window closes. Under Windows and X11 the source window keeps the pointer and finds the target by its bounds, front to back (`drop_dragged_tab_outside`). Outside its window, where GPUI cannot draw it, the tab goes on in the file drag's ghost window on Windows, held at the same point (`follow_tab_drag`, the `grip` of `place_drag_window`) and topmost; it closes on coming back or at release. Wayland gives no global position: the drag goes on through the compositor under a private type only Oxyde's windows take (`ExternalDragPayload::Private`, a patch of `vendor/gpui` and `vendor/gpui_linux`), the target's drop zones adopt the tab (`adopt_dropped_tab`), and a drag taken nowhere (`FileDropEvent::Cancelled`) opens a window the compositor places. Escape cancels a Wayland drag the same way, so it detaches the tab too.

Closing a window that is not the last keeps operations running: its Properties windows close, its tabs join the recently closed tabs of the window that takes over (Ctrl+Shift+T), and the session is saved. A prompt it shows, or permissions being applied, keep it open. Closing the last window, Quit or an update closes them all and ends Oxyde. Prompts open over the window that asked, else the active one.

The session (`AppConfig::session`, `main_windows/session.rs`) holds each window's workspace and placement, and which was active. The single workspace and placement of earlier versions are read when no session is saved, then cleared. A window whose panes repeat another's is skipped on restore.

## File drag and drop

The ghost, in the window or its own, draws the tooltips' frame and type: the name at 13 px medium, then the actions at 12 px, the current one on the `selected` fill in the accent, its key muted after it.

On Windows, the ghost uses an owned GPUI window, click-through, with no activation or taskbar entry. It follows the pointer and its work area, also outside the owner. It becomes temporarily topmost during the OLE session, then is destroyed on drop, cancel or owner close. Native placements are deferred and grouped through `Platform`; during the OLE session, each feedback applies the pending one at once, without waiting for the modal loop. A move renders neither the main window nor the ghost: the ghost renders again only when the action or refusal it shows changes. The cursor stays unchanged; the ghost shows the negotiated action or refusal. Release or cancel hides the ghost from `QueryContinueDrag`, before calling the foreign `Drop`, which may take a while. This hiding invalidates pending placements and late measures, and no placement message can reopen the surface. Session end separately keeps the transfer acknowledgment.

Internal interactions stay in GPUI. On leaving the window, passing over an overlaid foreign window or changing application, real paths verified beforehand in the background go to an OLE session, started by message after GPUI borrows are released. The internal drag is then removed; returning to Oxyde goes through the same external drop as other programs. Virtual archive members are not exported without preparation.

On Linux, in Wayland, GPUI hands the gesture to the compositor when the pointer leaves the window (`app/drag/outgoing.rs`). It offers paths as `text/uri-list`; the receiver copies or moves itself, as from Nautilus, and Oxyde sees the result through folder watching. The compositor shows no ghost, as GPUI provides none. Returning to Oxyde resumes the internal drag, hence its move. A tab leaves the same way under its own type (below). A selection is refused whole if it holds an archive member, a non-UTF-8 name, or comes from the trash: the gesture then stays internal. GPUI offers no files on X11, where it always stays internal.

`Platform::install_file_drop_target` replaces GPUI's Windows receiver to pass on modifiers, allowed effects and refusal of target-less areas. Folders, lists (details/grid), physical sidebar entries and tabs share the targets in `app/drag/external.rs`. Operations and conflicts stay in the usual asynchronous paths. A drop on the tabs' free space opens folders after background verification.

Oxyde performs incoming moves itself. The receiver signals an optimized move (`Performed DropEffect = NONE`, return `NONE`) so the foreign source does not delete files a second time. For an outgoing drag, only explicit confirmation of a non-optimized move asks the operation engine to remove sources. The session carries the whole selection in a single `CF_HDROP` object, without changing the clipboard.

On Windows the secondary button drags too, as in Explorer (`SECONDARY_DRAG`, through the `secondary_drag` patch of `vendor/gpui`). File rows, cards and tree folders then select at its press and open their menu at its release (`file_list/item_menu.rs`); Linux desktops keep the menu at the press. A drop made with it opens a menu where the items land (`app/drag/menu.rs`): Copy here, Move here unless the source is read-only or refuses moves, Extract here when every item is an archive and the target a real folder, then Cancel. Only the menu's entries hold the drop: a menu closed otherwise drops it, with the streams of another application, which only Copy here takes. A drop from another application made with that button (`MK_RBUTTON`, remembered until `Drop`, where it is already released) returns `NONE` to its source and opens the same menu. An outgoing one holds that button in `QueryContinueDrag`, where the primary one cancels it, and the foreign target shows its own menu. Inside Oxyde, the other button cancels a drag.

A collapsed folder or drive of the directory tree opens under a drag, internal or external, that rests on it as long as a tab needs to activate (`DRAG_TAB_SWITCH_DELAY`, `app/drag/tree.rs`).

Files a source holds only as streams (`FileGroupDescriptorW` and `FileContents`: an Explorer ZIP folder, Outlook attachments and messages) are accepted as a copy, never a move (`windows_file_drag/streams.rs`). Entering reads the descriptor alone, and refuses the whole drop for a name that is absolute, climbs out, or that Windows would read as another file (the archive rules). The interface sees the top-level items in a staging folder under the temporary folder that does not exist yet. At Drop, the source is registered in the global interface table and an asynchronous source is told the transfer goes on; a worker thread in its own apartment writes streams, memory blocks and compound files (Outlook messages) there, then the usual copy runs with its conflicts, progress and undo. The staging folder is removed when that copy ends or its conflicts are cancelled, and a later drop removes any left for a day. Writing shows no progress of its own and is not synced to disk. A source that cannot reach the end of the operation, or a worker that cannot start, still hears that nothing was copied. A source without asynchronous support is read after its `DoDragDrop` has returned: Explorer ZIP folders are validated, Outlook is not yet.

Linux keeps GPUI's incoming events and the shared targets. The outgoing OLE session and independent window are Windows-specific.
