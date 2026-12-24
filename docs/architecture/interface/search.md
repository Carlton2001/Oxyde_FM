# Navigation, sorting and search

Each tab owns its criteria, results and cancellation. Workers prepare data; publication checks tab identity and request revision, so an old response never replaces a newer navigation. See also [folder sizes](folder-sizes.md) and [content search](content-search.md).

## Listing and sorting

- Folders stay first in both directions.
- Names sort in natural order, lowercased without stripping accents. Digit runs compare without size limit; at equal value fewer leading zeros come first. Extensions sort lexicographically, names breaking ties.
- Name and location filters are case-insensitive, accent-sensitive substrings.
- On Linux, a name search reads metadata only for folders and matching files; an unreadable entry is never a result.
- Hidden and system visibility is the same in listing and search.

## Navigation

- Going up selects and reveals the folder left; Up from a GVfs share selects it in its server.
- A refreshed listing drops vanished entries from the selection; a selection made ahead of its listing waits.
- Date grouping is persisted per tab, collapsing is not. Filters and groups share six calendar periods; a day or time zone change invalidates them in the background.

## Search

[`oxyde-search`](../../../crates/oxyde-search/src/commands/search.rs) runs name and content searches and [duplicate detection](../../../crates/oxyde-search/src/commands/duplicates.rs).

| Path | Contract |
| --- | --- |
| Path completion | Up to 12 folders after 150 ms; Up/Down, Tab and click keep editing, Enter submits; no virtual completion |
| Quick search | Recursive names, `*` and `?`, starts after 350 ms or Enter; no content, no archives |
| Advanced search | Criteria in its window, results in the originating panel |
| Archive search | Names and metadata through a worker; unsupported criteria are flagged |
| Duplicates | Name, size, content; name and size by default |

- Results come in bounded batches; Stop keeps them. The view offers no new folder or paste; Open location reveals the file.
- Archives are indexed by [`index_archive_contents`](../../../crates/oxyde-archive/src/commands/archive.rs): the listing worker, or the I/O worker for split RAR. An unreadable archive emits `ArchiveSkipped`; cancel is not reported as one.

## Duplicates

- Locations list the open tabs' folders of all windows, then added folders. A drive's root checks its drive. A warning shows once two drives are checked.
- Comparing content requires equal size. Overlapping roots are deduplicated; `$Recycle.Bin` is excluded unless a root is inside.
- Content is compared by full BLAKE3 hash. Files over 4,096 bytes are first filtered by their first, then last 4,096 bytes.
- A file whose size or date changed since the scan leaves its group, checked after reading and again when building the list: users delete on the strength of it.
- A group needs two files. An unreadable file counts once.
- Results are virtualized; filtering and row ranges are prepared in the background.
