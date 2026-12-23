# Navigation, sorting and search

Each tab owns its criteria, results and cancellation. Workers prepare data; publication checks the tab's identity and the request's revision. An old response must never replace a more recent navigation.

Duplicate results use a virtualized list shared by group headers and files. Filter, min/max sizes and row ranges are prepared in the background; collapsing a group invalidates the previous preparation. Rendering walks only the rows the viewport asks for, even for a group of 100,000 files. A common size shows if all members share it; otherwise the group shows its size range.

## Listing and filters

Folders stay first in ascending and descending order. The UI sorts names in natural order, in Unicode lowercase without stripping accents: `file2` comes before `file10`. ASCII digit runs compare with no size limit; at equal value, fewer leading zeros come first (`2`, `02`, `002`). Extensions stay lexicographic, with names as natural tiebreak for all columns and stable ties. The backend's public natural sort keeps its other consumers.

Name and location use a case-insensitive, accent-sensitive substring. Prepare the query once per traversal. Where the name alone decides visibility (Linux), a search by name reads the metadata of folders and of matching files only; an entry whose metadata cannot be read is never a result. Hidden/system visibility must stay consistent between listing and search.

Going back up to an ancestor selects and reveals the folder just left; Up from the root of a share GVfs mounted selects that share, listed by URI, in its server. A listing that replaces the previous one drops from the selection the entries it no longer has (deleted or moved by another program), as Nautilus does; a selection made ahead of its listing waits for it. Date grouping belongs to the tab and is persisted; collapsing stays temporary. The six calendar periods are shared by filters and groups. A day/timezone change invalidates caches in the background, inactive tabs included, without rereading files. Groups use the same geometry for rendering and selection.

## Folder sizes

The calculation gives an indicative size of accessible items, suited to a file explorer. A disk analyzer's exhaustiveness is not a goal: unreadable items may be omitted without asking for more rights or showing an incompleteness status. Watchers and deferred recalculation improve freshness, with no guarantee of exhaustive measure or snapshot. This limit is an accepted product decision.

The status bar button turns the calculation on for the tab's path until its next navigation. A refresh keeps non-invalidated sizes and only restarts folders flagged, unmeasured, or whose invalidated measure failed. A traversal already running or ready to publish is not duplicated if no new change arrived. The refreshed listing adds new folders to measure. Watching becomes recursive during this mode; a deep change recalculates only the immediate subfolder concerned. Symbolic links and junctions are excluded from the calculation, virtual views and archives from this mode.

Events are grouped by root and child, falling back to full invalidation on overflow or lost events. Refresh also accounts for events received before the 500 ms periodic processing, without reapplying them twice or losing listing requests or other tabs' changes on the same root. Keeping a size without a new traversal requires an error-free native recursive watcher; without one, during installation, after an error or with polling, a refresh reinvalidates all sizes as a precaution.

Watching stays active during the first pass to remember changes. The queue keeps at most one pending request per folder; a change during its traversal or before publication keeps the shown measure and adds one new pass. A value to refresh only changes color (the active theme's `accent`), with no prefix or font/width change. In the grid, the folder's type label uses the same color. The three explanatory sentences appear on three lines in a frame inside the file's normal tooltip: accent border and text, slightly tinted accent background. Width calculation includes the frame's margins and border. No tooltip nests on the size or label. The shared hover session alone handles showing and closing. Normal color returns after a traversal publishes with no new change.

Explicit activation asks for the recursive watcher before starting first measures, then starts with no fixed delay. A logged installation failure lets the initial calculation start. Installation does not reinvalidate intact initial requests; replacing a watcher keeps a cautious check for measures already started or available. Initial queuing alone does not mark a size provisional. The tooltip says a refresh is running or pending, which may also come from a cautious check, without claiming a change was seen.

Watch events group over 500 ms. Folders with no first measure go before eligible recalculations of the same tab. After a measure, an automatic recalculation waits at least five seconds after the traversal ends and five seconds with no new event. Continuous activity thus defers recalculation, keeping the last shown value: large active trees are no longer rescanned in a loop. The first measure stays publishable even under continuous writes. Refreshing or re-clicking the sizes button forces the needed requests without waiting, keeping up-to-date sizes; later events neither push back this explicit request nor turn later passes into forced recalculations.

A finished result awaits publication before another traversal of the same folder can start. The scheduler stays active during these waits, holding no physical slot, and fills two slots without waiting for slower folders or display preparation; the engine keeps its global limit of two physical traversals, even after cancel. Changes during a listing ask for one extra listing. Native watching stays event-driven. Polling media keep two seconds for non-recursive listings; their recursive snapshots are thirty seconds apart, since each walks the subtree. Their initial snapshot and periodic traversals cost disk time and detect deep changes less immediately.

The general Turbo preference also applies to Properties. Windows priority follows the mode during traversal; the budget is chosen at the next traversal without restarting running work. Each SSD traversal uses up to 2 workers without Turbo and up to 8 with it, capped by logical processors; HDD, network or unknown storage stay at 1 worker per traversal. Pools are reused, independent between both traversals, and their threads return to normal priority at the end. Counters aggregate per directory before merging. Results wait in a separate queue and publish in batches of at most 128, with 50 ms grouping before each batch; their revisions are rechecked before publication. A preparation gone stale is retried on the still-valid subset, without blocking on a changed folder. Exclusions `System Volume Information` and `Microsoft\Windows\Containers` stay active in both modes, on full path components, case-insensitively.

Each result checks tab identity, path, mode generation and folder revision before publication. Sorting, filters and column summaries are prepared in the background. Navigation cancels the traversal and empties the queue, also toward a search or after a disk is removed. Watch errors are logged; a manual refresh can always restart the calculation. The result stays a measure of the traversal, with no snapshot guarantee against concurrent writes.

## Search paths

[`oxyde-search`](../../crates/oxyde-search/src/commands/search.rs) runs name and content searches and [duplicate detection](../../crates/oxyde-search/src/commands/duplicates.rs). Advanced search passes its cancellation checkpoint to [`index_archive_contents`](../../crates/oxyde-archive/src/commands/archive.rs). The listing worker indexes a single archive. Split RAR sets use the I/O worker's manifest with the original volume handles. The search applies metadata filters to returned entries and checks cancellation before publishing matches. An unreadable archive emits `ArchiveSkipped` and the traversal continues. Cancellation stops the search without reporting a skipped archive.

The search tests inject the indexer into the background task. Real format fixtures use the same confined workers as the application. The local reader tests stay with the archive libraries.

| Path | Contract |
| --- | --- |
| Path completion | Up to twelve folders, read deferred by 150 ms; Up/Down, Tab and click keep editing active, Enter submits the completion chosen with the arrows; leaving the field or submitting closes the list; no virtual completion |
| Quick search | Recursive names, case-insensitive, `*`/`?` patterns, starts after 350 ms or Enter; neither content nor archives |
| Advanced search | Criteria kept in its window; runs in the originating panel without closing the form |
| Archive search | Names/metadata via a dedicated worker; unsupported criteria flagged, without publishing misleading matches |
| Duplicates | Name, size and content combinable, name and size by default; comparing content requires equal size; overlapping roots deduplicated; `$Recycle.Bin` folders excluded case-insensitively, roots inside a trash included. Locations list the folders of open tabs in every main window, checked, then folders added with Oxyde's chooser, both removable; a drive's root checks its drive, which can only be unchecked. Calling the tool again adds tabs opened since. A warning shows once two drives are checked. The results' filter stays disabled until a search finds some |

Results arrive in bounded batches; Stop keeps those received. The virtual view offers neither folder creation nor paste. Open location selects and reveals the file in its folder.

### Duplicate content

Files with candidates of the same size are compared by the BLAKE3 hash of their whole content, computed in the last pass. Files over 4,096 bytes first go through the hash of their first, then of their last 4,096 bytes, so that most different files are never read in full. Smaller files skip these two passes and are read once, in the last pass with the others. The user deletes files on the strength of this list: a file of any size leaves its group when its size or date is no longer the scan's, once after its whole content is read and again when the list is built, even if its content now matches. A group needs two remaining files. A file without a date is checked by its size. Searches by size check the size when the list is built, searches by name nothing more. Each pass reports its own number of files. A file that cannot be read counts once as unreadable.

## Content reads

[`disk_turns.rs`](../../crates/oxyde-search/src/commands/search/disk_turns.rs) paces the files read for their content on each physical disk, all searches together. An internal solid-state disk takes up to eight at once. A hard disk, a network share, a USB, card or virtual disk and an unknown medium take one. `Volumes::is_internal_ssd` decides from every physical disk behind the volume: each must have no seek penalty and a bus known to be internal, which Windows reports (NVMe, SATA, ATA, RAID controller, UFS) and Linux reads from the disk's place in sysfs (NVMe, SATA). Nothing is opened before its turn, and waiting for one checks cancellation every 10 ms. The files of a folder share its disk. A symbolic link takes the turn of the disk holding its target, and is left out when that target is a cloud placeholder: opening it would download it.

A content search whose root allows it uses up to eight threads, capped by logical processors ([`content_pool.rs`](../../crates/oxyde-search/src/commands/search/content_pool.rs)); any other search reads in its walking thread. On an NVMe disk with cached files, eight threads searched the generated corpus about three times faster than one, and sixteen were no faster than eight. One thread walks the folders, up to 4,096 entries ahead of the oldest file still being read, and publishes the results in the order of the walk. The result limit therefore keeps the same files as a sequential search, and a large file delays the results behind it, never the reading of the others within that range. Reaching the limit stops the reads in progress at their next block; cancellation is checked by each thread as described below.

Turns are first come, first served on each disk, so later readers never overtake one that must read alone. Office documents stay at one confined worker at a time for the whole application, whatever the number of threads. A document gets its disk turn and this permit together, or waits without holding either: one whose disk is stalled leaves the permit to the other disks, and no two reads can wait for each other. While one is being read, the oldest whose disk is ready keeps the next turn of that disk, even when older ones wait for a stalled disk. The time allowed for a document starts after this wait. Archives are never read by these threads. Each thread has its own line buffer and matching state, whose size depends on the pattern alone. Capture groups are not followed, since only whether a line matches counts. The state sets that grow with the pattern share 32 MiB: a pattern that compiles to more than about 32,000 states gets fewer than eight threads, down to one.

## Text content: bounded memory

[`commands/search/content.rs`](../../crates/oxyde-search/src/commands/search/content.rs) keeps short lines up to 64 KiB, then uses an incremental Thompson automaton. Block boundaries must change neither anchors, Unicode nor matching: no truncation or approximate fixed overlap.

Validate the whole line before publishing a match; a UTF-8/I/O error or cancel invalidates it. The automaton's memory depends on the pattern. Normalizing exceptional combining sequences may use a private temporary: the RAM bound is not a disk quota.

This bound concerns plain text. Content search inside archives stays unavailable. None of these paths guarantees a global RSS cap or a snapshot against concurrent changes.

## Office content search

`Platform::office_search_text` produces whole text within its scope or an explicit error. On Windows, a dedicated mode of `oxyde-image-worker` receives only the read source handle and its extension. It runs in capability-less LPAC, with the existing supervisor and aggregate admission, and no local fallback if the worker is missing, failing or late. Its admission is separate from Office previews; cancel is checked during waiting and supervision.

Limits: encoded source 128 MiB, 10,000 entries, 1 MiB of cumulative names, 16 MiB per XML part and 64 MiB of cumulative XML, 8 MiB of response text, 512 MiB job and a 15 s timeout including admission waiting. The parent does not decompress the document and validates a bounded text response before using the streaming search engine. Linux uses the same extractor in a [confined worker](linux-previews.md#images-office-and-audio), without LPAC guarantees.

The Word body, slide parts and sheet cells are walked with no arbitrary limit to the first three slides or 64 columns. Inline cells and shared string references are supported; XML entities share their decoding with the Viewer. Search computes neither formulas nor number formats and ignores OpenDocument presentation notes, like the Viewer's main text.

A decompression or output limit, an unreadable document or a worker failure produces `ContentSkipped`: the banner says in all five languages that some content was not verified and gives the first path concerned. No Office truncation is presented as a successful full search.
