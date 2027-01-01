# Undo and Redo

Ctrl+Z undoes the last recorded operation; Ctrl+Y or Ctrl+Shift+Z redoes it. The top bar (hidden in the trash) and the list's context menu offer both, labelled with the operation (`components/history_actions.rs`).

[`HistoryManager`](../../../crates/oxyde-fs/src/models/history.rs) keeps [transactions](../../../crates/oxyde-fs/src/models/transaction.rs) in memory only: closing Oxyde forgets them. At most 100 entries; a new operation clears Redo.

## What is recorded

| Operation | Recorded by | Undo |
| --- | --- | --- |
| Copy | `systems/file_ops/execution.rs` (`oxyde-fs`) | Removes what the copy created, each file checked against its [proof](#proof-of-a-copy) and identity |
| Copy out of an archive into a folder | same | As a copy, then the entry goes with no Redo: its sources were a temporary view |
| Move | same | Moves items back, folders and links included, and makes again the [junctions](links.md#windows) that left with their folder |
| Move to the trash | same, and `history_delete.rs` on Windows | [Restores](trash.md#restoring) the items |
| Rename | `app/rename.rs`, `commands::io::record_captured_rename` | Restores the old name, checked against the identity captured on its handle |
| [Batch rename](batch-rename.md) | `app/batch_rename/publish.rs` | Restores every name in reverse order, one entry per batch |
| New folder | `app/new_item.rs` | Removes the folder while empty; its first naming belongs to the creation |
| [Pasted image](clipboard.md#pasting-an-image) | `app/new_item.rs` | Removes the file while unchanged; Redo writes it again |
| [Links and shortcuts](links.md#creating) | `app/new_link.rs` | Removes each one still unchanged, one entry per action; those that stay keep the entry |

Not recorded: permanent deletions, renames inside archives, renames and new folders on a phone, compression, extraction, permission and property changes.

### Reach of an entry

The engine picks `HistoryReach` from the archive contract's virtual path checks.

| Reach | Used for |
| --- | --- |
| `UndoAndRedo` | Ordinary reversible actions |
| `UndoOnly` | Copies from an archive or a phone into a real folder, transfers and deletions [done as administrator](administrator.md) |
| `Barrier` | Other transfers touching an archive (into it, inside it, a move out): Undo stops there, disabled with its reason (`UndoArchiveUnavailable`), rather than undoing an older action |
| `ClosedBarrier` | Transfers as administrator that put a [private folder](administrator.md#copies-and-moves) out of the user's sight: same stop (`UndoClosedUnavailable`) |
| `PortableBarrier` | Transfers to a [phone](../system/volumes.md#phones-and-cameras) and moves from it: same stop (`UndoPortableUnavailable`) |

The [archive implementation](../../../crates/oxyde-archive/src/systems/archive_operations/transfer.rs) forgets effects recorded at temporary view paths and keeps those written into real folders.

## Guarantees

The journal records what each operation did (items created, moved or copied, with identities and proofs of content), not its request.

- Undo and Redo act only on items that still match. A changed, replaced or missing item stops the action, which a card tells (`errors.rs`); nothing is overwritten. When files are left for the user to look at, a [notice](../interface/conventions.md#messages) lists them.
- A new folder, a pasted image, links or shortcuts all deleted or moved elsewhere by another program are already undone: the next Undo reaches the action before, and Redo does not make them again.
- They count as undone only where their volume answers (`systems/history_gone.rs`): on an unplugged drive or a disconnected share, Undo is refused and the entry stays. So it is on a share or a phone of GVfs that no longer has their folder either, as nothing tells that from a disconnection.
- A move that left a copy beside its source, whose removal was [skipped](operations.md#items-that-fail): Undo removes the copy, or moves it back when its source is gone since, as it holds the only content left. If the source holds something else since, Undo is refused and names the copy: it goes back once the user has put that source elsewhere. Redo copies it again and leaves the source.
- A copy that replaced files cannot be undone or redone: old contents are deliberately not kept. So it is with a move whose only effect is to have replaced files, their sources having stayed: Undo stops there, with its reason (`UndoOverwriteUnavailable`), rather than undoing an older action.
- Windows: an item trashed without a readable identity (volume without file identifiers) stays in the Recycle Bin on Undo, which names it (`UndoLeftInTrash`). Redo skips it. Undo is refused only when no item has an identity.
- Undoing a copy sets each output aside, through its held parent, before removing it. The outputs of one folder share one hidden `.oxyde-undo-<uuid>` folder, which keeps descriptor use low. FAT and exFAT give a renamed file another identity: Undo then follows the new one.
- One Undo or Redo runs at a time; further presses are ignored.
- A rename, a new folder, a link or shortcut, a copy, a move or a deletion that the user's rights refuse to undo is [offered as administrator](administrator.md), its proofs checked first. So is the Redo of the first three.
- A folder recreated by Undo or Redo takes back its source's attributes (`directory_attributes`).

### Proof of a copy

A copy read back has a BLAKE3 hash. One that shares its source's blocks (Btrfs, XFS) was never read: the journal keeps the state of both files instead (`models/content.rs`): identity, size, modification date and change time. It is used only where the kernel alone sets the change time (`ChangeProof::Kernel`), so a write shows even when a program puts the date back.

| | With a hash | With the state of both files |
| --- | --- | --- |
| Undo, copy untouched | Reads it once (Windows: three times) | Reads nothing |
| Undo, copy touched (permissions, name, date) | Reads it once (Windows: three times) | Compares it with its source, and keeps it if the source is gone or was touched too |
| Undo, content changed | Refused | Refused |
| Redo | Reads the source, refused if its content changed | Refused if the source was touched at all, permissions included |

On Linux, a copy read once by Undo is then followed by its state: setting it aside and removing it read nothing more. Windows gives no such state: both read it again.

When Undo moves a copy back because its source is gone, that file is the source from then on: the journal takes its new state, which Redo compares.

### Redo of a copy

It copies the files again as a panel operation (`systems/file_ops/history_redo.rs`): queued, with progress, pause and cancel. Cancelled, it removes what it made and the entry stays redoable. It records no new entry. Its files are flushed to their device together, as those of a [copy](operations.md#durability), then on Linux the folders it created, once they have their attributes.

Platform details: [copies](copies.md), [moves](moves.md), [links](links.md), [deletion](../../diagnostics/delete.md).
