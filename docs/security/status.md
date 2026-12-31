# Security: protections and limits

Shipped protections and open points. This is neither an expert assessment nor a certification.

## Windows trust model

The parent is trusted; a worker may be compromised by a codec. Kernel, launch and runtime are trusted; a hostile administrator or compromised parent is out of scope.

| Code | Confinement |
| --- | --- |
| Archive decode, encode, listing and index; images, SVG; Office text and search; audio tags and covers; batch rename fields | Capability-less LPAC, no permissive fallback |
| PDF, video, Viewer player, Shell thumbnails and icons | Outside LPAC: jobs and timeouts, ordinary permissions kept |

- For the gallery, the parent itself reads the size of pictures, videos and album covers in their headers and tags, in safe Rust, with bounded reads and no decoding ([sizes](../architecture/content/previews.md#sizes-for-the-gallery)).
- The parent keeps sources, checks and writes. Launch is suspended until the job is attached; only allowed IPC and source handles are passed.
- A worker starts from a private checked copy of its executable, held without write sharing and remade when the installed file changes. AppContainers may only read and execute it.
- Two workers alive at once never share a package identity. One that has ended leaves its own to a later worker, with nothing attached: its profile was deleted before it ran, its named objects went with it (`windows_worker_sandbox/identities.rs`).
- Accepted ACL exception: access granted to the worker's exact SID or to `ALL RESTRICTED APPLICATION PACKAGES` may remain possible.
- The application never reads `OXYDE_TEST_*` to select a worker.
- Office search results are bounded text; a limit or failure is reported as unverified content ([details](../architecture/interface/content-search.md#office-documents)).

### Outside LPAC

- PDFium is loaded from `pdfium.dll` next to the executable and fetched against pinned hashes; fixes ship with Oxyde releases, not Windows Update.
- Reused sessions may keep a compromised decoder's state between files; recycling only shortens it ([sessions](../architecture/content/preview-sessions.md)).
- The Viewer player heartbeat watches IPC, not codec progress.

## Answering other applications' dialogs (optional)

Both options are off by default.

| Platform | Exposure | Contract |
| --- | --- | --- |
| Windows (experimental) | `oxyde_file_dialog.dll` runs inside every application of the user that shows a dialog, unconfined, with its rights. This is COM hijacking to security products | [Windows dialogs](../architecture/system/file-dialogs.md#windows-dialogs-experimental) |
| Linux | Oxyde answers the portal; a sandboxed application only gets what the user chose. Nothing is loaded into applications | [Portal](../architecture/system/file-dialogs.md#linux-portal) |

## Changes as administrator

In a folder the user may not write in, New folder, New file, Rename, copies, moves, deletions and their Undo, and extractions can [continue as administrator](../architecture/files/administrator.md), after a question of Oxyde then the system's own.

- **Protection**: Oxyde stays without rights. Windows' own file operation or GVfs' daemon acts, told the paths to create, copy, rename, recycle, restore or remove.
- On Windows it also reads the file a new document is copied from, a template made with the user's rights. That file and its parents are held against any writing or replacement until the copy ends, and the copy is compared with it. On Linux Oxyde reads it and hands over its bytes.
- The parents are held to the end of the change and the item's identity checked before it; the result is checked after it with the user's rights. A taken name is never replaced, and a removed folder is empty. Only the Recycle Bin takes a folder with what it holds.
- In a copy or a move, the elevated side is given sources that Oxyde holds and could read itself, and every copy is compared with its source. A file is removed only if it is still the one held, and replaced only on the user's decision, by a verified copy.
- An archive is decoded by its [confined worker](../architecture/content/archives.md) in a private folder, with the user's rights: only the checked result is copied as administrator.
- A deletion removes one item at a time, each found by the user before the question and still the same. No link is followed, no mounted volume entered, and the folders the system needs are refused.
- Windows is asked nothing for a folder the user could turn into a link in place, by its attributes or its rights. Recycling a folder from there first puts a file beside it, held against anyone, so that its parent cannot be emptied.
- Linux names to root only a folder whose every parent the user cannot change: elsewhere another program could put a link there meanwhile. Removable media, volumes `/etc/fstab` lets anyone mount and filesystems served by a program of the user are refused for the same reason.
- The agreement serves one action, or one whole transfer with the items it was started with, plus the first name of an item just created, typed in the same window within two minutes. Nothing is kept on disk, and there is no option to skip the question.
- **Limit**: UAC is not a boundary against a program already running as the user, which could show the same prompt or drive Oxyde's window. polkit keeps its agreement a few minutes for Oxyde's process.
- **Limit**: once in the Recycle Bin, an item is the user's to change, as after a deletion by Explorer; Undo and Restore then put its contents back as they are, with the rights of its folder.
- **Limit**: unsigned, Oxyde shows in UAC as an unknown publisher.

## Tracking R1–R9

### R1 Permissions

- **Protection**: LPAC for pure codecs, private runtime, explicit inheritance, native checks.
- **Limit**: native services outside LPAC; production network and universal inheritance unproven. COM and registry permissions studied in tests are not enabled.

### R2 Deletions

- **Protection**: descendant receipts, partial effects, restoration, resume after conflict.
- **Limit**: the Windows Trash is kept by user choice, with path races, no atomicity on the initial object and unvalidated providers.

### R3 Resources

| Job | Limit |
| --- | --- |
| Shared workers | 2.5 GiB, 7 processes, 70 % CPU |
| Grid thumbnails and icons, from 15 GiB of memory | Own job of 1.5 to 3.5 GiB, 8 processes ([sessions](../architecture/content/preview-sessions.md#grid-thumbnails)) |
| Archive encoder, from 15 GiB | Own job of 2 to 6 GiB ([limits](../architecture/content/archive-performance.md#memory)) |
| Retained pixels | 256 MiB, 256 images |

- **Limit**: no instantaneous cap on the parent, global memory, GPU, external COM or disk. A cache unknown after a crash is not counted.

### R4 Identity and provenance

- **Protection**: rejection of null identity or foreign objects, held handles, BLAKE3 check, `Zone.Identifier`.
- **Validated on**: local fixed NTFS `C:`. Other volumes, cloud, SMB, all alternate streams and immutable snapshots are unproven; another hard link can be renamed.
- **No mark** on volumes without alternate streams (FAT, exFAT, WSL, some SMB), as Windows.
- **Volumes without file IDs or serial** (WebDAV, SharePoint): an object is identified by its exact path, without creation date. A file replaced under the same name goes unnoticed, as in Explorer. Two spellings of a folder count as two objects. A staged Undo output is then checked by hash only.
- **Unlistable network parents** cannot be held: nothing blocks their renaming, and the object reached is only refused if it is a reparse point. Local volumes refuse such a folder.

### R5 Linux

- **Protection**: [decoders in workers](../architecture/content/linux-sandbox.md) under bubblewrap and seccomp; the parent owns files; trash without overwrite.
- **Limit**: [confinement](../architecture/content/linux-sandbox.md#confinement) is weaker than LPAC, more so without bubblewrap; no archive group publication; names are not frozen ([held effects](../architecture/files/held-effects.md)). Windows guarantees do not carry over.

### R6 Cancellation

- **Protection**: `Platform::watch_broker_io`, `CancelSynchronousIo`, preparation and broker scopes.
- **Limit**: cooperative, a driver may refuse. No parent thread is killed. Cleanup of owned outputs is not cancelled (`suspend_broker_io_cancellation`), so on a stalled share it waits for the protocol timeout.

### R7 Recovery

- **Protection**: Windows cache with a DPAPI/MAC authenticated journal; Linux cache with [write-lease eviction](../architecture/content/archive-open-cache.md).
- **Limit**: old cache entries without proof are kept, outside the quota. A lost key or insufficient proof forbids adoption or purge.

### R8 Archive groups

- **Protection**: all archives prepared, originals held, group restored on failure.
- **Limit**: no atomic visibility or durable transaction after a crash; unrestorable backups are kept and reported.

### R9 Fidelity

- **Protection**: independent check of content, inventory and metadata for uncompressed TAR.
- **Links of an archive**: their text comes from the confined decoder, unverified; the parent alone decides [which are created](../architecture/files/links.md#links-in-archives). A rebuild writes it back as it was given, and only an uncompressed TAR is then checked without that decoder.
- **Limit**: other formats, listings, pixels and text have no independent reference. This risk is neither accepted nor closed.

## Where to work

| Area | Code |
| --- | --- |
| Confinement, launch | `windows_worker_sandbox.rs`, `windows_process_launch.rs`, the worker crates |
| Changes as administrator | `windows_administrator.rs`, `linux_gio/administrator.rs`, `commands/administered.rs`, `file_ops/agreement.rs`, `copy/administered.rs`, `delete/administered.rs`, `administered_undo.rs`, `windows_trash_restore.rs` |
| Budgets, pressure | `windows_worker_budget.rs`, `windows_resource_pressure.rs`, `crates/oxyde-ui/src/preview_budget.rs` |
| Deletions | `windows_shell_delete*`, `file_ops/delete.rs`, `file_ops/execution.rs` |
| Archives, recovery | `oxyde-archive`: `archive_io.rs`, `archive_encode.rs`, `native_commit.rs`, `archive_open_cache/recovery.rs`, `tar_fidelity.rs` |

Before resuming a point, pick its ID and define the expected proof; a refactor or visual check closes nothing. A validation states revision, target and scope. See [dependencies](dependencies.md) and [shutdown](../diagnostics/shutdown.md).
