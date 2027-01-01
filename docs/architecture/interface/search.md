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
| Quick search | Opens on a click or Ctrl+F, never on hover; recursive names, `*` and `?`, starts after 200 ms or Enter; no content, no archives |
| Advanced search | Criteria in its window, which closes once the search starts; results in the originating panel |
| Archive search | Names and metadata through a worker; unsupported criteria are flagged |
| Duplicates | Criteria in its window, results in a tab of the main window; name and size by default |

- Folders are read ahead by up to 8 threads on an internal SSD, by one elsewhere ([`walk.rs`](../../../crates/oxyde-search/src/commands/search/walk.rs)). Another disk mounted under the searched folder follows its own rule. Entries leave in the order of a single thread, so the result limit always keeps the same files.
- What is read ahead is bounded: the threads pause 8,192 entries past the walk, and a folder is read 4,096 entries at a time.
- Quick search is an advanced search with only a name.
- A search stops at 500,000 results (`RESULT_LIMIT`), about 240 MB. The navigation bar then says so and offers "Show all", which searches again without a limit. That holds for the same search in its tab, until another one starts there or it is submitted again.
- Each addition prepares the whole list again, so the pause between two grows with the time that takes, from 100 ms to 1 s.
- Results come in bounded batches; Stop keeps them, and the navigation bar says so. The view offers no new folder or paste; Open location reveals the file.
- Archives are indexed by [`index_archive_contents`](../../../crates/oxyde-archive/src/commands/archive.rs): the listing worker, or the I/O worker for split RAR. An unreadable archive emits `ArchiveSkipped`; cancel is not reported as one.

### Results

Quick, advanced and duplicate searches show their results the same way. [`app/results`](../../../crates/oxyde-ui/src/app/results.rs) holds what they share, and [`results_bar`](../../../crates/oxyde-ui/src/components/results_bar.rs) draws the strip above the list.

- The navigation bar tells what was searched and where in place of a path, then the criteria the title leaves out, and what the results lack (`navigation_bar.rs`, `search/summary.rs`). Progress takes the place of the criteria while the search runs. They give way first when room is short; the tooltip holds everything.
- It ends with Stop while the search runs, "Show all" once the limit cut it, "Modify" and "Close", which goes back to the folder searched. Under 720 px of pane, both are icons alone. Under 560 px, what the results lack is an icon too, and the title drops the "Search for" that the tab and the history never have.
- These controls stay under the pointer: a press on one does not fold the quick search field beside them (`render_quick_search_control`).
- "Modify" opens the Advanced Search window on the search shown, a quick one included. File choosers do not offer it.
- Asked again, an open window comes forward. One of another pane is replaced, as is one opened from another location with nothing typed or chosen since.
- The bar holds a title, not a path: a press only makes the pane active, Tab and F6 pass over it, and Ctrl+L, `/` and `~` type no path there (`has_path`).
- The strip filters what was found and never searches again, by a text and by folders. Sizes, types and dates are left to the column headers, and to "Filter by" in the context menu of the cards and the grid: the strip does not repeat them.
- The strip has no button to clear the filters. "N hidden" does, in the status bar for a search and at the end of the strip over the groups for duplicates (`filter_status::hidden_button`): text, folders and column filters. Its tooltip lists them.
- The text matches names and paths from the searched folder; `*` and `?` make it a pattern.
- Folders unfolds a tree of the folders holding results, each with its count. A folder unchecked is ignored with all it holds, and stays named in the strip.
- Paths start at the searched folder: in the Location column, on cards, and in the headings of groups by location (`ResultFolders`).
- Filtering runs off the UI thread with the other filters (`FileFilters`). Searching something else drops the filters.
- A finished quick or advanced search keeps the files it found with its tab ([`results/found.rs`](../../../crates/oxyde-ui/src/app/results/found.rs)). Back and Forward show them again at once, with their filters, selection and scroll position.
- A finished operation, F5 or a return reads those files again (`read_again`) and never searches. What is gone leaves the list, and an undo brings it back; an edited file stays without its criteria being checked again. New files show only in a new search.
- A folder with several results is listed once instead of asking for each of them, which on Windows opens every file (`LISTED_FROM`).
- An archive is listed again only when it was written since the search read it (`ArchiveSearched`).
- What Oxyde renames or moves stays among the results, under its new name or folder. One renamed or moved by another program leaves the list.
- These search again: Enter in the quick search, "Modify" then Search, a change of the hidden or system files settings, "Show all", and F5 on a search stopped or failed.
- A refresh asked while the search runs waits for its end, then reads its files again.
- A press among the files takes the keyboard from the filter field (`press_leaves_results_field`), so that Delete reaches the file selected.

## Duplicates

### Search

- Locations list the open tabs' folders of all windows, then added folders. A drive's root checks its drive. A warning shows once two drives are checked.
- Only the active pane's folder is checked, or the folders its search looked in, and comes first in the list. From the Trash, the network or an archive, nothing is.
- Asked again while open, the window checks the active pane's folder if it changed, and otherwise keeps what the user checked (`follow_tabs`).
- Comparing content requires equal size. Overlapping roots are deduplicated; `$Recycle.Bin` is excluded unless a root is inside.
- Hidden and system files are searched when the listings show them.
- System and application folders are skipped by default (`Platform::is_managed_folder`: Windows, program files, `AppData`, package stores), unless a root is inside one.
- Folders are read by as many threads as in the [other searches](#search), disk by disk, but in no order: groups are sorted at the end ([`listing.rs`](../../../crates/oxyde-search/src/commands/duplicates/listing.rs)). The locations of one disk are walked one after the other.
- Names, sizes and dates come from the folder listings, for which Windows opens no file.
- Contents are read several at once on a solid-state disk, elsewhere one at a time for each physical disk, by one thread in the order of the paths (`turns.rs`). A disk is identified once per volume walked, not per file.
- A comparison has its own threads: a disk that no longer answers holds up no other tab.
- Content is compared by full BLAKE3 hash. Files over 64 KiB are first filtered by their first, then last 4,096 bytes; smaller ones are read once.
- NTFS may list a late size or date, for a file written through another hard link or still open. So files about to be compared by content are first asked for their own (`ask_files`), and each joins those of its real size, even one listed alone.
- A copy listed alone with a late size is not asked, and is missed.
- When contents are compared, a file whose size or date changed since it was asked leaves its group, checked after reading and again when building the list: users delete on the strength of it.
- Without contents, the list shows the files as the walk saw them. Those of a group are read when it opens, and before a [deletion](#last-copy).
- A group needs two files. An unreadable file counts once.
- A file available online only (`is_cloud_placeholder`, Windows) is never read, as that would download it: comparing contents leaves it out, and the navigation bar tells how many had a possible copy. Without contents to compare, it is listed as any other.

### Results tab

[`duplicate_tab`](../../../crates/oxyde-ui/src/app/duplicate_tab.rs) owns the tab. Its location, `search://["duplicates",[roots],options]`, gives it history, tab moves and splits like any other.

- The criteria window lists the drives and the folders side by side, so that both show without scrolling.
- The criteria window closes once its search starts, after the main window came forward. A search reuses the Duplicates tab, whose "Modify" opens that window again on the tab's locations and options, beside the folders of the open tabs.
- The navigation bar and the strip are those of [every search](#results), without the cross: the tab holds nothing else. The progress shows in the list's place.
- The tab is not a folder's list: a table of groups on top, and under it the copies of the selected group, one group at a time, each under a strip that says what it lists ([`duplicate_groups`](../../../crates/oxyde-ui/src/components/duplicate_groups.rs)). Those copies are the ordinary file list, with its views, sort, selection, menus and operations.
- `Listing` (`groups.rs`) holds everything found; `Listing::shown` filters and sorts the groups off the UI thread, by criteria kept in `GroupsView`. A change while it runs only runs it again (`refresh_duplicate_groups`).
- The table has a Type column for its filter, which no other control offers. A group compared by contents alone may hold several types: it shows them all.
- A narrow pane drops no column of the table: it scrolls sideways, as the file list.
- Text, size, type and date keep a group by any one of its copies, and never hide copies of a group shown. The tab's column filters serve the groups (`FileFilters::of_list` leaves the copies unfiltered), and their panel counts everything found (`filterable_files`).
- With a folder ignored, a group stays only by a copy elsewhere. Each folder counts the groups that have a copy in it, whatever is ignored.
- When several folders were searched, paths start at the name of theirs (`Roots`).
- "Single file" marks a group whose names are all hard links to one file: deleting one frees nothing (`is_one_file`, read in the background after the table shows). The criteria's "Skip hard links", on by default, leaves those groups out of the results; a group that also holds a real copy stays whole. A group reduced to one file after the search, by a deletion, stays with its mark.
- `TabState::duplicates` keeps the files found while the tab is elsewhere. A finished operation, F5 or a return reads those files again (`still_duplicated`) and never searches.
- Only the group consulted is live (`consulted.rs`); the others are not, on purpose. The folders of its copies are watched (32 at most), and its files are read when it opens and when those folders change. Once one is gone or changed, everything found is read again.
- A copy taken by another program is named under the strip. A group left without copies leaves the table, and the reason takes the place of its copies until another group is selected. What Oxyde deleted, moved or renamed itself is not told: the next group follows.
- Files found without comparing contents can be compared group by group, from the strip over the copies (`comparison.rs`); different ones stay listed, in parts. A group whose comparison would download a file is not compared, and a message says so.
- The session leaves the tab out, so that no search starts by itself at launch. A pane holding nothing else reopens on home.

### Last copy

A deletion that would empty a group is refused. `last_copy.rs` checks every deletion started from the tab before its prompt: menu, keyboard, buttons and drops on the trash.

- It reads on disk which other copies remain (`last_copies`). Another path to a deleted file is none: a hard link, or the same share mounted at two places, told by the number, size and date. Nor is a file another operation is deleting or moving, or about to.
- The check is made again once the prompt is confirmed, and by the Retry of a failed deletion (`queue_deletion`): a copy may have gone during the wait.
- So may it while the deletion waits in the queue, paused or for the user, or while it works: the operation asks again before its first effect, after each of these waits, when another operation, an Undo or a Redo begins, and every 30 s (`check_again`, `EffectCheck`). A refusal then stops it where it is, and a card counts what was already deleted.
- Items being deleted are compared under the path the results give too, whatever drive letter or junction they are deleted through. An Undo or a Redo under way is waited for, by the operation itself. A copy renamed from Oxyde meanwhile still counts.
- A refusal lists the files concerned and deletes nothing. If the disk does not answer in 30 s, nothing is deleted either.
- There is no selection by group and no "keep the newest": choosing what to delete stays with the user.
