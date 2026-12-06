# Oxyde

<p align="center">
  <img src="screenshots/win-dark-1920.webp" alt="Oxyde on Windows" width="100%" />
</p>

Oxyde is a native file manager built in **Rust**, with a **GPUI** interface and **Tokio** for background work. It combines flexible multipane browsing, an integrated viewer, advanced search, archives and tracked file operations in a customizable desktop workspace, built around one rule: a file operation must never cost you your data.

Oxyde runs on **Windows 10 and 11** and, since version 2.1, on **Linux** (x86-64, Wayland or X11). A few integrations differ between the two systems: see [Platform differences](#platform-differences).

<p align="center">
  <img src="screenshots/linux-light-1920.webp" alt="Oxyde on Linux" width="100%" />
</p>

## Data safety

Copying, moving and deleting are where a file manager can lose data. Oxyde does not consider an operation done because the system accepted it: each step is checked before the next one may destroy anything.

- **Every copy is read back**: once written, each file is read again from the destination and fingerprinted with BLAKE3, and it counts as copied only when that read covers its whole length. The operations window shows the bytes verified beside the bytes written, then "Data verified".
- **A move never removes a source it has not proved**: across volumes, a source is deleted only once its copy is on the disk and the source still matches the copy's fingerprint. If the source changed meanwhile, or the fingerprints differ, both files stay.
- **On the disk, not in a cache**: copies are flushed to the destination volume before the operation reports its end, and a move flushes each batch of copies before removing their sources. A finished operation does not wait in memory for the system to write it.
- **Nothing overwritten by surprise**: every conflict is resolved before the first byte moves, and new files are created exclusively, so a file that appears meanwhile under the same name is never overwritten. A replacement is written beside the existing file and takes its place only once complete and verified: until then, the old version is intact.
- **The file that was checked, and no other**: sources are identified and read through the handle that was checked. A file swapped between the check and the copy is never copied, moved or deleted in its place.
- **Interruptions cleaned up**: a cancel or a failure removes the file being written, and closing Oxyde while operations run asks first, then cancels them cleanly. An update waits for running operations. After a crash or a power cut, a journal kept during the copy lets the next start remove the partial files and say where they were.
- **Undo that checks before acting**: Undo and Redo act only on items that still match what the operation recorded (identity, and fingerprint for copies). An item changed since is left alone and named in a notice, never overwritten.
- **Deletions that report**: Delete moves to the trash, and on Windows the confirmation says when a setting or policy makes a deletion permanent. A deletion goes on past items the system refuses, names the cause and offers to retry them. Restoring from the trash never overwrites, and emptying it never hides an item it could not delete.
- **Archives rewritten safely**: a modified archive is rebuilt beside the original, which is replaced only if its identity, size, date and fingerprint have not changed meanwhile. A change to several archives keeps the originals until all succeed.
- **Read-only stays read-only**: on write-protected volumes and folders you cannot write to, write actions are hidden rather than attempted, and a move out of them becomes a copy.

The exact guarantees and their known limits (network volumes without file identifiers, file systems that record no creation date, interrupted operations that are cleaned but not resumed) are documented in [file operations](docs/architecture/operations.md), [copies](docs/architecture/copies.md), [Undo](docs/architecture/undo.md) and the [security limits](docs/security/status.md).

## Features

### Workspace and browsing

- **Multipane workspace**: browse several locations in resizable panes, rearrange tabs and panes, and drag files between them. On Windows, a drag with the right button ends on a Copy here, Move here or Extract here menu, as in File Explorer. Double-click a separator to share two panes equally, or the sidebar's edge to fit it to its content. Tabs, layout and window geometry are restored between sessions.
- **Tabs**: duplicate tabs, open folders with a middle click, switch locations independently in each pane, and hover a tab while dragging files to switch to it. Closed tabs reopen where they were, even after a restart, and a right click on the back and forward buttons lists the history.
- **Details, tiles and grid views**: virtualized lists, tiles and thumbnail grids in three card sizes, column filters in both views, natural filename sorting, date grouping, an optional checkbox column, type-ahead selection, and rectangle selection that scrolls the list when it reaches an edge.
- **Video thumbnails**: grid views and tooltips show video thumbnails, MKV, WMV, FLV and MPEG included, from the Windows shell or from a decoded frame.
- **Hidden files**: show hidden and system files on demand. On Linux, backup files and names listed in `.hidden` are hidden as in Nautilus.
- **Unix permissions**: an optional octal column on Linux, with its filter, and permissions in file tooltips.
- **Sidebar**: a folder tree whose collapsed folders open when a drag rests on them, the home folder, Oxyde's own favorite folders, quick access shared with the system (Windows quick access, GTK bookmarks) and reordered by dragging, drives and volumes, OneDrive, network locations, the trash, and WSL distributions on Windows.
- **Cloud files**: on Windows, sync status icons for OneDrive and other registered cloud drives, with actions to keep files on the device or free up space.
- **Folder sizes**: calculated in the background with Alt + Shift + S, faster with Turbo mode, and kept up to date while folders change.

### Viewer and previews

- **Integrated Viewer**: follows the selection in a pane, or opens as a separate, resizable window.
- **Documents**: full-resolution images with their technical labels and wheel zoom, animated GIF and WebP, multipage PDFs, and text and source code with syntax highlighting and selection.
- **Markdown and Office**: Markdown rendered GitHub-style (task lists, tables, alerts, footnotes), and text from Office Open XML and OpenDocument files.
- **Folders and archives as a tree**: a read-only tree in the Viewer, with content size, archive size and compression ratio.
- **Audio and video player**: album artwork, track skipping, one volume for audio and video, and technical labels (resolution, codecs, frame rate, sample rate, channels). When a codec is missing, the Viewer says which one.
- **Hover previews**: images, animations, documents and media straight from file tooltips. PowerToys Peek remains available as an optional Windows integration.

### Search

- **Advanced search**: recursive search by name with wildcards or regular expressions, content search (Office documents included, with Word headers, footers, notes and comments, and Excel notes and charts), and date and size filters. Results appear while the search runs, and stopping keeps what was found.
- **Duplicate search**: compares files by name, size, content or combined criteria across several locations, with virtualized results for large sets.

### File operations

- **Operations manager**: a dedicated window with progress, the bytes verified and the current stage (writing to the device, verifying), throughput graphs, pause and cancel, and per-item results. On Windows, progress also shows on the taskbar entry.
- **New submenu**: create files from the system's templates: Windows' own New menu, and on Linux the user's templates and KDE's.
- **Conflicts and Undo**: destination conflicts are resolved before transfers start, item by item or by folder, and Undo and Redo cover copies, moves, moves to the trash, renames and new folders for the session.
- **Partial failures**: a deletion keeps going past items it cannot remove, marks them as failed, names the cause (file in use, access denied) and offers to retry them.
- **Turbo mode**: higher priority and extra parallelism, with storage-aware transfers, deletions and folder sizes, and parallel ZIP, 7z and Zstandard compression.
- **Recycle Bin and trash**: browse, restore and delete trashed items, and set their limits. Emptying goes on past items that cannot be deleted, and the trash's properties show its progress. On Linux, Oxyde uses the freedesktop trash, with GNOME and KDE settings.
- **Deletion confirmation**: on by default, it can be turned off in the trash's properties (right click on the trash in the sidebar, then Properties, option "Display delete confirmation"). Without it, Delete and Shift + Delete act at once; a deletion that a Windows setting or policy would make permanent still asks.
- **Properties**: sections for general details, permissions and owners (Unix permissions and MIME types on Linux), and folder contents.
- **Open With**: the system's applications, with a search field and a default application switch on Linux.
- **Terminal**: open a folder in a terminal with Ctrl + . on Linux.

### Archives and disk images

- **Archive browsing**: browse (also from a path typed in the address bar), open and extract ZIP, 7z, RAR (multivolume included), TAR in all its compressions, and single compressed files. Extract here, or Extract to… a folder picked in Oxyde's own chooser.
- **Archive editing**: create and modify ZIP, 7z, TAR and TAR.ZST archives from the workspace.
- **Encrypted archives**: open and create password-protected ZIP and 7z archives, open protected RAR archives, and remember passwords for the session.
- **Disk images**: ISO9660 ISO/IMG images can be browsed directly, with their Joliet and Rock Ridge long names. ISO and IMG images can be mounted and unmounted on both systems, and VHD and VHDX images on Windows.

### Volumes and network

- **Windows volumes**: mount and eject drives, and see which applications block a USB ejection.
- **Linux volumes**: through UDisks2, mount on click, unmount and eject, and see which processes keep a volume busy.
- **Network on Windows**: map and disconnect network drives.
- **Network on Linux**: SMB, SFTP, FTP and WebDAV shares through GVfs, with recent servers shared with Nautilus and passwords remembered until logout.

### System integration

- **Default file manager** (Preferences › System integration, off by default): folders opened by other applications, and their "Show in folder", open in Oxyde in a new tab of the running window, with the file selected. On Windows, Windows + E opens Oxyde too, while folders opened inside a File Explorer window stay there. Turning the option off gives folders back to the application they opened with before.
- **Open and Save dialogs** (off by default): applications that ask for a file to open or a place to save get an Oxyde window. On Linux this goes through the desktop portal (Firefox, Chrome, Flatpak applications). On Windows it is **experimental** and installer-only: applications that add their own options to the dialog, run as administrator or are 32-bit keep the Windows dialog, and security software may flag the registration it relies on (see [System integration](docs/architecture/system-integration.md#windows-dialogs-experimental)).
- **Windows menus**: the installed copy adds **Open in Oxyde** to the menus of folders while it is not the default file manager, and Oxyde's taskbar menu lists the pinned folders and **Run as administrator**.

### Security

- **Confined workers**: decoders and archive codecs run in separate worker processes with resource limits, and their responses are checked. Windows uses AppContainer; Linux uses bubblewrap and seccomp, or Landlock where bubblewrap cannot run.
- **Data safety**: file identities, archive paths and copies are checked, and outputs are kept only once complete: see [Data safety](#data-safety).
- **Signed releases**: the Windows updater is signed with minisign, and Linux packages with Oxyde's own GPG key.
- **Details**: the [security documentation](docs/security/status.md) covers the scope and remaining limits.

### Personalization

- **Themes**: thirteen built-in themes, including GitHub, Ayu, Monokai and Solarized, plus your own themes built from six colors.
- **Theme files**: user themes are saved apart from preferences, so a preferences reset keeps them.
- **Color vision**: a setting that keeps file colors distinct for red-green and blue-yellow color vision.
- **Interface**: adjustable UI scale, window buttons in the style of the Linux desktop (GNOME or KDE), and five languages: English, French, Spanish, German and Italian.

## Issues and contributions

Oxyde started as a personal learning project. It has become a complete file manager for daily use, distributed for Windows and Linux with signed releases and automatic updates, and developed with documented architecture, automated tests and checks on both systems.

**Issues are very welcome.** Bug reports, crashes, an operation that did not do what you expected with your files, behavior that differs from your desktop's own file manager, missing features or ideas: [open an issue](https://github.com/Carlton2001/Oxyde_FM/issues). Reports of possible data loss are handled first. A useful report gives:

- the Oxyde version (Preferences › About) and the edition (installer, portable, DEB, RPM or per-user installation);
- the system: Windows version, or the distribution, desktop and session (Wayland or X11);
- the steps that reproduce the problem, and what you expected;
- when relevant, the lines of `oxyde.log` around it, with personal paths removed. The log sits next to `config.json`: `%APPDATA%\oxyde` on Windows, `~/.config/Oxyde` on Linux, the `data` folder of the portable edition.

**Pull requests are not accepted.** Oxyde's code is written and reviewed by its author alone, to keep one consistent design and one standard of verification; pull requests are closed without being merged. If you have a fix in mind, describe it in an issue: it is the fastest way to get it into Oxyde.

Since the project is licensed under the **GNU GPL v3**, you are welcome to fork it, experiment with the code and build your own versions.

## Keyboard shortcuts

These shortcuts apply while the file pane has keyboard focus.

| Navigation and focus | Shortcut |
| --- | --- |
| Switch between panes | Tab / Shift + Tab |
| Go back, or up if there is no history | Backspace |
| Go to the parent directory | Alt + Up |
| Open the selected folder or file | Enter |
| Select the file starting with a letter | Type its first letters |
| Open quick search | Ctrl + F |
| Edit the path | Ctrl + L |
| Add a pane | Ctrl + N |
| Open / Close the Viewer | Alt + V |
| Open a folder in a new tab | Middle click |
| Open a terminal here (Linux) | Ctrl + . |

| File operations | Shortcut |
| --- | --- |
| Copy / Cut / Paste | Ctrl + C / X / V |
| Copy full paths | Ctrl + Shift + C |
| Copy names | Ctrl + Alt + C |
| Create a folder | Ctrl + Shift + N |
| Move to the trash | Delete |
| Delete permanently | Shift + Delete |
| Rename | F2 |
| Select all / Deselect all | Ctrl + A / Ctrl + Shift + A |
| Show properties | Alt + Enter |
| Open the context menu | Menu or Shift + F10 |
| Calculate folder sizes | Alt + Shift + S |
| Undo / Redo supported operations | Ctrl + Z / Ctrl + Y or Ctrl + Shift + Z |

| Tabs and view | Shortcut |
| --- | --- |
| Next tab | Ctrl + Tab or Ctrl + PageDown |
| Previous tab | Ctrl + Shift + Tab or Ctrl + PageUp |
| Reopen the last closed tab | Ctrl + Shift + T |
| Change the grid card size | Ctrl + wheel over a grid |
| Refresh | F5 or Ctrl + R |
| Increase / Decrease UI scale | Ctrl + Plus / Minus |
| Reset UI scale | Ctrl + 0 |

In the media Viewer, Space toggles playback, and Left / Right navigate images or videos of the same type. PowerToys Peek uses its configured activation shortcut; Space is available when enabled in Peek.

## Installation

Downloads are on the [releases page](https://github.com/Carlton2001/Oxyde_FM/releases/latest). Every release lists its files and their SHA-256 in `SHA256SUMS`, signed in `SHA256SUMS.asc`.

### Windows

Windows 10 or 11, x64.

| Edition | File | Updates |
| --- | --- | --- |
| **Installer** (recommended) | `Oxyde_FM_<version>_x64-setup.exe` | Automatic: Oxyde announces new versions and installs them from Preferences › About |
| **Portable** | `Oxyde_FM-<version>-x64-portable.zip` | By hand: download the new ZIP from the releases page |

- **Installer**:
  - installs for the current user into `%LOCALAPPDATA%\Programs\Oxyde_FM`, without administrator rights;
  - adds a Start menu shortcut, an optional desktop shortcut and an uninstall entry;
  - adds **Open in Oxyde** to the menus of folders and changes no file association: Oxyde takes over folders from File Explorer only when **Default file manager** is turned on.
- **Portable edition**: extract the ZIP and run `Oxyde_FM/Oxyde_FM.exe`. Preferences, session, logs and caches stay in the `data` folder next to it, so the whole folder can move to a USB stick. Keep the worker executables and `oxyde-folder-launcher.exe` next to `Oxyde_FM.exe`. The Open and Save dialogs and the Open in Oxyde menu need the installer.
- **Executables** are not code-signed: Windows SmartScreen may ask for confirmation on first launch.

### Linux

x86-64 only, glibc 2.39 or newer: Fedora 44+, Ubuntu 24.04+, Debian 13+, and other distributions of the same generation. Wayland is recommended; X11 works with the limits listed below.

#### Recommended: the install script

```bash
curl -fsSL https://github.com/Carlton2001/Oxyde_FM/releases/latest/download/install.sh | bash
```

The script checks the release signature with `gpgv` (or the checksums alone when `gpgv` is missing), then picks the right format for your system:

| Distribution | What the script installs | Updates |
| --- | --- | --- |
| **Ubuntu, Debian** and derivatives | The DEB package, through `apt` (asks for your password) | Oxyde announces new versions and downloads the DEB |
| **Fedora Workstation**, **Fedora Silverblue / Kinoite** and other image-based systems, **Arch**, **openSUSE** and others | A per-user installation in `~/.local`: no root, no reboot | Automatic: Oxyde downloads, verifies and installs new versions from Preferences › About |

- **Why the DEB on Debian and Ubuntu**: it installs the AppArmor profile Ubuntu needs to let Oxyde confine its decoders.
- **Missing dependencies**: the script lists the missing runtime dependencies with the feature each one carries, shows the exact `dnf`, `rpm-ostree`, `apt-get`, `pacman` or `zypper` command, and offers to run it. On image-based systems such as Silverblue, Oxyde itself needs no system change: only these components are layered with `rpm-ostree`, and become available after a restart.

**Update or uninstall**: run the same command again. A menu, driven with the arrow keys, says which version is installed and offers to update, reinstall or uninstall it; uninstalling asks whether to keep your settings.

**Preferences › System integration** makes Oxyde the default file manager and the Open and Save dialogs of other applications (see [System integration](#system-integration)). The dock's Files icon stays the desktop's.

Options, for scripts (with an option, no menu is shown):

| Option | Effect |
| --- | --- |
| `--version X.Y.Z` | Installs a given version |
| `--archive FILE` | Installs a downloaded archive, offline |
| `--set-default` | Makes Oxyde the default application for folders, as its option in Preferences does |
| `--yes` | Installs missing dependencies without asking |
| `--uninstall` | Removes the per-user installation, its cache and the associations naming it (folders and Open dialogs included), then asks whether to delete your settings |
| `--purge` | With `--uninstall`, deletes your settings without asking |

To pass options through the pipe, add `-s --` after `bash`:

```bash
curl -fsSL https://github.com/Carlton2001/Oxyde_FM/releases/latest/download/install.sh | bash -s -- --version 2.1.0
```

Running the `install.sh` found in an extracted archive installs that archive.

#### Other installation methods

| Method | Command | When to use it |
| --- | --- | --- |
| **RPM** (Fedora 44+) | `sudo dnf install ./oxyde-<version>-1.fc44.x86_64.rpm` | You want Oxyde in `/usr`, managed by `dnf`. Oxyde announces new versions; install them with `dnf`. |
| **RPM on Silverblue** | `rpm-ostree install ./oxyde-<version>-1.fc44.x86_64.rpm` | Possible, but needs a reboot for every version: the per-user installation is better suited. |
| **DEB** (Ubuntu 24.04+, Debian 13+) | `sudo apt install ./oxyde_<version>-1_amd64.deb` | What the script does on these systems. |
| **Archive** | `tar -xzf oxyde-<version>-x86_64-linux.tar.gz && ./oxyde-<version>-x86_64-linux/install.sh` | Offline installation, any distribution. |

Install Oxyde one way only: a system package and a per-user installation side by side give two copies, and the per-user one takes over the menu entry and the `oxyde` command. Settings in `~/.config/Oxyde` are shared, so switching methods loses nothing.

#### Verifying a download by hand

```bash
gpg --import oxyde-packages.asc   # packaging/linux/signing/oxyde-packages.asc
gpg --verify SHA256SUMS.asc SHA256SUMS && sha256sum --ignore-missing -c SHA256SUMS
rpm --import oxyde-packages.asc && rpm -K oxyde-<version>-1.fc44.x86_64.rpm   # RPM signature
```

Key fingerprint: `F9D7 6B9E 3BED D5EA CC9C  FE7D AC2E 961F 3202 9706`.

#### Runtime dependencies

The packages and the install script take care of these; the signature check is only proposed by the install script. Recommended dependencies only remove their own feature when missing.

| Role | Fedora | Debian / Ubuntu | Level |
| --- | --- | --- | --- |
| Decoder confinement | `bubblewrap`, `libseccomp` | `bubblewrap`, `libseccomp2` | required |
| GIO, trash settings | `glib2` | `libglib2.0-0t64`, `libglib2.0-bin` | required |
| Rendering | `vulkan-loader`, `mesa-vulkan-drivers` | `libvulkan1`, `mesa-vulkan-drivers` | required |
| Windows and fonts | `libwayland-client`, `fontconfig`, a sans font | `libwayland-client0`, `libfontconfig1`, a font | required |
| Opening files elsewhere | `xdg-utils` | `xdg-utils` | required |
| PDF | `poppler-glib` | `libpoppler-glib8t64` | recommended |
| Audio and video | `gstreamer1-plugins-base`, `-good` | `gstreamer1.0-plugins-base`, `-good` | recommended |
| Network shares | `gvfs`, `gvfs-fuse`, `gvfs-smb` | `gvfs`, `gvfs-fuse`, `gvfs-backends` | recommended |
| Volumes | `udisks2` | `udisks2` | recommended |
| Signature check | `gnupg2` | `gpgv` | recommended, required for updates |

**Video codecs** are left to you:
- **Fedora**: has no H.264 or HEVC decoder of its own. Enable [RPM Fusion](https://rpmfusion.org/Configuration), then install `libavcodec-freeworld`, with `dnf`, or `rpm-ostree` on Silverblue.
- **Ubuntu and Debian**: install `gstreamer1.0-libav`.

When a codec is missing, the Viewer names it.

### Platform differences

| Feature | Windows | Linux |
| --- | --- | --- |
| Automatic updates | Installer | Per-user installation |
| Disk image mounting | ISO, IMG, VHD, VHDX | ISO, IMG |
| Network drive mapping | Yes | GVfs shares instead |
| Open and Save dialogs | Experimental, installer only | Through the desktop portal |
| Open in Oxyde menu, taskbar menu | Yes | No |
| PowerToys Peek, Shell "More options" menu | Yes | No |
| New submenu | Windows' New menu | User and KDE templates |
| Cloud sync status | OneDrive and registered cloud drives | No |
| Taskbar progress | Yes | No |
| Right-button drag menu | Yes | No |
| Dragging files to other applications | Yes | Wayland only |
| Confinement | AppContainer | bubblewrap + seccomp, or Landlock |

## Building from source

### Windows

- [Rust](https://www.rust-lang.org/tools/install) with the MSVC x64 toolchain.
- Visual Studio Build Tools with the Visual C++ build tools and the Windows SDK.

```powershell
cargo build --bins
cargo run
```

Build all binaries before launching: `cargo run` alone does not rebuild the worker executables. The library shown in place of the Open and Save dialogs is a package of its own:

```powershell
cargo build --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target
```

Add `--offline` once dependencies are cached. The portable ZIP and the installer are built as described in the [Windows distribution guide](docs/guides/distribution.md).

### Linux

On Fedora:

```bash
sudo dnf install gcc gcc-c++ make pkgconf-pkg-config fontconfig-devel freetype-devel \
  libxkbcommon-devel libxkbcommon-x11-devel libxcb-devel wayland-devel vulkan-loader
cargo build --bins
cargo run
```

Packages are built with `bash scripts/build-linux-packages.sh --rpm | --deb | --tar`: see the [Linux distribution guide](docs/guides/linux-distribution.md) and the [Linux development guide](docs/guides/linux-development.md).

## Technology stack

- **Application and UI**: Rust and [GPUI](https://github.com/zed-industries/zed/tree/main/crates/gpui), with GPU-accelerated native rendering.
- **Background work**: Tokio, confined worker processes, and asynchronous folder watching.
- **System integration**: a shared `Platform` abstraction with Windows and Linux implementations (Win32, Shell and COM on Windows; GIO, GVfs, UDisks2, GStreamer, poppler and the desktop portal on Linux).
- **Localization**: Fluent catalogs for five languages.
- **Icons**: official [Lucide](https://lucide.dev/) SVG assets.

## Documentation

Technical documentation lives in [docs/](docs/README.md), with guides for [development](docs/guides/development.md), [Windows distribution](docs/guides/distribution.md), [Linux distribution](docs/guides/linux-distribution.md) and [security protections and limits](docs/security/status.md).

## License

This project is licensed under the **GNU GPL v3**. See the [LICENSE](LICENSE) file for details.

Developed with passion by **Carlton2001**.
