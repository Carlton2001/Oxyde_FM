# Trash

The Windows Recycle Bin and the freedesktop trash, shown as one location, `trash://`. Moving items there is a deletion like the others ([operations](operations.md#per-item-results)).

## Browsing

Items come from `Platform::list_trash_items` (`linux_trash.rs` in `oxyde-fs`, `windows_trash/listing.rs` in `oxyde-platform-windows`).

- The list adds **Original location** and **Deleted at**, sortable and groupable there only (`SortColumn`, `GroupMode::Deleted`, `GroupMode::Origin`).
- The search field filters the list in place. Undo and Redo are hidden from the top bar.
- Windows: the `$I…` sidecar of a `$R…` file gives the original path, hidden extensions included (`windows_trash.rs`).
- Linux: an item is `$trash/files/<name>` with `$trash/info/<name>.trashinfo`, which is its identity in the list (`linux_trash.rs` in `oxyde-platform-linux`).
- Copy and cut keep the physical path as identity and resolve names through `Platform`. Items of the same original name go together, [numbered](operations.md#conflicts-and-integrity) like any others.

## Restoring

Each selected item goes back to its original path independently; the notice names the cause of each failure (`TrashRestoreFailure`).

- Nothing is overwritten, and a missing original folder is not recreated. Restoring asks no question: to replace or [keep both](operations.md#keep-both), cut the item and paste it in its folder.
- Linux: a no-replace rename, then the `.trashinfo` and the KDE `directorysizes` entry are removed. Restoring across file systems is refused.
- Windows: the payload is moved back after its parents are held and checked (`windows_trash_restore.rs`); a guessed name is never retried.
- Windows: the bin replaced the inherited rights of the item and of all it holds by its own, for the user alone. Once back, they inherit from their folder again (`windows_inherited_rights.rs`): about 0.7 s for 10,000 files. Rights given to an item itself stay, what inherits nothing is left alone, and no link is followed.
- What could not be given back is told (`TrashRestoreIssue::Rights`). An item cut from the Trash and pasted keeps the bin's rights.
- Windows: items whose folder is closed to the user, as those [recycled as administrator](administrator.md#deletions), are asked about once the others are back (`ClosedItem`). Declined, they stay in the bin.

## Emptying and permanent deletion

Deleting inside the trash, or **Empty trash**, removes items permanently, without system confirmation or progress (`windows_trash::purge::items`, `linux_trash::purge`). An item that cannot go stays listed, holds back only itself, and the error names the first one.

- Windows: the Shell stops at its first failure, so items are deleted by halves around the refusing ones (`windows_trash/purge.rs`). The `$I…` record is removed after the `$R…` content, or it would stay unseen.
- `SHEmptyRecycleBinW` is not used: it opens its own prompt for items in use, then drops their records and reports success, leaving content on disk.
- Linux: a folder loses all it can (`linux_file_tree::remove_what_can_go`). Refused entries stay with their parents and record; links are not followed, other file systems not entered.

## Settings

The trash window (`app/trash_settings/`) edits the system's settings; Oxyde keeps none of its own.

| Desktop | Settings |
| --- | --- |
| Windows | Per volume, `MaxCapacity` (MB) and `NukeOnDelete` under `HKCU\…\Explorer\BitBucket\Volume\{GUID}` |
| GNOME | `org.gnome.desktop.privacy` `remove-old-trash-files` and `old-files-age`, applied by housekeeping to all applications |
| KDE | Per trash directory in `~/.config/ktrashrc`: age limit, size limit, action when reached. Applied when KDE applications trash files |
| Others | None; the trash still works |

Windows specifics:

- The deletion confirmation reads the policy again just before showing (`trash_settings/deletion_policy.rs`), so it announces a permanent deletion.
- The `NoRecycleFiles` policy (HKLM or HKCU, `…\Policies\Explorer`) overrides every volume. It is read from the registry at each check, since `SHRestricted` caches its first answer.
- While it applies, the switch is locked with a note (`forced_by_policy`) and saving keeps the volume's own `NukeOnDelete`.
