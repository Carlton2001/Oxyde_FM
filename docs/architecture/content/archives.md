# Archives

Codecs run in workers on both systems; the parent owns the files and decides effects. A worker failure must never lead to less restricted local parsing. See also [archive performance and limits](archive-performance.md), [Linux workers](linux-sandbox.md#archives) and [limits R1–R9](../../security/status.md).

## Paths and responsibilities

| Part | Role |
| --- | --- |
| `oxyde-platform-windows`, `oxyde-platform-linux` | Process creation, sandbox, transport, handles, supervision |
| `crates/oxyde-archive-codec/src/` | Format readers, writers, error conversion, called by the worker entry points |
| [`oxyde-archive`](../../../crates/oxyde-archive/src/lib.rs) | Passwords, probes, temporary views, parent-side verification (`tar_fidelity`), mutation locks, limits |
| [Archive contract](../../../crates/oxyde-fs/src/systems/file_ops/archives.rs) in `oxyde-fs` | The engine asks `ArchiveOperations` to resolve paths and conflicts, transfer, remove, create, compress, extract |

| Use | Entry point | Contract |
| --- | --- | --- |
| Navigation, search index | `Platform::list_archive_directory`, `oxyde-archive-list-worker` | Validated metadata; 512 MiB, 120 s, 32 MiB response |
| Extraction | `archive_io::decode` (`systems/archive_io.rs`) | Decode broker, parent-owned outputs |
| Creation, rebuild | `archive_encode::run` | `Platform::run_archive_io_worker` |
| Modification | `archive_workspace/native_commit.rs` | Preparation, checks of the original, publication with backup and recovery |

- Workers run in capability-less LPAC on Windows, under bubblewrap and seccomp on Linux. The parent validates paths, types, sizes and sequences.
- Readers receive an open file and the secret of that request; they never reopen the path or look up a password.
- Only the Linux listing worker installs `LinuxPlatform`, for source checks.
- The implementation is installed once before dispatch. It copies through the engine's `perform_copy_real`, so progress, pause, cancel and outcomes go through the same `FileOperation`, which follows the items in the views until everything is published (`follow_in_views`, `views_published`). An `ArchiveContext` carries its state through rebuilds and retries.
- `cfg(test)` local variants do not prove the production path; `archive_io_pipeline` and `linux_archive_workers` in [`oxyde-integration-tests`](../../../crates/oxyde-integration-tests/tests/README.md) do.

### Permissions on Linux

An extraction gives the permissions of the archive (tar, zip and 7z made on Unix, RAR; an ISO with Rock Ridge, whose owner always keeps the right to write), under the umask and without setuid, setgid or sticky, as `tar` and Nautilus do without root.

- Files and folders stay writable by their owner until everything is written, then take their exact mode, the deepest first.
- A volume without permissions keeps its own. Windows ignores them.
- A file copied out keeps them too, always open to its owner. An opened member does not carry them. A new archive records them, except from Windows, which has none.

### Transport

The supervisor wakes on receipt or write completion, with capacity-one queues and one credit per frame. Cancel, deadline and pause are checked before each frame's effect; a confirmed pause counts against no time limit (`PauseClock`). Helpers are never joined without a bound at shutdown.

## Formats

| Formats | Support |
| --- | --- |
| ZIP, 7z, TAR, TAR.ZST, TAR.GZ, TAR.XZ, TAR.BZ2, TAR.LZ4 | Create and modify |
| TAR.LZMA, RAR, other browsable formats | Read and extract |
| `.gz`, `.xz`, `.bz2`, `.zst`, `.lz4`, `.lzma` single files | Read: one member |
| ISO, IMG (ISO9660) | Virtual, read-only |
| Unrecognized images, VHD, VHDX (Windows) | Native mount |

- `ArchiveFormat::from_path` checks compound TAR suffixes first. Codecs: [`utils/archive_codec.rs`](../../../crates/oxyde-archive-codec/src/utils/archive_codec.rs).
- TAR members are read the same way everywhere ([`tar_members.rs`](../../../crates/oxyde-archive-codec/src/utils/tar_members.rs)): PAX global headers are skipped, contiguous and GNU sparse members are files, PAX sparse members refuse the archive. [Links and special files](../files/links.md#links-in-archives) are members of their own kind (`Special`), whose content is the target.

### Single compressed files

- The size is only known by decoding: listing decodes under its budget, and extraction decodes twice (size and hash, then checked content).
- The parent passes the member name (`Operation::Decode::stream_name`); the worker never sees the path.
- Extraction goes through a hidden private folder ([another one](../files/administrator.md#extractions) where only an administrator can write), then renames without replacing (`notes (1).txt` on conflict).
- Concatenated members are accepted; LZMA/xz memory and zstd windows are capped at 1 GiB.

### Disk images on Windows

Mounting uses `virtdisk.dll` directly, without PowerShell, off the UI thread. Mounted images, including external ones, are tracked by `GetStorageDependencyInformation`. ISO/IMG mount read-only and stay mounted after the handle closes.

### RAR

RAR 1.3 to 7 is read by `rars` (pure Rust, no writer), only inside confined workers ([`archive_rar.rs`](../../../crates/oxyde-archive-codec/src/commands/archive_rar.rs)).

- Bounds: header count (twice the entry limit + 64) and bytes (64 MiB), output, reader workspace (512 MiB), dictionaries (1 GiB). Links come from the headers. Oxyde never creates or modifies a RAR.
- A split set opens from any volume (`utils/archive_volumes.rs`); volumes are passed as sources, so no worker sees a path.
- Listing, index and password check use the broker's manifest. RAR 5 refuses a wrong password there, RAR 4 only at decoding.
- A selection decodes preceding members, as in a solid archive. Extracting several volumes is one job. A member continued outside the set is refused.

## Kept indexes

Listing one folder parses the whole archive, so [`archive_index.rs`](../../../crates/oxyde-archive/src/systems/archive_index.rs) keeps recent indexes.

- An index is only a worker reply, validated like any other (`directory-with-index`, `encode_listed`). Too large, duplicated or too deeply nested, it is not kept and the folder is listed normally. The parent checks names, large indexes on their own thread.
- Before use, every volume is reopened and compared: volume list, identity, size, date and `Platform::file_changed` (Linux change time; on Windows the USN journal number, else a hash of the first and last 64 KiB).
- Nothing is kept on FAT, exFAT, network paths or unknown Linux file systems, nor for an archive changed under 2 s ago.
- **Limit**: without a change journal, a file over 128 KiB changed only in its middle, with size and dates restored, passes as unchanged.
- An index is served only while its password is remembered, and dropped on refusal or when Oxyde rewrites the archive.
- 32 MiB and 200,000 entries in all, LRU, released after 5 idle minutes. No `Debug`, nothing logged. No lock is held during disk access or worker runs. Name search reads indexes but keeps none.

## Mutations

- The [free space](../files/operations.md#free-space) is checked for an extraction, not for a rebuild: what it will take is unknown.
- A rebuild keeps the names, contents, permissions, dates and [links](../files/links.md#views-of-archives) of every member (`Records`), including the dates of folders. It loses owners, extended attributes, other PAX records, ZIP extras and comments, Windows attributes, and what a TAR date has below the second.
- An archive that gives a name twice is never changed: the member is named. The reader of a ZIP keeps the last member of a name only, which listing and extraction give; for a rebuild, `Operation::Decode::repeats` makes the worker announce the name twice. TAR and 7z announce every member, and extraction refuses them too.
- An archive marked read-only is refused before anything is rebuilt (`ARCHIVE_READ_ONLY`), and again before publication.
- A mutation rebuilds in the original's folder. Identity, size, date, BLAKE3 and provenance are checked before replacing; an external change aborts.
- Creating a folder in an archive is a panel operation (`file_ops/new_folder.rs`), taking one of the two scheduler slots.
- For a group, all archives are prepared, then published keeping originals until all succeed, restored on failure. **This is neither atomic nor a durable transaction after a crash.** Unrestorable backups are kept and reported.
- A move removes only sources actually copied. A copy out of an archive is undone without Redo; mutations and moves out stop Undo ([undo](../files/undo.md#reach-of-an-entry)).
- Opening externally uses a temporary copy: edits are not reintegrated.

### Conflict check

Before queuing and again before running, conflicts are looked up in the indexes, then the password checked ([`conflicts.rs`](../../../crates/oxyde-archive/src/systems/archive_operations/conflicts.rs)).

- A temporary view is extracted when the index cannot answer: folder merge, taken name in a dateless format, split RAR, case-only equality, unusual date, oversized or refused archive.
- The check waits at most 300 ms for a worker slot, then uses a view.
- The transfer always extracts its own view: a damaged archive may only be reported then, leaving nothing at the destination and keeping sources.

## Encrypted archives

ZIP (ZipCrypto, AES), 7z and RAR with a password are read and extracted. Oxyde creates ZIP and 7z in AES-256, and a rebuild re-encrypts with the same password.

| Point | Rule |
| --- | --- |
| Storage | In memory until exit, per displayed and resolved path (`utils/archive_password.rs`); `ArchiveSecret` hides and wipes it |
| Listing worker | Password on standard input after the start gate (u16 length, 1024 bytes max), never in arguments |
| Decode, encode | `Operation::Decode::password`, `Operation::Encode::password` |
| New archive | From the compression dialog (`app/archive_protection.rs`); compressing without forgets any old one |
| Rebuild | Carried by `FileOperation::archive_context` |
| Limits | Encrypted ZIP is written on one thread; folders stay unencrypted |

- A refusal is `ArchivePasswordFailure` (`Required`, `Wrong`). Encrypted headers refuse even listing. A ZipCrypto password passing the one-byte check but failing CRC is wrong.
- The dialog (`app/archive_password.rs`) checks the password in the metadata worker (`verify` mode) before closing; for ZIP it also tests up to 8 other members. A wrong one keeps it open.
- The refused action runs again. A file operation reruns only on untouched sources (`untouched_retry`); if a source may hold part of the work, the refusal is reported instead.
- A 7z or RAR without a remembered password is listed before the tab moves into it.
- **Known gap**: a file opened from an encrypted archive stays decrypted in the open cache (up to 7 days on Linux).

## Guarantees to preserve

- Exclusive creation, destination checks and partial-effect recovery in the parent. A new archive is written under its final name; unfinished, it is emptied and removed.
- No adoption or purge of a foreign object or old cache without proof.
- The recoverable Windows cache uses authenticated proofs; lost keys and incomplete states stay protected.
- The Linux cache evicts only under a [write lease](archive-open-cache.md).
- Independent content and metadata fidelity is established only for uncompressed TAR (R9).
- Windows confinement validations do not apply to Linux.

Read the [R1–R9 limits](../../security/status.md) before extending a guarantee.
