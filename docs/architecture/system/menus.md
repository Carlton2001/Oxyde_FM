# System menus

The New submenu, Open With, and on Windows the folder verb, taskbar menu, More options and sharing. Code of the folder and taskbar menus: `app/system_menus.rs`, written off the UI thread.

## Open in Oxyde (Windows)

A verb `Oxyde` on `Directory`, `Directory\Background` and `Drive` (`windows_folder_handler/menu.rs`). Only the installed copy writes it, and only while it is not the default for folders. On Windows 11 it shows under Show more options. It can only be tried from a Setup.

## Taskbar menu (Windows)

`windows_jump_list.rs`: Favorites, then Pinned folders, plus a New window task.

- Missing favorites are left out; a folder both pinned and favorite shows once.
- With recent items off (`Start_TrackDocs` 0), categories are refused and folders are listed as tasks.
- The process identity is `Oxyde.GPUI.Windows` (`.Devel` in debug), set before the first window; each window also has a relaunch command (`windows_relaunch.rs`).

## New submenu

A folder's background menu offers New (`app/new_menu.rs`): New folder, Empty file, then the system's items. Inside an archive, only New folder.

### Windows

The Shell's own New commands (`windows_shell/new_menu.rs`), matched by label, verb and rank, and removed from More options.

- Loaded off the UI thread, cached a minute; the previous list stays until the new one arrives.
- If the Shell fails, Oxyde lists and creates the simple registrations itself, without overwriting.
- Rename starts on the new item, unless a program or wizard creates it.

### Linux

The templates folder (`XDG_TEMPLATES_DIR`, `linux_templates.rs`), as Nautilus; on KDE, its templates after a separator. Ends with Open templates folder.

- Readable files; subfolders up to 5 levels, 30 entries per menu, 64 folders at most.
- Hidden files show only when hidden files are shown.
- KDE `.desktop` templates: only `Type=Link` to a readable file, at most 30, localized.
- Choosing copies the contents with default permissions and current time, numbers a taken name, then renames. Not in Undo.

## Open With

For local files, archives included but not their members (`app/open_with.rs`): recommended applications, default first, then Other application…

| Platform | Source | Other application |
| --- | --- | --- |
| Linux | GIO desktop entries (`linux_gio/applications.rs`) | Oxyde's prompt, can set the default |
| Windows | `SHAssocEnumHandlers` (`windows_open_with.rs`) | The Shell's `openas` |

On Windows the handler opens the whole selection, which must share one extension.

Opening in the default application (`Platform::open_item`) goes through `explorer.exe` on Windows, except files it would browse as folders, such as a ZIP, when another application opens them by default (`windows_browsable_file.rs`).

## More options (Windows)

The Shell's menu of the selection or background, drawn by Oxyde (`app/context_menu_render/native.rs`). A server or a network device has none: Oxyde does not read the Shell's menu of a place without files.

Commands every menu of Oxyde has are removed (`windows_shell/menu_read.rs`). Those it offers on some items only (format, eject, disconnect, mount, extract, cloud availability) are removed where its own menu shows them (`app/own_shell_commands.rs`), and the commands an extension adds twice are shown once.

Entries keep the icon Windows gives them, whatever the "system icons" setting, or none: Oxyde does not guess one from a label, which changes with the language, nor from an identifier, which does not tell what a program's command does. A glyph of a single shade takes the color of the text (`components/icons/menu_entry.rs`), so that no theme hides it.

"Open file location" of a shortcut shows the target in Oxyde (`app/shortcut_target.rs`). A drive's Rename stays left out: Windows only runs it inside File Explorer.

### Menu thread

`windows_shell/menu_thread.rs`: one long-lived STA thread keeps extensions loaded and runs commands on the same `IContextMenu`.

- The menu is released 2 s after Oxyde's menus close, or after 5 idle minutes.
- A thread running a command serves no other menu. One busy for 8 s is left and replaced, four at most.

### Pinned entries

A pin at the end of the row under the pointer or the keyboard, or P, shows an entry in Oxyde's own menu, above More options (`app/shell_pins.rs`).

- Entries are kept by canonical verb (`pinned_shell_entries`, kept by a preferences reset), never by label. An entry without a verb has no pin.
- Rows come from the Windows menu, or from the last item of the same kind until it is read; a click before that waits for it. A row no longer offered is dimmed in place.
- Where the menu is read on demand only (below), pinned entries stay in More options.

### Prefetch and late submenus

- Pressing the right button on an item reads its Windows menu, which opens on release. Menus opened otherwise prefetch it 100 ms later, or at once with pinned entries. More options reuses one read in the last 30 s.
- With pinned entries, two reads two seconds after start load the extensions.
- Network and removable locations, missing items and selections over 64 are read on demand only.
- Slow submenus are filled later, waiting at most 1.5 s when opened.
- A released menu is read again and the command matched by label and verb, refused if ambiguous.

## Sharing on a folder background (Windows)

The background's empty Give access to is replaced by the folder's own sharing submenu, read on a second STA thread (`windows_shell/sharing.rs`). Commands are matched by label and verb.

## Tests

`windows_shell/tests/` and `windows_open_with/tests` for Windows, `linux_templates/tests` for Linux. Tests needing a desktop session are ignored by default.
