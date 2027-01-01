# Continuing as administrator

In a folder the user's rights do not reach: New folder, New file, a [pasted image](clipboard.md#pasting-an-image), Rename and [links or shortcuts](links.md#creating), with their Undo and Redo, then [copies and moves](#copies-and-moves), those out of an archive included, and [deletions](#deletions), with their Undo, and [extractions](#extractions). Batch rename, transfers from a phone and changes of an archive do not ask: their actions stay [hidden there](../interface/file-views.md#read-only-locations), or are refused.

## Sequence

1. The action runs with the user's rights. Only a refusal about rights goes further (`errors::rights_refused`), and only if an administrator could do it (`Platform::administrator_reach`).
2. The proofs are checked and a taken name is told, before any question (`administered::renamable`, `replayable`).
3. Oxyde asks in the window of the action (`components/administrator_dialog.rs`, `app/administered.rs`), then the system asks in its own way (`Platform::administrator`).
4. The change is made, its result checked with the user's rights, and the history records it ([`administered.rs`](../../../crates/oxyde-fs/src/commands/administered.rs)).

- What the path of the folder goes through may lead elsewhere while the user answers: New folder, New file, a pasted image, Rename, links and their Redo then create or rename nothing (`Place`). The Undo of a move or a deletion and Restore do not check this: they follow the path as it is after the answer.
- Declined, nothing was done: a name being typed stays in its field. Clicking elsewhere then abandons it instead of asking again.
- The first name of an item just created uses the agreement of its creation (`NamingAgreement`): in the same window, within two minutes. Any other change asks again.
- One question shows at a time, each over its own window. A question about Undo or Redo holds the history until it is answered.
- An elevated side silent for a minute is given up, and a system prompt after five: the history is free again, and Oxyde says that the folder must be checked, as the change may have been made.
- In a batch on Linux, the prompt can come back with any item, once the system has forgotten the answer: its copy waits five minutes too, and a deletion has it asked before its file is checked. The mode and the date of a copy wait one minute: silence leaves them out.
- Into and out of the Recycle Bin, silence lasts up to an hour, or a minute once cancelled: Windows rewrites the rights of all a folder holds without a word. A process that ends is noticed at once.
- File choosers never ask: they belong to another application (`with_the_users_rights`). Nor does a rename inside an archive, whose file is written anew.

## Copies and moves

A transfer starts with the user's rights. The first item that needs an administrator raises the dialog of [items that fail](operations.md#items-that-fail), with Continue in place of Retry; Skip leaves it out as any other. Conflicts and the check of the free space come before, unchanged.

- One agreement per operation (`file_ops/agreement.rs`), whatever its items and workers, dropped when it ends. Declined, the same question comes back. Two operations ask each for theirs.
- Files go in batches of 64 or 16 MiB, on the operation's own thread before the workers start (`copy/administered.rs`). Oxyde holds each source, the elevated side writes, then Oxyde reads the copy back and [compares it](operations.md#comparison-with-the-source) with the user's rights (`administered/kept.rs`). A copy only its owner may read is read through the elevated side.
- What differs is removed. A replacement is written beside the old file and takes its name once verified: until then the old file stays. A name taken meanwhile is told, never numbered.
- A move removes a source, by whoever may, only once its copy is verified, and still in place after any wait. A folder that cannot be renamed whole moves item by item.
- Folders, links (Linux) and the removal of the sources use the same agreement. What the user just created takes what they put there without it.
- Reading is never done as administrator: a file that only root or the administrators can read fails as any unreadable one.
- An elevated side that ends midway (`AdministratorError::Lost`) leaves at most one incomplete file, known by its identity (`administered_partial.rs`). The next administrator of the same operation removes it, unless something wrote it since. If there is none, or if Oxyde ends, [the next starts name it](operations.md#interrupted-operations).
- An item it removed before it could say so counts as removed. So does one another program still holds, whose name stays until then on Windows (`Platform::awaits_removal`).
- Windows tells the name of each item it creates. Should it not (`AdministratorError::Unnamed`), Oxyde removes nothing and says where the item may be: under the name asked, it could be another program's.
- A share on Windows: the administrator may be unknown to its server, so each source first comes to a private temporary folder.

| | Windows | Linux |
| --- | --- | --- |
| Small files | About 5 ms each | About 7 ms each, half of it for dates and rights |
| Kept from the source | Dates, attributes and streams of files; nothing for folders | Dates and mode |
| Copies | Flushed by Windows when it sees fit: the user may not | Flushed with their volume |
| Private folders (no right for others) | Take the rights of the folder | Closed to the user too, as they belong to root |
| Links | Skip only | Created; those of a move are removed |

Undo ([`administered_undo.rs`](../../../crates/oxyde-fs/src/systems/administered_undo.rs)) asks first, and only when the user's rights are refused. It checks every item before the first change:

- A copy goes only if it still holds what was copied, and a moved item goes back only where nothing took its place. A copy whose source is gone is the only one left: it stays (`HistoryCopyIssue::OnlyCopy`). So does the one of a move, once its source no longer holds the same bytes.
- A moved file is copied back and verified before the one in the protected folder goes.
- Stopped midway, it keeps what is left to undo, and the next one first removes the incomplete file an elevated side left (`TransactionDetails::undo_left`). It cannot be cancelled and shows no progress.
- No Undo after a transfer that put a private folder there on Linux: the user can no longer check what is in it. The button says so (`HistoryReach::ClosedBarrier`).
- There is no Redo: the transfer is done again by hand (`HistoryReach::UndoOnly`). Files put back in a protected folder are new ones, which an older entry of the history no longer recognizes.

## Extractions

An archive extracted into a protected folder asks first, as nothing is written there with the user's rights (`copy/extracted.rs`), then goes in two steps ([`aside.rs`](../../../crates/oxyde-archive/src/systems/archive_operations/aside.rs)).

- Oxyde decodes it with the user's rights in a private folder of its own temporary files (`oxyde-extract-…`), under the [same limits](../content/archives.md) as elsewhere: the elevated side never reads an archive. Only the user looks into it, and it goes at the end, whatever happens: a crash leaves it to the next start ([`private_folder.rs`](../../../crates/oxyde-fs/src/systems/private_folder.rs)).
- What it holds is then copied as administrator, with the verification, the dates and the rights of [any other copy](#copies-and-moves), under a free name if its own is taken. An item that cannot be copied can be skipped, and is named at the end. A cancellation takes back all that was brought. A volume that fills up on the way is asked about, with Retry: what was decoded is kept.
- On Linux, the permissions the archive gives go to the copies alone (`extracted_modes`): in the private folder, a file closed to all would be closed to Oxyde too.
- The [free space](operations.md#free-space) is checked on both volumes, twice over when they are one. Progress counts each step.
- Links that the [rule](links.md#links-in-archives) accepts are created on Linux. On Windows, only those the user may create there are: the others are left out and told (`MemberLeft::Protected`), as Windows' file operation makes none. Hard links become separate files.
- There is no Undo, as for any extraction.

Items dragged, copied or cut out of an archive come from its [view](../content/archives.md#mutations), as ordinary copies with their Undo. The archive keeps them: a move there is a copy (`stays_in_archive`).

## Deletions

A deletion takes what the user's rights allow, then asks once, for all that they refused (`file_ops/delete/administered.rs`). Cancel keeps those items. They are asked about again only if the administrator is lost midway.

| | Trash | Permanent deletion |
| --- | --- | --- |
| Windows, administrator of the computer | Goes to the user's own Recycle Bin, folders whole | Permanent |
| Windows, answered by another account, or maybe | Permanent, said before the prompt | Permanent |
| Linux | Permanent, said from the first confirmation | Permanent |

- Another account's bin is out of the user's sight. `Platform::administrator_recycles` tells it without asking: the user's own token holds the full rights, and Windows neither keeps an account apart for them (`TypeOfAdminApprovalMode`) nor asks for a password (`ConsentPromptBehaviorAdmin` 1 or 3), where another account may be typed.
- A question about a permanent deletion is red, and the keyboard is on Cancel. The user having answered "Move to Trash" changes nothing to it.
- A selected folder that needs an administrator stays whole until the user agrees.
- Permanent: the list is made before the question, with the user's rights, each item known by its identity. What appears or is replaced meanwhile stays, with the folders holding it, and is reported. So does a folder the user cannot list. A file merely written since goes.
- Links and junctions go alone, nothing is followed. A mounted volume stays, and so does a folder that is not what it seems (a reparse point other than a link).
- Recycling checks the selected item only, by its identity, just before the effect. Windows then moves it whole or not at all: an item in use inside keeps it in place, and one that would be destroyed instead is refused.
- An item that left its place is looked for in the user's bin by its identity, even when the elevated side never answered. Not found there, it has no Undo and is told (`NOT_IN_USERS_BIN`).
- A folder of the user's that holds a protected one is refused by Windows as a whole. It is asked about whole too (`ProtectedChange::RemoveHolder`). A hidden file, `.oxyde-recycle-<uuid>`, keeps its parent from being emptied and made a link during the change (`Anchor`). On Linux such a folder goes to the trash with the user's own rights.
- Pause, cancel and the report of what stays are those of other deletions. A permanent one takes about 5 ms per file on Windows.

**System folders** are never asked about, for a deletion, a move nor a rename: roots of volumes, `C:\Windows` with its `System32`, `SysWOW64` and `WinSxS`, `C:\Program Files`, `/usr`, `/etc`, `/var/lib`, the `bin` and `lib` folders of `/usr`, `/home`, `C:\Users` and the user's own folder (`is_system_folder`). What they hold can be, selected for itself.

Actions are hidden by name alone; before a change, the resolved path is compared (`leads_to_system_folder`).

Undo puts recycled items back as administrator where the user may not, each only if the bin still holds that very item and nothing took its name. One already back, its answer lost, counts as restored. So does Restore in the [Trash](trash.md#restoring), which asks once for the selection. There is no Undo of a permanent deletion.

## The elevated side

It only creates, copies, renames, recycles, restores and removes (`Administrator`): Oxyde never runs as administrator and is given nothing read with those rights. See its [limits](../../security/status.md#changes-as-administrator).

| | Windows | Linux |
| --- | --- | --- |
| Means | `IFileOperation` created through the elevation moniker, held by one thread | GVfs `admin://`, through GIO |
| Question | UAC, over the window; for an administrator it names Oxyde, for another user « File operation, Microsoft Windows » | polkit's agent; the system remembers the answer for a few minutes |
| Not offered | Shares, read-only volumes, Oxyde already elevated, and a folder the user could make a link | The same, GVfs without `admin://`, removable media, and a folder with a parent the user can change |
| Declined | Silent | Said: GVfs answers the same for a prompt dismissed, a refusal and a session without an agent |
| New items | Owned by the administrators, with the folder's inherited rights | Owned by root |

- Windows numbers a name taken meanwhile: the change is taken back and the name reported as taken.
- On Linux, GVfs also answers the same for polkit and for root's own refusal: a harmless read comes before each change to tell them apart.
- A template, a pasted image or a shortcut written again is made in a temporary folder only the user reads, with the user's rights, then copied. Windows' elevated side reads it by its path: every file given to it goes through `HeldSource`, which keeps another from taking its place.

## Tests

- `administered/tests/replay.rs`, `file_ops/tests/failures/administered.rs` and its `deletion.rs`: a folder closed to the user, opened by a stand-in administrator (`tests/closed_folder.rs`).
- Windows: the same `IFileOperation`, not elevated. The real prompt needs Windows Sandbox or a virtual machine.
- Extractions: `failures/administered/extraction.rs`, and `support/archive_links/administered.rs` with the real workers.
- Linux: `gvfs_creates_renames_and_removes_as_root` is ignored; it needs a root folder in `OXYDE_ADMIN_TEST_FOLDER` and a polkit rule that agrees.
