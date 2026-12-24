# System integration

How Oxyde stands in for the system's file manager. See also [Open and Save dialogs](file-dialogs.md), [system menus](menus.md), distribution on [Windows](../../guides/distribution.md) and [Linux](../../guides/linux-distribution.md), and [code loaded by other applications](../../security/status.md#answering-other-applications-dialogs-optional).

## Settings

Under **System integration** in Preferences: default file manager (`app/folder_handler.rs`) and file dialogs (`app/file_chooser/setting.rs`, `Platform::chooses_files`). Both are off by default; only options the system allows are shown.

## One instance per session

A later launch hands its locations to the running Oxyde, which opens tabs and comes forward (`app/instance.rs`). A launch without location opens another window.

### Linux

`linux_instance.rs`.

- The first process owns `io.github.Carlton2001.Oxyde` (`.Devel` for debug builds), requested with `DoNotQueue`, and serves `….Oxyde1.Open`.
- A later launch calls it with the activation token and exits before GPUI starts; the token brings the window forward (GPUI patch `activate_window_with_token`).
- Without a bus or an answer within 5 s, the process runs alone and leaves the session untouched.

### Windows

`windows_instance.rs`.

- A named pipe per release channel, elevation, session and storage folder, so installed, portable and debug copies stay apart. It is writable by the user's medium-integrity processes.
- An elevated Oxyde uses `.Elevated`; a launcher tries its own name then the other.
- The sender checks the pipe owner, allows it to take the foreground and writes its locations.
- Quitting closes the pipe first (`release_instance`), so nothing is taken and lost.
- `windows_startup.rs`: folder arguments open as tabs, a file as its folder, `C:"` as the drive root; switches and Shell names are ignored.

## Default file manager on Linux

`linux_gio/applications.rs`. Checked, the option:

- makes Oxyde the default for `inode/directory`, keeping the previous one (`folder_handler_before`) to restore;
- writes a user D-Bus service for `org.freedesktop.FileManager1` and requests the name, so the bus starts Oxyde rather than Nautilus.

Each start realigns the service with the default. `ShowFolders`, `ShowItems` and `ShowItemProperties` are served. `install.sh --uninstall` removes the service.

Limits: another program's service file for that name competes (the bus keeps the first read); the dock's Files icon is unchanged; non-UTF-8 names are ignored.

## Default file manager on Windows

`windows_folder_handler.rs`, under `HKCU\Software\Classes`, without elevation, followed by `SHChangeNotify`. The option needs `oxyde-folder-launcher.exe` and is not offered to portable copies, except to turn it off.

| Key | Change |
| --- | --- |
| `Directory`, `Drive` | Default verb `open`, command `"<launcher>" "%V"`, empty `DelegateExecute` |
| `CLSID\{52205fd8-…}\shell\opennewwindow` | Win+E goes to the launcher |

- Replaced values are kept as JSON and restored; values that did not exist are removed. Kept commands whose program is gone give back the system's.
- `Folder` is untouched: namespace folders stay Explorer's. The box is checked only if the registration names this copy.

### Win+E on Windows 11 26H2

Explorer bypasses the command while `…\SessionInfo\<session>\DirectLaunchHandlers` holds `microsoft.windows.explorer`, rewritten at each Explorer start (`windows_folder_handler/direct_launch.rs`).

- Oxyde removes the value and registers the launcher with `--reclaim-win-e` in `RunOnce`, which re-registers itself and removes the value again.
- Nothing stays resident. For some 10 to 20 s after Explorer starts, Win+E still opens Explorer.
- Undocumented behavior, measured on build 26300.

### The launcher

`crates/oxyde-folder-launcher` and `windows_folder_launcher.rs`: about 1 MB, no console or runtime. Explorer starts it for every folder. It leaves the folder to its Explorer tab, else hands it to the running Oxyde, else starts Oxyde. Without a folder, it opens a window.

**Explorer keeps its windows** (`windows_explorer_browse.rs`): when Explorer is the parent and an active tab has the folder selected, the tab browses in place. A folder in a multiple selection gets its own Explorer window. Desktop, taskbar, Run and Start requests go to Oxyde.

**Show in folder** (`windows_shell_window.rs`): programs call `SHOpenFolderAndSelectItems`, which asks a shell window to select the file. The launcher registers hidden windows for both identifier lists a profile folder has (drive and known folder), else one caller style fails with `E_ABORT`. It collects the items for up to 10 s and sends them over the pipe (`oxyde-select 1`).

Limit: a program running `explorer.exe /select` itself opens Explorer.

Test: `the_file_a_program_shows_in_the_folder_is_the_selection` (ignored by default, needs a desktop).
