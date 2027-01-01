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

### Dates

A file takes the date its archive gives, in every format, however it leaves the archive. A folder has the date it was extracted.

On Windows, a file from a marked archive then receives the Internet mark, a stream whose writing would move that date. The mark is written through a handle told to leave the dates alone (`windows_archive_security::fill`): the date never moves, not even for a moment, and nothing is written after the mark.

Where a volume refuses to keep dates, the mark goes first and the date gives way. A mark that cannot be written fails the file, as before.

### Permissions on Linux

An extraction gives the permissions of the archive (tar, zip and 7z made on Unix, RAR; an ISO with Rock Ridge, whose owner always keeps the right to write), under the umask and without setuid, setgid or sticky, as `tar` and Nautilus do without root.

- Files and folders stay writable by their owner until everything is written, then take their exact mode, the deepest first.
- A volume without permissions keeps its own. Windows ignores them.
- A file copied out keeps them too, always open to its owner. An opened member does not carry them. A new archive records them, except from Windows, which has none.

### Transport

The supervisor wakes on receipt or write completion, with capacity-one queues and one credit per frame. Cancel, deadline and pause are checked before each frame's effect; a confirmed pause counts against no time limit (`PauseClock`). Helpers are never joined without a bound at shutdown.

A frame is a round trip, so a worker keeps them few: content travels by blocks of 256 KiB, codecs read and write through buffers of that size, and a checkpoint is sent every 5 ms at most.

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
- A compressed TAR is read to the end of the compressed member where the TAR ends, whose checksum is only compared there. What follows, padding or foreign bytes, is ignored. LZMA-alone has no checksum.
- **Damaged or cut past its last member, a compressed TAR gives its files without proving them.**
  - The worker sends every member, then `Message::Unverified`, accepted once and only when nothing is left to send. Damage met before, that hides anything but the zeros that end a TAR, or where these zeros are missing, fails as any other.
  - An extraction, a copy or a drag out keeps the files and tells it at the end (`FilesNotGiven::unverified`), also when it is stopped or fails after some of them. Opening a file only writes it to the log, unless it is extracted to a folder for lack of room in the cache.
  - What would write the archive again, take files out of it or replace an existing file by one of its own is refused (`ArchiveUnverified`), nothing being changed. So is a new archive that holds links and is found so when it is read again.
  - Nothing remembers it: an index never says that a content was proved, and each action decodes the archive again.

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

- An index is only a worker reply, validated like any other (`directory-with-index`, `encode_listed`), 32 MiB at most and 64 MiB once read. Too large, duplicated or too deeply nested, it is not kept and the folder is listed normally. The parent checks names, large indexes on their own thread.
- Before use, every volume is reopened and compared: volume list, identity, size, date and `Platform::file_changed` (Linux change time; on Windows the USN journal number, else a hash of the first and last 64 KiB).
- Nothing is kept on FAT, exFAT, network paths or unknown Linux file systems, nor for an archive changed under 2 s ago.
- **Limit**: without a change journal, a file over 128 KiB changed only in its middle, with size and dates restored, passes as unchanged.
- An index is served only while its password is remembered, and dropped on refusal or when Oxyde rewrites the archive.
- It also keeps what the check of that password gave, or that the members need one: selecting the archive again starts no worker.
- 32 MiB and 200,000 entries in all, LRU, released after 5 idle minutes. No `Debug`, nothing logged. No lock is held during disk access or worker runs. Name search reads indexes but keeps none.

## Items that fail

An extraction or a copy out asks about the member that fails: [Retry, Skip, Skip all, Cancel](../files/operations.md#items-that-fail) (`archive_questions.rs`). A new archive asks about a source that cannot be read, before anything is published.

- The worker waits meanwhile: the handler answers `held`, the frame is kept, and `Message::Resume` brings it back with the answer. The wait counts against no time limit.
- What was true before a question is checked again after it: the archive read is still the same, and a file whose flush failed is read back and written again (the extraction starts again if its content is lost).
- A source moved in goes only while the published archive stands (`Published`). The source itself is checked last, right before its removal.
- Unchanged means the same length, date and change time (`archive_unchanged.rs`): a new date alone is a refusal, which keeps the sources. On a local Windows volume the archive is held against writing, so its date is ignored.
- On Linux, one other extraction, compression or bulk view may start while a question waits (`ASIDE`), so at most one more memory envelope. **On Windows the others wait for the answer**: workers share one budget, and an operation that found it spent would fail instead of waiting its turn.
- **Opening one file is never held up**: what the user waits for has a slot of its own (`run_archive_io_worker`, `waited`), which no operation takes, not even to copy one file, as it may be paused.
- A member skipped is removed, with the folder it was if it is one, and told at the end (`FilesNotGiven`). In a move it stays in the archive.
- **An archive never holds a part of a file.** A source that fails before its first byte is left out (`Message::Absent`). One that fails later is read again; skipped then, the archive starts again without it (`BEGIN_AGAIN`), as its beginning is already compressed. A source changed between two readings is refused. A move keeps the source of what was skipped.
- Damaged data can be skipped in a ZIP only (`Message::Damaged`), each member being on its own there. In a 7z, a RAR, a compressed TAR or a single file, what follows it cannot be trusted: the extraction stops, unless nothing follows it (see [formats](#formats)).
- A copy out goes through a [view](#mutations), which nobody is asked about: a member it cannot hold, damaged or with a name too long for the disk, is told at the end, and only if it was wanted.
- Changing an archive that holds a damaged member is refused: it could not be written again. So is a move out of it; a copy works.

## Repeated names

A TAR updated by `tar -r` gives a name twice. As GNU tar does, extraction and copies out give the last member of each name (`repeated_names.rs`), for a TAR, a 7z and a ZIP alike. A listing shows that one, and the index made for a search, for properties or for a transfer only holds it (`encode_index`).

- In a compressed TAR it is only known on the way: the extraction starts again and reads the names first (`Operation::Decode::last_names`).
- Names that only differ by case are two files for one place on Windows: refused; a change of the archive names them.
- Such an archive is never changed, as a rebuild would lose a member: it is named. For a rebuild, `Operation::Decode::repeats` makes the worker announce the name twice.

## Mutations

- The [free space](../files/operations.md#free-space) is checked for an extraction, not for a rebuild: what it will take is unknown.
- A rebuild keeps the names, contents, permissions, dates and [links](../files/links.md#views-of-archives) of every member (`Records`), including the dates of folders.
- It also gives back [what Oxyde does not use](#what-a-rebuild-gives-back) of the members that were not touched.
- An archive marked read-only is refused before anything is rebuilt (`ARCHIVE_READ_ONLY`), and again before publication.
- A mutation rebuilds in the original's folder. Identity, size, date, BLAKE3 and provenance are checked before replacing; an external change aborts.
- The rebuilt file takes what the user gave the original (`Platform::keep_attributes`).
  - Windows: added access rights, hidden and system attributes, creation date, other streams. It does not get back encryption, compression nor the owner, and a share that refuses the rights leaves those of the folder.
  - Linux: permissions, access list, owner or group where allowed, `user.*` attributes. Where the group cannot be given, the accounts of the access list keep theirs and the new group has no more than everybody.
- An archive opened through a link is changed where it is, and the link stays.
- A view opened to copy or to compare has no hash of its archive, and refuses a rebuild.
- The view of one ordinary file copied out to the disk, or compared with it, only holds that file (`resolve_only_source`), when a [kept index](#kept-indexes) knows it and it is less work (`OrdinaryFile::is_less_alone`): not for a large file, or one far in a compressed TAR, with few others to spare. Whatever fails then, the whole archive is decoded, and tells.
- Creating a folder in an archive is a panel operation (`file_ops/new_folder.rs`), taking one of the two scheduler slots.
- For a group, all archives are prepared, then published keeping originals until all succeed, restored on failure. **This is neither atomic nor a durable transaction after a crash.** Unrestorable backups are kept and reported.
- A move removes only sources actually copied. A copy out of an archive is undone without Redo; mutations and moves out stop Undo ([undo](../files/undo.md#reach-of-an-entry)).
- Opening externally uses a temporary copy: edits are not reintegrated.

### What a rebuild gives back

The worker sends it only for a view (`Operation::Decode::extras`), and the parent checks its bounds (`archive_extras.rs`). A renamed member keeps it, a replaced one is another file.

| Format | Kept | Lost |
| --- | --- | --- |
| ZIP | Comment of the archive, byte for byte, and of each member, attributes of Windows | Other extra fields |
| 7z | Attributes of Windows | Nothing else is read by the crate |
| TAR | Owners (numbers and names), PAX records: extended attributes, dates below the second | Global records, attributes whose value holds a line break, which the `tar` crate cannot read |

- A comment over 16 KiB, records over 16 KiB for a member, or more than 64 MiB in all are not kept.
- Records that tell what a member is (`path`, `linkpath`, `size`, `GNU.sparse.*`) are never taken over: they are written again from the member itself. A member with records has its long name in them too, not in one of GNU.
- An uncompressed TAR is compared with what was asked, owners and records included (`tar_fidelity::written_extras`).

### Conflict check

Before queuing and again before running, conflicts are looked up in the indexes, then the password checked ([`conflicts.rs`](../../../crates/oxyde-archive/src/systems/archive_operations/conflicts.rs)).

- A temporary view is extracted when the index cannot answer: folder merge, taken name in a dateless format, split RAR, case-only equality, unusual date, oversized or refused archive.
- The check waits at most 300 ms for a worker slot, then uses a view.
- It can be cancelled at any moment, however large the selection (`file_ops/checking.rs`): nothing is queued then.
- The transfer always extracts its own view, which may only hold the file it copies: a damaged archive may only be reported then, leaving nothing at the destination and keeping sources.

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
