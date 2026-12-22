# Folder watching

For each watched folder (tabs, expanded folders, drive roots, live sizes), the choice between system events and `notify` polling. The change queue, list refresh and folder sizes are separate.

The sidebar queries in [`oxyde-fs`](../../crates/oxyde-fs/src/commands/sidebar.rs) read the visible children of a folder. The interface still decides which folders to watch and when to refresh. The [quick access watcher](../../crates/oxyde-platform-api/src/systems/quick_access_watcher.rs) is shared through the platform API.

## Why it differs by platform

On Windows, polling USB sticks avoids holding handles that block ejection. On Linux, inotify holds nothing open and does not prevent unmounting; it also sees changes made locally on a FUSE mount (ntfs-3g). It does not see those from another machine on a network share.

## Interface

`Volumes` has a default method carrying the rule:

```rust
/// Whether `path` is watched by polling rather than system events.
fn polls(&self, path: &str, drives: &[DriveInfo]) -> bool;
```

- **Windows**: the default, USB drive or unknown media type.
- **Linux**: the deepest mount containing the path decides. Polling for network mounts (`drive_type == "remote"`: NFS, CIFS, sshfs…), events everywhere else, USB sticks and NTFS included.

If inotify fails (`max_user_watches` reached on a very large tree), the error `DirectoryWatcher` already handles triggers a reread.

**Changes only.** Watchers ask `notify` for its core events (`EventKindMask::CORE`): creations, modifications, removals, renames. Inotify then filters in the kernel the opens and closes that reading a folder produces, Oxyde's own listings and size scans included. Installing a recursive watch reads each subfolder: with those events, about 48,000 for 24,000 folders, the kernel queue (`max_queued_events`, 16,384) overflowed and asked to remeasure everything. Now it reports nothing, and an overflow is always a real loss.

**Drive gone for a moment.** A drive missing from the surveys is forgotten only after two seconds (`drive_watchers/absences.rs`), so a tab survives a quick unmount and mount. On Linux `notify` reports an unmount as the removal of each watched folder on it and drops their watches: Oxyde ignores these events, as the surveys decide whether a tab leaves the drive. A drive seen again within the grace has its watchers released and recreated, and its watched folders listed again (`renew_returned_drives`).

Code: `drive_watchers.rs`, `drive_watchers/changes.rs`, `volumes.rs`.

## Pitfall

Moving from polling to events also changes event volume. Without the core mask, large trees overflow the kernel queue right at installation.
