# Batch rename

A window that renames a whole list of files and folders by rules, with every new name shown beforehand. The names come from the `oxyde-rename` library (`crates/oxyde-rename/src/commands/batch_rename/`), which reads no file: recipes, rules, conflicts and numbering, from what its caller gives. The [native engine](../../crates/oxyde-fs/src/commands/batch_rename/execution.rs) in `oxyde-fs` captures the entries, lists their folders, prepares and publishes the changes. The window is `ui/app/batch_rename/`.

## Opening

F2, the Rename button and the context menu open it on a multiple selection; a single selection is still renamed inline. Tools > Batch rename opens it without a selection, on an empty list to fill with the Add button or by dropping files. One window exists at a time: asking again brings it forward, and offers to add or replace when the selection is another one. It opens with the rules and options of the window last closed, however it was closed (`Draft`, kept in `rename-recipes.json`); the list, unchecked rows and corrections never come back, and Reset gives a new window's rules. Its place and size are saved under a key of its own, since the prompt renaming one item has the same icon; it first opens tall enough for an unfolded rule and the options, within the display.

A folder is added alone, with its contents, or as its contents only, recursively on request (`batch_rename/sources.rs`). The context menu of a listed folder adds all it contains. Links and mount points are not walked into, an entry joins once, and what cannot be read is reported. A folder walked gives what the panel shows: hidden and system entries are left out unless the panel shows them, a hidden folder is not entered, and their number is told. An entry given itself joins in any case.

## Recipes

`Recipe` (`recipe.rs`) holds the rules and the options of the batch: scope (name, extension or both), numbering, linked files. It holds no path, result or manual correction. Rules apply from top to bottom, each on the result of the one before, on the part of the name the options give or on its own (`Rule::scope`, cut by `names::Cut`); conditions (all or any, with an Else) read the original entry. The condition Type (file or folder) is tested, never written in a name: a numbering rule for files only leaves folders out of its counter. Any text a rule writes is a template mixing literal parts and fields: name, counter, dates, size, and the metadata below, each with its format and a fallback.

A counter counts up or down, in digits or in letters (a to z, then aa); its width is fixed, or automatic: the width of the largest number the batch could reach, counted over the entries of its folder or of the list. A number below zero, or below a, marks the row. A date is written in a preset format or by a pattern typed with the letters of the interface's language (AAAA-MM-JJ in French, YYYY-MM-DD in English) and kept in the same neutral form in every language (`%Y-%m-%d`), so a recipe reads the same after a change of language. Today's date is a field too, taken when the names are computed. Counters follow the list's order, which rows dragged or moved with Alt+↑ and Alt+↓ change, or the order of a name, a date, the size or the track, ascending or descending; entries without the value come last either way.

The menus of fields group them in four families that fold. Those of the kinds of files listed, and of the field in use, are open at first; the others stay within reach, since a list may grow and a recipe is made for later lists. In a template field a name is one block: an edit that could cut two names starting alike is read where it cuts neither (`template.rs`). Its spaces show as muted dots, so that a separator such as the one before the counter can be seen; the text itself keeps spaces.

Reset puts back the rules, options, unchecked rows and corrections of a new window and keeps the list. Its banner undoes it until the next edit.

Saved recipes and the last draft are in `rename-recipes.json` beside `config.json`, read and written by the `oxyde-config` library with the other settings files; import and export use the same JSON, bounded to 1 MiB and 128 rules, with a version. A file made for a later version is refused.

## Metadata

`utils/file_metadata` reads EXIF and XMP, audio tags, video headers and the properties of Office, OpenDocument, EPUB and PDF files, in Rust only and without decoding any image, sound or video. It reads untrusted files, so it runs only in the isolated preview worker ([Windows](previews.md#batch-rename-fields), [Linux](linux-previews.md)), which the window asks (`ui/app/batch_rename/media.rs`) and gives to `evaluate`. A field is read only when the recipe uses it, and kept with the window (`batch::Cache`): editing a rule reads nothing again. A missing value marks the row and holds the batch, unless the template gives a fallback.

## Preview

`evaluate` (`batch.rs`) runs off the UI thread and writes nothing. It opens each entry to keep its identity and reads the fields asked for. The library computes the names (`assess`, `assessment.rs`), then checks each folder as a whole (`conflicts.rs`) with the normalization of the folder's own name rules, which the engine gives (`FileNameRules`: reserved names, length, case): two rows with the same name, a name already taken, a name the file system refuses. Names freed by the batch itself are available, and the changes are ordered so that each target is free when its turn comes. A cycle (A to B, B to A) is reported, not renamed. Numbering duplicates is an option, off by default (`duplicates.rs`): the library receives the path of each entry and, for each folder, the names it holds and their normalization. The engine turns the checked names into changes (`prepare`, `execution.rs`), with the proofs taken at capture.

Two refusals come from the file system and say so in their tooltip. On Linux, a name differing only by case is refused where the folder ignores case (FAT, exFAT, Windows shares, `casefold` folders): the kernel sees both names as one and would change nothing. The way round, through another name, is left to the user, as Nautilus does; F2 says the same (`CaseOnlyRenameIgnored`). A folder on a file system known to refuse `RENAME_NOREPLACE` (`Platform::exclusive_rename`: NFS, sshfs, `fuseblk` such as ntfs-3g) is refused as a whole, since a name taken between a check and the rename would be overwritten; F2, which accepts that window, still renames there one item at a time.

The window shows the last complete answer and drops the answers of older edits. It renames exactly the changes of that answer (`Change`), never names computed again. Coming back to the window checks the names against their folders again, without disabling the button meanwhile (`recheck`).

F2, Enter or a double click corrects one name in the list. Enter keeps it, Escape does not, Tab and Shift+Tab keep it and open the next or the previous row shown (`correct_next`); past either end, the keyboard goes back to the list. A field opened but not typed in follows the name its row gets meanwhile, as correcting one linked file names the others. Ctrl+Enter or the Rename button takes a name still being typed: it is checked with the others first (`keep_name`), and the rename starts with that answer only if nothing is wrong (`rename_next`). Any other edit, or Escape, cancels that rename.

A list of names corrects many rows at once (`names_list.rs`): pasted (Ctrl+V or the row menu) or imported from a text or CSV file, it applies to the rows selected when several are, or else to those shown and checked. When every line holds a tab, or else a semicolon outside quotes, it pairs current and new names and is matched by name, in any order; otherwise it gives one name per row in the order shown. Lines that find no row, and rows an ordered list leaves without a name, are told. Ctrl+C or the row menu copies the current and new names, a tab between them, in a form the import reads back.

## Publication and undo

`Source::capture` rejects virtual archive members before opening the parent. The preview keeps the chosen numbering order and the exact names to publish. Before the first mutation, `execute` verifies every source and parent against the preview. It checks both identities again on the handles used for each rename.

`execute` renames one entry at a time, descendants before their parents, through the entry's held handle and its held parent: an entry modified or replaced since the preview stops the batch, and the system call itself refuses an existing target (`Platform::rename_batch_item`; `RENAME_NOREPLACE` on Linux, with no fallback). Another FUSE server refusing the flag fails at the first rename with `ExclusiveRenameUnavailable`, and the failure banner gives the same explanation as the preview. At the first failure, or on Cancel, the names already changed are put back in reverse order; any that could not be are listed and stay undoable.

The main window owns the running batch: closing the batch window does not stop it, and closing Oxyde waits for it. A batch is one entry of [Undo and Redo](undo.md), replayed with the same checks and without reading any metadata again. The batch does not appear in the Operations window.

## Limits

- Cycles are refused rather than solved with temporary names.
- Linked files (a RAW file, its JPEG, its XMP sidecar) are kept together only among the entries of the list. The option is on in a new recipe and shows only when the list holds such files. They share the name, each keeping its extension: a name typed with another one marks its row and holds the batch (`RowProblem::Suffix`). A rule on the extension alone applies to each file's own; a rule on the whole name parts them, each file then named on its own (`Recipe::can_link`).
- Entries inside archives and the trash are not renamed here.
