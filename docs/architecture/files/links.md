# Symbolic links

How Oxyde handles symbolic links on Linux. Deleting and renaming act on the link, never its target. On Windows, links and junctions keep the single link icon and are refused by transfers.

## Display

| Link to | Behaves as |
| --- | --- |
| Folder | A folder, browsed in the link's path as in Nautilus |
| File | Shows the target's size |
| Nothing | Stays a link, typed "Broken link" |

- The icon tells the kind of target. Properties show the target path and describe the object pointed to, or the link itself when broken.
- Folder size measures never measure or traverse a link.
- `file_entry_from_metadata` follows the link outside Windows for type and size.

## Copy

Like `cp -P` and Nautilus, the link is recreated with the same target text, never followed.

1. **Selection** (`SelectedLink`): identity and target are read on the link's `O_PATH` descriptor, not its name. Windows returns no target (`Platform::source_link_target`).
2. **Plan**: links are 0-byte items validated with files. A broken link occupies its name, so it is a conflict.
3. **Execution**, after folders and before files: identity and target are rechecked, then `symlinkat` in the held destination parent, which refuses an existing name.

- Replace creates the link under a private name then renames it over the destination; a folder is thus never replaced.
- FAT and exFAT have no links: the copy fails with the system error.
- The journal records source, target and identity (`HistoryLink`). Undo removes the link only if still the same; Redo needs the same source target and a free destination. A replacement blocks Undo.

## Move

`link_moves::move_link` rechecks the link, renames it without replacing between held parents, then rechecks it; a substituted link is put back.

- ntfs-3g refuses `RENAME_NOREPLACE`: name check then rename, with a race window.
- Across volumes the link is recreated, and the source removed only if unchanged; otherwise the copy is removed and the move fails.
- Undo (`moved_links`) needs a free original location and the same link, and recreates original folders. Redo applies the same checks.

## Archives refuse links

tar, zip and 7z can store links, but an extracted link followed by a later entry can write outside the destination.

- Link entries are refused on opening, extraction and in the archive workspace.
- Compressing or copying into an archive a link, or a folder holding one, is refused before any write (`ArchiveLinkRefusal`). Archiving the target instead would pull in outside data.
- Lifting this requires extracting links last, never following them, with targets confined to the destination.

Pitfall: `exists()` misses a broken link; conflict and replacement detection use `symlink_metadata`.
