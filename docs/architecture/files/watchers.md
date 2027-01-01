# Folder watching

For each watched folder (tabs, expanded folders, drive roots, live sizes, the folders of the [duplicates group consulted](../interface/search.md#results-tab)), Oxyde chooses between system events and `notify` polling. The change queue, list refresh and folder sizes are separate.

| Part | Code |
| --- | --- |
| Watched folders and refresh decisions | `drive_watchers.rs`, `drive_watchers/changes.rs`, `volumes.rs` |
| Visible children of a folder | [`sidebar.rs`](../../../crates/oxyde-fs/src/commands/sidebar.rs) in `oxyde-fs` |
| [Quick access watcher](../../../crates/oxyde-platform-api/src/systems/quick_access_watcher.rs) | shared through the platform API |

## Events or polling

`Volumes::polls(drive)` decides, on the drive that holds the folder (`drive_of`).

| Platform | Polls | Reason |
| --- | --- | --- |
| Windows | USB drives and unknown media | An event handle would block ejection |
| Linux | Network mounts (`drive_type == "remote"`), by the deepest mount of the path | inotify does not block unmounting and sees local FUSE changes (ntfs-3g), not those of other machines |

If inotify fails (`max_user_watches` reached), the `DirectoryWatcher` error triggers a reread.

## Events kept

Watchers ask `notify` for core events only (`EventKindMask::CORE`): creations, modifications, removals, renames.

Without that mask, opens and closes from Oxyde's own listings and size scans reach the queue. Installing a recursive watch on a large tree then overflows it (`max_queued_events`) and asks to remeasure everything. With the mask, an overflow is always a real loss.

## Watches made again

A watch does not survive the removal or the rename of its folder, and a drive operation releases them all (`drive_watchers/renewal.rs`). The folders are watched again, then listed again for what changed in between.

One absent at that moment is tried again every 2 s (`watch_refused`), and as soon as a listing finds it; any other refusal waits 60 s. Windows reports no rename of a watched folder itself.

## Refresh after an operation

`refresh_all_tabs` lists the shown tabs, and the hidden ones that no event watcher follows. A hidden tab whose folder is watched is marked stale, and listed once shown (`TabState::awaits_listing`). A hidden tab never listed is left alone: listing it could ask for a password.

## Subfolders of a changing folder

After a listing, a tab opens the listed subfolders to know which show an arrow and which refuse writes (`app/subfolder_checks.rs`). Opening them all can cost several times the listing, which a download or a build repeats twice a second.

| Listing | Subfolders asked |
| --- | --- |
| Navigation, F5, finished operation, setting, drive back | All, at once |
| Watcher | New ones, those an event named, those whose date, permissions or kind changed |
| Watcher, `SPACING` and `COST_FACTOR` times its duration, at most `MAX_SPACING`, after the last complete check | All |

- A last complete check follows the changes. Its timer exists only after a partial check.
- It is needed: FAT and some servers keep no date for a folder's children, and NTFS updates the date seen in the parent, and tells the watcher, only once something opens the subfolder.
- Events name the subfolders whose permissions change, which no date shows. Polling and overflows name nothing.
- One check runs at a time per tab. Leaving the folder stops it and drops its answers. Ejecting its drive puts it off, as a folder it opens would keep the drive.

## Folders of the tree

An unfolded folder of the sidebar is read once for all windows, one reading at a time, followed by one more for what changed meanwhile (`navigation/sidebar_nodes.rs`). A reading after a change opens only the subfolders it names, and all of them again once the last full reading is `ARROWS_KEPT` old.

## Drive gone for a moment

- A drive missing from the surveys is forgotten after two seconds (`drive_watchers/absences.rs`), so a tab survives a quick remount.
- Linux `notify` reports an unmount as removals and drops the watches: these events are ignored, and the surveys decide whether a tab leaves the drive.
- A drive seen again within the delay gets new watchers and its folders listed again (`renew_returned_drives`).
