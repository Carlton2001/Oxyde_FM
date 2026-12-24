# Security: protections and limits

This summarizes shipped protections and open points. It is neither an expert assessment nor a certification.

## Windows trust model

The parent is trusted; a worker may be compromised by a codec. Kernel, launch and runtime are part of the trust base; a hostile administrator or compromised parent is out of contract.

Archive Decode/Encode, listing/index, images/SVG, Office text, audio tags/covers and batch rename fields use capability-less LPAC workers, with no permissive local fallback. The parent keeps sources, checks and writes. Suspended launch attaches jobs before resuming; only explicitly allowed IPC and source handles are passed.

Archive search uses the listing worker and the I/O broker for split RAR sets. Only native test fixtures can override the listing executable. The application never reads `OXYDE_TEST_*` to select a worker.

This includes Office content search: decompression and extraction stay in a dedicated worker, with a cumulative XML and response cap; a limit or failure is reported as unverified content. The parent receives only bounded text. Details: [Office search](../architecture/search.md#office-content-search).

On Windows, a confined worker starts from a private copy of its executable, checked once then shared by the next workers until Oxyde exits. The copy is held without write or delete sharing, and made again when the installed file changes (identity, length or date). Its ACL lets AppContainers read and execute it, as it does for installed programs, and nothing else; each worker keeps an LPAC identity of its own.

ACL exceptions were accepted by the user: explicit access to the worker's exact SID or to `ALL RESTRICTED APPLICATION PACKAGES` may remain possible. Confinement is not independent of ACLs.

PDF workers (Viewer, thumbnails, previews) render with PDFium, loaded from `pdfium.dll` next to the executable only (System32 for its imports), and fetched against pinned hashes; its fixes ship with Oxyde's releases, not Windows Update. PDF thumbnails and previews reuse a native session outside LPAC, separate from the Viewer and icons. The parent holds the source during each render and validates bounded responses. Recycling after 32 requests/60 s shortens engine retention (240 requests/60 s for the confined grid image workers), without restoring per-document isolation or removing its ordinary rights.

PDF, video, the Viewer's audio/video player and native Shell/thumbnail/icon services stay outside LPAC. Their jobs and timeouts do not remove ordinary permissions. The Viewer uses system codecs in a separate self-worker, with no media decoding in the parent; its heartbeat watches the IPC response, not codec progress. Reusable image and audio cover sessions may keep a compromised decoder's state between requests; their sessions are distinct: [previews](../architecture/previews.md).

## Answering other applications' dialogs (optional)

The experimental **Open and Save dialogs** option registers `oxyde_file_dialog.dll` for the user in place of the system's dialog classes: the library then runs inside every application of the user that shows a dialog, outside any confinement, with that application's rights. It is off by default and only wraps the system's dialog, asking Oxyde through its launcher. This is the registration security products know as COM hijacking; consequences, limits and how to undo it by hand: [system integration](../architecture/system-integration.md#windows-dialogs-experimental).

On Linux, the **Open and Save dialogs** option makes Oxyde the file chooser of the desktop portal: what Oxyde answers is what the portal grants a sandboxed application, which only reaches the files the user chose in Oxyde's window. Nothing is loaded into other applications; contract: [system integration](../architecture/system-integration.md#the-linux-portal).

## Tracking R1–R9

| ID | Shipped protection | Remaining limit |
| --- | --- | --- |
| R1 permissions | LPAC for pure codecs, private runtime, explicit inheritance, native checks | Native services outside LPAC; production network and universal inheritance unproven. COM/registry permissions studied in tests are not enabled. |
| R2 deletions | Descendant receipts, partial effects, restoration and resume after conflict | Windows Trash kept by user choice; path races, no atomicity on the initial object, providers not validated. |
| R3 resources | Aggregate job 2.5 GiB / 7 processes / CPU 70%, shared admission; from 15 GiB of memory, grid thumbnails and icons have their own job of 1.5 to 3.5 GiB / 8 processes, by number of thumbnail workers, outside these 2.5 GiB ([sessions](../architecture/previews.md#windows-sessions)); from 15 GiB of memory, one archive encoder, which parses nothing, has its own job of 2 to 6 GiB (an eighth of the memory) outside these 2.5 GiB ([limits](../architecture/archives.md#compression-and-turbo-on-windows)), retained pixels 256 MiB / 256 images, pressure monitoring | No universal instantaneous cap on the parent, global RSS/GPU, external COM or physical disk. Cache unknown after a crash is not automatically included. |
| R4 identity/provenance | Rejection of null identity/foreign object (except a network volume giving neither file IDs nor a serial, such as WebDAV/SharePoint: there an object is identified by its exact path, without creation date, so a file replaced under the same name is not detected, as in Explorer, and, the path's case being kept because a server may tell `a` from `A`, one file reached through two spellings of its folder (`Docs`, `docs`) counts as two objects on a server that ignores case, such as SharePoint; a staged Undo output is then checked by its content hash only), held handles, BLAKE3 check and `Zone.Identifier` | Native matrix on local fixed C: NTFS. A volume without alternate streams (FAT, exFAT, WSL share, some SMB servers) carries no mark: it is neither read nor written there, as Windows does; tested on the WSL share. Other volumes, cloud/SMB, all ADS and immutable snapshots unproven. Another hard link can be renamed. On a network volume, a parent folder the user may traverse but not list cannot be opened at all: it is not held, nothing blocks its renaming during the operation, and the lookup below it is resolved by the server; the object reached is still refused if it is a reparse point. A local volume keeps refusing such a folder. |
| R5 Linux | [All decoders in workers](../architecture/linux-previews.md) confined by bubblewrap and seccomp, parent owns files; freedesktop trash without overwrite, transfers through the shared engine | [Confinement](../architecture/linux-previews.md#confinement-bubblewrap) less strict than LPAC, reduced to Landlock and seccomp if bubblewrap is unusable; no archive group publication; file operations do not freeze names, Linux only guarantees acting on the verified object ([contract](../architecture/linux-held-effects.md)). Windows guarantees do not carry over. |
| R6 cancellation | `Platform::watch_broker_io`, `CancelSynchronousIo` attempt, preparation and broker scopes | Cooperative: a driver may refuse. No parent thread is killed and no guard abandoned during I/O. Cleanup of owned outputs (`Platform::suspend_broker_io_cancellation`) is neither cancelled nor bounded by the scope's deadline, so the operation's own leftovers are removed rather than reported; on a stalled share it waits for the protocol's own timeout. |
| R7 recovery | Windows cache v2, owner v4, DPAPI/MAC authenticated journal, crash recovery; Linux cache v1 in the user's folder, eviction under a write lease ([contract](../architecture/linux-open-cache.md)) | v1 cache/v3 preparations without proof kept, outside the new storage quota. Lost key, foreign/modified objects and insufficient proof forbid adoption/global purge. |
| R8 archive groups | All archives prepared, originals held then group restored on failure | No atomic visibility or durable multi-file transaction after a crash; unrestorable backups kept and reported. |
| R9 fidelity | Independent check of content/inventory/defined metadata for uncompressed TAR | Other formats, listing/index and pixels/text have no general independent reference. Features kept; this risk is neither accepted nor closed by a user's silence. |

## Where to work

- Confinement/launch: `crates/oxyde-platform-windows/src/platform/windows_worker_sandbox.rs`, `windows_process_launch.rs`, `crates/oxyde-archive-io-worker/`, `crates/oxyde-archive-list-worker/`, `crates/oxyde-image-worker/`, `crates/oxyde-folder-launcher/`.
- Budgets/pressure: `crates/oxyde-platform-windows/src/platform/windows_worker_budget.rs`, `windows_resource_pressure.rs`, `crates/oxyde-ui/src/preview_budget.rs`.
- Deletions: `crates/oxyde-platform-windows/src/platform/windows_shell_delete*`, `crates/oxyde-fs/src/systems/file_ops/delete.rs`, `crates/oxyde-fs/src/systems/file_ops/execution.rs`.
- Archives/recovery in [`oxyde-archive`](../../crates/oxyde-archive/src/): `systems/archive_io.rs`, `systems/archive_encode.rs`, `systems/archive_workspace/native_commit.rs`, `systems/archive_open_cache/recovery.rs`, `utils/tar_fidelity.rs`.

Before resuming a point, pick its ID and define the expected proof. A refactor or visual check does not close a security limit. Any new validation states revision, target and scope. See also the [dependency decision](dependencies.md) and [shutdown contract](../diagnostics/shutdown.md).
