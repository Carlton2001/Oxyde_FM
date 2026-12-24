# Effects through held directories on Linux

Copy, move, publication, cleanup and Undo hold the parent directories and verified objects (`HeldParents`), then ask `Platform` to act relative to them. A folder renamed or replaced after the check receives nothing, and a substituted file is neither renamed nor deleted.

Code: `linux_held.rs`. Windows acts through its handles.

## Rules

- **Relative effects**: `openat`, `mkdirat`, `renameat2`, `unlinkat` on the held directory and last component, never following a final link.
- **Held object**: a verified object is renamed or deleted where the kernel says it is now (`/proc/self/fd`), after checking `dev` and `ino` there.
- **Deletion**: Linux cannot delete "this name only if it is this object". The entry is renamed aside, checked, then deleted; another object is put back.
- **Checked rename**: identity is checked before and on arrival; a substitute is put back and the operation fails.
- **Exclusive publication**: `RENAME_NOREPLACE`; on ntfs-3g, a hard link then checked removal; without hard links, name check then rename.
- Files of one folder share their parents' handles (`Arc<File>`) to limit descriptors, as each file's source and output stay held until publication.

These rules are not a transaction: Oxyde acts only on verified objects, but names are not frozen.

## Remaining gaps

- exFAT: deletion checks then deletes directly, since renaming gives a folder a new creation date and would void its history proof.
- Without `RENAME_NOREPLACE` or hard links, a substitution can slip between check and rename.

## Pitfall

ntfs-3g stops describing an `O_PATH` descriptor whose name is gone (`ENOENT`): identity then comes from `/proc/self/fdinfo` and `mountinfo`.

`OXYDE_TEST_PUBLISH=<folders>` runs the publication tests on other file systems.
