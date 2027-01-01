# Oxyde GPUI Linux patch

Source: `crates/gpui` and `crates/gpui_linux` from Zed v1.31.0, commit
`d62d34e7670e83f6972ce583a54530bab66e8d9e`, the pin of Oxyde's `gpui` and `gpui_platform`.
Upstream source and Apache license are preserved, as for `vendor/gpui_windows`.

The manifests resolve workspace inheritance to the same versions (x11rb's `shape` feature
aside, below) and pinned Git packages, leave out examples, tests, benches and
dev-dependencies, and allow `unexpected_cfgs`, which Zed's workspace does. The `LICENSE-APACHE` symlinks are expanded
to the repository's text.

Local source changes, all marked `Oxyde:`:

- `gpui/src/elements/img.rs`: animated images advance in inactive windows too. A Wayland
  hover popup never becomes active, so GIF and WebP previews stayed on their first frame.
  They stop while the window's frames are not shown (covered, minimized).

- `gpui/src/platform.rs`: `PlatformWindow::reposition_popup`, false by default.
- `gpui/src/window.rs`: `Window::reposition_popup`, which forwards to it.
- `gpui_linux/src/linux/wayland/window.rs`: its Wayland version, which updates the anchored
  popup's rectangle and reuses the existing `xdg_popup.reposition` path. A popup that only
  moved answers its configure with a bare commit instead of a redraw, which measured 20
  moves per second under Mutter 50 (a commit every 49.6 ms, 8.8 ms without the redraw).
  A resized popup holds its frames until the compositor's answer, and its bare commits until
  the new frame is on the surface: `wp_viewport`'s destination changes at the configure, so a
  commit in between would stretch the old buffer to the new size.
- `Window::popup_offset` (all three files): where the compositor put a popup, for converting
  its coordinates to its parent's.
- `gpui_linux/src/linux/wayland/client.rs`: a press closes the grabbing popups that do not
  contain its target, after the press is delivered. A grab leaves the client's own surfaces
  clickable without dismissing the popup.
- `gpui_linux/src/linux/wayland/{client,serial}.rs`: a popup's keyboard grab names the press
  of the key held longest (`SerialTracker::popup_key_serial`), not the latest press. Mutter
  checks the serial at the popup's first commit, against the presses of the keys still down
  and the latest release: once F10 and then Shift were released, the press of F10 no longer
  counted and Shift+F10's menu closed at once.
- `gpui_linux/src/linux/wayland/{client,window}.rs`: a window opened while a popup holds the
  keyboard takes the popup's toplevel as parent. Upstream parents it to nothing, so Properties
  opened from a menu could fall behind the main window. From a popup's leave or closing until
  the next Enter of a known window (`keyboard_return_window`), no window holds the keyboard:
  a window opened then, as after an action's work off the UI thread, takes the toplevel the
  keyboard returns to. Mutter sends the leave and the Enter of a closing submenu's parent on
  surfaces already destroyed, so the leave is read from the window that held the keyboard.
- `gpui_linux/src/linux/wayland/window.rs`: a toplevel gets its `app_id` with its creation.
  Upstream sets it after the renderer's setup, whose Vulkan calls flush the connection: for
  that long, GNOME Shell knew a window without application, and docks and taskbars showed an
  unnamed icon beside the application's own at every launch.
- `gpui_linux/src/linux/wayland/client.rs`: displays report their logical bounds from
  xdg-output. Upstream divides the mode by `wl_output.scale`, the next integer at a fractional
  scale: 2560x1600 at 125 % reported 1280x800 instead of 2048x1280. The outputs are asked
  for theirs as they are bound, so upstream's roundtrip at startup also receives them.

- `PlatformWindow::activate_with_token` (`gpui/src/platform.rs`, `activate` by default),
  `Window::activate_window_with_token` (`gpui/src/window.rs`) and its Wayland version
  (`gpui_linux/src/linux/wayland/window.rs`): presents an xdg-activation token that another
  process received, so the running Oxyde comes forward when a second launch or a
  FileManager1 call hands it a folder. Upstream only requests a new token, which Mutter and
  KWin refuse without a recent input event.

- `WindowOptions::foreign_parent` and `WindowParams::foreign_parent` (`gpui/src/platform.rs`,
  `gpui/src/window.rs`), with `ForeignWindow::{X11, Wayland}`: another process's window, as
  xdg-desktop-portal names it, which the new window opens over, modal to it. X11
  (`gpui_linux/src/linux/x11/window.rs`) sets `WM_TRANSIENT_FOR`, the dialog type and the
  modal state before mapping; Wayland (`gpui_linux/src/linux/wayland/{client,window}.rs`)
  binds `zxdg_importer_v2` (and v1, used when v2 is missing), imports the handle, calls
  `set_parent_of` after any GPUI parent and adds a modal `xdg_dialog_v1`; the import is
  destroyed before the toplevel. A handle of the other protocol is ignored. Upstream has no
  way to parent a window to another process's, which the portal file chooser needs.

- `WindowOptions::parent_window` and `WindowParams::parent_window` (`gpui/src/platform.rs`,
  `gpui/src/window.rs`): the window of the application a floating window or a dialog opens over,
  read by both backends (`gpui_linux/src/linux/{wayland,x11}/client.rs`). Upstream takes the
  window holding the keyboard: a question an operation asked while another application had it
  got no parent, or the operations window, and went behind the main window at the next click.

Reason: GPUI repositions a popup only when it resizes, so a tooltip could not follow the
pointer. Windows and X11 reject anchored popups and are unchanged. When updating GPUI,
compare both copies to the new upstream.
- `gpui_linux/src/linux/wayland/client.rs`: while one of the client's popups holds a grab, a
  held button survives a Leave followed by an Enter on another of its surfaces, and the
  MouseMove synthesized at Enter carries it. Mutter then moves the pointer from the popup to
  its parent with the button still down (Leave and Enter in separate frames) and delivers the
  release to the client; upstream forgot the press, so a menu's scrollbar stopped following
  the pointer as soon as it reached the window beneath. Without a grab, as upstream.
- `gpui/src/window.rs`: a window the pointer leaves (hover status false, from Wayland's Leave
  or Windows' `WM_MOUSELEAVE`) moves its mouse position out of its bounds, so its next frame
  hovers nothing. Upstream kept the last position: a menu left by the pointer, or whose
  scrollbar was released over the window beneath, kept a highlighted row. A GPUI drag in
  progress keeps the position, its preview being drawn there.
- `gpui_linux/src/linux/wayland/{client,window}.rs`: a window's mouse position is the pointer's
  only while the pointer is over it. Upstream gives every window the last location in the
  hovered surface's coordinates, so a submenu opened beside its parent showed a hovered row.
- `PlatformWindow::is_activated` and `on_activated_change` (`gpui/src/platform.rs`, None and
  no-op by default), `Window::is_window_activated` (`gpui/src/window.rs`, keyboard focus where
  the platform returns None, with a deferred refresh and the activation observers run on each
  change) and their Wayland version (`gpui_linux/src/linux/wayland/window.rs`, the toplevel's
  `activated` configure state). Mutter takes the keyboard (`wl_keyboard.leave`) for the length
  of an interactive move while the window stays activated, so a look based on keyboard focus
  went to the backdrop whenever a window was dragged. GTK uses the same state for `:backdrop`.
- `gpui/src/window.rs`: the 30 frames per second cap on inactive windows follows
  `Window::is_window_activated`, not keyboard focus. Mutter takes the keyboard for an
  interactive resize or move, so every window resize was capped.
- `gpui_linux/src/linux/wayland/window.rs`: an interactive-resize configure skipped by the
  once-per-frame throttle keeps its size (`throttled_size`), applied with the window geometry at
  the next frame callback. Upstream acked it and dropped the size, so the window kept a stale
  size until another configure came: wider or narrower than the pointer after a resize.
- `gpui_linux/src/linux/wayland/{client,clipboard}.rs`: a clipboard item with external paths is
  offered as files too, as `text/uri-list`, `x-special/gnome-copied-files` and
  `application/x-kde-cutselection`, each sent in its own format; a text entry whose metadata
  is `cut` marks them as cut. Upstream offered text only, so Oxyde ran `wl-copy` for GNOME's
  format alone, which Dolphin and GTK 4 do not read.
- `gpui_linux/src/linux/wayland/clipboard.rs` and `gpui_linux/src/linux/x11/{client,clipboard}.rs`:
  a clipboard item with an image is offered in the image's format; upstream wrote an empty text.
  Under X11, data over 192 KiB goes in chunks (`INCR`, ICCCM 2.7.2): sent at once, an image over
  the server's request limit stopped the clipboard's thread, and later copies with it.
- `gpui_linux/src/linux/wayland/{client,clipboard}.rs`: the clipboard's offer is kept through
  drags. Upstream held two offers and destroyed the oldest, the clipboard's as soon as a second
  drag entered a window: a paste then read nothing where the compositor does not announce the
  selection again after a drag, as KWin.
- `Platform::clipboard_offers` (`gpui/src/platform.rs`, false by default), `App::clipboard_offers`
  (`gpui/src/app.rs`), `DisplayConnection::clipboard_offers`
  (`gpui_linux/src/linux/{platform,display_connection}.rs`; X11 answers as said below) and its Wayland version (`gpui_linux/src/linux/wayland/{client,clipboard}.rs`): whether another
  client's selection announced a type, from the offer GPUI already tracks, without reading it.
  Oxyde enables Paste for files another file manager copied; upstream only exposes a read.
- `gpui_linux/src/linux/x11/window.rs` and `Cargo.toml` (x11rb's `shape` feature): X11 windows
  implement `set_input_region` with the SHAPE extension's input shape, in device pixels. A
  client-decorated window's shadow then lets clicks through to the window beneath, as GTK
  does on X11; upstream ignored the region there.
- `gpui_linux/src/linux/x11/client.rs`: a key pressed again before its release reports
  `is_held`, as Wayland does. X11's key repeat sends KeyPress again (GPUI already drops the
  KeyRelease that comes with it); upstream marked every press as new, so holding Enter on a
  button of the conflict dialog answered every remaining conflict.
- `gpui/src/elements/div.rs`: `secondary_drag` (`Interactivity` and
  `StatefulInteractiveElement`) lets the secondary button start an element's `on_drag` too,
  for Windows, where right-dragging files asks what to do at the drop. The button is now
  checked before the drag listener is taken: upstream, moving with another button pressed
  lost the listener until the next frame.
- `gpui/src/svg_renderer.rs`: an image an SVG links to by name (`<image href="photo.png">`,
  an absolute path) is not loaded; embedded `data:` images still are, as browsers show an SVG
  image. Upstream read the named file, so previewing an SVG made Oxyde open another file.
- `gpui_linux/src/linux/wayland/client.rs`: writing to the clipboard no longer requires a
  window with pointer or keyboard focus. An action run from a menu popup wrote after the popup
  closed and before the main window's Enter, so the write was silently dropped; the compositor
  still refuses a client without keyboard focus.
- `gpui_linux/src/linux/wayland/window.rs`: dropping a window ends its state's borrow before
  `drop_window`, which reads a closing popup's parents to know where the keyboard returns.
  Upstream calls it with the borrow held, where those parents cannot be read.
- `gpui/src/app.rs` and `gpui/src/app/entity_map.rs`, on every platform: `App::observe_window_scope`
  calls back an entity each time the innermost window being updated changes (opened, drawn,
  dispatching an event, running one of its callbacks), and again when that update ends, with
  the window around it or none; `App::window_in_update` returns that window. Nothing is called
  while the entity is itself being updated. Oxyde renders all its main windows with one
  entity and keeps the fields of the window being worked on in it (`ui/app/main_windows.rs`).

- `ExternalDragPayload::Private` and `FileDropEvent::Cancelled` (`gpui/src/interactive.rs`),
  `gpui/src/{app,window}.rs` and `gpui_linux/src/linux/wayland/client.rs`: a drag only the
  application's own windows take. Under Wayland it leaves its window as a system drag offering
  its type with no data; entering another of the client's windows accepts it and resumes the
  typed drag there (`restore_platform_drag` took it back in its source window only), so drop
  targets work from one window to the next. The source learns whether a drag was cancelled
  (`Cancelled`) or dropped (`Ended`), and is told nothing when the drop closed it. Oxyde drags
  its tabs between main windows this way; upstream ended the drag at the window's edge.
- `ExternalDragPayload::Promised`, `FilePromise`, `PromisedDrop` and `PromisedState`
  (`gpui/src/interactive.rs`, `gpui/src/window.rs`, `gpui/src/platform/test/window.rs`) and
  their Wayland version (`gpui_linux/src/linux/wayland/{client,promised}.rs`): files that exist
  only once dropped. The drag goes to the compositor as it starts, offering `text/uri-list` and
  the types the application answers itself; the client's own windows resume the typed drag, as
  for a private one. A read of the list before the drop is held until the files are written,
  at the drop when a reader waits, or at the first read after it. A receiver that closes its
  reads and leaves is told as abandoned. A read of a type the application answers may be how a
  receiver takes the files another way (`FilePromise::taken_when` then tells, and nothing is
  written), or not, as Plasma reads them all on hover: with such types offered, writing waits
  300 ms after the drop, and a second more when one of them was read.
  A promise that may only be copied (`FilePromise::copying_only`, real files dragged with
  members of archives) offers no move, and the keys held are then not told in the client's
  windows. Upstream offers existing paths only. Tested by `cargo test -p gpui_linux --lib promised`;
  upstream's tests in `linux/platform.rs` are built with `test-support` only.
  Files quickly written (`FilePromise::written_on_hover`) are as soon as an application hovered
  reads their list, which Firefox does then only: `PromisedState::Hovered` until the drop, then
  `Cancelled` when they are dropped on no other application.
- `gpui_linux/src/linux/wayland/file_transfer.rs`, with `client.rs`, `promised.rs` and
  `by_path_only` (`FileDragPaths` and `FilePromise`, `gpui/src/interactive.rs`): dragged files are
  offered as `application/vnd.portal.filetransfer` too, whose data is the key of a transfer
  registered with `org.freedesktop.portal.FileTransfer`, for receivers whose sandbox does not
  show their paths. Upstream offers `text/uri-list` alone. `ashpd`'s own wrapper is not used:
  it misspells the `writable` option.
- `WindowOptions::drag_icon` and `WindowParams::drag_icon` (`gpui/src/platform.rs`,
  `gpui/src/window.rs`) and their Wayland version (`gpui_linux/src/linux/wayland/{client,window}.rs`,
  `WaylandSurfaceState::DragIcon`): a window that waits, with no role and unseen, to be the
  icon of the next drag GPUI hands to the compositor (`wl_data_device.start_drag`), the given
  point of it under the pointer (`wl_surface.offset`, version 5). It draws from then on, at the
  scale of the window holding the keyboard when it opened. With such a window waiting
  (`PlatformWindow::has_drag_icon`), the drag goes to the compositor as it starts, not as it
  leaves its window, so its ghost is the same in the windows and outside, never cut at their
  edge; `App::platform_drag_shows_icon` tells the windows to draw none of it, and
  `App::platform_drag_over` which of the application's windows the pointer is over. The
  pointer events of such a drag carry the keys held. Over the client's own windows the drop
  offer prefers a move, the application choosing itself what its files do there. Upstream
  starts every drag without an icon, so nothing followed the pointer outside the windows.
- `gpui/src/{app,window}.rs` and `gpui/src/elements/div.rs`: a window draws the active drag,
  and the drop styles under it, only while it holds the drag: the window a drag run by the
  platform resumed in, or the window it brings its paths to, or, where the platform can run
  drags (Wayland), the window under the pointer. Every window drew it at its own mouse
  position, which a window the pointer left during a drag keeps, so another window that
  redrew showed a stale copy of the drag there.
- `gpui_linux/src/linux/wayland/{client,window,serial}.rs`: a window asked to activate during
  a drag of the client's own activates once the keyboard comes back, its token naming the
  surface holding the keyboard and the serial of its entry, which Mutter accepts. Mutter takes
  the keyboard and the pointer for a drag, so a token asked then references nothing and only
  marks the window as demanding attention ("is ready"). A new press drops the request.
  A window asked to activate from a menu waits the same way: the token named the menu's
  surface, destroyed before Mutter looks at it, so a tool window already open stayed behind.
  Once the press's surface is gone, the keyboard's entry replaces it. A window asked to
  activate as another closes with the keyboard waits too, if asked within a second, since
  some compositors never send the Leave: a notice gives it back to the question under it.
- `gpui/src/window.rs`, on every platform: `Window::set_last_input_keyboard` counts the last
  input as the keyboard's. A window starts in mouse modality, so the focus ring of a prompt a
  key opened from another window stayed hidden until a key was pressed in it.
- `gpui/src/window.rs`, on every platform: `Window::last_key_was_held` tells an action that its
  key repeats. A field's Escape is an action, without `KeyDownEvent::is_held`: held, it
  declined one after the other the passwords asked for several archives.
- `gpui/src/window.rs` and `gpui/src/elements/div.rs`, on every platform: the element the
  keyboard focuses scrolls into view in the innermost scrolling container drawing it, once per
  focus change, as a browser does (`Window::reveal_focused`, fed by a stack of the containers
  being prepainted). Tab reached controls hidden below a scrolled form's edge and left them
  there. Half a rem stays around the element for its focus ring, and moving toward an end then
  less than a quarter of the viewport away goes on to that end while the element still shows
  whole (`reveal_offset`, public so Oxyde's list cursors follow the same rule). A pointer
  focus, or an element taller than the viewport, scrolls nothing.
- `gpui_linux/src/linux/wayland/client.rs`: a key code past the evdev range wraps to a code with
  no symbol instead of overflowing. WSLg forwards one for input sent without a scan code, which
  panicked a debug build; release builds already wrapped.
- `gpui_linux/src/linux/wayland/client.rs`: modifiers and keys that arrive before any keymap
  are ignored instead of panicking. Sway sends no keymap while its seat has no keyboard, for
  instance once a virtual keyboard (`wtype`) is gone, but still sends the modifiers of a
  keyboard entry.
- `gpui/src/elements/div.rs`, on every platform: a tooltip hidden while its window draws asks
  for one more frame (`refresh_after_hide`). Its visibility check runs in prepaint, where
  `Window::refresh` does nothing, and the frame being drawn still holds the tooltip's request,
  so its view lived until something else redrew the window. Oxyde's tooltips in a surface of
  their own close when that view is released: one stayed shown after the pointer left its
  element in a single move.
- `Platform::clipboard_source` and the `ClipboardSource` trait (`gpui/src/platform.rs`, None by
  default), `App::clipboard_source` (`gpui/src/app.rs`),
  `gpui_linux/src/linux/{platform,display_connection}.rs` and both backends
  (`gpui_linux/src/linux/wayland/{client,clipboard}.rs`, `x11/{client,clipboard}.rs`): the
  clipboard's selection as a handle another thread reads, type by type, with a size limit and
  deadlines (`FileTooLarge`, `TimedOut`), on Wayland from the offer the window received, on X11
  by ICCCM transfers, `INCR` included. Oxyde pastes a copied image as a file with it: upstream
  reads the clipboard on the calling thread only, without a limit, and Wayland's read has no
  overall deadline.
- `Platform::clipboard_types` and `Platform::on_clipboard_change` (`gpui/src/platform.rs`),
  `App::clipboard_types` and `App::on_clipboard_change` (`gpui/src/app.rs`): the types the
  clipboard is offered as, from memory, and when they change. Wayland answers from its offer,
  while a window has the keyboard, and tells each selection and keyboard entry. X11
  (`gpui_linux/src/linux/x11/{client,clipboard}.rs`) watches the clipboard's owner with
  XFixes on the clipboard thread's connection and asks it `TARGETS` once per change, on a
  thread of its own; `clipboard_offers` answers from that. Oxyde enables Paste with them.
- `gpui_linux/src/linux/x11/clipboard.rs`: the size an `INCR` transfer announces is refused at
  once past a bounded read's limit and never reserved whole (upstream looked for it in a
  second read of a property the first had deleted). The clipboard is handed over when its
  last handle drops, counted apart: a source or a reading thread also holds it. The module's
  `oxyde_tests` need an X server; to run them, make the crate a workspace member for the run
  and use `--features x11,wayland,test-support` under `xvfb-run`.
- `digit_of_shifted_row` (`src/linux/platform.rs`): with Ctrl or Alt, a key of the top row that
  types its digit with Shift only (AZERTY) is that digit, unless it types a sign shortcuts use,
  as "-" on the key of 6. Upstream did so for the accented letters alone (`guess_ascii`).
- `gpui/src/{view,window}.rs`, on every platform: a cached view is drawn again when an entity it
  read was notified (`Window::notified_entities`), not only when it holds a notified view, and
  for two more frames after a change (`SETTLING_FRAMES`), since what it draws may follow
  measures its previous frame took, such as how far its contents scroll. Oxyde's root view
  holds the state every part of a window reads, so upstream's cache kept parts that a change
  of that state had made stale. Oxyde caches the bars, the sidebar and the file lists
  (`crates/oxyde-ui/src/app/layout/section.rs`).
- `Window::set_client_opaque_area` (`gpui/src/window.rs`), `PlatformWindow::set_client_opaque_area`
  (`gpui/src/platform.rs`, no-op by default) and its Wayland version
  (`gpui_linux/src/linux/wayland/window.rs`): a window with client side decorations tells the
  compositor where it is opaque, inside its shadow and rounded corners, in the commit of the
  frame drawn so. Upstream declares nothing for such a window, whose shadow is transparent:
  Mutter then drew what lies behind and blended the whole window over it, 2.0 to 2.4 ms of GPU
  time per frame against 1.2 to 1.3 ms, at 2560x1600 on an Intel integrated GPU.
- `PopupRenderers` (`gpui_linux/src/linux/wayland/{client,window}.rs`): the renderers of closed
  popups, three at most, without surface nor image, serve the next ones. Upstream creates one
  for each popup, which compiles every shader on the drawing thread: 15 to 27 ms at each menu,
  submenu and tooltip.
- `gpui_linux/src/linux/{wayland,x11}/client.rs`: a press counts from one again once the pointer
  left the place of the press before, as Qt does. Upstream compares only the places of the
  presses, so two quick drags from one place were a double click (see
  `vendor/gpui_windows/README.oxyde.md`).
