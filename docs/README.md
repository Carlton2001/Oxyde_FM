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

Shared:
[workspace and crates](architecture/workspace.md),
[interface](architecture/interface.md),
[windows and menus](architecture/windows.md),
[previews](architecture/previews.md),
[archives](architecture/archives.md),
[operations and Turbo](architecture/operations.md),
[Undo and Redo](architecture/undo.md),
[batch rename](architecture/batch-rename.md),
[trash](architecture/trash.md),
[navigation and search](architecture/search.md),
[volumes](architecture/volumes.md),
[file clipboard](architecture/clipboard.md),
[folder watching](architecture/watchers.md),
[quick access](architecture/quick-access.md),
[system integration](architecture/system-integration.md): default file manager, Open and Save dialogs, single instance, New submenu (Windows Shell, Linux templates folder), More options (Windows).

Linux:
[previews and sandbox](architecture/linux-previews.md),
[copies](architecture/copies.md),
[moves](architecture/moves.md),
[symbolic links](architecture/links.md),
[held-directory effects](architecture/linux-held-effects.md),
[access and deletion](architecture/linux-access.md),
[names and paths](architecture/linux-names.md),
[names that are not valid Unicode](architecture/non-utf8-names.md),
[archive open cache](architecture/linux-open-cache.md),
[properties](architecture/linux-properties.md),
[network](architecture/linux-network.md),
[desktop identity](architecture/desktop-identity.md).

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

## Workspace migration

[Migration to a Cargo workspace](migration/README.md) (French, temporary): plan, progress log, generated crate graph. Removed when the migration closes.

## Maintaining these docs

- English, `kebab-case` file names. `guides/` holds procedures, `architecture/` current contracts, `diagnostics/` problem-solving, `security/` guarantees and decisions.
- State the current behavior, with useful exceptions and code entry points. No work logs, dated results or exhaustive test lists; Git keeps the history. Dated reports and work logs were removed after commit `6d5d720c`, where they can still be read.
- One rule, one reference; other documents link to it. Update this index when adding, moving or removing a page.
