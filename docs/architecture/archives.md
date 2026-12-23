# Archive paths

In production, codecs run in workers on both systems; the parent owns the files and decides effects. Linux specifics: [Linux previews](linux-previews.md#archives). A worker failure must never trigger less restricted local parsing.

## Paths and responsibilities

The target library owns process creation, sandbox setup, transport, live handles and supervision. Windows uses `oxyde-platform-windows` and Linux uses `oxyde-platform-linux`. Only the Linux listing worker installs the typed `LinuxPlatform` for source checks. It does not retain the full media dispatch table. The I/O and image workers initialize neither the application platform nor a user profile. The startup byte precedes document access. Process initialization and final exit use `oxyde-worker-runtime`.

`crates/oxyde-archive-codec/src/` owns the format readers, writers and error conversions. The worker entry points call these readers directly. [`oxyde-archive`](../../crates/oxyde-archive/src/lib.rs) owns the password store, probes, temporary views and parent-side verification, including `tar_fidelity`. Only its test build uses local codecs for disk-backed fixtures.

The listing worker passes each reader an already open file and the optional secret received for that request. Windows supplies an inherited read-only handle. For navigation and search on Linux the worker holds parent guards while parsing the sandbox source. The logical name identifies the format and the virtual paths. Readers never reopen it or look up a password.

| Use | Entry point | Contract |
| --- | --- | --- |
| Navigation and search index | `Platform::list_archive_directory`, worker `oxyde-archive-list-worker` | Validated metadata, relative internal paths; 512 MiB, 120 s, 32 MiB response at most |
| Extraction | `crates/oxyde-archive/src/systems/archive_io.rs`, `archive_io::decode` | Decode broker; bounded reads/writes and parent-owned outputs. ZIP reads its source through a 256 KiB window kept across seeks |
| Creation and rebuild | `crates/oxyde-archive/src/systems/archive_encode.rs`, `archive_encode::run` | Same encoder via `Platform::run_archive_io_worker` |
| Modifying an archive | `crates/oxyde-archive/src/systems/archive_workspace/native_commit.rs` | Preparation, checks of the original, publication with backup and recovery |

Decode/Encode and listing/index workers run in capability-less LPAC on Windows, under bubblewrap and seccomp on Linux. The parent validates paths, types, sizes and sequences, and holds sources and outputs. Typed errors are translated at render time, without exposing internal codes.

The Decode/Encode transport wakes the supervisor on receipt or write completion, with capacity-one queues and one credit per frame read. Helpers may block on pipes; the supervisor keeps its pause, cancel and timeout checks. Its idle wait asks for at most 5 ms before rechecking, with no absolute guarantee on scheduling or native callbacks. Every frame of the worker is checked for cancellation and deadline, and held by a pause, before its effect, so a request sends no checkpoint before it; codecs send checkpoints only while they compute. A confirmed pause counts neither against the parent's deadline nor against the worker's own time limit, whichever request it holds (`PauseClock`). A partial frame does not block this monitoring. Helpers are never joined without a bound at shutdown.

The [archive contract](../../crates/oxyde-fs/src/systems/file_ops/archives.rs) belongs to `oxyde-fs`. The engine asks `ArchiveOperations` to identify virtual paths, resolve conflicts, transfer or remove entries, create folders, compress and extract. [The implementation in `oxyde-archive`](../../crates/oxyde-archive/src/systems/archive_operations.rs) owns mutation locks, private views, limits and broker requests. The application installs it once before dispatch. The operation carries an opaque `ArchiveContext` through rebuilds and retries.

The implementation calls back into the engine to copy resolved paths with `perform_copy_real`. It lends opaque guards and a budget to the copy and keeps ownership of the trees through the last effect. The guards let the copy adopt and verify outputs and remove replacements. Both sides report through the same `FileOperation`, including pause, cancellation, progress, publication and per-item outcomes. The implementation clears effects at temporary paths before history is recorded. The engine decides which real effects can be undone.

Local `cfg(test)` variants only serve unit tests, which do not prove the production path (`cfg(not(test))`). `archive_io_pipeline` and `linux_archive_workers`, in [`oxyde-integration-tests`](../../crates/oxyde-integration-tests/tests/README.md), link the engine crates without `cfg(test)` and exercise the real Windows and Linux workers.

## Formats and mutations

ZIP, 7z, TAR, TAR.ZST, TAR.GZ, TAR.XZ, TAR.BZ2 and TAR.LZ4 can be created and modified through a workspace. TAR.LZMA, RAR and the other browsable formats stay read/extract only. `ArchiveFormat::from_path` checks compound TAR suffixes (`.tar.gz`, `.tgz`, `.tlz`…) before the last extension; the codecs live in [`utils/archive_codec.rs`](../../crates/oxyde-archive-codec/src/utils/archive_codec.rs). TAR members are read the same way by listing, decoding, opening and the independent verifier ([`utils/tar_members.rs`](../../crates/oxyde-archive-codec/src/utils/tar_members.rs)): a PAX global header (`git archive`, GitHub source archives) describes no member and is skipped, contiguous and GNU sparse members are files, and links, special files and PAX sparse members refuse the archive.

A single compressed file (`.gz`, `.xz`, `.bz2`, `.zst`, `.lz4`, `.lzma`) is browsed as an archive holding one member named after the file without its suffix. Its size is only known by decoding: listing decodes it under the listing budget, and the worker decodes it twice, once to declare size and hash, then to stream the content checked against that hash. The parent passes the member name in `Operation::Decode::stream_name`, because the worker never sees the path; the Linux listing sandbox names the document `source.gz`, so the parent restores the name. Extraction decodes into a hidden private folder of the destination, then renames the member beside the archive without replacing anything (`notes (1).txt` on conflict) and removes the folder. Decoders accept concatenated members, refuse an empty or foreign prefix, and cap LZMA-alone and xz memory and zstd windows at 1 GiB (zstd's own default stops at 128 MiB, which refused `--long` archives). These files are never created or modified. ISO and IMG ISO9660 are virtual and read-only; on Windows, unrecognized images and VHD/VHDX go through native mounting via `Platform`.

Windows mounting uses `virtdisk.dll` directly (`OpenVirtualDisk`, `AttachVirtualDisk`, `DetachVirtualDisk`). Image tracking queries disk/CD-ROM devices with `GetStorageDependencyInformation` and matches drive letters by device number and type. It also detects images mounted outside Oxyde, without PowerShell. These calls stay off the UI thread. ISO/IMG mount read-only, and mounts persist after the handle closes.

### Compression and Turbo on Windows

Turbo keeps the chosen quality level and raises parallelism, on top of process priority. The job's CPU limit stays active: Turbo does not promise 100% CPU.

7z creation/rebuild reserves a 2 GiB job, even without Turbo so it can be turned on midway. Other Decode/Encode paths keep 1 GiB. The global budget stays 2.5 GiB, with 512 MiB reserved for small navigation workers; another targeted archive read needing 1 GiB may wait up to 30 s, then be refused if its reservation stays unavailable.

| Format | Parallel work and limits |
| --- | --- |
| ZIP | Up to 16 files compressed at once depending on CPU, assembled in order without recompression. Admission estimated at 768 MiB for sources, results and encoders; a file over 256 MiB streams on one thread. A single file is not split into parallel DEFLATE. |
| 7z | Multithreaded LZMA2, large files included; thread count reduced by dictionary and a 1.5 GiB encoder estimate. Small files grouped in solid blocks of 128 MiB at most, separated by large files. Fast/normal/best dictionaries: 1/16/32 MiB. |
| TAR.ZST | Up to 8 Zstandard threads, 2 at best level, 8 MiB window. Thread count fixed at stream start; toggling Turbo later only changes priority. |
| TAR.XZ | xz presets 1/6/8 through lzma-rust2, in pure Rust. With several threads, independent blocks of three dictionaries, as `xz -T` writes them; threads reduced until the estimate (encoders, blocks in flight and their worst-case output) fits 512 MiB, so best runs on one thread as a single block. Fixed at stream start like TAR.ZST. |
| TAR.GZ, TAR.BZ2, TAR.LZ4 | Single-threaded streams (gzip/bzip2 levels 1/6/9; LZ4 has no level, 4 MiB blocks with a content checksum). Turbo keeps priority only. |
| TAR | No compression: sequential traversal and writing, Turbo priority kept. |

Since sevenz-rust2 0.24 (lzma-rust2 0.22), the multithreaded LZMA2 encoder keeps at most one pending segment per thread, so memory no longer grows with file size and the 256 MiB single-thread limit only concerns ZIP. Directories are recorded immediately, even if earlier files still await their solid block, so internal 7z entry order may change. Admission estimates do not replace the job's hard memory limit. ZIP and 7z parallelism is reassessed at file/block boundaries; running tasks may finish computing after Turbo is turned off or during a pause, but effects stay blocked by the parent.

A control conversation stays active during I/O-free computation and finalization. Codecs and their threads stay in the isolated worker; the protocol and parent publication are unchanged.

A mutation rebuilds in the original's folder. The parent checks identity, size, date, BLAKE3 and provenance before replacing; an external change aborts publication. Links inside the archive are not followed. Pause and cancel stay active during reading and rebuilding. Creating a folder in an archive is such a mutation and runs as an operation of the panel (`crates/oxyde-fs/src/systems/file_ops/new_folder.rs`): its card shows progress, Cancel leaves the original untouched, and it takes one of the scheduler's two slots, so it may wait behind two large copies. The new folder then opens for renaming.

For a group, prepare all archives then publish while keeping originals until complete success; restore the group on failure. **This is neither atomic visibility nor a durable transaction after a crash.** Keep and report unrestorable backups.

A move removes only sources actually copied; skipped conflicts stay. A copy out of an archive into a folder is undone like a copy, without Redo ([undo](undo.md)); archive mutations and moves out of an archive have no Undo/Redo, and their history entry stops Undo there. An external open uses a temporary copy, with no automatic reintegration of edits.

### RAR

RAR 1.3 to 7 is read by `rars` (pure Rust, Apache-2.0), compiled without its writer, recovery or Rayon; tests alone enable its writer to build fixtures. [`commands/archive_rar.rs`](../../crates/oxyde-archive-codec/src/commands/archive_rar.rs) serves listing, search index, password check and broker decoding, only inside the confined workers: the crate is young and fast-moving. Its options bound header count (twice the entry limit plus 64) and bytes (64 MiB), member and total output (the byte limit), reader workspace (512 MiB) and RAR 5/7 dictionaries (1 GiB). Links (redirections) are refused. A split RAR (`name.part1.rar`, `name.part2.rar`… or `name.rar`, `name.r00`…) opens from any of its volumes: `crates/oxyde-core/src/utils/archive_volumes.rs` finds the consecutive volumes by name, a missing one ending the set. The broker reads them as sources 0, 1, 2… (`Operation::Decode::volumes` carries the later sizes, [`systems/archive_volumes.rs`](../../crates/oxyde-archive/src/systems/archive_volumes.rs) serves them), so no worker sees a path. Its listing, search index and password check are the broker's manifest (`manifest_only`, on the targeted slot) rather than the metadata worker, which holds one file; RAR 5 refuses a wrong password there, RAR 4 only at decoding. A selection in a set decodes the members before it, as in a solid archive, then stops. Extracting several volumes of one set makes one job, into a folder named after the set. Out of a set, a member continued in another volume is refused. A solid archive decodes the members before a selected one into a sink. Oxyde never creates or modifies a RAR.

## Encrypted archives

ZIP (ZipCrypto, AES), 7z and RAR encrypted with a password are read, browsed, opened and extracted. Oxyde creates them in AES-256 (ZIP entries with WinZip AES, 7z blocks and header), and a rebuild re-encrypts with the archive's password. `crates/oxyde-archive/src/utils/archive_password.rs` holds the passwords:

- The parent remembers each password in memory for its archive path until Oxyde exits, under the displayed path and the resolved one operations open (mapped drive, SUBST, links), resolved off the UI thread; never in configuration, workspace or logs. `ArchiveSecret` hides its value from `Debug` and clears its memory on drop.
- A listing worker receives a `u16` length and the UTF-8 password (1024 bytes at most, empty without one) on its standard input right after the start gate, never in its arguments. Decode receives it in `Operation::Decode::password`, accepted for ZIP, 7z and RAR.
- `Operation::Encode::password` encrypts a ZIP or 7z. A new archive takes the password its compression dialog remembered for its path (`app/archive_protection.rs`: no password, or password and confirmation, ZIP and 7z only); compressing without one forgets any password left for that path. A rebuild runs at a temporary path, so the workspace passes the original's password in the operation's opaque context (`FileOperation::archive_context`, built and read only by `crates/oxyde-archive/src/utils/archive_password.rs`) and restores the previous context afterwards; a retry of untouched sources carries the same context. An encrypted ZIP is written on one thread: its parallel jobs copy compressed data raw, which the writer cannot encrypt. Folders stay unencrypted.
- A refusal is the typed `ArchivePasswordFailure` (`Required`, `Wrong`), carried by `FailureKind::PasswordRequired`/`PasswordWrong` or by the listing's error text. 7z and RAR with encrypted headers refuse even their listing; ZIP and 7z with clear headers list without a password. A ZipCrypto password passing its one-byte check but failing the CRC counts as wrong.
- The interface (`app/archive_password.rs`) asks for the password when a listing, an opening or an extraction (or a copy out of an archive) is refused. Before closing, the dialog checks it in the metadata worker (`verify` mode, [`commands/archive_verify.rs`](../../crates/oxyde-archive-codec/src/commands/archive_verify.rs): the smallest encrypted member or 7z block decoded up to 1 MiB, the first encrypted member of a solid RAR; for ZIP, the key check of up to 8 other encrypted members too, which refuses a ZipCrypto password passing one member's one-byte check by chance); a wrong one keeps the dialog open, shakes and empties the field. The refused action then runs again; cancelling leaves the translated error. Looking for a copy's or a move's conflicts opens the archives involved: a refusal there asks too, then the transfer is prepared again, conflicts asked as usual (`retry_preparation_with_password`). A refused file operation runs again as a new operation (`FileOperationManager::untouched_retry`, `crates/oxyde-fs/src/systems/file_ops/retry.rs`) for the sources its failure left untouched, with its requested destination, conflict decisions, copy suffix, qualities and Turbo: a deletion across several archives rewrites them one after the other and records each one's sources as done, and an archive transfer marks its sources started only once its private views are open. If a source may hold part of the work (started, partial or unknown), the refusal is reported instead, since running it again could do that part twice.
- A 7z or RAR without a remembered password is listed before the tab moves into it, so a password its header needs is asked over the current folder, not an empty pane.

Known gap: a file opened from an encrypted archive stays decrypted in the open cache under the cache's usual rules (up to 7 days on Linux), not until exit.

## Guarantees to preserve

- Exclusive creation, destination checks and partial-effect recovery in the parent. A new archive is created under its final name (`report (1).zip` when taken) and written there; one not finished is emptied and removed ([interrupted operations](operations.md#interrupted-operations)).
- No adoption or purge of a foreign object or old cache without sufficient proof.
- The recoverable Windows cache uses authenticated persistent proofs; lost/corrupted keys and incomplete states stay protected.
- The Linux cache evicts only with a write lease on each file, proof no reader holds it open: see [Linux cache](linux-open-cache.md).
- Independent fidelity of content/metadata is only established for the uncompressed TAR scope of R9. Other formats and worker results have no such general guarantee.
- Linux runs the same codecs and protocol in [bubblewrap-confined workers](linux-previews.md#archives); Windows confinement and its validations do not apply there.

Read the [R1–R9 limits](../security/status.md) before extending a guarantee.
