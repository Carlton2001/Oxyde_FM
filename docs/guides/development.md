# Developing and checking Oxyde

On Windows, use Rust MSVC x64 and the Visual C++ Build Tools; on Linux, see [Linux development](linux-development.md) for packages, an isolated profile and checking Windows from Linux. `--offline` commands need dependencies already downloaded; drop the flag the first time.

## Build and run

Close Oxyde before rebuilding its executables:

```powershell
cargo build --offline --bins
cargo run --offline
```

`cargo run` alone does not rebuild workers. Keep the helper executables (the three workers and `oxyde-folder-launcher`) next to the main binary. On Linux, `oxyde-image-worker` and `oxyde-folder-launcher` are empty programs: previews run in a worker of `oxyde` itself. To ship: [distribution](distribution.md).

### Dialog library (Windows)

`cargo build --bins` does not build the library shown in place of the Open and Save dialogs of other applications (`shell/oxyde-file-dialog`, `oxyde_file_dialog.dll`, see [system integration](../architecture/system-integration.md#windows-dialogs-experimental)). It is a package of its own, with its own `Cargo.lock`: it is loaded by other applications and shares nothing with Oxyde's crate. Build it into the same target folder, next to `oxyde.exe` and the launcher, after any change to it, and before testing, since its tests load the library:

```powershell
cargo build --offline --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target
cargo test --offline --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target
```

An application that showed a dialog through a registered debug build keeps `target/debug/oxyde_file_dialog.dll` loaded until it ends, and the build cannot replace it meanwhile (`failed to remove file …oxyde_file_dialog.dll`): close those applications first. Uncheck the option before removing the `target` folder: a registration that points to a missing library leaves applications without a dialog until Oxyde next starts, which removes it.

## Check a change

```powershell
cargo check --offline --locked --all-targets
```

Run the relevant tests and report the scenarios actually discovered, failures and unverified targets. A filter matching no test validates nothing. Compilation, native tests and [visual checks](visual-checks.md) are different things.

For native file operations, use `cargo test --offline --locked -p oxyde-fs --lib systems::file_ops:: -- --test-threads=1`. Its tests install the native platform and `WithoutArchives`. Exercise the same engine with real archives through `cargo test --offline --locked -p oxyde-archive --lib systems::archive_operations:: -- --test-threads=1`. The [worker tests](../../tests/README.md) cover production dispatch.

Use [the worker launcher](../../scripts/test_workers.py) for tests that index archives or run native archive workers. It builds binaries and validates the absolute paths reported by Cargo for the selected target, profile and output directory. With a direct `cargo test` command, put `--target`, `--profile` and `--target-dir` before the separator. Use `python3` on Linux.

```powershell
python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-search --lib commands::search:: -- --test-threads=1
```

The launcher supplies `OXYDE_TEST_ARCHIVE_LIST_WORKER` for listing and indexing and `OXYDE_TEST_ARCHIVE_IO_WORKER` for the split RAR broker. Missing executables fail the tests. The native suites already prepare both paths.

The full Windows suite uses a private TEMP/TMP, compiles all targets, builds binaries explicitly, then runs tests serially and prints the time of each phase:

```powershell
./scripts/test-windows.ps1 -Offline
```

`.github/workflows/tests.yml` uses the same script. Linux uses `scripts/check-linux.sh`: see [Linux development](linux-development.md), which also covers `scripts/check-windows.sh` for compiling the Windows target from Linux.

Native CI uses current stable Rust and the dev profile, with Cargo dependencies restored by a pinned `Swatinem/rust-cache`. This cache is separate from the release distribution cache and saved only after success on the default branch. An Oxyde-only change keeps the dependency key; compiler, manifests, lockfile and Rust configuration are part of it.

## Split without changing behavior

A facade declares private submodules and assembles their results. Name children by responsibility (`details`, `validation`, `thumbnails`), without catch-all modules or circular dependencies. Spread `impl` blocks across children when that keeps state private. Keep helpers local and use targeted re-exports.

When extracting, preserve action types, captures, GPUI identifiers, focus, event propagation, overlay order, geometry, virtualization and task/subscription owners. Work in verifiable steps, within the change's scope.

## Where unit tests go

The native packages compile only for their own OS. Each has a test constructor for the platform. Run `cargo build --offline --bins` before testing sessions that spawn workers. The other OS must discover zero tests. The façade, `oxyde-archive` and `oxyde-fs` each group consumer tests under `native_tests`. The target-specific development dependency enables `test-support` for native fixtures. Keep readers, archive creation and engine tests with those consumers to avoid a dependency cycle.

New tests go in a `tests/` subfolder of the module. The root [`tests/`](../../tests/README.md) folder is for public-interface integration tests. Keep fixtures and helpers near their scenarios.

Moving a file keeps the Rust parent and module name:

```rust
#[cfg(test)]
#[path = "search/tests/content_tests.rs"]
mod content_tests;
```

The extracted file holds the former module's body directly, with no added `mod tests`. Keep target conditions, attributes (`ignore`, Tokio, `should_panic`), assertions, synchronization and cleanup. Do not widen visibility; conditional helpers may stay in the parent.

Check the paths of `include_str!`, `include_bytes!`, `file!` and `#[path]`. Compare test discovery before and after, then compile and run the same available configurations. Do not migrate every small existing block as part of a local task.
