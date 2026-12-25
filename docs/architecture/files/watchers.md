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

## Drive gone for a moment

- A drive missing from the surveys is forgotten after two seconds (`drive_watchers/absences.rs`), so a tab survives a quick remount.
- Linux `notify` reports an unmount as removals and drops the watches: these events are ignored, and the surveys decide whether a tab leaves the drive.
- A drive seen again within the delay gets new watchers and its folders listed again (`renew_returned_drives`).
