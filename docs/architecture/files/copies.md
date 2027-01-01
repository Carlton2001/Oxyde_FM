# Linux copies

How a file is copied on Linux, cross-volume moves included. Exclusive creation, the comparison with the source, cleanup and history are [shared](operations.md#writing-files). Windows copies through `CopyFileEx`.

| Part | Code |
| --- | --- |
| Planning | [`copy.rs`](../../../crates/oxyde-fs/src/systems/file_ops/copy.rs), `copy/directories.rs` |
| [Output guards](../../../crates/oxyde-fs/src/systems/copy_output.rs) | keep the published object through verification and cleanup |
| Transfer | `linux_file_copy.rs`, `linux_extended_attributes.rs` |

## Transfer

- Read through the verified descriptor when the caller provides one: a file substituted after the check is never copied.
- On Btrfs and XFS, the copy first tries to share the source's blocks whole (`FICLONE`): nothing is written, and nothing is read back: the copy could only be compared with itself. Undo and Redo then [rely on the state of both files](undo.md#proof-of-a-copy) instead of a hash. A copy out of an archive's temporary view is still read once, for its hash.
- Otherwise the kernel copies (`copy_file_range`), with a fallback loop where refused (ntfs-3g, FAT, old kernels). Pause, cancel and progress are checked between chunks.
- A file with holes (virtual machine disks) keeps them: only its data is copied (`SEEK_DATA`, `SEEK_HOLE`). Both volumes must be local ext4, XFS, Btrfs, F2FS, bcachefs, ZFS or tmpfs. Elsewhere holes are written as zeros: FAT would write them all at once, and nothing compares what comes from a share. The comparison that follows still reads the whole length, so a hole reported by mistake is caught.
- `Writeback` sends pages to the device during the copy. An SSD is never waited for: the final flush only finds the last ones. Any other device keeps two windows of pages at most, so progress follows it.

## Durability

`copy_durability.rs`, `copy/worker.rs`.

- Up to 32 new files and folders are flushed one by one (`fsync`) before the operation ends, with the folders that name them, on ext4, XFS and Btrfs (`Platform::flushes_alone`). `syncfs` would also wait for all that other programs are writing to the volume: 20 s for a 20 KB file.
- Beyond, and on other file systems, one `syncfs` per destination volume: per-file `fsync` made many small files several times slower.
- A replacement is flushed before its rename, and in a move after it too, with its batch. A single copy outside a batch (Undo, archives) is flushed before it is kept.
- A move removes sources in batches (32 files, 256 MiB or one second), only after the same flush. Files already copied when it stops still lose their source. The folders it created are flushed again once they have their attributes, before the source folders go.

## Cross-volume verification

Removal trusts the [comparison](operations.md#comparison-with-the-source) only if the source's size, modification and change times are unchanged, else reads the source again (`copied_source.rs`).

## Attributes

| Kept | Not copied |
| --- | --- |
| Mode, access and modification dates, ACLs, `user.*` attributes | Owner, SELinux context, other attribute namespaces |

- A source without ACLs leaves the copy the destination's inherited default ACL, as Nautilus.
- Extended attributes are written before the mode: writing `user.*` needs write permission, and `chmod` then recomputes the ACL mask without parsing it.
- setuid and setgid are kept only if the copy has the same owner.
- A created folder gets its attributes after its content, deepest first, through its held descriptor. Its owner keeps at least `700`. A merged existing folder is never changed.
- An attribute the destination cannot keep is logged by name; the copy goes on. A volume that refuses modes or dates refuses them for all its files: the log names only the first of the operation (`tell_refused`).
- A volume without owners (FAT, exFAT, NTFS, a share) mounted writable by all gives its files to root, who alone may change their mode, and their dates on some: the copy keeps what the mount gives (`file_dates::kept_for_owner`).
- Undo and Redo restore folder attributes from the journal (`history_directory_attributes.rs`).

Same-volume moves that recreate folders follow these rules; whole-folder renames are in [moves](moves.md).

## Known limits

- A restored access date lasts until the first read, as with `cp -p`. Oxyde re-reads its copies with `O_NOATIME` and resets the date, since ntfs-3g ignores the flag.
- ntfs-3g without `permissions` shows every file as `777`; it keeps `user.*` but not ACLs. FAT keeps neither mode nor extended attributes.
- A folder with a read-only subfolder (`550`) moves only by whole rename on its mount.

NTFS trials use an image (`udisksctl loop-setup`), never the user's disks.
