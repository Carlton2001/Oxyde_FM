# File clipboard

Copy, cut and paste of a file selection (Ctrl+C, X, V and the Paste button), and [pasting a copied image](#pasting-an-image) as a file. Copied text (paths, names) stays with GPUI.

## Paste targets

- The background menu and the bar paste into the folder shown.
- A writable single folder's menu offers Paste Into Folder, as Nautilus. A file's menu offers no Paste.
- While files are held, the background menu also offers [links or shortcuts](links.md#creating) to them, copied or cut: the clipboard keeps them.

## Interface

`Platform::file_clipboard` returns a `FileClipboard` (`crates/oxyde-platform-api/src/platform/file_clipboard.rs`). Calls may block: run them on a background worker.

| Method | Role |
| --- | --- |
| `set_files` | Transfers paths with their cut intent; says whether the interface must write them as text |
| `interface_offers_files` | Whether that text also carries the files for other applications |
| `get_files` | Returns paths and intent; files offered as text give way to newer text |
| `has_file_format` | Whether files are offered, without reading |
| `external_files_types` | Types under which other applications offer files |
| `paste_with_system` | Hands to the system a paste Oxyde cannot do itself |
| `has_image_format`, `image` | On Windows, whether an image can be pasted, without reading, then the image |

## Windows

`windows_file_clipboard.rs` delegates to `clipboard.rs` (`CF_HDROP`, `Preferred DropEffect`). Files of a [phone](../system/volumes.md#phones-and-cameras) have no path to offer: they go in a format of Oxyde's own (`Oxyde Portable Files`), which other applications ignore.

The shell's own Paste verb, with its dialogs, takes over (`windows_system_paste.rs`) when the clipboard holds only virtual files (`FileGroupDescriptorW`) or `CF_HDROP` paths none of which exists yet.

- VMware Tools needs this: a host folder arrives as a staging path filled only when the shell pastes.
- A selection only partly missing stays Oxyde's paste, which reports it. Items copied inside an archive do too.
- The shell does not know Oxyde's paths of a phone: pasting such files there is refused, with the advice to paste them in a folder first.

- A clipboard another application keeps open is tried again for one second, to copy files as to paste files and images, then Oxyde says that it is held. It is never taken for an empty one. A paste asked before a copy or cut failed is dropped (`clipboard::Gate`): it would take what an earlier one left.
- A name ending with a dot or a space is refused: Windows would give its twin without them. Renames, deletions and drops reach the item itself (`path_security::validate_item` and `literal`).

## Linux

Under Wayland only the focused application reads or fills the clipboard, through its own connection, here GPUI's; under X11 any client does. Oxyde keeps the selection in memory for all its windows (`linux_file_clipboard.rs`).

- Copy and cut write the paths as text. Under Wayland, the patched GPUI also offers them as `text/uri-list`, `x-special/gnome-copied-files` and `application/x-kde-cutselection`.
- Paste takes, in order: files GPUI provides from another application (copy), Oxyde's selection while the clipboard text is still its own, files read by `wl-paste` if installed (`linux_file_clipboard/wayland.rs`), then files another application offers, read through `App::clipboard_source`: `x-special/gnome-copied-files`, or `text/uri-list` with KDE's cut mark.
- Paste as link takes the same files. Under X11, what another application offers is the only way to its files, and even the text is read on the worker.
- `wl-paste` is killed after 3 s if the owner does not answer. It replaces GPUI's synchronous Wayland read, which would block the interface.
- A cut selection pastes once.
- After text is copied elsewhere, Paste stays active until the first paste.
- Whether Paste has something to take comes from the announced types alone, kept by the patched GPUI and told when they change (`App::clipboard_types`, `App::on_clipboard_change`): Wayland's offer, known only while an Oxyde window has the keyboard, and on X11 the answer to one `TARGETS` request per change of owner (XFixes).
- A menu dims Paste only when the clipboard is known to hold nothing for it: never while the types are unknown.

## Pasting an image

With no file on the clipboard, Paste writes the image it holds (a screenshot, a browser's Copy image) as a new file, as Nautilus and Dolphin (Explorer does not). Code: `app/pasted_image.rs`, history in `oxyde-fs/src/systems/pasted_file.rs`.

- Files win: paths under any file format are pasted instead. Right after Oxyde's own Copy image, the picture is what gets pasted, even if files were held before. Paste as link or as shortcut ignores images.
- Read off the UI thread, at most 256 MiB. An owner that does not answer is told, and no file is left.
- Named `Pasted image` in the interface's language, numbered from the second on, created exclusively, then selected. No renaming starts.
- Undo removes the file while it is unchanged, and Redo writes it again. A protected folder [asks for an administrator](administrator.md). Archives, phones, the Trash, the Network view and search results take no image.

On Linux (`pasted_image/offer.rs`):

- Text or HTML beside the image changes nothing.
- The bytes are written as offered, never decoded (PNG, else JPEG, WebP, GIF, AVIF, TIFF, BMP), after a check of the signature. SVG is left out. PNG and WebP must also be whole.
- They come through `App::clipboard_source` (patched GPUI), given up after 10 s of silence or 60 s in all.

On Windows (`pasted_image/system.rs`, `clipboard/picture.rs` in the platform crate):

- Text beside the image wins, and nothing is pasted: spreadsheets and word processors join a picture of what was copied to its text. Browsers join HTML only.
- The file is always a PNG: the one offered as `PNG` or `image/png` once checked whole, else the bitmap (`CF_DIB` or `CF_DIBV5`, the one its owner wrote), decoded then encoded. An alpha channel left at zero throughout is dropped.
- Whether there is an image comes from the announced formats, looked at with those of files, without opening the clipboard: opening it would make the owner render what it only promised.

Test on an NTFS volume too, not only Btrfs: some copy defects appear only with FUSE.
