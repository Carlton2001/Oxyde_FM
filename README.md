# Oxyde

<p align="center">
  <img src="docs/images/win-dark-1920.webp" alt="Oxyde on Windows" width="100%" />
</p>

Oxyde is a native file manager for **Windows 10 and 11** and **Linux**, built in **Rust** with a **GPUI** interface and **Tokio** for background work. It combines multipane browsing, an integrated viewer, advanced search, archives and tracked file operations, built around one rule: a file operation must never cost you your data.

## Data safety

Oxyde does not consider an operation done because the system accepted it: each step is checked before the next one may destroy anything.

- **Every copy is read back** from the destination, compared with its source and flushed to the disk before the operation ends. From a network share, comparing would download everything twice: the copy is read back alone, and Oxyde says so.
- **A move never removes a source it has not proved**: the source goes only once its copy is on the disk and still matches it.
- **Nothing is overwritten by surprise**: conflicts are settled before the first byte moves, and a replaced file stays intact until its replacement is complete and verified.
- **Interruptions are cleaned up**: a cancel or a failure removes the partial file, and after a crash or a power cut the next start removes what was left and says where.
- **Undo checks before acting**, and deletions name the items the system refused.

The guarantees and their limits: [file operations](docs/architecture/files/operations.md), [copies](docs/architecture/files/copies.md), [Undo](docs/architecture/files/undo.md), [security](docs/security/status.md).

## Features

- **Workspace**: tabs, resizable panes and several windows, with drag and drop between them, restored between sessions.
- **Views**: details, tiles, thumbnail grids and a photo gallery, column filters, natural sorting and date grouping.
- **Sidebar**: folder tree, favorites, folders pinned with the system, cloud drives, volumes, network and trash.
- **Viewer**: images, PDF, text and code, Markdown, Office documents, audio and video, in a pane or a window of its own.
- **Search**: by name, wildcards or regular expressions, inside documents, by date and size, and a duplicate search.
- **Operations**: progress, throughput, pause, verification, Undo and Redo, and a Turbo mode.
- **Archives and disk images**: create and edit ZIP, 7z and TAR, open RAR, passwords included; ISO and IMG browsed or mounted, VHD and VHDX on Windows.
- **Volumes and network**: mount and eject, see what keeps a volume busy; network drives on Windows, SMB, SFTP, FTP and WebDAV on Linux.
- **System integration**: default file manager and Open and Save dialogs, both optional (experimental dialogs on Windows).
- **Keyboard**: the keys of Explorer and Nautilus, listed in Preferences › Keyboard shortcuts (F1).
- **Confinement**: decoders and archive codecs run in confined worker processes.
- **Personalization**: fourteen themes plus your own, following the system's light and dark modes, a color vision setting, interface scale and five languages.

## Installation

Downloads are on the [releases page](https://github.com/Carlton2001/Oxyde_FM/releases/latest).

- **Windows** 10 or 11, x64: the installer (`Oxyde_FM_<version>_x64-setup.exe`) installs for the current user, without administrator rights, and updates itself; the portable ZIP keeps everything in its folder. Executables are not code-signed: SmartScreen may ask for confirmation. With winget:

  ```powershell
  winget install Oxyde.Oxyde
  ```

- **Linux** x86-64 with glibc 2.39 or newer (Fedora 44+, Ubuntu 24.04+, Debian 13+):

  ```bash
  curl -fsSL https://github.com/Carlton2001/Oxyde_FM/releases/latest/download/install.sh | bash
  ```

  The script checks the release signature, installs the DEB on Debian and Ubuntu or a per-user installation elsewhere, and offers the missing dependencies. Run it again to update or uninstall.

Other methods, script options, signature checks, dependencies and platform differences: [installation guide](docs/guides/install.md). To build from source: [development guide](docs/guides/development.md).

## Issues and contributions

**Issues are very welcome**: bugs, crashes, an operation that did not do what you expected, missing features or ideas. [Open an issue](https://github.com/Carlton2001/Oxyde_FM/issues); reports of possible data loss are handled first. Give the Oxyde version and edition (Preferences › About), your system, the steps to reproduce, and if relevant the lines of `oxyde.log` around the problem (next to `config.json`: `%APPDATA%\oxyde` on Windows, `~/.config/Oxyde` on Linux, the `data` folder of the portable edition).

**Pull requests are not accepted**: the code is written and reviewed by its author alone, to keep one design and one standard of verification. Describe a fix in an issue instead. Under the GPL v3, you are welcome to fork the project.

Technical documentation: [docs/](docs/README.md).

## License

This project is licensed under the **GNU GPL v3**. See the [LICENSE](LICENSE) file for details.

Developed with passion by **Carlton2001**.
