# Oxyde GPUI Windows patch

Source: `crates/gpui_windows` from Zed v1.31.0, commit
`d62d34e7670e83f6972ce583a54530bab66e8d9e`, the pin of Oxyde's `gpui` and
`gpui_platform`. Upstream source and Apache license are preserved. This is the
same dependency, not a second renderer. Upstream files larger than the project's
module guideline are kept intact to make the native patch reviewable.

The crate's upstream LICENSE-APACHE symlink is expanded to the license text
from the same repository revision, so it remains readable in this standalone copy.

The manifest resolves workspace inheritance to the same versions, features and
pinned Git packages already in Oxyde's lockfile. No upstream dependencies are
added to Oxyde. `Cargo.toml` selects this copy through a source patch.

Local source changes are the atlas upload below (`src/directx_atlas.rs`, its pure
`atlas_upload.rs` validation helper, and one module declaration), the pointer
tracking, the minimize/restore fixes and the vsync rest described after it.

Atlas upload:

- New full-size atlases (1024..16384 pixels on both axes) receive their first
  pixels via `CreateTexture2D` initial data instead of `UpdateSubresource`.
- Existing atlas slots, subregions and smaller images keep the original upload.
- Since Zed v1.31 the upload happens in `AtlasBackend::insert`, behind gpui's
  shared `AtlasState`: that is where an atlas created with its pixels skips it.
- Input length is checked before passing initial data to D3D11. Unexpected
  nonzero tile origins fall back to the existing upload for correct placement.
- Debug logs expose texture creation/removal/destruction; no graphics purge,
  working-set trim, sleep or GPU wait is added to production rendering.

Reason: on the tested Intel adapter, the original upload retained two 64 MB
native staging buffers after the texture and all `RenderImage`s were released.
A real GPUI eight-image/30-second-idle probe measured 261,808,128 versus
133,226,496 Private Bytes with initial-data creation (about 122.6 MiB less).
These are local hardware measurements, not a cross-driver memory guarantee.

The focused tests live in `src/tests/directx_atlas_memory.rs` and run directly
with `rustc --test src/atlas_upload.rs --edition 2024 -o <test.exe>` (then run
the executable). This tests the actual helper without enabling GPUI's upstream
`test-support` feature or adding its extra dependencies. Oxyde also has
opt-in D3D11 and real-GPUI lifecycle probes. See `docs/diagnostics/memory.md` in
the application repository. When updating GPUI, compare this copy to the new
upstream and remove the source patch once the upload fix exists upstream.

Pointer tracking (`src/events.rs`, one field in `src/window.rs`, marked `Oxyde:`):

- A `WM_MOUSELEAVE` or `WM_NCMOUSELEAVE` received while the pointer is still over
  the window (going between the client area and a caption button drawn by GPUI)
  tracks the area entered instead of reporting a leave, at most once per move.
  Reported, it cleared the button's hover: the close button flickered and could
  stay unlit under the pointer.
- A reported leave forgets the last pointer position, as Oxyde's `gpui` patch
  does. Since Zed v1.31 a `WM_MOUSEMOVE` at that position is dropped as a
  repaint's, so the move Windows sends when a menu closes under a still pointer
  left nothing hovered.

`gpui`'s window-control hit test (`vendor/gpui/src/window.rs`) goes with them: it
tests the current pointer position rather than the last event's hit test.

Renderer resize on restore (`src/events.rs`, marked `Oxyde:`):

- The `WM_SIZE` that restores a minimized window resizes the renderer like any
  other. Upstream skipped it, citing an `update_drawable_size_even_if_unchanged`
  that does not exist in this crate. When the size changed while minimized (a
  placement applied then, as for a window launched minimized), the layout took
  the new size on restore and the swap chain kept the old one: part of the
  window stayed undrawn until the next resize (issue #22). `DirectXRenderer::resize` returns at once when the size is
  unchanged, so an ordinary restore does no extra work.
- Defensive, not reproduced: upstream sets aside `request_frame.take()` on each
  `WM_SIZE` with `SIZE_MINIMIZED`, so a second one before the restore would
  replace the callback with `None` and the restored window would never draw
  again. Windows 11 did not send it (a sized `SetWindowPos` on the minimized
  window, a display scale change); older versions were not checked. The callback
  is now set aside only when present.

Vsync rest (`src/vsync_rest.rs`, one module declaration, call sites in
`src/platform.rs` and `src/events.rs`, marked `Oxyde:`):

- Upstream's vsync thread invalidates every window at the display's rate, even
  when none can be presented. An idle, minimized Oxyde used about 4 % of a core
  and 4,000 context switches a second at 240 Hz.
- Without a presentable window (minimized, hidden, cloaked by another virtual
  desktop, or none open), the thread now turns every 100 ms, after 500 ms more at
  full rate. `WM_SIZE`, `WM_SHOWWINDOW`, an activation, a new window and the end of
  the thread wake it at once. Uncloaking sends no message: the 100 ms bound it.
- A window merely covered by others still counts as presentable: Windows does not
  report it.

The tests live in `src/tests/vsync_rest.rs` and run like the atlas ones, with
`rustc --test src/vsync_rest.rs --edition 2024 -o <test.exe>`.
