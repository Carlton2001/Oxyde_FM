# Linux moves

Moves and renames on Linux behave as in Nautilus. A cross-volume move [copies](copies.md) then deletes. Windows moves folders item by item (`Platform::same_mount` is `false`).

Code: [`whole_moves.rs`](../../../crates/oxyde-fs/src/systems/file_ops/copy/whole_moves.rs) (planner), [`history_renamed_dirs.rs`](../../../crates/oxyde-fs/src/systems/history_renamed_dirs.rs) (replay), `linux_rename.rs` (also item rename, trash restore and links).

## Whole-folder moves

A selected folder is renamed whole when its name is free in the destination and both share mount and device (`statx`).

- Item by item otherwise: merge into an existing folder, two selected folders of the same name, another volume, trash and archives.
- The rename waits until all destinations validate, like other effects.
- The folder's identity is the one the selection verified, checked before and tracked after.
- Undo and Redo rename the folder back through the same primitive, never replacing; if the rest fails, renamed folders are put back (journal `renamed_dirs`).

## Volumes without `RENAME_NOREPLACE`

ntfs-3g answers `EINVAL`: the rename checks the name is free, then renames, leaving a race window. Files use a hard-link fallback instead, which has none.

## Pitfalls

- `st_dev` alone does not predict `EXDEV`: Btrfs subvolumes share a mount across devices, bind mounts the reverse.
- Renaming during planning left a folder moved when another source collided.

NTFS rename tests use `OXYDE_TEST_NTFS`.
