# Developing the Linux version

Linux and Windows share `main` and are released together. System calls go through the `Platform` trait, and code for one system lives in a module gated by target, so that a change for one leaves the other's behavior intact. Touching a shared file requires checking that Windows still compiles (see below).

## Setup on Fedora Workstation

Recent Linux Rust (CI pins 1.100.0; Fedora 44 and later), then:

```bash
sudo dnf install gcc gcc-c++ make pkgconf-pkg-config \
  fontconfig-devel freetype-devel libxkbcommon-devel \
  libxkbcommon-x11-devel libxcb-devel wayland-devel vulkan-loader
```

On physical machines check the Vulkan driver: `mesa-vulkan-drivers` for Intel/AMD, the proprietary driver (RPM Fusion `akmod-nvidia`) for NVIDIA. The GPUI pin and `Cargo.lock` are shared with Windows: do not update them to fix an SDK problem.

## Check and run

```bash
bash scripts/check-linux.sh            # cargo check --locked --workspace --all-targets, warning-free
export CARGO_TARGET_DIR="${XDG_CACHE_HOME:-$HOME/.cache}/oxyde-gpui/target"
cargo build --locked --workspace --bins
```

The full suite is `bash scripts/test-linux.sh`, with `--offline` once the dependencies are downloaded.

It builds in `target/`: run it from a checkout on a Linux filesystem, not from a Windows folder mounted in WSL. Its last pass, `scripts/test-linux-prerequisites.sh`, fails if a sandbox, media or video test skipped its check: it needs bubblewrap, libseccomp, Python, a kernel with Landlock, a sound server and `gst-launch-1.0` with the OpenH264 encoder.

CI runs it on the sandbox tests only, without the sound one.

Run on an **isolated profile** when testing file operations, so configuration, cache, trash and temporary files stay in a disposable folder:

```bash
P=~/oxyde-test; mkdir -p $P/{config,cache,data,tmp}
XDG_CONFIG_HOME=$P/config XDG_CACHE_HOME=$P/cache XDG_DATA_HOME=$P/data TMPDIR=$P/tmp \
  RUST_LOG=info "$CARGO_TARGET_DIR/debug/oxyde"
```

The log goes to `$P/config/Oxyde/oxyde.log` (chosen GPU adapter, decorations). An isolated trash only receives deletions on the same filesystem as `$P`, and **GNOME trash settings (`gsettings`) stay global**. Do not run writes on real data.

`bash scripts/install-linux-desktop.sh --exec <binary> --profile ~/oxyde-test` installs the desktop entry and icon for the user: see [desktop identity](../architecture/system/desktop-identity.md).

`oxyde-image-worker` is an empty `main` on Linux; previews run in a worker of Oxyde itself, confined by bubblewrap and seccomp ([Linux previews](../architecture/content/linux-sandbox.md)).

For worker tests use `python3 scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-search --lib commands::search::` or `-p oxyde-integration-tests --test linux_archive_workers`. The [launcher](development.md#check-a-change) builds the binaries and passes their paths to the tests. WSL works for `check-linux.sh` but validates neither GPU, desktop nor volumes.

Root permission tests run in a user namespace: `unshare --map-auto --map-root-user <test binary> linux_permissions`.

## Checking Windows from Linux

After any shared-file change, check from Linux that Windows compiles:

```bash
bash scripts/check-windows.sh          # cargo xwin check, MSVC target, all targets
```

It catches misplaced `cfg` and broken imports, without linking or running. One-time setup: `sudo dnf install llvm lld clang`, `rustup target add x86_64-pc-windows-msvc`, `cargo install --locked cargo-xwin`, then a first run with `XWIN_ACCEPT_LICENSE=1`, which accepts Microsoft's CRT and SDK license and downloads them (1.2 GB in `~/.cache/cargo-xwin`).

`scripts/llvm-rc-crate-root.sh` makes `llvm-rc` look for resources from each crate root, as on Windows.

Tests still run on Windows: `./scripts/test-windows.ps1 -Offline`, or without rebooting by manually dispatching `tests.yml` on a pushed branch.

## Desktop behavior worth knowing

- Hybrid GPU: at startup, Vulkan drivers of every vendor but the compositor's GPU are excluded (`VK_LOADER_DRIVERS_DISABLE`, `crates/oxyde-platform-linux/src/platform/linux_gpu.rs`). The compositor names that GPU through linux-dmabuf's default feedback, which GPUI and Mesa also follow; a window drawn by another GPU can be refused by it.

  Without that answer (X11, older compositors), only cards whose kernel runtime power state is `suspended` lose their drivers. A user or desktop choice of GPU is left untouched, and applications opened by Oxyde do not inherit this. It keeps a discrete GPU suspended without depending on where screens are wired.
- Rounded corners: `client_decorations` rounds floating corners of client-decorated windows by 10 px, and no corner touching a screen edge. GPUI only clips to rectangles, so a background reaching a corner rounds itself with `inner_corners`.
- Scales: screens report logical size through xdg-output, because `wl_output` gives the next whole scale (1280x800 instead of 2048x1280 for 2560x1600 at 125%). The compositor hides window positions, so only the largest screen bounds a restored size. The minimum size yields on a logical screen too small for it.
- KDE: titled windows request `WindowDecorations::Client` (`oxyde_ui::window_decorations`).
- Drag and drop: an incoming drop is always a copy, since GPUI only negotiates Copy on Wayland and X11; Ctrl and Shift stay with the source. Volumes are told apart by the deepest mount point (`/proc/self/mountinfo`, reread in the background), without resolving symlinks.
- Trash: `trash_transfer_entries` (`linux_trash/transfer.rs`) handles cut, paste and drag out of the trash. The `.trashinfo` record is set aside in `$trash/.oxyde-trash-*.tmp` only once the item has left, and Undo restores it.

  Other applications do not receive these items, as they would split content from its record. Contents of a trashed folder stay refused. Restoring to another filesystem goes through a move. KDE's `ktrashrc` limits and GNOME's cleanup stay theirs; Oxyde sets them and never purges on its own.

## Open points

Not yet verified:

- An external screen plugged into the NVIDIA card of a hybrid laptop while Oxyde runs, and a real external screen with mixed scales (nested KWin ignores fractional scale).
- A real KDE Plasma session: shadows, secondary windows, trash limits.
- A real X11 session: X11 is kept working on a best-effort basis.

Known gaps:

- X11 tooltips are bounded by the window size and can bite a few pixels into the shadow margin (`tooltip/position.rs`).
- Undoing a deletion across filesystems, with no operation to show, is still refused.
- Dragging files to other applications is impossible on X11: GPUI does not offer files there.
- "More options" (Shell menu) is hidden outside Windows.
