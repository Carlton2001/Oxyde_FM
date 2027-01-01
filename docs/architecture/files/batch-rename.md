# Batch rename

A window that renames a list of files and folders by rules, showing every new name beforehand.

| Part | Code |
| --- | --- |
| Recipes, rules, conflicts, numbering (reads no file) | `oxyde-rename` (`crates/oxyde-rename/src/commands/batch_rename/`) |
| Capture, folder listing, publication | [`execution.rs`](../../../crates/oxyde-fs/src/commands/batch_rename/execution.rs) in `oxyde-fs` |
| Window | `app/batch_rename/` |

## Opening

- F2, the Rename button and the context menu open it on a multiple selection; a single selection is renamed inline.
- Tools > Batch rename opens it on an empty list, filled with the Add button or by dropping files.
- There is one window: asking again brings it forward and offers to add or replace the selection.
- It opens with the rules and options of the window last closed (`Draft`). The list, unchecked rows and corrections never come back.
- Its place and size are saved under their own key, since the single rename prompt has the same icon.

### Folders

- A folder is added alone, with its contents, or as its contents only, recursively on request (`batch_rename/sources.rs`). The context menu of a listed folder adds all it contains.
- Links and mount points are not walked into, an entry joins once, and unreadable entries are reported.
- A walk follows the panel: hidden and system entries are left out, and counted, unless the panel shows them. An entry added itself always joins.
- Additions asked while one is read wait their turn (`asked`); what each leaves out stays told together. Emptying the list or closing drops them.

## Recipes

`Recipe` (`recipe.rs`) holds the rules and the options (scope, numbering, linked files), never a path, result or manual correction.

- Rules apply top to bottom, each on the previous result, on the batch's part of the name or on its own (`Rule::scope`, cut by `names::Cut`).
- Conditions (all or any, with an Else) read the original entry. The Type condition is tested, never written: a numbering rule for files only leaves folders out of its counter.
- Any text a rule writes is a template of literals and fields (name, counter, dates, size, metadata), each with its format and fallback.

### Fields

- A counter counts up or down, in digits or letters (a to z, then aa). Its width is fixed, or automatic: that of the largest number the batch could reach, over its folder or the list.
- A number below zero, or below a, marks the row.
- A date uses a preset or a pattern typed with the letters of the interface's language (AAAA-MM-JJ, YYYY-MM-DD), stored neutrally (`%Y-%m-%d`). Today's date is taken when names are computed.
- Counters follow the list's order (rows dragged or moved with Alt+↑ and Alt+↓) or the order of a name, date, size or track, either way. Entries without the value come last.
- Field menus group fields in four folding families; those of the listed kinds of files, and of the field in use, start open.
- In a template, a field name is one block: an edit that could cut two names starting alike is read where it cuts neither (`template.rs`). Spaces show as muted dots.

### Saving

- Reset restores a new window's rules, options, rows and corrections, and keeps the list; its banner undoes it until the next edit.
- Save as asks before replacing a recipe of the same name (`Banner::Replace`); Save of the recipe in use does not.
- Saved recipes and the draft live in `rename-recipes.json` beside `config.json` (`oxyde-config`).
- Import and export use the same versioned JSON, bounded to 1 MiB and 128 rules. A file from a later version is refused.

## Metadata

`utils/file_metadata` reads EXIF, XMP, audio tags, video headers and Office, OpenDocument, EPUB and PDF properties, in Rust, without decoding images, sound or video.

- It reads untrusted files, so it runs only in the isolated preview worker ([Windows](../content/preview-sessions.md#audio-covers-and-rename-fields), [Linux](../content/linux-sandbox.md)), asked by `app/batch_rename/media.rs`.
- A field is read only when the recipe uses it, then cached for the window (`batch::Cache`): editing a rule reads nothing again.
- A missing value without fallback marks the row and holds the batch.

## Preview

`evaluate` (`batch.rs`) runs off the UI thread and writes nothing:

1. It opens each entry to keep its identity and reads the fields asked for.
2. The library computes the names (`assess`, `assessment.rs`).
3. It checks each folder as a whole (`conflicts.rs`) with that folder's name rules (`FileNameRules`: reserved names, length, case): duplicate rows, taken names, refused names.
4. The engine turns the checked names into changes (`prepare`), with the proofs taken at capture.

- Names freed by the batch are available, and changes are ordered so each target is free in turn. A cycle (A to B, B to A) is reported, not renamed.
- Numbering duplicates is optional and off by default (`duplicates.rs`).
- The window shows the last complete answer and renames exactly its changes (`Change`), never recomputed names. Coming back to the window checks the names again (`recheck`).

### Refusals from the file system

Both are explained in a tooltip.

| Case | Behavior |
| --- | --- |
| Linux, case-only change where the folder ignores case (FAT, exFAT, Windows shares, `casefold`) | Refused: the kernel would change nothing. Going through another name is left to the user, as in Nautilus; F2 says the same (`CaseOnlyRenameIgnored`). |
| File system refusing `RENAME_NOREPLACE` (`Platform::exclusive_rename`: NFS, sshfs, `fuseblk` such as ntfs-3g) | The whole folder is refused, as a taken name could be overwritten. F2, which accepts that window, renames there one item at a time. |

### Correcting names

- F2, Enter or a double click edits one name. Enter keeps it, Escape drops it, Tab and Shift+Tab keep it and edit the next or previous row (`correct_next`).
- A field opened but not typed in follows the name its row gets meanwhile.
- Ctrl+Enter or the Rename button also takes a name still being typed: it is checked first (`keep_name`), then the rename starts only if nothing is wrong (`rename_next`).
- A list of names corrects many rows (`names_list.rs`): pasted (Ctrl+V, row menu) or imported from a text or CSV file, on the selected rows when several are, else on those shown and checked.
- Lines all holding a tab, or else a semicolon outside quotes, pair current and new names, matched by name; lines repeating a name go to its rows in the order shown. Otherwise one name per row, in the order shown. Unmatched lines and rows are told.
- Ctrl+C or the row menu copies current and new names, tab-separated, readable by the import.

## Publication and undo

- `Source::capture` rejects virtual archive members before opening the parent.
- Before the first mutation, `execute` verifies every source and parent against the preview, then checks both identities again on the handles of each rename.
- It renames one entry at a time, descendants before parents, through held handles. A modified or replaced entry stops the batch, and the system call refuses an existing target (`Platform::rename_batch_item`; `RENAME_NOREPLACE` on Linux, without fallback).
- A FUSE server refusing that flag fails at the first rename (`ExclusiveRenameUnavailable`), with the preview's explanation.
- On Windows, a folder's entries share its held parents (`SharedParents`) when the handles prove no name leading to it can change (`HeldParents::names_are_fixed`: local path without junction, link or SUBST). The path and identities are still checked per entry. Elsewhere, parents are held again for each entry.
- At the first failure, or on Cancel, renamed entries are put back in reverse order; those that could not be are listed and stay undoable.
- The main window owns the running batch: closing the batch window does not stop it, and closing Oxyde waits for it.
- A batch is one entry of [Undo and Redo](undo.md), replayed with the same checks and no metadata read. It does not appear in the Operations window.

## Limits

- Cycles are refused rather than solved with temporary names.
- Linked files (a RAW, its JPEG, its XMP sidecar) are kept together only among listed entries. The option is on in a new recipe and shows only when the list holds such files.
- They share the name and keep their extensions: a name typed with another extension holds the batch (`RowProblem::Suffix`). A rule on the whole name names each file on its own (`Recipe::can_link`).
- Entries inside archives and the trash are not renamed here.
