# Linux copies

How a file is copied on Linux, cross-volume moves included. Exclusive creation, the BLAKE3 re-read, cleanup and history are [shared](operations.md#writing-files). Windows copies through `CopyFileEx`.

| Part | Code |
| --- | --- |
| Planning | [`copy.rs`](../../../crates/oxyde-fs/src/systems/file_ops/copy.rs), `copy/directories.rs` |
| [Output guards](../../../crates/oxyde-fs/src/systems/copy_output.rs) | keep the published object through verification and cleanup |
| Transfer | `linux_file_copy.rs`, `linux_extended_attributes.rs` |

## Transfer

- Read through the verified descriptor when the caller provides one: a file substituted after the check is never copied.
- The kernel copies (`copy_file_range`, sharing blocks where possible), with a fallback loop where refused (ntfs-3g, FAT, old kernels). Pause, cancel and progress are checked between chunks.

## Durability

`copy_durability.rs`, `copy/worker.rs`.

- A batch's new files are flushed by one `syncfs` per destination volume before the operation ends: per-file `fsync` made small files several times slower.
- A replacement is flushed before its rename, and a single copy outside a batch (Undo, Redo, archives) before it is kept.
- A move removes sources in batches (32 files, 256 MiB or one second), only after `syncfs` of their destination volumes. Files already copied when it stops still lose their source.

## Cross-volume verification

A move reads the source back on its own thread while the copy is re-read (`copied_source.rs`, `Alongside` in `file_copy.rs`). Removal trusts that read only if the source's size, modification and change times are unchanged, else reads again. Windows reads the source again before removal.

## Attributes

| Kept | Not copied |
| --- | --- |
| Mode, access and modification dates, ACLs, `user.*` attributes | Owner, SELinux context, other attribute namespaces |

- A source without ACLs leaves the copy the destination's inherited default ACL, as Nautilus.
- Extended attributes are written before the mode: writing `user.*` needs write permission, and `chmod` then recomputes the ACL mask without parsing it.
- setuid and setgid are kept only if the copy has the same owner.
- A created folder gets its attributes after its content, deepest first, through its held descriptor. Its owner keeps at least `700`. A merged existing folder is never changed.
- An attribute the destination cannot keep is logged by name; the copy goes on.
- Undo and Redo restore folder attributes from the journal (`history_directory_attributes.rs`).

Same-volume moves that recreate folders follow these rules; whole-folder renames are in [moves](moves.md).

## Known limits

- A restored access date lasts until the first read, as with `cp -p`. Oxyde re-reads its copies with `O_NOATIME` and resets the date, since ntfs-3g ignores the flag.
- ntfs-3g without `permissions` shows every file as `777`; it keeps `user.*` but not ACLs. FAT keeps neither mode nor extended attributes.
- A folder with a read-only subfolder (`550`) moves only by whole rename on its mount.

NTFS trials use an image (`udisksctl loop-setup`), never the user's disks.
