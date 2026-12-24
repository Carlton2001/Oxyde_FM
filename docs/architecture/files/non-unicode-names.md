# Names that are not valid Unicode

Unix names are bytes (`photo-\xe9t\xe9.jpg` in Latin-1) and NTFS names UTF-16 units that may hold a lone surrogate. Oxyde keeps paths as `String`. A lossy conversion could give two files the same path and act on the wrong one.

## Reversible text

`utils::path_text` keeps a valid path unchanged.

| Platform | Escape |
| --- | --- |
| Unix | Each invalid byte: NUL + 2 hex digits |
| Windows | Each lone surrogate: NUL + 4 hex digits |

NUL appears in no path, so the text matches no other file, and code opening it without `decode` fails (`InvalidInput`). This avoided reworking some 370 `String`/`Path` conversions.

## Behavior

- **Display**, as GLib: `U+FFFD` in names, tabs and address bar; "(invalid encoding)" in the list, grid and tooltip.
- **Supported**: listing and watching such a folder, search, renaming such an item (the remedy), trash restore and purge.
- **Refused before any effect**: copy, move, delete, trash, compress and extract (`UnrepresentablePathFailure`, checked at preparation and in the queue), with a message inviting a rename. Accepting them would mean keeping bytes across the engine and the journal.
- Open, preview and Properties use the decoded path on Windows. On Linux they fail without effect.

Code: `models/file_entry.rs` (`has_invalid_name`) and `models/error.rs` in `oxyde-core`; `systems/file_ops/scheduler.rs`, `commands/ops/conflicts.rs`, `commands/io.rs` in `oxyde-fs`; `commands/search.rs` in `oxyde-search`.

## Windows

A Windows API reads text up to the first NUL: given escaped text, it would act on a shorter path, possibly another file.

- Every UTF-16 conversion of a path goes through `path_text::wide` or `path_text::hstring`, which decode and refuse a leftover NUL.
- The worker sandbox decodes its arguments the same way.
- Code: `utils/path_text.rs` (`oxyde-core`), `windows_worker_sandbox.rs`, `windows_shell_selection.rs` (`shell_wide`).

Testing: ntfs-3g refuses these names (`EILSEQ`), so use Btrfs, ext4 or tmpfs. On Windows, create one with `OsString::from_wide`.
