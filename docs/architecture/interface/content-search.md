# Content search

How file contents are read by [search](search.md): disk pacing, bounded memory and Office documents. Content inside archives is not searched.

## Disk turns

[`disk_turns.rs`](../../../crates/oxyde-search/src/commands/search/disk_turns.rs) paces reads per physical disk, across all searches.

| Disk | Readers |
| --- | --- |
| Internal SSD (`Volumes::is_internal_ssd`: no seek penalty and a known internal bus on every disk behind the volume) | Up to 8 |
| Hard disk, network, USB, card, virtual, unknown; F2FS, bcachefs, XFS with a real-time device | 1 |

- The disk is asked for once for the volume of the searched folder, and for each folder of another one.
- Nothing opens before its turn; waiting checks cancel every 10 ms.
- A symbolic link takes its target's disk turn, and is skipped if the target is a cloud placeholder.
- Turns are first come, first served.

## Threads

- A search whose root allows it uses up to 8 threads ([`content_pool.rs`](../../../crates/oxyde-search/src/commands/search/content_pool.rs)); others read in the walking thread.
- Beside them, up to 8 threads [read folders ahead](search.md#search). One thread takes the entries in walk order, at most 4,096 past the oldest file still being read, and publishes in that order: the result limit keeps the same files as a sequential search.
- Office documents go to one confined worker at a time for the whole application. A document takes its disk turn and this permit together or neither, so no two reads deadlock.
- State sets growing with the pattern share 32 MiB; beyond about 32,000 states, fewer threads are used.

## Plain text

[`content.rs`](../../../crates/oxyde-search/src/commands/search/content.rs) keeps lines up to 64 KiB, then uses an incremental Thompson automaton.

- Block boundaries change neither anchors, Unicode nor matching.
- A line is validated whole before publishing; a UTF-8 or I/O error invalidates it.
- Memory depends on the pattern; this is no global memory cap.

## Office documents

`Platform::office_search_text` returns the whole text or an explicit error.

- Windows: a dedicated LPAC mode of `oxyde-image-worker`, given only the source handle and extension, without local fallback. Linux: a [confined worker](../content/linux-sandbox.md#images-office-and-audio).
- Limits: 128 MiB source, 10,000 entries, 1 MiB of names, 16 MiB per XML part, 64 MiB of XML, 8 MiB of text, 512 MiB job, 15 s including admission.
- All Word body, slides and sheet cells are read. No formulas or number formats; OpenDocument presentation notes are ignored.
- A skipped or failed document gives `ContentSkipped`: a banner names the first path. A truncation is never reported as a full search.
