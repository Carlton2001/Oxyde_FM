# Moves

Moves behave as in Explorer and Nautilus: a rename on the same volume, else a [copy](operations.md#writing-files) then a deletion.

Code: [`whole_moves.rs`](../../../crates/oxyde-fs/src/systems/file_ops/copy/whole_moves.rs) (planner), [`history_renamed_dirs.rs`](../../../crates/oxyde-fs/src/systems/history_renamed_dirs.rs) (replay), `linux_rename.rs` (also item rename, trash restore and links).

## Whole-folder moves

A selected folder is renamed whole when its name is free in the destination and both are on the same volume (`Platform::same_mount`; on Linux, same mount and device by `statx`).

- Item by item otherwise: merge into an existing folder, two selected folders of the same name, something skipped in it, another volume, trash and archives.
- The rename waits until all destinations validate, like other effects.
- Windows refuses to rename a folder while a program holds an item below it, or without the right to delete it. The folder then moves item by item, and those that cannot are [asked about](operations.md#items-that-fail).
- On Windows, a folder renamed whole keeps its permissions, as in Explorer; moved item by item, its folders take the destination's.
- The folder's identity is the one the selection verified, checked before and taken again after each rename: exFAT identifies a folder by its entry in its parent.
- Undo and Redo rename the folder back through the same primitive, never replacing; if the rest fails, renamed folders are put back (journal `renamed_dirs`).

## Linux volumes without `RENAME_NOREPLACE`

ntfs-3g answers `EINVAL`: the rename checks the name is free, then renames, leaving a race window. Files use a hard-link fallback instead, which has none.

## Pitfalls

- `st_dev` alone does not predict `EXDEV`: Btrfs subvolumes share a mount across devices, bind mounts the reverse.
- Renaming during planning left a folder moved when another source collided.

NTFS rename tests on Linux use `OXYDE_TEST_NTFS`; exFAT ones on Windows, `OXYDE_TEST_EXFAT`.
