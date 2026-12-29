# Installing Oxyde

Downloads are on the [releases page](https://github.com/Carlton2001/Oxyde_FM/releases/latest). Every release lists its files and their SHA-256 in `SHA256SUMS`, signed in `SHA256SUMS.asc`.

## Windows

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

### With winget

```powershell
winget install Oxyde.Oxyde
```

winget downloads the same installer from the releases page and runs it for the current user. Oxyde then updates itself as above; `winget upgrade Oxyde.Oxyde` also works once the new version reaches the winget catalog.

## Linux

x86-64 only, glibc 2.39 or newer: Fedora 44+, Ubuntu 24.04+, Debian 13+, and other distributions of the same generation. Wayland is recommended; X11 works with the limits listed below.

### Recommended: the install script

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

**Preferences › System integration** makes Oxyde the default file manager and the Open and Save dialogs of other applications (see [system integration](../architecture/system/integration.md)). The dock's Files icon stays the desktop's.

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

### Other installation methods

| Method | Command | When to use it |
| --- | --- | --- |
| **RPM** (Fedora 44+) | `sudo dnf install ./oxyde-<version>-1.fc44.x86_64.rpm` | You want Oxyde in `/usr`, managed by `dnf`. Oxyde announces new versions; install them with `dnf`. |
| **RPM on Silverblue** | `rpm-ostree install ./oxyde-<version>-1.fc44.x86_64.rpm` | Possible, but needs a reboot for every version: the per-user installation is better suited. |
| **DEB** (Ubuntu 24.04+, Debian 13+) | `sudo apt install ./oxyde_<version>-1_amd64.deb` | What the script does on these systems. |
| **Archive** | `tar -xzf oxyde-<version>-x86_64-linux.tar.gz && ./oxyde-<version>-x86_64-linux/install.sh` | Offline installation, any distribution. |

Install Oxyde one way only: a system package and a per-user installation side by side give two copies, and the per-user one takes over the menu entry and the `oxyde` command. Settings in `~/.config/Oxyde` are shared, so switching methods loses nothing.

### Verifying a download by hand

```bash
gpg --import oxyde-packages.asc   # packaging/linux/signing/oxyde-packages.asc
gpg --verify SHA256SUMS.asc SHA256SUMS && sha256sum --ignore-missing -c SHA256SUMS
rpm --import oxyde-packages.asc && rpm -K oxyde-<version>-1.fc44.x86_64.rpm   # RPM signature
```

Key fingerprint: `F9D7 6B9E 3BED D5EA CC9C  FE7D AC2E 961F 3202 9706`.

### Runtime dependencies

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
| Phones and cameras | `gvfs-mtp`, `gvfs-gphoto2`, `gvfs-afc` (iPhone) | `gvfs-backends` | recommended |
| Volumes | `udisks2` | `udisks2` | recommended |
| Signature check | `gnupg2` | `gpgv` | recommended, required for updates |

**Video codecs** are left to you:
- **Fedora**: has no H.264 or HEVC decoder of its own. Enable [RPM Fusion](https://rpmfusion.org/Configuration), then install `libavcodec-freeworld`, with `dnf`, or `rpm-ostree` on Silverblue.
- **Ubuntu and Debian**: install `gstreamer1.0-libav`.

When a codec is missing, the Viewer names it.

## Platform differences

| Feature | Windows | Linux |
| --- | --- | --- |
| Automatic updates | Installer | Per-user installation |
| Disk image mounting | ISO, IMG, VHD, VHDX | ISO, IMG |
| Network drive mapping | Yes | GVfs shares instead |
| Open and Save dialogs | Experimental, installer only | Through the desktop portal |
| Open in Oxyde menu, taskbar menu | Yes | No |
| Shell "More options" menu | Yes | No |
| New submenu | Windows' New menu | User and KDE templates |
| Running programs | By opening them | [Asked first](../architecture/system/programs.md) |
| Cloud sync status | OneDrive and registered cloud drives | No |
| Taskbar progress | Yes | No |
| Right-button drag menu | Yes | No |
| Dragging files to other applications | Yes | Wayland only |
| Confinement | AppContainer | bubblewrap + seccomp, or Landlock |

## Building from source

See the [development guide](development.md), and the [Linux development guide](linux-development.md) for the packages Linux needs.
