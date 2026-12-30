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

## Creating

The menu of items has Create link on Linux (a symbolic link) and Create shortcut on Windows (a `.lnk`), made beside each item (`app/new_link.rs`). While the clipboard holds files, the background menu has Paste as Link or Paste shortcut. Ctrl+Shift+M and Ctrl+M do the same, as in Nautilus, and a [drag](../interface/drag-and-drop.md#links) makes them too. The new items are selected, no renaming starts.

- A symbolic link holds the absolute path as browsed, as in Nautilus. A link to a link points to that link.
- A shortcut holds its target and, for a file, the folder to start in. The icon is left to Windows. A shortcut to a shortcut is a copy of it, as in Explorer. A long path is written with short names (`windows_shortcuts.rs`).
- Windows symbolic links are not offered: `mklink` makes them.
- Names follow Nautilus, "Link to a" then "Link to a (2)", with "a" itself first in another folder; and Explorer, "a - Shortcut.lnk" then "a - Shortcut (2).lnk". A name too long loses the end of the target's name.
- Nothing is offered for the trash nor what it holds (`Platform::in_trash`), a server, a phone or an item inside an archive. A volume that holds no link says so.
- On Windows, the menu of a drive in the sidebar has Create shortcut on Desktop, as no folder holds a drive.
- In a protected folder, Oxyde [asks to continue as administrator](administrator.md). It does not offer the Desktop, as Explorer would.
- Undo removes an item only if it is still the one created and unchanged, the content of a shortcut included; one already [deleted](undo.md#guarantees) counts as removed. Redo writes the same content again, all or none (`systems/link_history.rs`).

## Copy

Like `cp -P` and Nautilus, the link is recreated with the same target, relative or absolute, never followed.

1. **Selection** (`SelectedLink`): identity and target (`LinkTarget`) are read on the link's own handle, not its name (`Platform::source_link_target`).
2. **Plan**: links are 0-byte items validated with files. A broken link occupies its name, so it is a conflict. A link to a folder is one item too, never merged with a folder.
3. **Execution**, after folders and before files: identity and target are rechecked, then the link is made in the held destination parent (`Platform::create_link`), which refuses an existing name.

- The link keeps its own dates (`LinkTarget::dated`): `utimensat` with `AT_SYMLINK_NOFOLLOW`, `SetFileTime` on the link's handle. So does one moved between volumes or extracted. Permissions follow as for files. A volume that refuses them is not an error.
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

- The reparse data is copied without being read further. Dates and the hidden, system and read-only attributes follow, permissions do not, except the entry that closes a junction kept for old programs to listing (`LinkTarget::rights`): some lead back to the folder that holds them.
- Junctions kept for old programs are hidden, system and closed to listing: Documents holds three (My Music, My Pictures, My Videos). `LinkTarget::is_compatibility` knows them by their attributes.
- As in Explorer, these junctions never raise a question: copies, archives and phones go without them (`goes_quietly`).
- A move takes these junctions along, after everything else. Where the destination holds no link, has the name already or lets the user add none, they are removed with their folder, once nothing else is left in it (`SourceDirectories::leave_with`): a folder that stays keeps them.
- The history keeps the junctions a move removed (`left_links`): Undo makes them again last, and names those it could not; Redo removes them with their folder, if they are still the ones Undo made and nothing else is there. Chosen themselves, these junctions are links like any other.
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
| Extract | Created if confined, else left out and told, as in a [protected folder](administrator.md#extractions) of Windows |
| Copy, drag or move out | Created if confined, the destination folder being the root; else left out and told, and a move leaves it in the archive |
| Change the archive | Every link stays as it was, those no extraction would create included |
| Compress or copy in | Stored as a link, never followed |
| Move in | The same, removed from the disk once the new archive was read back. One that no extraction would create stays on the disk with its folder, and is told (`NoReturn`): a junction, a full path, a target that leads out of the archive |
| From an archive to another | Stored as the first one gave it |

**The rule** (`confined_target`): a relative target in valid UTF-8, up to 4,096 bytes, whose `..` come before any name and do not climb above the destination folder. `docs/../x` is refused: `docs` may be a link, and `..` would then lead beside its target. A Windows link recorded by 7-Zip (reparse data) is reduced to its text, then follows the same rule.

**`\` in a target** separates names on Windows only. Elsewhere the link is created with it unchanged, but the rule must hold both ways, since a share or a volume of Windows may read it as a separator: `..\..\x` is left out. Links that Windows recorded are written with `/` first.

**Marks of Windows** (attribute 0x400 without a Unix mode): a file is a link only if its data says so, since deduplicated and online files bear the mark too. A folder with members is a folder (OneDrive); an empty one is a link to a folder, of which 7-Zip keeps nothing: told as `Unreadable`, and changes are refused.

**Order**: files and folders, then the folders that hold links, even left out, hard links, and symbolic links in the archive's order; permissions close last. Creation is exclusive, below held folders. A link that meets a folder or an item of its name is left out. Cleanup removes links first, by identity.

- A link takes the date the archive gives it.
- A hard link may come before its file. It never leaves the archive (`NoOriginal`). Where a file has a single name (FAT), or when RAR says "copy", it is a copy that counts against the size limit.
- Another name of a symbolic link is that link, under the rule where the name stands.
- Pipes, sockets and devices are never created.
- What is left out is not a failure: the rest stays, and the operation ends as `FilesNotGiven` with its causes counted (`MemberLeft`). On Windows, the first refusal for lack of right (`RightMissing`) or on a volume without links (`NotHeld`) holds for the links after it. A target too long for the volume (`TooLong`) concerns its link only.
- In a folder that only an administrator can write, Windows makes no link for them (`Protected`).
- A link that leads nowhere is made as a file link on Windows, unless its target ends with a separator.

### Views of archives

A [view](../content/archives.md#mutations) holds no link: a file of 40 bytes stands for each ([`archive_members.rs`](../../../crates/oxyde-archive/src/systems/archive_members.rs)), made of 32 random bytes of the operation (`HeldLinks`) and a number.

- The engine copies it like any file between views. `ArchiveViewLinks` tells it what becomes of one that leaves for a disk, and makes one for a link that enters (`copy/archived_links.rs`).
- A rebuild stores the link instead (`describe`). One without its record is an error, never an empty file.
- An archive that holds links is read again whole before it replaces another or a source is removed (`archive_encode::verify`): same members, kinds, targets and permissions. `tar_fidelity` does it for an uncompressed TAR.
- `ArchiveMoveSources` removes a moved link last, after checking that the new one is in place.
- In a TAR, the names of one file stay hard links; the other formats hold as many files.

### What is refused

- Changing an archive with a pipe, a device, an unreadable target or two items of [one name](../content/archives.md#repeated-names): a rebuild would lose it, so it is named and nothing is written (`ArchiveHoldsLinks`). Copying out of it works.
- More than 16 MiB of targets in one archive (`ArchiveLimitKind::LinkTargets`), before anything is written.
- Storing a mounted volume, an app execution alias or a target that is no UTF-8 text (`ArchiveLinkRefusal`), named before the start.
- Junctions kept for old programs are left out without a word, and a move leaves them in their folder.

A Windows target is stored as other systems write it (`storable`): `/` between names, `C:/folder` or `//server/share` when absolute. Junctions only know such targets, so Oxyde leaves them out when it extracts. Hard links of a disk are stored as separate files.

Pitfall: `exists()` misses a broken link; conflict and replacement detection use `symlink_metadata`.
