# Access rights and Linux deletion

The rights an operation needs on Linux. Moving or renaming changes an entry of its folder: it needs write on the folder, not read on the item. Traversing needs `x`, not `r`.

## Rules

- Held directories are opened for reading if allowed, else `O_PATH`, which is enough for identity, relative calls and mounting. Only listing and changing attributes need read, and then fail like `cp`.
- A moved or renamed file is opened `O_PATH | O_NOFOLLOW`; content is read only if the move becomes a copy.

The result matches `mv`, `cp` and Nautilus:

| Item | Result |
| --- | --- |
| Unreadable file | Moves and renames on its disk |
| `-wx` folder | Moves but does not copy; can be copied into |
| `--x` folder | Gives access to its contents |
| `000` folder | Does not move: its `..` entry would change |

## Recursive deletion

`linux_file_tree.rs` traverses by descriptors, without following links.

- Pause and cancel are checked before each item.
- Each folder is removed after its content, through its held parent.
- Another filesystem mounted inside is not visited and its removal fails, like `rm -r --one-file-system`.
- An item that cannot go stays, with the folders holding it, and the rest goes; what stays is [reported](operations.md#per-item-results). Unreadable subfolders are not forced open.

## Turbo and parallelism

Turbo deletes as on Windows: up to 4 selected items at once, or 4 subfolders of a single one. Except on Btrfs (`Platform::parallel_deletion`): its locks serialize deletions, so one worker is used. Ext4 gains from parallelism on small files.

A flat folder gains nothing: its files are deleted by the listing thread. Parallel workers keep the same pause, cancel and failure guarantees; the selected folder goes last.

## Special tests

- `OXYDE_TEST_MOUNTED=<folder>:<mount inside>`, for example under `unshare --map-root-user --mount` with a `tmpfs`.
- `OXYDE_TEST_ACL=<prepared folder>` (layout in the test), under another user: `unshare --map-auto --map-root-user --mount`, the folder bound on `/mnt`, then `setpriv --reuid=1000`.
