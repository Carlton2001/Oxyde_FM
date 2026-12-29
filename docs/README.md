# Oxyde documentation

Code paths in backticks start at `crates/oxyde-ui/src/` for the interface, at `crates/oxyde/` for the application itself, or at the repository root.

## Guides

- [Installation](guides/install.md): editions, install script, signatures, dependencies, platform differences
- [Development](guides/development.md): build, test, split modules
- [Linux development](guides/linux-development.md): setup, checking Windows from Linux, open points
- [Windows distribution](guides/distribution.md): portable, installer, updates, CI and release
- [Linux distribution](guides/linux-distribution.md): RPM, DEB, CI
- [Copy engine benchmark](guides/copy-benchmark.md)
- [Examples](guides/examples.md): benchmarks and generators, by package
- [Visual checks](guides/visual-checks.md)
- [Wayland checks](guides/wayland-checks.md): what was checked and what remains per compositor, driving sway, Mutter and KWin
- Keyboard shortcuts: [English](guides/shortcuts/en.md), [français](guides/shortcuts/fr.md), [Deutsch](guides/shortcuts/de.md), [español](guides/shortcuts/es.md), [italiano](guides/shortcuts/it.md). Oxyde shows these pages in its settings: edit them here.

## Architecture

[Workspace and crates](architecture/workspace.md)

### Interface

- [Interface conventions](architecture/interface/conventions.md)
- [Keyboard](architecture/interface/keyboard.md)
- [File views](architecture/interface/file-views.md)
- [Menus, tooltips and prompts](architecture/interface/windows.md)
- [Main windows and tabs](architecture/interface/main-windows.md)
- [Drag and drop](architecture/interface/drag-and-drop.md)
- [Navigation and search](architecture/interface/search.md)
- [Folder sizes](architecture/interface/folder-sizes.md)
- [Content search](architecture/interface/content-search.md)
- [Quick access](architecture/interface/quick-access.md)

### Files

- [Operations and Turbo](architecture/files/operations.md)
- [Undo and Redo](architecture/files/undo.md)
- [Batch rename](architecture/files/batch-rename.md)
- [Continuing as administrator](architecture/files/administrator.md)
- [Links](architecture/files/links.md)
- [Trash](architecture/files/trash.md)
- [File clipboard](architecture/files/clipboard.md)
- [Folder watching](architecture/files/watchers.md)

Linux:

- [Copies](architecture/files/copies.md)
- [Moves](architecture/files/moves.md)
- [Held-directory effects](architecture/files/held-effects.md)
- [Access and deletion](architecture/files/access.md)
- [Names and paths](architecture/files/names.md)
- [Names that are not valid Unicode](architecture/files/non-unicode-names.md)
- [Properties](architecture/files/properties.md)

### Content

- [Previews](architecture/content/previews.md)
- [Viewer](architecture/content/viewer.md)
- [Windows preview sessions](architecture/content/preview-sessions.md)
- [Linux previews and sandbox](architecture/content/linux-sandbox.md)
- [Archives](architecture/content/archives.md)
- [Archive performance and limits](architecture/content/archive-performance.md)
- [Linux archive open cache](architecture/content/archive-open-cache.md)

### System

- [System integration](architecture/system/integration.md)
- [Open and Save dialogs](architecture/system/file-dialogs.md)
- [System menus](architecture/system/menus.md)
- [Running programs](architecture/system/programs.md)
- [Volumes](architecture/system/volumes.md)
- [Format window](architecture/system/format.md)
- [Network shares](architecture/system/network.md)
- [Linux desktop identity](architecture/system/desktop-identity.md)

## Diagnostics

[Copy](diagnostics/copy.md),
[deletion](diagnostics/delete.md),
[archive compression](diagnostics/archive-compression.md),
[memory](diagnostics/memory.md),
[shutdown](diagnostics/shutdown.md),
[enterprise networks](diagnostics/enterprise-networks.md).

## Security

[Protections and limits](security/status.md),
[retained dependencies and audit](security/dependencies.md).

## Maintaining these docs

[Documentation rules](STYLE.md): folders, names, page structure and writing.
