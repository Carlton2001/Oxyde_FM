# Keyboard

## Shortcuts

`shortcuts.rs` lists every main window shortcut once (`Command`, per platform). Key handlers, menus, tooltips and the drag ghost read it, with key names in the interface language.

- Add a shortcut to the registry first; never spell a key by hand in a label.
- Write it in the five [shortcut pages](../../guides/shortcuts/en.md) too: a test checks them.
- Where platforms differ, the first chord follows the platform and both work (Redo).
- A file chooser ignores tab, pane, window and settings keys (`chooser_key`).

F1 opens the settings on the shortcuts page, embedded at build time from `docs/guides/shortcuts/` and drawn by the Viewer's Markdown renderer (`app/shortcuts_page.rs`).

## Main window regions

F6 and Tab (Shift reverses) cycle the sidebar, then the panes from left to right: each one's path and files, with a Duplicates tab's groups between them, and the settings, which open last (`app/regions.rs`). The Trash and search results have no path to reach. Each region is one stop, arrows move inside it, Escape returns to the files.

After the regions come the cards of the operations [waiting for an answer](../files/operations.md#items-that-fail), each a stop where Enter or Space shows the question (`Region::Question`).

- A click in the sidebar or settings leaves the keyboard to the file list, except on a settings drop-down.
- From the sidebar or settings, window commands work (`Command::of_window`), file commands do not.
- Sidebar (`app/sidebar_keys.rs`): Up, Down, Home, End, pages; Enter or Space activates; Right and Left unfold and fold; Menu or Shift+F10 opens the context menu.
- Groups of duplicates (`duplicate_tab/keys.rs`): Up, Down, Home, End, pages select a group and list its copies; Enter goes to the copies; Escape empties the filter, then goes to the copies. Ctrl+F reaches the filter, whose Enter and Escape return to the groups. The table takes the keyboard when a search ends.
- Search results (`app/keyboard.rs`): Ctrl+F reaches the filter of an advanced search; on quick results it reopens the quick search. Enter and Escape in the filter return to the files, where Escape empties it, then leaves the search.
- Settings rows are walked like menus; Left and Right change steppers.
- Tab in the path field completes first, then leaves.

## Secondary windows and prompts

As Windows and GTK dialogs.

- Tab and Shift+Tab reach every control. A group of choices or a list is one stop, arrows choosing within it. Footer buttons are stops and arrows also move between them.
- The focus ring shows only when the keyboard brought the focus.
- A clicked drop-down keeps the focus; Space, Enter or Down reopens it.

A window walks its stops one way only:

| Way | Windows | A new control must |
| --- | --- | --- |
| Own list, `dialog::cycle` | Prompts, Properties, Advanced Search, theme window, file chooser | Join the list |
| GPUI order, `focus_next` | Duplicates, Operations, conflicts, batch rename | Use a handle with `tab_stop(true)`; `tab_index` does not reach `track_focus` handles or `TextInput` |

GPUI already clicks a focused element when Space or Enter is released. A window that handles these keys itself uses `on_pointer_click` (`elements/pointer_click.rs`) on the control: with `on_click`, Space would check a box and uncheck it at once.

| Window | Specific keys |
| --- | --- |
| Properties | Ctrl+Tab, Ctrl+Page Up/Down or arrows change tab; Permissions stops in reading order |
| Duplicates locations | One stop: arrows move, Left and Right between drives and folders, Enter or Space checks, Delete removes a folder |
| Operations | Up, Down, Home, End choose the operation |
| Theme window | The light themes, the dark ones and color vision are one stop each; the arrows follow the grid; Menu or Shift+F10 opens the menu of the theme reached |
| Conflicts | Filters are one stop (Left, Right); Up, Down move the list |

## Shell shortcuts

### Terminal

Ctrl+. or the folder menu opens the selected folder, else the folder shown. Not offered in the trash or archives.

- Linux (`linux_terminal.rs`): `xdg-terminal-exec`, then the desktop's terminal, then common ones.
- Windows (`windows_terminal.rs`): Windows Terminal's "Open in Terminal", offered only when installed; More options then omits it.

### Space

Opens the [Viewer window](../content/viewer.md#window-and-detaching), or the application chosen in Viewer (Space) (`settings/space_viewer.rs`), for example QuickLook or PowerToys Peek.

- Detected previewers (Windows only, `installed_viewer_applications`) cannot be removed; added applications can.
- The application gets the item's path as its only argument.
- A missing application, an item not on disk or the trash fall back to the Viewer (`app/shell_features.rs`).
- A previewer running elevated ignores a non-elevated request.
