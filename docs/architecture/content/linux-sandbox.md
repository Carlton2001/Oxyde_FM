# Linux previews and sandbox

As Nautilus delegates to external thumbnailers, Oxyde decodes in workers, so a booby-trapped file only brings down a worker. Windows: [previews](previews.md).

## Workers

- Executables: `oxyde` (`--oxyde-preview-worker-v1`) for previews, `oxyde-archive-list-worker` and `oxyde-archive-io-worker` for archives. [The packages](../../guides/linux-distribution.md) install all three; a launch failure never triggers local decoding.
- System libraries (GIO, poppler, GStreamer) load on first use (`library!` in `linux_library.rs`): without one, only its feature is missing, and no `-devel` package is needed to build.
- A package update replaces the program of a running Oxyde: workers then start from the new one (`linux_worker::program`).
- `linux_worker.rs`: piped I/O, start byte `0xA7`, time-bounded reads, `SIGKILL` to the whole process group and reaping on release.
- `linux_spawn.rs` starts them with `clone(CLONE_VM | CLONE_VFORK)`, as `posix_spawn`, and runs the confinement's steps before the exec: system calls alone, in Oxyde's memory. `Command` with a `pre_exec` forks, which marks all of Oxyde's memory as shared: while a folder's thumbnails were made, the interface took 180,000 page faults a second and drew half as many frames.
- Memory is capped by `RLIMIT_DATA`, not `RLIMIT_AS`, which would count the binary's mapped code. `MALLOC_ARENA_MAX=2`.
- A worker thread watches the parent's end of stdin and kills the worker when it closes. `PR_SET_PDEATHSIG` follows the launching thread, which a pool may retire.

## Confinement

`linux_sandbox.rs` launches each worker through `bwrap`, as GNOME does for thumbnailers.

- Namespaces: user (no nesting), process, network, IPC, hostname, cgroup.
- A session and process group of its own, taken before `bwrap` starts: no terminal of the user's, and one signal ends all of it. `bwrap --new-session` would leave its inner processes out of that group; `--die-with-parent` follows the launching thread.
- Files: empty root; read-only `/usr` and its links, `/etc/ld.so.cache`, minimal `/proc` and `/dev`, empty `/tmp`. Oxyde's binary alone if outside `/usr` and the Nix and Guix stores.
- The document is mounted alone at `/oxyde/source.<extension>` through its descriptor.
- The environment is cleared; only store entries of `LD_LIBRARY_PATH` and GStreamer plugin paths survive, for NixOS and Guix.

| Mode | Added access |
| --- | --- |
| Archives, Office, audio, raster thumbnails | None |
| PDF and images | Fonts and fontconfig, read-only |
| Video hover | Oxyde's GStreamer registry, read-only |
| Viewer player | Registry, PulseAudio and PipeWire sockets and configuration. No GPU |

### Seccomp

`linux_sandbox/seccomp.rs` builds a denylist with libseccomp, as Flatpak: kernel administration, other processes' memory, mounts, namespaces, `bpf`, `io_uring`, `userfaultfd`, perf, keys, sessions and process groups, terminal ioctls, `personality`. They return `EPERM`; non-`AF_UNIX` sockets return `EAFNOSUPPORT`; a foreign architecture kills the worker.

An allowlist would break with library versions.

### Without bubblewrap

The log says so once, and the worker confines itself with Landlock and the seccomp filter (`linux_sandbox/landlock.rs`). It is less strict:

- The player can reach any local socket by path, the session bus included.
- Before Linux 6.12, a worker can signal the user's other processes.
- Without Landlock only the filter remains; without libseccomp there is no syscall filter.

Test with `user.max_user_namespaces=0`. Ubuntu needs an [AppArmor profile](../../guides/linux-distribution.md#ubuntu-and-apparmor).

### GStreamer registry

A full plugin scan costs seconds, so Oxyde keeps its own registry in `<cache>/Oxyde/gstreamer-1.0/registry.bin`.

- A `media-registry` worker updates it before the first media worker: it opens no document and can write only that folder. Others read it only.
- User plugins are not loaded.
- A newer `/etc/ld.so.cache` deletes the registry first, so codec libraries installed later are seen.

## Images, Office and audio

One worker per request (`linux_preview.rs`), so a compromised decoder never sees the next document. The parent validates responses and never retries locally.

- Modes: `image`, `image-thumbnail`, `image-gallery`, `image-viewer`, `thumbnail`, `office`, `office-text`, `office-document`, `office-search`, `audio-metadata`, `file-metadata` ([batch rename](../files/batch-rename.md)), `audio-cover`, `audio-cover-thumbnail`.
- Caps: 512 MiB, 15 s; Viewer image 1 GiB, 30 s; cover 256 MiB. Responses as on Windows (32 MiB; 256 MiB Viewer; 8 MiB search).
- Named pipes and folders are refused without blocking.

## Archives

| Use | Code | Caps |
| --- | --- | --- |
| Listing, search index | `linux_archive_list.rs`: the worker sees only the archive | 512 MiB, 120 s, 32 MiB response |
| Extraction, creation, rebuild, opening | `linux_archive_io.rs`: the worker sees no file and asks for each block | 1 GiB; 2 GiB to create 7z |

- The parent keeps sources and destinations (`OwnedTree`), checks names, types and sizes, and removes what it created on failure.
- Non-blocking writes keep cancel and timeout active; only a confirmed pause suspends the timeout.
- Differences from Windows: no per-file `fsync` on extraction, Turbo changes no priority, rebuild without group publication (R8).

## PDF (poppler)

- `linux_pdf.rs` renders with cairo in premultiplied ARGB32 (BGRA in memory): 128 px grid, 1024 px hover, 2048 px Viewer, at most 100,000 pages.
- `linux_pdf/session.rs`: one worker per thumbnail (`pdf-grid`, `pdf`); one per document for the Viewer (`pdf-session`), with the Windows protocol and restarts.
- Text comes with one box per character (`pdf_text.rs`), at most 1,048,576; unboxed right-to-left marks are dropped.
- Caps: 1 GiB, 15 s per response. A page error keeps the session, and a page that cannot be read does not prevent opening the others.
- There is no reusable thumbnail session; password-protected files show poppler's error.

## Video on hover (GStreamer)

- `linux_video.rs`: `playbin3 flags=video`, so audio and subtitles are never queued. `appsink` without clock, BGRA, at most 640 px per side, no enlarging. Loops by restarting after 200 ms.
- A video filmed upright is stored lying, with the turn to give it. `playbin3` leaves that to its sink: `videoflip video-direction=auto`, after scaling, when fewer pixels remain. What follows it must take the turned size, or playback stops: hovering and the grid ask for a square.
- `linux_video/stream.rs`: one video worker at a time; packets of at most 2 MiB; 15 s without a frame expires it.
- Codecs are those installed. A missing one shows "Missing … video codec" with the GStreamer hint (`MediaInfo::missing_decoders`); Oxyde offers no install.
- Read bus messages by exact type: extended types share bits with EOS and ERROR.

## Viewer player

Wayland does not let GPUI insert a foreign surface, so the worker sends frames and GPUI paints them; sound goes straight to the desktop output.

| Part | Code |
| --- | --- |
| Shared `Player` | `linux_gstreamer.rs` |
| Worker (`viewer-media`) | `linux_media/worker.rs` |
| Parent | `linux_media.rs`: 22-byte commands, frames checked (3840 × 3840 max) |
| Interface | `VideoLayout`, paints and frees each `RenderImage` |

- With `native-video`, a first `videoconvertscale` scales into a square of the Viewer's longer side, `videoflip` turns, and a second one fits the Viewer and converts. Scaling before converting makes 4K about three times lighter on the processor.
- Reports give the source size, turned as shown: a rounded scaled size made the video tremble.
- The sink follows the audio clock and drops frames rather than delay sound.
- Frames match the displayed physical size, renegotiated 150 ms after a resize. The next one, already scaled to the old size, must still pass (`caps-change-mode=delayed`): refused, it stopped the player when the Viewer shrank. A paused player makes no new frame by itself: when the Viewer outgrows the one shown, the worker seeks to the same position.
- Volume is in the pipeline description, so playback never starts loud.
- Reports are 25 bytes every 100 ms. 15 s without one fails the session.
- The fullscreen bar and overlays are painted in the Viewer window.
- Caps: 1 GiB. Decoder threads are set to 4 (`element-setup`), as one per core exhausted memory on large machines.

## Limits

- This is not Windows LPAC: allowed syscalls expose the kernel. The player can capture audio through the sound server, like a Flatpak with PulseAudio.
- With no usable sandbox at all, workers have the user's rights; video then needs a UTF-8 path.
- Player frames cross a pipe and a new GPU texture each time.

## Tests

Prefix with `python3 scripts/test_workers.py --offline --`:

- `cargo test --offline -p oxyde-ui -p oxyde-platform-linux --lib -- linux_spawn linux_sandbox linux_pdf linux_video linux_media linux_preview linux_archive`
- `cargo test --offline -p oxyde-integration-tests --test linux_archive_workers`, the only production archive path.

Videos are encoded by `gst-launch-1.0` during the tests; `scripts/test-linux.sh` refuses to skip them.
