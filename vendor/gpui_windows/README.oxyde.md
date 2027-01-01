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

Vsync rest, frames on demand (`src/vsync_rest.rs`, one module declaration, call sites
in `src/platform.rs`, `src/events.rs`, `src/window.rs` and `src/direct_manipulation.rs`,
marked `Oxyde:`):

- Upstream's vsync thread invalidates every window at the display's rate, even with
  nothing to draw. At 240 Hz an idle Oxyde used about 4 % of a core and 4,000 context
  switches a second, minimized or not. It now takes 0.3 % minimized, 0.6 % covered.
- The thread turns every 100 ms at rest. `PlatformWindow::frame_waker` and
  `schedule_frame`, which upstream leaves unset on Windows, bring it back to the
  display's rate for 100 ms at each frame GPUI asks for. Input, a window shown, moved,
  resized or activated and a new window do so for a second (`restores_full_rate`).
- A frame asked for while no window can be presented (minimized, hidden, cloaked by
  another virtual desktop) waits: a wake follows when one can. Uncloaking sends no
  message: the 100 ms bound it.
- A frame asked for during a draw is passed on at its end (`DrawCoordinator`): the draw
  validates its window, which would cancel the invalidation.
- A touchpad gesture and its inertia only advance when the window paints: they keep the
  full rate, as do the 5 s after fingers touch the touchpad
  (`DirectManipulationHandler::needs_updates`).
- A missed wake shows as a frame up to 100 ms late, never as a lost one. From rest, a
  frame comes about 1 ms later than at the full rate.

The tests live in `src/tests/vsync_rest.rs` and run like the atlas ones, with
`rustc --test src/vsync_rest.rs --edition 2024 -o <test.exe>`.

Key presses in the application's modal loops (`src/events.rs`, marked `Oxyde:`): a
registered message, `Oxyde.GpuiModalKeyDown`, gives a `WM_KEYDOWN` to the window as
`translate_accelerator` does in GPUI's own loop, and answers 1 when it was taken. Without it,
Enter, Escape, Backspace or the arrows were dead while Oxyde wrote the files of a drag inside
its own loop (`windows_file_drag/promised.rs`).

Alt+F4 (`src/events.rs`, `closes_window`, marked `Oxyde:`): the handlers see the key, then
Windows always gets it and asks the window to close (`on_window_should_close`), as its close
button does. A prompt that stops every key, so that none reaches what is behind, also stopped
this one. Repeats of a held Alt+F4 are dropped: they would close the window behind.

Opaque windows (`src/directx_renderer.rs`, `set_opaque`, called by
`set_background_appearance` in `src/window.rs`, marked `Oxyde:`): the swap chain of a window
whose background is `Opaque` ignores its alpha. Upstream declares every window premultiplied,
so the desktop compositor blended the whole window over what lies behind it at each frame.
Measured on an Intel UHD at 240 Hz, a 2200 x 1400 window scrolling a list: 78 to 170 ms of GPU
time a second for `dwm.exe` before, 21 after, Oxyde's own time unchanged. Menus, tooltips and
drag images stay premultiplied.

Click counts (`ClickState` in `src/window.rs`, fed by `src/events.rs`, marked `Oxyde:`): a press
counts from one again once the pointer left the place of the press before, as Qt does. Upstream
compares only the places of the presses: two quick drags from one place were a double click, so
panning a zoomed picture twice put it in full screen, and two quick selection rectangles opened
the file they started on.

Digits with Ctrl or Alt (`digit_of_shifted_row` in `src/keyboard.rs`, marked `Oxyde:`): a key of
the top row that types its digit with Shift only, as on AZERTY, is that digit when Ctrl or Alt is
held, as in other applications. Upstream gives the sign it types alone: Ctrl+0 was Ctrl+à. Keys
that type a sign shortcuts use keep it: "-" is on the key of 6 in French. AltGr, which Windows
reports as Ctrl+Alt, changes nothing.
