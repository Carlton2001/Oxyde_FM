# Linux Properties

Unix permissions and Linux information in the Properties window, modeled on Nautilus. Windows keeps its own tabs and shows neither permissions nor MIME type.

Code: `models/permissions.rs`, `FileProperties` (`permissions`, `mime_type`), `Platform` (`unix_permissions`, `set_unix_permissions`, `mime_type`), `commands::io::set_selection_permissions`, the window's `tabs` module.

## Permissions of one item

Owner, group and others each have a level in a segmented control.

| Item | Levels | Note |
| --- | --- | --- |
| File | None, Read only, Read and write | No "None" for the owner |
| Folder | None, List files only, Access files, Create and delete files | Same |

- "Allow executing file as program" sets the three execute bits. As in GIO, it shows only for subtypes of `application/x-executable` or `text/plain`.
- A combination matching no level (`rw-`…) stays a segment of its own, in italics.
- Only the owner or root can change; otherwise the tab is read-only. The group is one of the user's groups.
- Run as root, owner and group list every NSS account ("login – Real name") and group. The tab never asks for elevation.
- A symbolic link describes its target; a broken link has no tab. Account names come from `getent` (local, SSSD, LDAP).

## Applying

On OK, off the UI thread, on the object opened at load. If its identity, rights or group changed, nothing is applied. setuid, setgid and sticky bits are kept, unless the kernel drops them on a group change.

A filesystem without Unix rights (ntfs-3g without `permissions`, FAT) accepts `chmod` and keeps nothing: Oxyde re-reads and reports it.

## Multiple selection

- One level per class, separately for files and folders (Files | Folders control).
- Differing items show "Mixed", which gives each back its own bits. Owner and group are read-only, common or "Several"; no execute switch.
- Editable if every item of the type can be changed. OK applies item by item; failures are counted, the first named, and a new OK retries only those.
- Account names are cached a few seconds.

## Enclosed items

Folders only, when the whole selection is editable folders: the Content section, after Nautilus's "Change permissions of enclosed items".

- A level for files and one for folders per class, prefilled from the umask (`/proc/self/status`); unmatched bits stay "Unchanged".
- Nothing changes unless the switch is on. OK then applies the levels at any depth, before changing the folder itself.
- Folders change after their content, so one closing itself is still traversed; a closed folder being opened changes first. A list, not recursion, handles deep trees.
- Links are not followed, other filesystems not visited, and each item changes through the descriptor whose type was checked.

## MIME type

Shown as "PNG image (image/png)", using GIO's algorithm (xdgmime) on shared-mime-info.

1. By name (`globs2`): exact name, else the longest `*.ext` suffix, then other patterns while fewer than two types remain.
2. One type by name wins; otherwise content (`magic`) decides: a rule of priority 80 or more, else the first name type deriving from it.
3. No name match: content, else text if the first 128 bytes hold no control character, else unknown. An empty file is `application/x-zerosize`.

Folders keep Oxyde's label; pipes, sockets and devices are named without being opened.

## Differences from Nautilus

- No elevation (`admin://`, PolKit).
- Changes apply on OK, not immediately.
- Every ELF is a program by MIME type; sorting by `e_type` would hide the execute switch of PIE programs.
