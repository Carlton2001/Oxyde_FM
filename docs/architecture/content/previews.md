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
| Gallery thumbnail | One frame, 256 or 512 px by the column's width in physical pixels |
| Persisted thumbnail | JPEG 75 if opaque, PNG with alpha; 24 KiB per file, 1 MiB for the gallery (usually 20 to 80 KiB) |
| Windows storage | `oxyde/thumbnails` under the user or portable cache; 256 MiB, 4096 entries; once full, a sixteenth is freed at once |

### HEIC photos

`image_preview_decode/heif.rs` decodes them with `heifer`, on both systems and in the same workers as the other images: plain Rust without `unsafe`, so no codec of the Store nor package to install.

- The grid takes the thumbnail in the file when it has the frame of the photo: 8 ms for 12 megapixels, where the photo takes 50 to 90 ms on four threads. The largest photo allowed takes about 300 MB.
- Photos come out upright and in sRGB. The files of an iPhone are Display P3: their coded colors look dull.
- AVIF, sequences (`.heics`) and the extra light of HDR photos are not shown.
- The crate dates from October 2026 and has one main author: its version is pinned. Its three advisories, panics and exhausted memory, were fixed in 0.3.27; the worker would contain such faults.

### Sizes for the gallery

`utils/picture_size.rs` reads the size of a picture or video, turned as displayed, for the [gallery](../interface/file-views.md#gallery): JPEG, PNG, GIF, BMP, WebP, HEIC, MP4 and MOV. `picture_size/cover.rs` finds the cover of a song in its tags (MP3, FLAC, M4A, WAV, AIFF) and reads its size the same way; it tells when a song has none, and leaves the shape of an Ogg cover to its thumbnail.

Both decode nothing and run in the interface's process, on a background thread: at most 256 places visited and 64 KiB held at once. A wrong answer only misplaces a card until its thumbnail loads.

### Grid video thumbnails

- Linux: a one-shot `video-grid` worker takes the key frame at or before 2 s (first frame if shorter), `video-gallery` the same at 512 px.
- Windows: the thumbnail made by the file's own handler, never Explorer's cache; else the frame at 2 s from the hover decoder.
- Windows turns a video as its file asks, but ignores a mirror: the short videos an iPhone's front camera takes with a photo would lie on their side. `windows_mirrored_video.rs` gives it the turn alone, then the Viewer, hovering and the grid mirror the pictures. The file's handler is not asked for these.

### Phones and cameras

Where a phone has no path (Windows), its files cannot be decoded in place (`portable_previews.rs`). Linux mounts it: its files are ordinary ones.

Only the videos of a camera or an iPhone are not, on Linux: GVfs gives them whole, up to 30 s each. The grid and hovering take the thumbnail the device keeps (`linux_gio/kept_thumbnails.rs`), 25 ms on an iPhone XS Max. Its photos are read whole: the thumbnail of one taken upright lies on its side.

- The grid reads a picture of at most 16 MiB whole: a Pixel 7 gives 2 MB in 60 ms, its own thumbnail in 30 to 200 ms, and none for WebP, GIF, some JPEG and videos.
- PDFs of at most 16 MiB are read whole too. Larger ones keep their icon.
- Songs and videos are read in part (`commands/portable/excerpt.rs`): the tags of a FLAC, MP3 or MP4, or a video's index and first 3 seconds. The parts keep their place in a sparse copy as long as the file, which the usual decoders read. On a Pixel 7: 70 ms for the cover of a 25 MiB FLAC, 0.9 s for the image of a video, whatever its size.
- An iPhone gives no parts: its videos only show the thumbnail it keeps of them, on hover too ([why](viewer.md#files-of-a-phone)).
- The image of a video comes from the frame decoder, not from the Shell's handler, which reads beyond the first seconds.
- Larger pictures, and formats Oxyde does not decode, such as DNG, take the thumbnail the device keeps (`PortableContent::Thumbnail`), or their icon, as do the videos of a device that gives no parts. It may lie on its side: a camera's thumbnail is not turned.
- Two are made at a time, one read while the other is decoded: a listing never waits for more than two requests. The result goes to the disk cache, under the size and date the listing gave.
- Hovering copies a file of at most 64 MiB to a protected temporary folder, then shows the copy. A song shows its cover from its tags alone, and a larger video a still image.
- Local disks and network shares need none of this: their decoders already read only what they use (on a share, 3 to 19 requests for a cover, a PDF or a video).
- The [Viewer](viewer.md#files-of-a-phone) does the same with all it can show. Copies go after a day, or past 1 GiB.

### Disk cache

- Hover neither reads nor writes it, except for Office thumbnails (256 px).
- Windows: Office entries are read and written by a one-shot worker, so the parent decodes nothing encoded where Shell handlers ran. Linux: the parent does.
- Keys use path, type, size and date, checked around decoding. Errors are not cached. The signature proves neither identity nor content.
- Linux: entries are not flushed to the disk, except those of Office, which have no end marker to show that one was cut. The folder (256 MiB, 4096 entries) is listed once a minute or when its totals reach the budget, and eviction goes a sixteenth below it.
- A new thumbnail is shown first, then written by one thread (`preview_disk/writer.rs`), from a queue of 256 thumbnails and 16 MiB where requests find it meanwhile. Past it, the thread that made a thumbnail writes it itself: a folder seen ends up cached. Exit leaves it 2 s.
- Clear cache empties that queue and invalidates running generations; old preview caches are ignored until then.

## Lifetime of pixels

- `preview_disk` and grid assets tie a thumbnail to the listed revision (`FileStamp`). The last card releasing it drops the pixels from the GPUI atlas. No metadata call during rendering.
- A card keeps the previous thumbnail until the new one loads or fails. A revision under 1.5 s old waits, so a file being written is not read repeatedly.
- `tooltip/pixels` removes replaced textures from the atlas by a deferred action. Hiding the window also empties GPUI frames: a hidden HWND gets no `WM_PAINT`.
- Viewer content and PDF pages are removed the same way, since `drop_image` can miss a window GPUI has temporarily taken out. Stale PDF requests are cancelled.
- None of this bounds process memory or GPU use.

GPUI's image element is patched to animate in inactive windows (a Wayland popup never is active). Measures: [memory diagnostics](../../diagnostics/memory.md).

## Audio covers

Grid cards and hovers use the embedded cover (`Platform::audio_metadata`), reduced to 128 px (grid) or 512 px (hover and gallery). Without one, the icon stays.

- RAM quotas: 16 MiB of grid covers for each size (256 of 128 px, 64 of 256 px, 16 of 512 px) and 32 hover covers (32 MiB). Revisions are checked before reuse.
- A BLAKE3 hash of dimensions and pixels shares identical covers. On disk, a 40-byte reference per track points to one thumbnail; a missing one is regenerated.
- Audio hover and Viewer tags each have their own single-request admission, so they do not wait for the thumbnail queue. Budgets stay shared.
