# Previews, thumbnails and icons

Hover previews stay in memory; grid thumbnails have a disk cache. Loading, validation and decoding stay on workers. See also the [Viewer](viewer.md), [preview sessions](preview-sessions.md) and [Linux previews](linux-sandbox.md).

- Files inside archives have no hover preview nor grid thumbnail: their tooltip shows metadata only.
- Starting a file drag closes the hover preview; hovers stay disabled during drag and drop.
- [Office search](../interface/content-search.md#office-documents) has its own worker mode and an 8 MiB text response; it never reuses hover output.

## Hover timing

`components/tooltip/hover.rs` shares one session per window, panel and tab or folder. Leaving, clicking, scrolling, navigating or opening a menu closes it.

| Delay | Value |
| --- | --- |
| Initial delay | 750 ms |
| Tolerance between items | 300 ms |
| Hide with no hovered item | 150 ms |
| "Loading preview…" appears | after 1 s |

- The first preview is prepared during the 750 ms. Publication waits for content or a definitive error, so text and picture appear together.
- A replacement loads at once and appears as soon as it is ready. Until then, it shows new metadata over the old picture, grey at 15 % opacity (GPU only). If the new pixels are already in RAM, the old bubble stays sharp while they are validated.
- The RAM hint reads no file, blocks on no lock and never publishes unvalidated pixels.
- Videos and tooltips without preview change at once.
- Between two cards, the gap keeps the session and dims the previous picture; leaving the list hides it at once.
- An item that goes away under a still pointer never reports a leave. Its region's container finds it missing from the frame (`leave_vanished`) and ends its hover as a leave would; the item that takes its place may follow.

## Presentation

- Maximum height 15 rem for every preview, width 30 rem. Proportions are kept, small sources are not enlarged, the name wraps.
- The integrated bubble anchors the name block at the cursor; the preview appears above without moving it (`tooltip/position.rs`, `placement.rs`). Native windows: [windows](../interface/windows.md).

## Readers and registration

- `install` in `crates/oxyde/src/main.rs` registers the platform and the ICO and Office thumbnail readers before auxiliary modes (`thumbnail_readers.rs`, from `oxyde-preview`).
- `crates/platform-native/` is shared source, without a Cargo package, compiled into the platform libraries. Portable readers: `preview_readers.rs`.
- The protocol owns the budgets; native supervisors keep deadlines, cancellation and session resources.
- Coloring grammars load at the first analysis, not when opening images.

## Cache limits

| Use | Limit and policy |
| --- | --- |
| Image pixels | RAM LRU: 32 entries, 64 MiB; all frames count |
| PDF pixels | Separate RAM LRU: 32 entries, 64 MiB |
| Hover decoding | 1024 px envelope, no intermediate JPEG |
| Animated GIF, WebP | Hover: 256 frames, 2 s of decoding. Viewer: 1,024 frames, 10 s. Beyond: first frame with a notice. Delays under 20 ms play at 100 ms |
| Source decoding | 64 MiB encoded, 256 MiB of pixels |
| Grid thumbnail | One frame, 128 px, Triangle; reuses RAM pixels, loads no preview on miss |
| Persisted thumbnail | JPEG 75 if opaque, PNG with alpha; 24 KiB per file |
| Windows storage | `oxyde/thumbnails` under the user or portable cache; 256 MiB, 4096 entries |

### Grid video thumbnails

- Linux: a one-shot `video-grid` worker takes the key frame at or before 2 s (first frame if shorter).
- Windows: the thumbnail made by the file's own handler, never Explorer's cache; else the frame at 2 s from the hover decoder.

### Disk cache

- Hover neither reads nor writes it, except for Office thumbnails (256 px).
- Windows: Office entries are read and written by a one-shot worker, so the parent decodes nothing encoded where Shell handlers ran. Linux: the parent does.
- Keys use path, type, size and date, checked around decoding. Errors are not cached. The signature proves neither identity nor content.
- Clear cache invalidates running generations; old preview caches are ignored until then.

## Lifetime of pixels

- `preview_disk` and grid assets tie a thumbnail to the listed revision (`FileStamp`). The last card releasing it drops the pixels from the GPUI atlas. No metadata call during rendering.
- A card keeps the previous thumbnail until the new one loads or fails. A revision under 1.5 s old waits, so a file being written is not read repeatedly.
- `tooltip/pixels` removes replaced textures from the atlas by a deferred action. Hiding the window also empties GPUI frames: a hidden HWND gets no `WM_PAINT`.
- Viewer content and PDF pages are removed the same way, since `drop_image` can miss a window GPUI has temporarily taken out. Stale PDF requests are cancelled.
- None of this bounds process memory or GPU use.

GPUI's image element is patched to animate in inactive windows (a Wayland popup never is active). Measures: [memory diagnostics](../../diagnostics/memory.md).

## Audio covers

Grid cards and hovers use the embedded cover (`Platform::audio_metadata`), reduced to 128 px (grid) or 512 px (hover). Without one, the icon stays.

- RAM quotas: 256 grid covers (16 MiB) and 32 hover covers (32 MiB). Revisions are checked before reuse.
- A BLAKE3 hash of dimensions and pixels shares identical covers. On disk, a 40-byte reference per track points to one thumbnail; a missing one is regenerated.
- Audio hover and Viewer tags each have their own single-request admission, so they do not wait for the thumbnail queue. Budgets stay shared.
