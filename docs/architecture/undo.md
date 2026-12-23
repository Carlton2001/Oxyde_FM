# Undo and Redo

Ctrl + Z undoes the last recorded operation, Ctrl + Y or Ctrl + Shift + Z redoes it; the top bar and the list's context menu offer both, labelled with the operation (`components/history_actions.rs`). The top bar hides them in the trash.

## What is recorded

In `oxyde-fs`, [`HistoryManager`](../../crates/oxyde-fs/src/models/history.rs) keeps a stack of [transactions](../../crates/oxyde-fs/src/models/transaction.rs) for the session only: nothing is written to disk, and closing Oxyde forgets it. At most 100 entries; a new operation clears Redo.

| Operation | Recorded by | Undo |
| --- | --- | --- |
| Copy | `crates/oxyde-fs/src/systems/file_ops/execution.rs` | Removes what the copy created, each file checked against its hash and identity |
| Copy out of an archive into a folder | same | As a copy; the entry then goes, with no Redo: its sources were a temporary view of the archive |
| Move | same | Moves items back, folders and links included |
| Move to the trash | same, and `history_delete.rs` on Windows | Restores the items ([trash](trash.md#restoring)) |
| Rename | `app/rename.rs`, `commands::io::record_captured_rename` | Gives the item its old name back, checked against the identity captured on its handle |
| [Batch rename](batch-rename.md) | `app/batch_rename/publish.rs` | Puts every name back in reverse order, each entry checked against its identity; one entry for the whole batch |
| New folder | `app/rename.rs` | Removes the folder while it is still empty; naming it right after creation belongs to the creation, not a separate rename |

Not recorded: permanent deletions, renames inside archives, compression and extraction commands, permission and property changes.

Other transfers touching an archive (into it, inside it, a move out of it) are not reversed, but they leave an entry that stops Undo there (`HistoryReach::Barrier`): the button stays disabled with its reason (`UndoArchiveUnavailable`) instead of undoing an older action. Ordinary reversible actions use `UndoAndRedo`. Copies from an archive into a real folder use `UndoOnly`. The engine decides this reach from the archive contract's virtual source and destination checks. The [archive implementation](../../crates/oxyde-archive/src/systems/archive_operations/transfer.rs) forgets the effects recorded at temporary view paths and keeps those written into a real folder, for Undo.

## Guarantees

The journal records what each operation actually did (files and folders created, moved or copied, with their identities and hashes) rather than its request. Undo and Redo act only on items that still match: an item changed, replaced or gone since stops the action with a notice (`errors.rs`, `UndoMoveChanged`, `UndoNewFolderNotEmpty`…), and nothing is overwritten.

- A copy that replaced existing files cannot be undone: the old contents are deliberately not kept. Its Redo is refused too, as it would need a new conflict resolution.
- On Windows, an item whose identity could not be read when it was moved to the Recycle Bin (a volume without file identifiers) stays there on Undo, which restores the others and names it in a notice (`UndoLeftInTrash`); Redo skips it. Undo is refused only when no item of the operation has an identity.
- Undoing a copy sets each output aside, through its held parent, before removing it. The outputs of one folder wait in a single hidden `.oxyde-undo-<uuid>` folder there (`output`, `output-1`…), rather than one folder each: undoing a copy of 50,000 files held about 100,000 descriptors on Linux, 104 now.
- One Undo or Redo runs at a time; a press while one runs is ignored.
- The Redo of a copy copies its files again as an operation of the panel (`crates/oxyde-fs/src/systems/file_ops/history_redo.rs`): queued with the others, it shows its progress and can be paused or cancelled. Cancelled, it removes what it had copied and the folders it had made, and the entry stays to redo. It records no entry of its own: the Redo moves its entry back to Undo.
- A folder recreated by Undo or Redo takes back the attributes its source had (`directory_attributes`, Linux only).

Platform details of the effects: [copies](copies.md), [moves](moves.md), [links](links.md), [deletion](../diagnostics/delete.md).
