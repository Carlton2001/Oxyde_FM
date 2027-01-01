# Viewer

The single view that shows one file in full, docked as a tab or in its own window. Its paths are separate from [hover previews and thumbnails](previews.md), which keep their own modes and limits. Code: `app/viewer`.

## Tab and selection

- The title bar's eye button opens or closes the single `viewer://` tab, alone in its panel. Tab drops never merge with it; split zones move it with its panel. The session restores it without listing or watching its location.
- With a Viewer in several main windows, each follows its own window; a single one follows them all.
- It follows the selection of the last active explorer tab: the cursor's (or anchor's) file if selected, else the first selected in list order. With no selection, preview and player are freed.
- The panel never becomes active: the explorer keeps selection, keyboard and toolbar. The detached window takes keyboard focus; docked, only a click in other content than an image does, for text selection, until a click among a pane's files.
- On media, side arrows or ←/→ go to the previous or next file of the same type in the source list, and select it there.
- Hovering a pane's quick-search icon expands its field without activating the pane, so the Viewer keeps its file.
- Folders and archives show a tree. Files inside archives and unsupported types have no preview; unviewable files get a message and an Open button.

### Before a deletion

`viewer/deletion` blocks reopening the paths until the operation ends. The Viewer frees its content and waits for committed loads before handing over the deletion. The PDF worker closes its document and acknowledges, with a forced stop as fallback. An error or cancel allows showing the kept file again.

## Window and detaching

- The toolbar holds the file name, display options and detach button; there is no status bar. The window shows the full path.
- The detach button shows only when a window would show something.
- Detaching opens a resizable window owned by the main one, with remembered geometry. Only it renders preview and player; closing it restores the panel. Closing the main window closes detached Viewers.
- Its title bar adds Open (Enter, closes the window), Open With (`viewer/open_with_menu.rs`) and, for images and videos, fullscreen (F11).
- Space opens the same window without a tab (`open_viewer_window`, key `viewer-window`); Space or Esc closes it, except on sound and video where Space plays and pauses. A docked Viewer detaches instead, so only one Viewer exists.
- Position, state and scroll survive detaching and returning.

### Keys in the window

`viewer/keys.rs`. Left and Right always go to the neighboring media.

| Content | Keys |
| --- | --- |
| Text, Markdown, PDF, Office, tree | Up, Down, Page Up, Page Down, Home, End scroll |
| Image | `+`, `-` zoom, `0` fits, Ctrl+C copies the image |
| Sound, video | Shift+Left/Right seek 10 s, Home restarts, Up/Down volume, M mutes |

## Content types

Loaded by `app/viewer/content`.

| Type | How | Limits |
| --- | --- | --- |
| Image | LPAC session of its own (`image_session`), reused, freed when the content changes; [large ones](#large-pictures) are painted from tiles | 1 GiB job, 30 s, side 16384 px, 256 MiB of pixels; never enlarged |
| PDF | All pages, in a `pdf-session` self-worker keeping the document open | 1 GiB job, 15 s per page; 6 decoded pages, 12 when more are on screen; 3 restarts per document |
| Text | Whole file in memory (`viewer/text`) | 512 MiB |
| Office | `office-document` in the Office worker: Word, each sheet, each slide, as `tag<TAB>text` | Stored values, no formats or formulas; doc, xls, ppt keep the hover preview |

- Image labels (format, pixels, megapixels, frames) sit below the image, at the bottom when zoomed, and are absent in fullscreen (`viewer/media_labels.rs`).
- PDF renders only pages near the view, with PDFium on Windows (`windows_pdfium`). A stalled or crashed request fails alone; a restart is refused if the page count changed.
- Text wraps at spaces (JetBrains Mono, 4-column tabs, wide characters count double), computed in the background, keeping the initial indent.
- Long contents are virtualized with the shared scrollbar. A large Office document is not measured whole: rows are laid out as they scroll, over height hints, so its thumb is approximate.

### Large pictures

Uploading a picture to the GPU blocks the frame that first paints it, about 2.6 ms per megapixel on Windows. Still pictures above 2 megapixels are therefore painted from pieces (`viewer/large_image.rs`); smaller ones and animations are painted whole.

- The whole decoded picture stays in memory, for Copy image, the labels and the zoom. It is never uploaded.
- An overview, the first power of two reduction at most 1024 px a side, is made with the decoding and shows at once.
- When more pixels are shown than it has, tiles of the coarsest level still as wide as the display are painted: 1022 px of the level and a one pixel border, which bilinear sampling reads (`oxyde_preview::utils::image_tiles`, box filter, colors weighted by opacity).
- Only visible tiles are made, in the background, one at a time, nearest to the center first. At most one new texture is uploaded per frame.
- Each cell of the picture shows one layer: its tile, else the tiles of the level just left, else the overview. Nothing is blended twice, so transparency keeps its strength.
- Edges are computed in device pixels from their place in the source: neighbors share them exactly.
- Tiles further than one tile from the view, of another level once covered, or of another window are given back.

### Files of a phone

On Windows, a phone's files have no path. `viewer/portable.rs` copies the shown one to a temporary folder ([previews](previews.md#phones-and-cameras)), then loads the copy as any file. All types above but archives and folders are shown.

- At most 1 GiB, about half a minute for a Pixel 7. From 16 MiB, the wait shows a percentage. A larger video shows its picture, and Open in place of Play (`Held::TooLarge`).
- Leaving the file gives up its copy between two parts, at once on an iPhone. One already copied is shown at once.

On Linux, GVfs gives a path to the files of a phone.

The videos of an iPhone, and on Linux those of a camera, wait for **Play** (`held_videos.rs`, `viewer/waiting.rs`). Such a device gives a file whole (`Platform::gives_files_whole`): it gives no other file meanwhile, and GVfs cannot stop it (1.4 GB: 45 s). An iPhone may also convert the video first, often in vain.

- The picture the device keeps shows at once, with Play over it. Going from one video to the next, or hovering one, reads none. It is the picture of the grid, at most 128 pixels wide or high.
- Below it, only what the user has to know: the setting that keeps the originals when the iPhone converts, or the seconds needed past 64 MiB.
- With automatic playback, a video of at most 64 MiB that the device does not convert plays by itself, once shown for half a second.
- Play, or Space, reads the video and starts it, even without automatic playback. The picture stays until the first frame.
- On Linux, one video of a camera is received at a time (`linux_media.rs`). One left meanwhile still delays the next, which the picture then says (`ViewerMediaControl::queued`).
- It is received once, into a file without a name in Oxyde's cache folder (`linux_media/device_copy.rs`), then played from there: GVfs drops what it read as soon as any program closes the file, and GStreamer opens one three times. On an iPhone, 38 MB show after 1.6 s instead of 5.6 s.
- The last copy, of at most 512 MiB, serves to play the video again or in another window. Without 1 GiB to spare on the disk, the video is played from the device.
- GStreamer cannot be given the open file instead (`fd://`): read from start to end, some videos whose index comes last never start.

Images do not wait: an iPhone converts one in a quarter of a second.

## Syntax highlighting

- The language comes from the name or extension, then from the first line (shebang, mode line). `.txt` stays plain. Analysis runs off the UI thread with theme colors.
- The engine is MDen's `mden-syntax`, vendored in `vendor/mden-syntax`. Never edit the copy: change it in MDen, run `scripts/sync-mden-syntax.ps1`; `scripts/check-mden-syntax.py` compares it with GitHub.
- Oxyde adds Markdown fenced code and colors (`text/syntax.rs`). `file_types.rs` lists extensions and names for families, icons and previews without loading grammars.
- Two grammar packs are searched in order: Syntect's, then bat's through `two-face`. `.sass` and `.fish` take bat's.
- XAML and Visual Studio projects use the XML grammar.
- Each grammar compiles on first use and is freed 30 s after its last analysis.
- Notices ship in `licenses/syntaxes/`.

Coloring limits: files up to 2 MiB and 1,000,000 ranges; it stops before a line over 16 KiB or after 200 ms, continuing as plain text. The delay is cooperative: it bounds neither one line nor a grammar compilation.

### Oniguruma

A C library linked statically by `onig_sys`, archived upstream since April 2025. It only runs the bundled grammars' fixed expressions, in the main process, on the previewed text within the limits above.

It is kept because a grammar compiles in far less memory and colors a first file several times faster than with `fancy-regex` (measured with `syntax_grammar_costs`, see [memory](../../diagnostics/memory.md#grammar-initialization)). `.ts`, `.mts`, `.cts`, `.tsx` use bat's TypeScript grammars and `.jsx` its Babel grammar.

If a vulnerability affects this use, switch back:

1. In `mden-syntax`'s `Cargo.toml` (in MDen, then synchronize) and the dev-dependencies of `crates/oxyde-ui`, replace `regex-onig` with `regex-fancy` (`syntect`) and `syntect-onig` with `syntect-fancy` (`two-face`).
2. In the crate's `src/grammars.rs`, alias `ts`, `mts`, `cts`, `tsx`, `jsx`, `typescript` to `js` and never choose the `TypeScript` grammars.
3. Remove `babel`, `cjs`, `es6`, `hosts`, `mjs`, `sls`, `vimhelp` from `file_types.rs`. PowerShell also stays plain.

## Markdown

`md`, `markdown`, `mdown`, `mkd`, `mkdn` are parsed by `pulldown-cmark` and drawn natively, laid out as in MDen. Body text has the interface's size (0.8125 rem, `markdown/frame.rs`); headings, spacing and the column keep MDen's proportions to it. Rendering is on by default; a Rendered | Code control and a syntax highlighting button persist in `AppConfig`.

| Feature | Support |
| --- | --- |
| GFM | Tables, strikethrough, task lists, autolinks, footnotes, alerts, GitHub heading anchors |
| Front matter (YAML, TOML) | Folded Metadata panel |
| Code blocks | Language label, copy button, colored up to 1 MiB of code per document |
| Raw HTML | Common tags through a small tokenizer (`html.rs`, `parse/html_events.rs`); unknown tags show as code |
| Not rendered | Emoji shortcodes, math, Mermaid |

- Links: `http`, `https`, `mailto` open externally; anchors and footnotes scroll; relative paths open in the followed pane. Other schemes and absolute paths are not followed.
- Images: only relative ones, through the isolated preview path, at most 32 requests per document. No remote URL or absolute/UNC path is ever loaded.
- Tables have a button copying tab-separated rows.

### Loading

- The source is read off the UI thread. A file over 16 MiB shows its beginning, with a warning.
- Blocks are published in batches of at most 32, without resetting scroll, each measured whole for a stable scrollbar. Long blocks split at 16 KiB; copying joins the pieces again.
- Changing file or mode interrupts reading and analysis between chunks; a running parser call is not preempted.

## Text selection

Text, rendered Markdown and PDF text are selectable; Office documents are not.

- Shift+click extends, double click selects a word, triple click a line or block; dragging then extends by the same unit. Ctrl+A, Ctrl+C.
- Text copies the original, tabs included. Markdown joins selected blocks with line breaks.
- PDF text comes with one box per character, from poppler on Linux and PDFium on Windows (`platform/pdf_text`). Ctrl+C reads pages not laid out in the background.
- Dragging past the view scrolls it, faster with distance.

## Copying an image

`viewer/image_copy.rs`. Copy image puts the picture itself on the clipboard: toolbar button, right click, Ctrl+C in the Viewer's window (docked, Ctrl+C copies the selected file), and Copy's submenu for one image file in the list.

- The whole decoded image goes, whatever the zoom; an animation gives the frame shown. A vector goes at its own size, 1024 px at least.
- It is offered as PNG, encoded off the UI thread. Windows adds a 24-bit `CF_DIB` on white, for applications that read no PNG (`Platform::set_clipboard_image`); on Linux, GPUI offers the PNG.
- The outcome shows over the image, or as a message of the main window from the file list.

## Folders and archives

A folder, navigable archive or folder inside one shows a read-only tree (`viewer/tree`). Nested archives stay plain members; remote URIs have no tree.

- A band sums folders, files and size. Archives read them from the index, with the compression ratio and a password note. Local folders count in the background, without following links, up to 100,000 entries or 10 s.
- Rows show icon, name, size and date; only the name truncates. No selection, menu, drag or preview. A double click selects the item in the source pane.
- Hidden files and order follow the source pane.
- A level reads at most 10,000 entries (beyond, reading order is kept) and shows 1,000, then a row counting the others. Past 20,000 rows, folders no longer open.
- The tree is a snapshot, read again when the selection changes. An archive listing that needs a password shows only a message.

## Audio

Lofty text tags and the embedded cover (front first) in a card: title, artist, album, track, year, above the progress bar. Without a cover, the music icon stays; a metadata error does not block playback.

- Tags are limited to 4096 characters, 256 fields and 256 KiB of text.
- Windows extracts in `oxyde-image-worker` (LPAC, source handle only, 512 MiB, 15 s), response bounded to 8 MiB, cover at most 512 × 512. Embedded images over 16 MiB or 64 MiB of pixels are skipped.
- Labels under the player give codec, bitrate, sample rate, depth and channels (`AudioMetadata::format`). Under a video: definition, size, codecs, frame rate (`MediaInfo`).

## Volume

One persisted volume (`AppConfig::media_volume`, 100 by default) serves audio and video; hover videos are muted. The player bar has a mute button and a slider in 5 % steps (click, drag, wheel). The level goes in `ViewerMediaCommand::volume` to `IMFMediaEngine::SetVolume` or `playbin3`.

## Windows media player

Audio and video use system codecs through `IMFMediaEngine` in the `viewer-media` self-worker.

- Autoplay is on by default and persisted.
- Opening the file outside Oxyde (open, Open with, playback verbs) pauses the player; resuming is manual.
- Reports are 25 bytes (state, position, duration, video size). Commands are bounded to 512 bytes.
- Dragging a tab hides the video surface; playback goes on.
- The job is outside LPAC, 1 GiB, with a 15 s startup and heartbeat timeout (not a proof of codec progress). Two sessions at most; a playback failure never falls back to the parent.

### Video surface

The worker owns a native surface owned by the Viewer window, just above it, never topmost, so GPUI composition cannot hide the video.

- It takes the mouse without activation or focus (`WS_EX_NOACTIVATE`, `MA_NOACTIVATE`).
- Left clicks are posted to the GPUI owner; right clicks are absorbed.
- It follows the content rectangle in physical pixels.

## Fullscreen and overlays

Double click on an image or video toggles fullscreen on black; Esc leaves. Hovering shows `maximize-2` / `minimize-2`, and previous/next arrows near the edges. Audio has no fullscreen.

- For images, `app/viewer/media_overlay` draws overlays in the Viewer. For video they are transparent GPUI popups without activation, owned by the surface (class `OxydeMediaSurface`), kept across files.
- GPUI creates popups topmost: that status is removed. Hidden popups get no `WM_PAINT`, so a popup to show is force-redrawn. Before the surface is destroyed they return to the GPUI window.
- Video fills the screen; the control bar floats over it and hides after 2 s without movement, except under the pointer or while seeking.
- The surface may miss leave events: the pointer position is re-read every 100 ms.
- Tooltips and hover previews move above this surface each time they appear.

Image zoom: the wheel zooms around the pointer (1 to 32 times the fitted size), left drag pans, a new file resets. Ctrl+wheel only sizes grid cards.
