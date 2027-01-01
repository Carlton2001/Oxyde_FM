# Names that are not valid Unicode

Unix names are bytes (`photo-\xe9t\xe9.jpg` in Latin-1) and NTFS names UTF-16 units that may hold a lone surrogate. Oxyde keeps paths as `String`. A lossy conversion could give two files the same path and act on the wrong one.

## Reversible text

`utils::path_text` keeps a valid path unchanged.

| Platform | Escape |
| --- | --- |
| Unix | Each invalid byte: NUL + 2 hex digits |
| Windows | Each lone surrogate: NUL + 4 hex digits |

NUL appears in no path, so the text matches no other file, and code opening it without `decode` fails (`InvalidInput`). This avoided reworking some 370 `String`/`Path` conversions. The engine decodes on entry (`FileOperation::new`) and works on real paths; the history keeps the reversible text and decodes it for Undo and Redo.

## Behavior

- **Display**, as GLib: `U+FFFD` in names, tabs and address bar; "(invalid encoding)" in the list, grid and tooltip.
- **Supported**: listing and watching such a folder, search, renaming such an item, New folder and New file inside it with their Undo, trash restore and purge, copy and move between folders with their conflicts, Undo and Redo, as in Nautilus. The name stays byte for byte.
- **Refused before any effect** (`UnrepresentablePathFailure`, checked at preparation and in the queue), with a message inviting a rename: delete and trash, whose journal and results name items by text; compress, extract and transfers with an archive or a phone, which hold names in Unicode.
- **Asked about** (`MemberNameFailure`): such a name inside a folder that goes to an archive, on Linux one that holds `\`, which separates folders there, and a name Oxyde would refuse when reading the archive (`archive_security::refused_name`): ending with a dot or a space, or reserved, on Windows. The item can only be skipped; a move keeps its source.
- Paste on Linux takes such names from Nautilus, and gives them to it. Such an item is not offered to another program by a drag.
- Open, preview and Properties use the decoded path on Windows. On Linux they fail without effect; Open With, Display and Run reach the file by its bytes.

Code: `models/file_entry.rs` (`has_invalid_name`) and `models/error.rs` in `oxyde-core`; `systems/file_ops/scheduler.rs` (`check_representable`), `systems/file_ops/checking.rs`, `commands/ops/conflicts.rs`, `commands/io.rs` in `oxyde-fs`; `commands/search.rs` in `oxyde-search`.

## Windows

A Windows API reads text up to the first NUL: given escaped text, it would act on a shorter path, possibly another file.

- Every UTF-16 conversion of a path goes through `path_text::wide` or `path_text::hstring`, which decode and refuse a leftover NUL.
- The worker sandbox decodes its arguments the same way.
- Code: `utils/path_text.rs` (`oxyde-core`), `windows_worker_sandbox.rs`, `windows_shell_selection.rs` (`shell_wide`).

Testing: ntfs-3g refuses these names (`EILSEQ`), so use Btrfs, ext4 or tmpfs. On Windows, create one with `OsString::from_wide`.
