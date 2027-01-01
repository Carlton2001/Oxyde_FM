# Archive performance and resource limits

How [archive](archives.md) workers use threads, memory and handles.

## Compression and Turbo on Windows

Turbo keeps the quality level and raises parallelism; the job's 70 % CPU cap stays. Workers run at normal priority in both modes, as a lowered one starves on a busy machine.

| Format | Parallel work and limits |
| --- | --- |
| ZIP | Up to 16 files at once, assembled in order. Files over 256 MiB stream on one thread; one file is never split |
| 7z | Multithreaded LZMA2, threads reduced until the estimate fits the job. Solid blocks of at most 128 MiB, identical whatever the memory. Dictionaries 1/16/32 MiB |
| TAR.ZST | Up to 8 threads, 8 MiB window; at the best level, 2 threads in a 1 GiB job and up to 16 in larger ones. Fixed at stream start |
| TAR.XZ | Presets 1/6/8 (lzma-rust2), independent blocks of three dictionaries. Fixed at stream start |
| TAR.GZ, TAR.BZ2, TAR.LZ4 | Single-threaded |
| TAR | No compression |

A new archive may take the size of its sources, an eighth more, 64 MiB and 4 KiB for each item. Past that the worker stops, and names this limit whatever the format (`ArchiveLimitKind::EncodedBytes`): some libraries only keep the debug form of an error, which for `ArchiveLimitFailure` is its text.

On Windows, a new archive of small files just written mostly waits for the antivirus, at the first opening of each ([`sources_ahead.rs`](../../../crates/oxyde-archive/src/systems/sources_ahead.rs)). Up to 4 threads open the next ones, 256 KiB at most and 16 entries ahead, and close them without reading. Only while openings are slow, and only on a disk without moving parts. At its turn each source is opened and checked as ever.

Internal 7z entry order may change. Turbo off or a pause lets running tasks finish computing; effects stay blocked by the parent.

## Memory

Decoding always uses a 1 GiB job; all parsing workers share 2.5 GiB, 512 MiB reserved for navigation. The encoder's job depends on the machine ([`windows_worker_budget.rs`](../../../crates/oxyde-platform-windows/src/platform/windows_worker_budget.rs)):

| Physical memory | Encoder job | Counted in |
| --- | --- | --- |
| Under 5 GiB | 1 GiB | the 2.5 GiB |
| Up to 15 GiB | 2 GiB for 7z, 1 GiB otherwise | the 2.5 GiB |
| From 15 GiB | 1/8 of memory, 2 to 6 GiB, if as much again is free; else half of free, never below the row above | its own pool, one encoder |

- The parent chooses the limit at launch, enforces it and tells the worker (`Operation::Encode::memory`).
- An encoder parses no archive: a rebuild decodes in another worker first.
- On smaller machines, a read needing 1 GiB during a 7z creation may wait 30 s, then fail.
- Linux passes 2 GiB for 7z, 1 GiB otherwise.

## Checkpoints

A codec that computes without reading or writing still has to answer a pause or a cancellation: `paced` sends a checkpoint every 5 ms at most, whatever the number of files. The files of a solid 7z block, already in memory, follow the same pace: 5,000 small ones cost about 40 checkpoints.

## Parallel ZIP extraction

With Turbo, a whole ZIP decodes up to 16 members at once in one confined worker ([`zip_members.rs`](../../../crates/oxyde-archive-codec/src/commands/archive_io_codec/zip_members.rs)). Other formats and single members use one thread.

- One thread talks to the parent, in archive order, with ordinary frames: the parent cannot tell the difference. Refusals wait for their member's turn.
- Bytes and time are charged to one budget. A member is verified (CRC or AES) before any of its content is sent.
- At most 256 MiB is held ahead. Very large members, unusual methods, over-declared compressed sizes and small members on an idle queue stream on one thread.
- The pressure guard may stop a Turbo extraction that one thread would have finished.

## Handles

Every decoded file and folder stays open until cleanup or publication ([`archive_owned_tree.rs`](../../../crates/oxyde-archive/src/systems/archive_owned_tree.rs)), so cleanup removes only what Oxyde created.

- Counted by [`kept_handles.rs`](../../../crates/oxyde-platform-api/src/systems/kept_handles.rs): 1 per file, 2 per folder while decoding, then 1; moves and rebuilds add more. The Windows leak guard (8,192) subtracts them, with those a deletion, a plain copy and an Undo keep: 1 per item to delete, 1 or more per folder (`HandleRoom::unbounded`, `SharedParents::counted`).
- Ceiling: 200,000, for archive operations only: those of the other operations are outside it; on Linux also 3/4 of the open file limit. Beyond: `ArchiveLimitKind::OpenFiles`.
- A transfer reserves all it will keep open before creating anything (`HandleRoom::set_aside`), so a move may be refused where an extraction fits.

## Durability

Each decoded file has a [`Durability`](../../../crates/oxyde-archive/src/systems/output_durability.rs), `Kept` by default.

| Durability | Waits for the device |
| --- | --- |
| `Kept` (extraction, export, open cache, rebuilt archive) | Yes |
| `View` (temporary view) | No: copies out of it are flushed by the engine |
| `Metadata` (names and dates only) | Nothing forced |

With Turbo on Windows, up to 16 decoded files wait for device flush and `Zone.Identifier` on up to 8 helper threads ([`output_completion.rs`](../../../crates/oxyde-archive/src/systems/output_completion.rs)).

- A file counts once flushed, checked, marked and closed; the first error in archive order is reported.
- At most 64 MiB wait; larger files, and files of 1 MiB or more on rotating, USB or unknown disks, finish alone.
- After a power cut, up to 16 files may be left without mark or not on the device; none was reported extracted.
- Without Turbo, and in the open cache, each file finishes before the next.
