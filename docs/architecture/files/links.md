# Links

How Oxyde handles symbolic links and, on Windows, junctions. Every operation acts on the link, never on its target: a copy, a move, a deletion, a measure or a comparison neither enters it nor loops.

## Display

On Windows, links and junctions keep the single link icon. On Linux:

| Link to | Behaves as |
| --- | --- |
| Folder | A folder, browsed in the link's path as in Nautilus |
| File | Shows the target's size |
| Nothing | Stays a link, typed "Broken link" |

- The icon tells the kind of target. Properties show the target path and describe the object pointed to, or the link itself when broken.
- Folder size measures never measure or traverse a link.
- `file_entry_from_metadata` follows the link outside Windows for type and size.

## Copy

Like `cp -P` and Nautilus, the link is recreated with the same target, relative or absolute, never followed.

1. **Selection** (`SelectedLink`): identity and target (`LinkTarget`) are read on the link's own handle, not its name (`Platform::source_link_target`).
2. **Plan**: links are 0-byte items validated with files. A broken link occupies its name, so it is a conflict. A link to a folder is one item too, never merged with a folder.
3. **Execution**, after folders and before files: identity and target are rechecked, then the link is made in the held destination parent (`Platform::create_link`), which refuses an existing name.

- Replace creates the link under a private name then renames it over the destination; a folder is thus never replaced.
- FAT, exFAT and the share of a WSL distribution hold no link: the item is [asked about](operations.md#items-that-fail), without Retry (`LINKS_NOT_HELD`). The server of a Windows share lets only the administrators of its computer create one, and answers any other account the same way.
- The journal records source, target and identity (`HistoryLink`). Undo removes the link only if still the same; Redo needs the same source target and a free destination. A replacement blocks Undo.

### Windows

Explorer copies the target of a link to a file, and an empty folder for a link to a folder. Oxyde copies the link, as `robocopy /SL /SJ` does (`windows_links.rs`).

| Reparse point | Copy |
| --- | --- |
| Symbolic link | As is. Windows wants an administrator or the developer mode, otherwise the item is asked about (`LINK_RIGHT_MISSING`) |
| Junction, volume mounted in a folder, WSL link, app execution alias | As is, no right needed |
| Junction kept for old programs | Left out |
| File whose content a driver or its server gives: deduplicated, kept elsewhere (`is_served`) | Its content, as for any file |
| Any other: socket, Linux link or FIFO seen through `\\wsl.localhost`, folder of an unknown kind | Asked about, without Retry |

- The reparse data is copied without being read further. Hidden, system and read-only attributes follow, dates and permissions do not.
- Junctions kept for old programs are hidden, system and closed to listing: Documents holds three (My Music, My Pictures, My Videos). `LinkTarget::is_compatibility` knows them by their attributes. As in Explorer, they never raise a question: copies, archives and phones go without them (`goes_quietly`). A move takes them along, after everything else. Where the destination holds no link or has the name already, they are removed with their folder, once nothing else is left in it (`SourceDirectories::leave_with`): a folder that stays keeps them. Undo does not bring those back. Chosen themselves, they are links like any other.
- OneDrive items show no reparse point to Oxyde and stay ordinary files. Files deduplicated by Windows Server show one, whose tag does not stand for another object. The bare object holds no usable content: `open_served` reads its tag, opens the file through its driver, then checks that both are the same file. Without the driver Windows opens nothing (error 1920), and the item is asked about.

## Special files

A FIFO, a socket or a device cannot be copied: the item is asked about, without Retry, and a move leaves it with its folders. Chosen alone, it is refused. A folder renamed whole takes them along.

## Move

`link_moves::move_link` rechecks the link, renames it without replacing between held parents, then rechecks it; a substituted link is put back.

- ntfs-3g refuses `RENAME_NOREPLACE`: name check then rename, with a race window.
- Across volumes the link is recreated, and the source removed only if unchanged; otherwise the copy is removed and the move fails.
- Undo (`moved_links`) needs a free original location and the same link, and recreates original folders. Redo applies the same checks.

## Links in archives

tar, zip, 7z, RAR and ISO images with Rock Ridge store links. An extracted link followed by a later entry could write outside the destination, so links are created last and only when they stay inside.

The rule and the resolution are text only, in [`archive_links.rs`](../../../crates/oxyde-archive-protocol/src/utils/archive_links.rs) of the protocol crate; [`systems/archive_links.rs`](../../../crates/oxyde-archive/src/systems/archive_links.rs) creates them. Decoders only report the kind and the text of a target, both hostile.

| Action | What becomes of a link |
| --- | --- |
| Browse | Shown as a link, to a folder, a file or nothing, with its target in Properties. Followed inside the archive only (`Tree::resolve`, 40 hops); a folder link lists its folder, under the folder's own path |
| Open | The file it leads to, under the link's name, whose extension chooses the program as on a disk. A 7z or an encrypted ZIP lacks targets in its index: `archive_follow.rs` reads them on their own, within the time limit of one read |
| Extract | Created if confined, else left out and told |
| Copy or drag out | Files and hard links only; symbolic links are left out and told, a selected one included |
| Move, delete, rename, create, copy in | Refused before any write (`ArchiveHoldsLinks`), hard links and special files included: a rebuild would lose them |
| Compress a link | Refused before any write (`ArchiveLinkRefusal`). Junctions kept for old programs are left out instead; a move into an archive leaves them in their folder |

**The rule** (`confined_target`): a relative target in valid UTF-8, up to 4,096 bytes, whose `..` come before any name and do not climb above the extracted folder. `docs/../x` is refused: `docs` may be a link, and `..` would then lead beside its target. A Windows link recorded by 7-Zip (reparse data) is reduced to its text, then follows the same rule.

**Marks of Windows** (attribute 0x400 without a Unix mode): a file is a link only if its data says so, since deduplicated and online files bear the mark too. A folder with members is a folder (OneDrive); an empty one is a link to a folder, of which 7-Zip keeps nothing: told as `Unreadable`, and changes are refused.

**Order**: files and folders, then the folders that hold links, even left out, hard links, and symbolic links in the archive's order; permissions close last. Creation is exclusive, below held folders. A link that meets a folder or an item of its name is left out. Cleanup removes links first, by identity.

- A hard link may come before its file. It never leaves the archive (`NoOriginal`). Where a file has a single name (FAT), or when RAR says "copy", it is a copy that counts against the size limit.
- Another name of a symbolic link is that link, under the rule where the name stands.
- Pipes, sockets and devices are never created.
- What is left out is not a failure: the rest stays, and the operation ends as `FilesNotGiven` with its causes counted (`MemberLeft`). On Windows, the first refusal for lack of right (`RightMissing`) or on a volume without links (`NotHeld`) holds for the links after it. A target too long for the volume (`TooLong`) concerns its link only.
- A link that leads nowhere is made as a file link on Windows, unless its target ends with a separator.

Pitfall: `exists()` misses a broken link; conflict and replacement detection use `symlink_metadata`.
