# File drag and drop

The ghost shows the name, then the actions, the current one highlighted. The cursor stays unchanged.

## Targets

Folders, lists, sidebar entries and tabs share the targets of `app/drag/external.rs`. A drop on empty tab space opens folders. A collapsed tree folder opens when a drag rests on it (`DRAG_TAB_SWITCH_DELAY`, `drag/tree.rs`).

In the lists, [programs take files](../system/programs.md#files-dropped-on-a-program) too.

## Windows

`Platform::install_file_drop_target` replaces GPUI's receiver to pass modifiers and effects.

### Ghost

- An owned click-through window; layered and transparent once placed, or the taskbar refuses the drop.
- Hidden over the Windows 11 taskbar, which labels the action itself; visible over Windows 10's.
- Temporarily topmost, destroyed at drop or cancel; hidden before calling the foreign `Drop`.
- A move renders neither the main window nor the ghost.

### Outgoing

Internal drags stay in GPUI. Leaving the window, verified real paths and [archive members](#archive-members) go to an OLE session.

- One object carries `CF_HDROP` and `Shell IDList Array`, needed by the taskbar to pin.
- Copy, move and link are offered. Sources are removed only on explicit confirmation of a non-optimized move.

### Incoming

Oxyde performs moves itself and returns `NONE`, so the source does not delete again.

Stream-only files (ZIP folders, Outlook: `FileGroupDescriptorW`) are copy only (`windows_file_drag/streams.rs`):

- A name that is absolute, climbs out or is misread by Windows refuses the whole drop.
- A worker thread writes them to a staging folder, then the usual copy runs; staging is removed after, or a day later.
- Writing shows no progress and is not synced. Outlook from a source without async support is not yet validated.

### Secondary button

The right button drags too (`SECONDARY_DRAG`): items select on press and open their menu on release. The drop opens Copy here, Move here, Create shortcut here, Extract here (all archives into a real folder), Cancel (`app/drag/menu.rs`). Inside Oxyde the other button cancels.

## Links

Ctrl and Shift held together make the drop create [links or shortcuts](../files/links.md#creating) in the target, as in Explorer and Nautilus; the ghost then names that action alone. Alt does nothing. Dropping on the folder that holds the items does nothing, as with Ctrl.

- Drops from another application are answered with the link effect, on Windows only.
- On Wayland the compositor reads the keys and offers copy or move alone, so Ctrl+Shift cannot ask for links there: Mutter then moves, and the ghost names that move.

## Linux

GPUI keeps incoming events and targets.

- On Wayland, leaving the window hands the gesture to the compositor (`app/drag/outgoing.rs`), offering `text/uri-list`; the receiver copies or moves.
- The file transfer portal is offered too, as GTK does (`vendor/gpui_linux`, `wayland/file_transfer.rs`): a sandboxed application (Flatpak, Snap) then reads files its sandbox does not show. It is not offered when a dragged item is a link, or one that no listing tells from a link (sidebar): the portal gives what a link leads to, and a move would take that.
- The portal takes about 20 ms per file for a sandboxed receiver, so more than 500 files are offered by path alone.
- The ghost is the drag icon (`app/drag/icon.rs`, `drag_icon` patch), opened at the lift, so it never cuts at window edges.
- Only the window holding a drag draws drop zones (`tab_drag_left_window`).
- [Archive members](#archive-members) are offered too.
- Non-UTF-8 names and trash items keep the drag internal. On X11 it is always internal.

## Archive members

Dropped on another application, the selected members become real files, copy only (`app/drag/export.rs`). Members are copied out of the archive at the drop, as into a folder, to a private staging folder that the receiver reads. On Linux, small ones are [as soon as an application asks](#members-written-on-hover).

The listing tells members from real files in a folder named like an archive, which are dragged as usual. Real files dragged with members (search results) may only be copied.

- The rules of an extraction apply: confined workers, limits, links left out and listed, free space, password asked at the drop. The operations window shows after a second. After a cancel or a failure the receiver gets nothing, and Oxyde says so.
- Staging: `oxyde-drops` in the temporary folder, on Linux in the cache folder since `/tmp` is often memory. Removed at once when nothing is given. Otherwise it stays for a slow receiver, and a later drag removes it once a day old, unless a file in it was changed, added or is open (`<folder>.record` lists what was written).
- Inside Oxyde, and between its windows, the drag stays internal. A phone's archives are not opened; an archive on a network place is read as a local one.

Windows: `CF_HDROP` holds the staging paths from the start, and the files are written at the release (`windows_file_drag/promised.rs`), as 7-Zip does. Only copy is offered. The writing runs inside the drag loop: key presses are handed to GPUI (`vendor/gpui_windows`), and another drag out of Oxyde waits for its end, which is said once.

Linux (Wayland): the compositor gets the drag at its start (`vendor/gpui_linux`, `wayland/promised.rs`), and `text/uri-list` and the portal's key are written once the drop is made.

Copy and move are offered so that Ctrl still works inside Oxyde; a receiver that moves only takes the staging's files. A drag with real files offers copy alone, and Ctrl and Shift are then not seen in Oxyde's windows. Limits:

- For members not written on hover, a receiver that reads before the drop waits (GTK) or gives up: Qt and Firefox after one second, and they get nothing.
- Dolphin and the Plasma desktop write the files themselves, as for Ark (`org.kde.ark.DndExtract`, `linux_drag_extraction.rs`): the copy goes straight to the folder of the drop, with Undo. Since reading their types does not mean asking (the desktop reads all of them on hover), writing waits 300 ms after the drop, and a second more once they were read.

### Members written on hover

Firefox asks for the list as the drag enters it, waits for a second and never asks again. Up to 100 files of 128 MiB in all, without folders or links (`quickly_written`), are therefore written as soon as an application hovered asks for them.

- Nothing is shown nor asked meanwhile: a failure or a missing password waits for the drop, which starts again.
- Not dropped on an application, or taken another way (Dolphin), they are removed at once.
