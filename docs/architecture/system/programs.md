# Running programs

On Linux `xdg-open` runs no program, so Oxyde asks before running one. Windows runs its programs by opening them: nothing differs there. Entry points: `app/run_program.rs`, `components/run_program_dialog.rs`, `crates/oxyde-platform-linux/src/platform/linux_programs.rs`.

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
- Shared libraries, `Type=Link` entries, other users' files that nobody may run and everything else open as before.
- Not looked at: GVfs locations, the trash, archive members, phones, the file chooser. A mount that does not answer is given up on.

## Opening and the menu

- Opening a program asks. Cancel holds the keyboard, so that a second Enter runs nothing.
- The dialog offers what fits: Run, Run in a terminal (binaries and scripts; alone for `Terminal=true`), Display for scripts and desktop entries.
- A desktop entry's name can lie: the dialog shows it beside the arguments as they will be passed, quoted, and `Path=`. Characters that hide or reorder text are replaced (`undisguised`).
- Display opens the default application of the type, else of plain text. A desktop entry is always shown as plain text, so that no desktop starts it.
- **Run as a program**, in the menu of a single item, runs binaries and AppImages at once and scripts in a terminal, as Nautilus. Desktop entries and files still to be allowed are asked about.
- The row follows Open from the start for a name or permissions that may be a program's, disabled until the file is read, so that no row moves. A file that proves none gets no row in its next menu.
- Opening several items runs none: scripts and desktop entries are displayed, binaries and AppImages are left out and counted in a toast.

## The execute permission

- Allowing gives it to the owner only, on the held file, once checked to be the one asked about (`ProgramStamp`).
- On a `noexec` volume, on a read-only one lacking the bit, or when the user may not run the file, the dialog says why and offers no run.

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
