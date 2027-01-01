# File operations

[`FileOperationManager`](../../../crates/oxyde-fs/src/systems/file_ops.rs) schedules operations in the background, tracks progress, publishes results and records [history](undo.md).

- `services.rs` of the binary creates one manager after registering the archive service and passes it to `OxydeApp` (`oxyde_ui::services`). Views share it and its queue.
- `components/operations/` holds the compact notifications (`compact`), the window's list (`list`), the selected operation (`detail`) and its items (`items`).
- The list lives in memory for the session. No operation history is written or restored; old `operation_history.json` files are ignored.

## Presentation

- Each active operation has a compact notification; a click opens the single operations window on it. The toolbar button opens it on the current selection. It never opens by itself.
- Closing the window keeps operations; closing the last main window removes it.
- While operations run or are paused, the title bar button takes the accent and a count badge (`footer`). It is static: an animation would redraw the whole window every frame.
- Taskbar entries show the average progress, paused or indeterminate (`taskbar`, `Platform::set_taskbar_progress`; Windows only).

### Operations window

Master-detail, with a `tool_window::footer`.

- Left: running then finished operations. The list is resizable (width saved as `operations_list_width`, double click restores) and reads `list_summaries()`, which clones no sources.
- It opens on the operation asked for, else the newest running one.
- Right: kind, sources, state badge, volume, shared source folder and destination (a click opens them in the main window), then the items.
- Items are sortable and filterable. Metadata, sorting (`file_ops::compare_names`) and filtering run off the UI thread. A double click shows the item in the main window (`show_in_main_window`).
- Footer: Remove finished, pause or resume, Turbo, cancel, remove, Close.
- State badges also differ by lightness.

### Progress

`elements::progress_bar` serves the detail, the list and the notifications; the sweep during finalization is off with reduced motion.

- Copies and moves also show verified bytes, and past the last byte the stage of the least advanced worker (writing to the device, verifying the copy, verifying the source, removing the source). Workers report through `copy_stages`.
- A pause dims the bar and graph and shows "Paused" instead of speed and remaining time.
- While a transfer still looks for what it has to take, there is no total: the detail tells the items found so far (`OperationDetail::found`), the list and the notifications say it is calculating once that has lasted a second (`preparing`).
- The graph shows only during active operations with throughput measures. Final duration and average throughput exclude paused time (`active_duration`).
- For counters and hovers use `operation_counts()`, `list_active_progress()` and `operation_state()`; do not clone sources and results.

## Writing files

Copies, compressions and undone moves write each file under its final name, created exclusively (`systems::copy_output`), as Explorer, Nautilus and `cp` do. A replacement writes to `.<name>.oxyde-<6 hex>` beside the target and renames over it once verified.

- A file is complete only once read back and [compared with its source](#comparison-with-the-source), unless it shares its blocks; until then it is visible but partial.
- On failure or cancel it is emptied through its creation handle, then removed if still the same object. If removal is refused (create-only drop folder), the empty file stays and the notice names it.
- Folders are created directly and kept, like finished files; Undo removes them.
- A cancelled transfer removes those it left empty (`copy/emptied.rs`), each proved by its identity, and forgets them. Stay: a folder another program filled, those of a selected item already transferred whole, and for a move those whose source is gone.
- It spends 10 s at most on them: a slow share keeps the rest. Folders created on a phone or in an archive, or by a transfer that failed, are left alone.

### Comparison with the source

A copy read back alone only proves that the device keeps the bytes it was given. The source is read back too (`systems::source_reading`), for copies as for moves.

- Below 8 MiB, both are read together and compared byte by byte. Above, each has its own reader and the BLAKE3 hashes are compared.
- On a difference, both are read again. If the source changed meanwhile, or a program can still write to it, the copy is one of its states and is kept, as with any file manager. Otherwise the copy is removed and the item fails (`COPY_DIFFERS_FROM_SOURCE`).
- A move removes its source only on that proof, and only if the source has not changed since. Linux checks its size and dates; Windows denies writers from before the copy.
- Not compared: a copy from a network share, which would download it twice and ends on « Copy read back » instead of « Data verified », and one that [shares its source's blocks](copies.md), whose copy is not read either. A move from a share still reads its source back.

These reads may come from the system cache: they catch errors of the copy and of memory, not of a disk that later returns other bytes.

### Verification performance

- Past 8 MiB, a helper thread reads ahead while the worker hashes (`systems::copy_hash`).
- The source is read behind the native copy, on the pages it just brought into memory.
- Windows re-reads through the handle `CopyFileEx` created (`Platform::copy_writer_verifies`): reopening waits for the antivirus scan. Archive moves and volumes identified by path (WebDAV) reopen.
- The output's re-read follows the copy only if it runs above 1.5 GiB/s over its first 32 MiB (system cache); otherwise it starts after the main stream, to avoid contention on write-through devices.
- A main stream of 64 MiB or more is flushed in 32 MiB windows (`windows_copy_flush`), so progress follows the device. The final flush stays complete.

### Durability

An operation ends, and a move removes its sources, only once their copies are on the device (`systems::copy_durability`).

- Linux flushes each destination volume once: see [Linux copies](copies.md#durability).
- On local NTFS and ReFS volumes, Windows writes each file and its metadata to the device (`NtFlushBuffersFileEx`), then flushes the device's own cache once for all, through the last file written. That flush starts at most 250 ms after the first file that waits for it, pauses included.
- FAT, exFAT and network volumes flush each file completely: they have no log to replay after a power cut, or answer for their own device.
- A replacement is flushed before it takes the name of the file it replaces. A move flushes that new name too (`MoveBatch::owe_name`) before it removes the source or writes the source's archive again, with its batch where the others are flushed together, by itself elsewhere.
- Windows flushes only through a handle that may write; for a file reopened without that right, it flushes the folder (`Platform::sync_name`). In a folder that only an administrator may write, the new name is not flushed on Windows.

## Interrupted operations

A crash, kill or power loss leaves partial files. `systems::staging_journal` notes each file at creation, with its identity and creation date, in `interrupted/` beside `config.json`.

- The date is taken again once verified, as a native copy applies the source's date. A move removes its source only after that.
- The owner keeps the note locked and empties it once the file is kept or cleaned. A thread reuses up to four emptied notes. A thread that wrote files together keeps all their notes until the disk has them empty.
- The note of a moved file is emptied on the disk itself before its source is removed from a phone, an archive or another volume, once per batch of a move (`settle_spares`): a power cut would otherwise cost the only copy.
- At start, a lockable note belongs to a dead process. If the file is still the one created, it is removed and a notification names the folders; otherwise it is left and logged. Empty notes are removed silently.
- A partial file in a folder closed to the user can only be named (`Recovered::closed`): each start does so until it is gone or written, for 90 days at most. Once named it is never removed, even if the folder opens: the user may have completed it. On Windows the system removes it itself when Oxyde ends.
- The private folder an [extraction as administrator](administrator.md#extractions) is decoded in has a note too: it goes whole, without a word.
- Staging folders of earlier versions (`.oxyde-copy-`…) are recovered the same way. Only the application and its workers write notes. Nothing is resumed.

Limits:

- A death between creation and note leaves an unnoted empty file.
- A death after verification but before the note is emptied removes a complete copy at the next start: it was never recorded.
- File systems without creation dates (ntfs-3g) keep partial files: an identifier alone can be reused.

## Closing during an operation

Closing Oxyde while an operation or batch rename is running or paused opens the `QuitConfirmation` dialog (`app/quit.rs`, `components/quit_confirmation.rs`).

- Keeping Oxyde open is focused first; Escape and the dialog's close do the same.
- Cancel-and-quit cancels everything, waits up to 15 s for cleanup, then closes. The dialog says it is waiting after 800 ms.
- Installing an update is refused while operations are active.

## Items that fail

A copy or a move goes on without an item that fails, as in Explorer and Nautilus: the operation waits while a dialog asks to retry, skip, skip all the next ones, or cancel.

- One mechanism serves planning, folders, links, renames, copy workers and the removal of the sources: `file_ops/failures.rs` decides, `file_ops/questions.rs` holds the question. The interface polls `failed_item` and answers with `answer_failure` (`app/failed_items.rs`, `components/failed_item_dialog.rs`).
- One question shows at a time, all operations included. The other workers of a Turbo copy go on meanwhile. The duration leaves the wait out, and the operation shows "Waiting for an answer".
- That state brings its question back in front ([prompts](../interface/windows.md#modal-prompts)): its card in the main window, and in the operations window its label and the "Answer" button. It then goes before the questions of the other operations, which stay in the queue. An answer names its operation and its question, so that a late click never answers another one (`answer_failed_item`).
- Asked only when the interface queued the transfer (`FileOperation::asking_about_failures`), its retries included. Nobody answers a Redo, a history check or a benchmark: a failure stops them.
- [Archives](../content/archives.md#items-that-fail) and the Windows interface to [phones](#per-item-results) ask the same questions, without offering an administrator (`Asked`).
- Never asked, the operation stops at once: a read-only target, a volume, share or device gone (`Platform::volume_answers`), a target folder that denies writes, a volume without file identities.
- Where an administrator could do it, the dialog offers [Continue](administrator.md#copies-and-moves) instead of Retry, and the target folder that denies writes is asked about too. A [deletion](administrator.md#deletions) asks there once, at its end, and for nothing else.
- Asked without Retry, which could not succeed: a special file, a kind of [link](links.md) that cannot be made again, a link going to a volume that holds none. Alone, such an item is refused at once.
- A file over 4 GiB on FAT is answered as a full disk by the system: `Platform::largest_file` tells it apart, and only that file is asked about. A name the target refuses and that no [replacement](names.md#names-windows-refuses) saves is an invalid argument for Linux: `failures.rs::refused_name` words it.
- A folder that cannot be listed or created counts as one item, with what it holds. A selected item alone is retried or cancelled, not skipped.
- Retry selects the item again through its held parent: a program may have saved it meanwhile by replacing the file, as Office does. A folder left out takes with it what was already left out below: Retry then takes it whole.
- A move between volumes checks that a source can be removed before copying it (`CopiedSource::stays`). If the removal is refused later, skipping keeps the verified copy and the source.
- The server of a WSL distribution refuses without telling: the name is read again after each removal of a file or folder, by Undo too, once its handles are closed (`Platform::confirm_removal`). Only an answer that shows the item gone or replaced counts as a removal.
- Retry is not offered for a source written or replaced since its copy (`MOVED_SOURCE_CHANGED`): it would be refused each time.
- A worker finishes its batch of [flushed copies](#durability) before it asks: only the item in question waits, on both sides. A source is removed only if its copy still has its name at the destination (`Platform::leads_to`), checked after any pause; otherwise the source stays and is listed as left out.
- On Windows, the handle kept on the copy fixes its name, except on a server: a program inside a WSL distribution can delete it. One replaced there goes unnoticed, as WSL finds what a handle holds by its name.
- What was skipped leaves no partial file; in a move, its source and the folders holding it stay. Undo and Redo cover what was done.

## Free space

Once planned and before its first effect, a transfer is compared with the free space of its volumes (`file_ops/space.rs`). When it cannot fit, the dialog of [items that fail](#items-that-fail) names the volume and tells what is needed, available and missing, with Retry, once some room is made, Continue anyway, as in Nautilus, and Cancel.

**A copy that would fit is not questioned.** What is uncertain counts for nothing, and the volume that fills up on the way asks the same question, without a partial file nor Continue anyway; Retry goes on from there.

One exception to the rule above: a server that compresses (ZFS or Btrfs on a NAS) tells its free space, not that it compresses. Continue anyway settles it: the operation no longer compares anything (`Questions::insists`).

- Each volume counts apart, those mounted below the target included. The check runs when the operation starts, and again at each Retry.
- What the other copies and moves under way still have to write there is deducted, and shown (`file_ops/promises.rs`). Only what is sure counts: files of 1 MiB or more not begun yet, on a volume that tells its free space. What an extraction, a compression or a phone still takes is not known to the others, nor what an operation planned at the same moment will.
- Free means for this user, quotas included (`Volumes::space`: `f_bavail`, `FileFsFullSizeInformation`).
- A file under 4 KiB decides nothing, as NTFS may hold it in its file table, but is part of the amount shown. A hole counts for nothing where it stays a hole (Linux); `CopyFileEx` writes it in full.
- A replaced file gives its room back once the new one is written: both must fit for a moment. Items skipped or left out are not counted, nor are links.
- On one volume, a move needs nothing, nor does a copy where files can share their blocks: Btrfs, XFS, ReFS, and the copies a server makes by itself.
- Not checked: a volume or folder that compresses (such as Btrfs with `compress`, the default of Fedora, or a marked NTFS folder, through ntfs-3g too), ZFS, bcachefs, overlays, FUSE other than sshfs, GVfs and NTFS or exFAT.
- Not checked either: a server without file identities (WebDAV), one that tells 0 or contradicts itself, one silent for 5 s (`patiently`, off the operation's thread), a list that takes over 20 s to count.
- Archives: extraction of ZIP, 7z and plain TAR, creation of a plain TAR, and transfers out of an archive. What a new archive of another format takes is unknown.
- A compressed TAR and a RAR are listed while they are written. Their sizes come from the [kept index](../content/archives.md#kept-indexes) when the user has just browsed them (`archive_index::sizes`). Otherwise the question comes once the volume is full, and Retry goes on with the member under way: those before it stay.
- A transfer into an archive stops once the volume is full.
- Phones and cameras through the Windows interface: checked both ways, without Continue anyway towards the device, which may only tell that it is full at the end of a long file.
- A Redo of a copy is checked as a copy. Undo and Redo of a move between volumes are checked before their first effect (`history_room.rs`), and refused with a card, as they have no operation to ask from: once some room is made, the entry is still there.
- Only the interface's operations ask. The others stop with the same report (`NotEnoughSpace`).

## Read-only files on Windows

As in Explorer, the attribute protects from changes, not from the user's own decisions: a permanent deletion, a move to another volume and a replacement agreed to take read-only files without a further question. A Git repository holds hundreds.

- Hard links share their attributes. `windows_file_moves::remove` therefore asks Windows to ignore the attribute (`FILE_DISPOSITION_FLAG_IGNORE_READONLY_ATTRIBUTE`), so that the other names keep it.
- Where the file system does not know that request to ignore it, as FAT, exFAT and some servers, the read-only attribute is cleared on the held file just before its removal, and put back if it is refused or on the names left. Replacements do the same.
- An archive marked read-only is the exception: nothing is added to it nor taken from it, as in Explorer and File Roller (`check_writable`, on Linux too). A rebuilt archive would be another file, without the mark.
- Copies keep the attribute, for Undo and Redo too. A copied folder keeps read-only, hidden, system, archive and not indexed (`restore_directory_attributes`), not its dates, as in Explorer.

On Linux, only the rights of the folder count, as for `rm -f` and Nautilus.

## Per-item results

| State | Meaning |
| --- | --- |
| Processed | Confirmed kept result |
| Not processed / skipped | No processing, or a decision to skip |
| Failed | Refused by the system (in use, access denied) while the others went on |
| Interrupted | Started, no confirmed kept effect |
| Partially processed | Confirmed published file or created folder |
| Unknown | Insufficient proof, old result or uncovered virtual path |

- Real receipts take priority over progress, and a final error removes none. Transfers track descendants and removal of the moved root; deletions track actual confirmation.
- A transfer from a phone or a camera goes on without a file the device does not give (`file_ops/left_out.rs`), as an iPhone that fails to convert a video. It then ends in error with `FilesNotGiven`: counts, first cause and up to 200 names, listed by the notice. A move leaves these files on the device. A file the destination refuses is asked about instead.
- It stops when the device is gone. GVfs shows the folder of an unplugged phone a moment longer, where each file fails at once: the transfer looks for its file under `/dev/bus/usb` (`Platform::device_node`), then for its folder (`device_root`).
- Any other failure of such a file is [asked about](#items-that-fail).
- Through the Windows portable device interface, an item that fails is asked about too, both ways and inside the device (`portable/asking.rs`), once the device has answered: gone, it stops the transfer. A move that cannot remove its source asks about the removal alone, after checking that the copy is still there.
- The copy is checked after a pause too: one on the computer stays held until its source goes, one on the device, where nothing can be held, is read again. A folder left out keeps its source, even empty; another of its name is still tried.
- What the user skipped ends the transfer in the same way, with `skipped` set: the operation is "Incomplete" rather than failed, and the notice lists the items.
- The notice's Retry takes the missing files only, each into the folder that lacks it (`file_ops/retry.rs`), with the conflict decisions of the transfer. After an unplugging, these are all the files not received. A file that came there meanwhile is kept, without a question; the one retried goes beside it if both were to be kept. A retry that fails is offered again for what is still missing.
- A retry finds the photos of an iPhone whose setting changed since: `IMG_1.JPG` is then `IMG_1.HEIC`. On Linux it mounts a phone plugged in again (`Platform::reach_device`). A retried move removes the folders it empties.
- Closing the notice gives up the retry: the list is kept nowhere else. Until then, files dropped by another program stay in their staging folder.
- A permanent deletion goes on after a refused item, also inside a folder, which stays with the folders holding that item and nothing else (`file_ops/delete/undeleted.rs`). It ends only when the volume or the phone is gone (`unfinished`: the notice then does not say that the rest was deleted). It asks nothing: the rest would go anyway.
- A move to the trash goes on after a refused selected item; a folder goes whole or stays whole.
- `DeleteBatchFailure` then lists counts, first cause and up to 200 names, with Retry on the selected items still on disk (`app/dialog_windows/fixed/notice.rs`).

## Turbo

The preference sets the initial mode of the six operation types; the button changes one operation. The preference also drives folder size calculations, running ones included. Turbo does not affect navigation, search or previews, and is never slower than normal mode.

### Priorities

Normal mode is discreet through low concurrency only. CPU priority stays normal: Windows background mode, or any lower priority, can stall a thread for a long time on a busy machine; low Windows I/O priority did too.

- All priorities go through `apply_thread_priority` / `follow_turbo_priority` (`crates/oxyde-platform-api/src/platform/thread_priority.rs`). Reused threads are restored (`RestoreNormalPriority`).
- Linux changes only the I/O priority (`linux_io_priority`): lowest best-effort without Turbo, highest for `High`. `none` and `mq-deadline` ignore it. CPU priority is never lowered, as raising it needs a privilege.

### Concurrency

| Operation | Turbo priority | Turbo concurrency | When applied |
| --- | --- | --- | --- |
| Copy, cross-volume move | Normal | Up to 4 files, see below | Priority: during copy. Concurrency: at file boundaries |
| Same-volume rename, [whole folders](moves.md) included | Normal | None | At start |
| Permanent deletion | High | Up to 4 selected items, or 4 first-level subfolders of a single folder; [one worker on Linux Btrfs](access.md#turbo-and-parallelism) | Priority: during traversal. Workers: at each item's start |
| Trash | Normal | None | Before each batch and at Shell checkpoints |
| Compression | Normal | [Format limits](../content/archive-performance.md#compression-and-turbo-on-windows) | At file or block boundaries; TAR.ZST and TAR.XZ at stream start |
| Extraction | Normal | [ZIP decoding](../content/archive-performance.md#parallel-zip-extraction); on Windows, waiting for the devices of several files | At file boundaries |
| Folder sizes | Normal | 2 traversals; on SSD, up to 2 workers each without Turbo and 8 with it; elsewhere 1 | Priority: during traversal. Workers: at start |

Copy workers (`copy/concurrency.rs`) are one per logical processor, between 2 and 4:

| Least fit storage of sources and destination | Parallel when |
| --- | --- |
| SSD | 2 files or more |
| Network share | 8 files or more, averaging under 32 MiB |
| Rotating, USB or unknown (including GVfs shares) | 8 files or more, averaging under 1 MiB |

Storage type comes from `Platform::is_ssd`, queried once per volume.

### Limits

- The Shell trashes sequentially, TAR has nothing to compress, a rename transfers nothing and a ZIP member is one DEFLATE stream.
- Turbo folder deletion parallelizes first-level subfolders only; files directly in the folder are deleted one by one, so a flat folder gains nothing. `Platform::remove_operation_tree` checkpoints apply pause, cancel and priority in every worker.
- Multithreaded 7z decoding (lzma-rust2) stays disabled: it buffers segments without bound.

## Conflicts and integrity

- Shared contracts and held-parent checks live in `oxyde-platform-api`; native libraries own identities, open resources, primitives and watchers. Callers keep guards through the final effect.
- [`commands/io.rs`](../../../crates/oxyde-fs/src/commands/io.rs) handles native entries; the [combined namespace](../../../crates/oxyde-archive/src/commands/io.rs) routes listing and renaming to native or archive paths.
- Archive paths reach the engine through the [archive contract](../content/archives.md#paths-and-responsibilities), which reports progress and outcomes in the same operation.
- All places are taken before the first effect (`copy/destinations.rs`). Permission to replace never allows overwriting another source of the batch. A move onto itself is skipped; a copy onto itself takes a [free name](names.md#free-names).
- Several items of one name in a copy or a move, selected in different folders or met in merged ones, all arrive: folders merge, and any later item takes the next free name. Nothing is asked and nothing is lost.
- The conflict dialog keeps one decision per path: Skip, Keep both or Replace. Skip all, Keep all and Replace all answer for the conflicts not decided yet, by themselves or with a folder. Nothing starts before full validation; Esc cancels.
- In the advanced list, what a folder holds follows the nearest folder decided, explicit exceptions first. At the first individual choice, the other items get the opposite one: Skip after Replace or Keep both, Replace after Skip. Not what the chosen folder holds, which takes its choice, nor the folders holding the chosen item, which merge.
- Replacing a folder merges into it. A file never replaces a folder nor a link, and a folder never merges into a linked one: Replace is dimmed there, and Replace all, or a Replace inherited from a folder, keeps both.
- A skipped folder stays with what the other one lacks. What was decided apart in it still goes.
- `file_ops/decisions.rs` applies the decisions. A file is replaced only for a decision of its own: one that came in a merged folder since the question refuses the transfer before any effect (`DESTINATION_CHANGED`), and a retry, which asks nothing, keeps it.
- Copy and cut from the trash keep physical paths as identity. Direct restore never overwrites or creates a missing parent, and one failure does not stop the others.
- Shell deletion keeps its path race limits ([security R2](../../security/status.md)).

### Keep both

The item that arrives takes a [free name](names.md#free-names); the one already there is not touched.

- A folder arrives whole under its new name, merged with nothing: what it holds meets no conflict any more. The dialog shows its content as decided with it and leaves it out of the counts (`conflict_dialog/rules.rs`).
- A move on the same volume stays a rename.
- `file_ops/copy/places.rs` decides where each item goes, `systems/given_names.rs` keeps the names given. When another program takes one before the item is created, the item takes the next (`another_name`); on a phone, the names are only chosen beforehand.
- Undo, Redo, history and the selection of the created items use the names taken in the end (`item_goes_to`).
- Extraction asks nothing: it always creates items of its own, numbered from `(1)`.

Engine tests against the real platform: `crates/oxyde-fs/src/tests/`. Measuring: [copy](../../diagnostics/copy.md), [deletion](../../diagnostics/delete.md).
