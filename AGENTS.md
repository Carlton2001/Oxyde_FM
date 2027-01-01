# Oxyde: agent instructions

Native file explorer in Rust, GPUI and Tokio. Documentation: [index](docs/README.md).

## Standing rules

- Keep `cargo check --workspace` free of project warnings.
- While iterating, run `cargo check --workspace` then only the affected test binary with a filter (`cargo test --offline -p oxyde-ui --lib <filter>` for the interface, the same with the package that owns the code elsewhere), not `--all-targets`. Tests that launch an Oxyde executable go through `scripts/test_workers.py`, which passes them its path (see the development guide). Run the `oxyde-integration-tests` binaries (notably the slow `archive_io_pipeline`) only when archive or worker code changes. Run the full suite, `scripts/test-windows.ps1 -Offline`, only before a push and after a cross-cutting change (shared file-engine code, workers, scheduler, `Platform`, dependencies or `Cargo.lock`, toolchain, vendored GPUI); a filter cannot bound those. CI and release tags run it again.
- Before every push, once all is committed, run `python scripts/check-before-push.py` (format, Clippy, RustSec audit, license notices, crate boundaries, documentation) and report what fails. Run it again if the push waits: an advisory may be published meanwhile.
- Write code in rustfmt style and run `cargo fmt` (and `cargo fmt --manifest-path shell/oxyde-file-dialog/Cargo.toml` when it changes) before each commit; `cargo fmt --check` must pass.
- Keep expensive work and file operations off the UI thread.
- System APIs go through the `Platform` trait (`crates/oxyde-platform-api/src/platform/mod.rs`), with implementations and dependencies gated by target. The exception is `oxyde-worker-runtime`, which calls target APIs directly for confined worker initialization and final process exit. Sandbox setup, resource limits, supervision and application cleanup stay with the native implementations.
- Prefer native interactions and left click for primary actions.
- Use the official Lucide SVGs from `lucide-icons/lucide/icons/<name>.svg`, with unmodified paths, at the version pinned in `licenses/dependencies/LUCIDE-SOURCE.txt`; change that version only when the user asks. If the source is unreachable, report it.
- Do not add or change a cursor change unless the user explicitly asks. New interactions keep the default cursor.
- Write commit messages in English. **Every push to GitHub requires an explicit request for that push**, branches and tags included, whatever the tool. A request to change, commit or merge does not authorize it, and an earlier approval does not cover the next push.
- PDFium is not in Git: in a new worktree, before building, copy `pdfium.dll`, `VERSION` and `licenses/` from the main checkout's `vendor/pdfium/` into the worktree's `vendor/pdfium/` (or run `scripts/fetch-pdfium.ps1`, online). Without them, PDFs show no pages and errors follow.
- After changing workers or their shared code, say they must be rebuilt: close Oxyde, `cargo build --offline --workspace --bins`, then `cargo run --offline`. `cargo run` alone does not rebuild the helper executables. The dialog library (`shell/oxyde-file-dialog`) is a package of its own, built with `cargo build --offline --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target`.

## Read before changing

| Area | Reference |
| --- | --- |
| Interface | [UI conventions](docs/architecture/interface/conventions.md), [keyboard](docs/architecture/interface/keyboard.md), [file views](docs/architecture/interface/file-views.md) |
| Menus, tooltips, secondary windows | [Menus and prompts](docs/architecture/interface/windows.md), [main windows](docs/architecture/interface/main-windows.md), [drag and drop](docs/architecture/interface/drag-and-drop.md) |
| Previews, thumbnails, sessions | [Previews](docs/architecture/content/previews.md), [Viewer](docs/architecture/content/viewer.md), [sessions](docs/architecture/content/preview-sessions.md) |
| Archives, confinement, guarantees | [Archives](docs/architecture/content/archives.md), [security limits](docs/security/status.md) |
| Default file manager, Open and Save dialogs, single instance, New submenu, More options | [System integration](docs/architecture/system/integration.md), [dialogs](docs/architecture/system/file-dialogs.md), [menus](docs/architecture/system/menus.md) |
| Final process exit | [Shutdown](docs/diagnostics/shutdown.md) |
| Crates, dependencies between them, installed services | [Workspace](docs/architecture/workspace.md) |
| Module splitting and tests | [Development](docs/guides/development.md) |

## Code organization

- `crates/oxyde-ui/src/app/` owns business state and actions, `components/` composes the interface, `elements/` provides primitives. Business decisions stay in the calling view.
- One identifiable responsibility per module. Facades declare and assemble; they do not accumulate traversals and rendering.
- Aim for 200–800 production lines (rustfmt style). Past 1000, consider splitting before a significant extension, or justify keeping it. Do not split artificially or count tests as production.
- Share a component only when several uses share presentation or behavior. Preserve minimal visibility, GPUI identifiers and lifecycles. Limit refactoring to the change.
- New unit tests go in the module's `tests/` folder, without changing their Rust parent or widening visibility: see the development guide.
- Use semantic colors and the catalogs of all five languages.

GPUI is vendored at a fixed pin in `vendor/gpui`, `vendor/gpui_linux` and `vendor/gpui_windows`, with Oxyde's patches listed in their `README.oxyde.md`.

Syntax highlighting is MDen's `mden-syntax` crate, copied unchanged into `vendor/mden-syntax`: change it in MDen, commit there, then run `scripts/sync-mden-syntax.ps1`. `vendor/mden-syntax/README.oxyde.md` describes the switch to a Git dependency once MDen publishes its releases on GitHub.
