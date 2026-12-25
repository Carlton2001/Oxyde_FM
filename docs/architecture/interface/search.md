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
| Duplicates | Criteria in its window, results in a tab of the main window; name and size by default |

- Results come in bounded batches; Stop keeps them. The view offers no new folder or paste; Open location reveals the file.
- Archives are indexed by [`index_archive_contents`](../../../crates/oxyde-archive/src/commands/archive.rs): the listing worker, or the I/O worker for split RAR. An unreadable archive emits `ArchiveSkipped`; cancel is not reported as one.

## Duplicates

### Search

- Locations list the open tabs' folders of all windows, then added folders. A drive's root checks its drive. A warning shows once two drives are checked.
- Comparing content requires equal size. Overlapping roots are deduplicated; `$Recycle.Bin` is excluded unless a root is inside.
- Hidden and system files are searched when the listings show them.
- System and application folders are skipped by default (`Platform::is_managed_folder`: Windows, program files, `AppData`, package stores), unless a root is inside one.
- Content is compared by full BLAKE3 hash. Files over 4,096 bytes are first filtered by their first, then last 4,096 bytes.
- A file whose size or date changed since the scan leaves its group, checked after reading and again when building the list: users delete on the strength of it.
- A group needs two files. An unreadable file counts once.

### Results tab

[`duplicate_tab`](../../../crates/oxyde-ui/src/app/duplicate_tab.rs) owns the tab. Its location, `search://["duplicates",[roots],options]`, gives it history, tab moves and splits like any other.

- The criteria window lists the drives and the folders side by side, so that both show without scrolling.
- The criteria window closes once its search starts, after the main window came forward. A search reuses the Duplicates tab, whose "Modify" opens that window again on the tab's locations and options, beside the folders of the open tabs.
- The navigation bar says where the search ran in place of a path, the files it could not read, Stop while it runs and "Modify" (`navigation_bar.rs`). The progress shows in the list's place.
- The tab is not a folder's list: a table of groups on top, and under it the copies of the selected group, one group at a time, each under a strip that says what it lists ([`duplicate_groups`](../../../crates/oxyde-ui/src/components/duplicate_groups.rs)). Those copies are the ordinary file list, with its views, sort, selection, menus and operations.
- `Listing` (`groups.rs`) holds everything found; `Listing::shown` filters and sorts the groups off the UI thread, by criteria kept in `GroupsView`. A change while it runs only runs it again (`refresh_duplicate_groups`).
- Text, size, type and date keep a group by any one of its copies, and never hide copies of a group shown. The text matches names and paths from the searched folder; `*` and `?` make it a pattern. The tab's column filters serve the groups (`FileFilters::of_list` leaves the copies unfiltered), and their panel counts everything found (`filterable_files`).
- A folder unchecked in Folders is ignored with all it holds: a group stays only by a copy elsewhere. Each folder counts the groups that have a copy in it, whatever is ignored.
- Paths start at the searched folder, or at its name when several were searched (`Roots`).
- "Single file" marks a group whose names are all hard links to one file: deleting one frees nothing (`is_one_file`, read in the background after the table shows).
- `TabState::duplicates` keeps the files found while the tab is elsewhere. A finished operation, F5 or a return reads those files again (`still_duplicated`) and never searches.
- Only the group consulted is live (`consulted.rs`); the others are not, on purpose. The folders of its copies are watched (32 at most), and its files are read when it opens and when those folders change. Once one is gone or changed, everything found is read again.
- A copy taken by another program is named under the strip. A group left without copies leaves the table, and the reason takes the place of its copies until another group is selected. What Oxyde deleted, moved or renamed itself is not told: the next group follows.
- Files found without comparing contents can be compared group by group, from the strip over the copies (`comparison.rs`); different ones stay listed, in parts.
- The session leaves the tab out, so that no search starts by itself at launch. A pane holding nothing else reopens on home.

### Last copy

Deleting never empties a group. `last_copy.rs` checks every deletion started from the tab before its prompt: menu, keyboard, buttons and drops on the trash.

- It reads on disk which other copies remain (`last_copies`). A file another operation is deleting or moving does not count.
- A refusal lists the files concerned and deletes nothing. If the disk does not answer in 30 s, nothing is deleted either.
- There is no selection by group and no "keep the newest": choosing what to delete stays with the user.
