# Open and Save dialogs

Oxyde can serve as the file dialog of other applications, through the portal on Linux and a COM library on Windows.

## The chooser window

`app/file_chooser/` answers a `FileChooserRequest`, in the portal's terms; Windows translates its dialog settings into them.

It is a main window in chooser mode, so sidebar, list, menus, keys, Viewer and file operations behave as in main windows. Differences:

- One pane, no tabs or splits; the header shows the application's title and a cancel button. Tab commands are disabled (`prune_chooser_menus`).
- Listing is filtered by the request's admission and type filter (`workspace/admission.rs`); MIME types are read only when a filter names one (`content_types.rs`). Hidden files show if asked.
- Places omit the trash; application folders are added (`chooser_places`).
- Opening chooses a file, and opens a folder. A typed path resolves from the open folder; replacing when saving is confirmed; anything invalid shakes.
- Enter opens or chooses; Esc cancels. Tab goes from entries to the form and footer.

### The form

Below the entries (`ChooserForm`): Name, type filter, choices and checkboxes, then Cancel and the action button. It scrolls past a third of the window.

| Request | Behavior |
| --- | --- |
| `SaveFile` | Name field, focused, from `current_name` or `current_file` |
| `SaveFiles` | Chooses a folder; existing files replaced after one prompt |
| `directory` | Select chooses the selected folders, else the open one |
| `current_folder` | Opens first |
| `choices` | Menus, then checkboxes; returned with any answer |
| `FileChooserExtras` (`additions.rs`) | Windows extras: labels, text fields, notes, disabled controls, button menu, places, per-client last folder (32) |

View, sort, sidebar width and last folder persist (`file_chooser_options`).

### Windows, sessions and operations

- A chooser is not saved in the session and receives no tab. An Oxyde started for one holds the session's tabs without a window until a browsing window opens.
- Notifications, progress cards and conflicts belong to the window they were asked in. A chooser shows no progress cards but opens the operations window after 1 s.
- Closing it while operations run keeps the operations window and Oxyde alive.
- Network locations listed by address cannot be chosen.

### Oxyde's own requests

`own_request.rs` asks the chooser for Extract to… and the Viewer (Space) application. The asking window stays open until the answer, and closing it brings the chooser forward. A chooser destroyed by its owner is forgotten (`main_windows/lifecycle.rs`).

## Linux portal

`linux_portal.rs`. Listed only if the portal reads user portal files (not on NixOS). Checked, the option:

- writes `oxyde.portal` and a D-Bus service under `$XDG_DATA_HOME`;
- puts `oxyde` first on the `FileChooser` line of the user's `portals.conf`, keeping the others as fallback, and restores the file when unchecked;
- restarts `xdg-desktop-portal`, waiting while a portal session (screen cast, remote desktop) or a call is active, up to an hour.

Turned off while the portal still knows Oxyde, the service stays and calls are relayed to the next portal until restart.

### Serving calls

- The running Oxyde serves `impl.portal.FileChooser`; otherwise the bus starts `oxyde --portal`.
- `parent_window` makes a modal child: X11 hints, or `zxdg_importer` on Wayland (GPUI patch `foreign_parent`). Otherwise the window is independent.
- Responses: 0 choice, 1 cancel, 2 closed.

### Falling back

The portal has no timeout for a backend, so Oxyde hands the call to the next portal whenever it cannot answer: interface gone, window failed or not shown within 10 s, or interface panic.

- After two starts without a window, the next one only relays, until 30 s without calls.
- Oxyde exits only once no call waits. A signal crash fails the application's dialog; the next call starts anew.
- `install.sh --uninstall` removes the files and restarts the portal.
- Applications using their toolkit's own dialog keep it.

Try it with `scripts/show-file-chooser.sh`.

## Windows dialogs (experimental)

Four pieces:

| Piece | Code | Role |
| --- | --- | --- |
| Library `oxyde_file_dialog.dll` | `shell/oxyde-file-dialog` | Loaded by applications; wraps the system's dialog |
| Launcher `--choose` | `windows_file_dialog/relay.rs` | Carries the request on stdin and the answer on stdout |
| Oxyde | `windows_file_dialog.rs` | Shows the chooser and answers on a private pipe |
| Registration | `windows_file_dialog/registration.rs` | `HKCU` `InprocServer32` of the open and save classes |

### When the system's dialog is used

The library passes everything to the real dialog, and shows that one if:

- the application added a menu or push button, used `SetFilter`, `SetNavigationRoot` or `FOS_ALLNONSTORAGEITEMS`, or took an unsupported interface (old `GetOpenFileName` path);
- the application is Oxyde, or Oxyde does not show within 15 s, or anything fails.

Combo boxes and radio lists become menus, check buttons checkboxes, edit boxes text fields. Answers are set back before `OnFileOk`; a refused choice is asked again. The save properties pane is not shown.

### Behavior details

- Oxyde's window is owned by the application's before showing, so it opens above it.
- The foreground goes back to the application just before closing.
- The shown filter's extension is added to a saved name without one; filters ignore case.
- A shortcut opened gives its target unless `FOS_NODEREFERENCELINKS`.

Not covered: elevated, 32-bit or packaged applications, and those drawing their own dialog.

### Safety of the registration

COM does not fall back to the system class, so a registration pointing nowhere removes all dialogs. Hence:

- offered only next to the library, not in portable copies;
- the uninstaller withdraws it, and Oxyde removes a registration to a missing library.

By hand, delete `HKCU\Software\Classes\CLSID\{DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7}` and `{C0B4E2F3-BA21-4773-8DBA-335EC946EB8B}`. Updates rename a loaded library ([distribution](../../guides/distribution.md#system-integration)).

### Security products

This is the COM hijacking technique (MITRE T1546.015), so products may alert, block or quarantine it, and some applications refuse unsigned libraries. The library is small, catches its panics in `Show`, writes nothing and contacts only the launcher.

### Diagnostics and tests

- `OXYDE_FILE_DIALOG_LOG=<file>` in an application's environment logs requests and fallbacks.
- `shell/oxyde-file-dialog/tests/dialog.rs` drives the library with a fake launcher; `windows_file_dialog/tests` use real pipes.
- `examples/show_dialog.rs`: `cargo run --offline --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target --example show_dialog -- --help`.
