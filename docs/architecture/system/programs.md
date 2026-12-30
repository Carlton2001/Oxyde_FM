# Running programs

On Linux `xdg-open` runs no program, so Oxyde asks before running one. Windows runs its programs by opening them: only [drops](#files-dropped-on-a-program) differ from a file there. Entry points: `app/run_program.rs`, `components/run_program_dialog.rs`, `crates/oxyde-platform-linux/src/platform/linux_programs.rs`.

## What is a program

The content decides, so that documents keep opening where every file has the execute bit, as on FAT, NTFS or SMB mounts (`detect.rs`).

| Kind | Recognised by | Without the execute bit |
| --- | --- | --- |
| Binary | ELF executable, or position-independent one | Opens as any file |
| AppImage | ELF with the `AI` marker at offset 8 | Offered to be allowed |
| Script | `#!` and an absolute interpreter | Offered to be allowed |
| Desktop entry | `.desktop` of `Type=Application` | Not needed |

- A desktop entry is read once, as bytes: what the dialog shows is what runs. One over 64 KiB, or with a group, a key or a line readers disagree about, is no program.
- `xdg-open` never gets a local `*.desktop`, as Xfce among others would start it: every way of opening one that is not asked about displays it as plain text.
- A `Type=Link` entry opens its address when it is `http`, `https` or `mailto`, as KDE does, whose own links have the key `URL[$e]`: `xdg-open` gets the address, never the file. One with a variable or a command to expand is displayed. Any other link is displayed, since a `file` one could lead to a program.
- Shared libraries, other users' files that nobody may run and everything else open as before.
- Not looked at: GVfs locations, the trash, archive members, phones, the file chooser. A mount that does not answer is given up on, once for a whole selection.

## Opening and the menu

- Opening a program asks. Cancel holds the keyboard, so that a second Enter runs nothing.
- The dialog offers what fits: Run, Run in a terminal (binaries and scripts; alone for `Terminal=true`), Display for scripts and desktop entries.
- A desktop entry's name can lie: the dialog shows it beside the arguments as they will be passed, quoted, and `Path=`. Characters that hide or reorder text are replaced (`undisguised`).
- Display opens the default application of the type, else of plain text. A desktop entry is always shown as plain text, so that no desktop starts it.
- **Run as a program**, in the menu of a single item, runs binaries and AppImages at once and scripts in a terminal, as Nautilus. Desktop entries and files still to be allowed are asked about.
- The row follows Open from the start for a name or permissions that may be a program's, disabled until the file is read, so that no row moves. A file that proves none gets no row in its next menu.
- One question at a time: a program opened meanwhile from another window brings it forward.
- Opening several items runs none: scripts and desktop entries are displayed, binaries and AppImages are left out and counted in a toast.

## The execute permission

- Allowing gives it to the owner only, on the held file, once checked to be the one asked about (`ProgramStamp`).
- On a `noexec` volume, on a read-only one lacking the bit, or when the user may not run the file, the dialog says why and offers no run.

## Files dropped on a program

Files and folders dropped on the name column of a list row, or on a card, are opened with that file (`app/drag/programs.rs`). Only the file the pointer is really on takes them. Oxyde's ghost names it, the row highlights, and Ctrl and Shift change nothing. The rest of the row stays the folder shown. A release starts the program named and no other: where a refresh or a scroll has put something else under the pointer, nothing is done.

- What a file takes is read off the UI thread as the drag passes over it, once per drag and one folder's file at a time, so that a silent mount keeps one thread waiting. Archives Oxyde writes and disk images keep their own drop; cloud placeholders, archive members, the trash and phones are not read.
- A program takes real files only, from Oxyde or another application. Not from the trash, the secondary button, a source of streams or the file chooser. The source never loses its files.
- It is never a target of a drag that carries it. In the folder dragged from, the pointer must also travel a few pixels, so that a slip on a press starts nothing.
- Linux asks the question above, which says what the program receives. Binaries, AppImages and scripts that already have the execute bit take files, and desktop entries with `%f` `%F` `%u` `%U`: a drop allows nothing. The paths are the arguments; `%f` and `%u` start the entry once for each.

### Windows

Windows asks nothing, as Explorer (`windows_drop_on_file.rs`).

- Only what runs takes a drop: `.exe` `.com` `.bat` `.cmd` `.scr` `.pif`, the scripts of Windows Script Host (`.js` `.jse` `.vbs` `.vbe` `.wsf` `.wsh`) where the Shell offers it, and shortcuts to these or to an application of the Apps folder. Other files have a drop handler too, and are left alone: a library moves what it is given.
- The Shell's drop handler of the file gets the items, to copy or link and never to move. It quotes their paths, asks for elevation and reports a command line over 32,767 characters.
- The program starts in the folder of the dropped files, or in the one its shortcut names. A batch too: the Shell's drop cannot give it its own folder.
- The Shell quotes a path that has a space and no other. A drop on a batch, or on a shortcut to a batch or to `cmd.exe`, is refused with a notice when a path holds `&` or `^` and no space, or when the line holds two `%`. PowerShell takes a drop only where `-File` names a script. A shortcut expands `%VARIABLE%` in the names it is given.
- A shortcut to a folder or to an archive receives the items by Oxyde's own operations.

## How a program runs

`run.rs`:

- In its folder, or the entry's `Path=` (else the home folder), in a session of its own, without input, reaped when it ends. A file the kernel refuses is not handed to `/bin/sh`.
- Without what Oxyde changed for itself (`environment.rs`): the portable temporary folder, the GPU driver variable, the activation token, the folders of its own AppImage.
- A desktop entry's `Exec` is run as read, without GIO; `gapplication launch` only for a `DBusActivatable` entry without one.
- The terminal is the one Open in terminal uses (`linux_terminal.rs`), in a session of its own. It waits for Enter once the program ends.
- Before a terminal, the kernel loads the program traced, and it is ended before its first instruction: the shell would interpret a refused file. Where tracing is forbidden, this check is skipped.
- An AppImage's errors go to a small `sh` that outlives Oxyde: it keeps the first 64 KiB, to tell that FUSE is missing, and drops the rest.
- Failures are told, among them a missing interpreter, a wrong architecture and an AppImage that ends at once for lack of FUSE.

## Limits

No Wayland activation token is passed to the program: the compositor decides whether its window takes the focus.
