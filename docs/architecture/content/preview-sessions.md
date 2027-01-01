# Windows preview sessions

The reusable worker processes that decode previews on Windows. Linux: [previews and sandbox](linux-sandbox.md). Limits: [security](../../security/status.md).

Common rules:

- The parent holds the source and passes only a read handle, or a path for native sessions.
- Commands and responses are bounded, identified and validated.
- An error, crash or timeout retires the session, with no local fallback and no automatic retry of the faulty file.
- A session of the shared budget at rest for 1 s ends when another worker waits for memory or a process.
- Reuse keeps a compromised decoder's state between files; recycling only narrows that window.
- [Shutdown](../../diagnostics/shutdown.md) stops the supervisors before process exit.

## Sessions

| Session | Sandbox | Memory | Recycled after |
| --- | --- | --- | --- |
| Images and SVG (`image_session.rs`) | LPAC | 512 MiB, 15 s per request | 32 requests or 60 s; idle 15 s |
| Grid images | LPAC | as above | 240 requests or 60 s |
| Audio covers | LPAC, its own | 256 MiB, 15 s per request | 32 requests or 60 s; idle 15 s |
| Batch rename fields (`FIELDS`) | LPAC, its own | 512 MiB | 240 requests or 60 s; idle 15 s |
| PDF previews (`pdf-previews`), up to 2 | native | 512 MiB, 15 s per request | 32 requests or 60 s; idle 15 s |
| Video thumbnails (`video-thumbnails`), up to 2 | native | 512 MiB | 32 requests or 60 s |
| Shell icons (`icon_session.rs`), up to 3 | native | 256 MiB | 64 requests; idle 15 s |

## Grid thumbnails

- Up to four image workers, by machine (`thumbnail_sessions`).

| Computer | Workers |
| --- | --- |
| 30 GiB and 12 threads | 4 |
| 15 GiB and 8 threads | 3 |
| 7 GiB and 4 threads | 2 |
| Otherwise | 1 |

- From 15 GiB, grid workers have their own job and budget. Below, the first is the hover session and another starts only if the shared budget leaves 1 GiB and two workers free.
- `lanes.rs` gives a request the lowest free worker, so the others idle out.
- The first worker starts 1 s after the first window (`warm_thumbnails`), as its copy and antivirus scan take 1 to 2 s ([shared copy](../../security/status.md)). Four seconds later, the archive listing worker gets the same (`warm_archive_listings`, about 0.6 s), for the first archive opened.
- The gallery's larger thumbnails (`GALLERY_KIND`, 512 px) use these workers too; its videos take the grid's image.
- Grid and hover images are reduced by `fast_image_resize` (colors weighted by opacity), with `image` as fallback.

## Audio covers and rename fields

- Audio requests pass the handle and resolution; responses are binary BGRA without tags. A valid file without a cover does not restart the worker.
- A rename field response is a bounded JSON of at most 256 KiB. Files of one batch share a process, without isolation between them, since starting one costs about 1.5 s.

## PDF

- The second session exists only where the grid has its own memory. The grid takes it first, so a hovered PDF seldom waits behind thumbnails. Measured on 200 PDFs: 13 to 24 ms each instead of 25 to 36.
- Grid and hover previews share these sessions, separate from the Viewer's and the icons'. Every page is rendered by PDFium (`windows_pdfium`) into the BGRA buffer, at 128 or 1024 px.
- A document is opened and freed per request. Paths too long for the protocol use a one-shot worker.
- It is outside LPAC and may keep engine state between documents.

## Icons

- Responses are at most 1 MiB and 256 × 256. The second and third sessions are grid workers, so a slow share does not hold other icons.
- Icons have six loading slots, apart from the four preview slots; disk thumbnails have four of their own.
- Parent and worker each cache up to 32 MiB and 1000 entries.
- Persistence runs on one parent thread (`windows_icon_persistence`), queue of 32 requests and 4 MiB; saturation only skips persisting. PNG is used for disk only.
- Clearing the cache suspends admissions and drops pending writes. On exit, the active write gets 2 s.
- Icons are shared by extension and size, and for generic folders; executables, shortcuts, drives and special paths keep their own. `desktop.ini` customizations are not detected.

Video hover uses a bounded queue, cancels with its last owner, and loops only streams that ended normally.
