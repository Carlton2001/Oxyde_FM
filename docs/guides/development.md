# Developing and checking Oxyde

On Windows, use Rust MSVC x64 and the Visual C++ Build Tools; on Linux, see [Linux development](linux-development.md) for packages, an isolated profile and checking Windows from Linux. `--offline` commands need dependencies already downloaded; drop the flag the first time.

## Build and run

Close Oxyde before rebuilding its executables:

```powershell
cargo build --offline --workspace --bins
cargo run --offline
```

The root manifest is virtual: it only holds the members, the shared versions, the profiles and the GPUI patches. `crates/oxyde` is the application. The helper executables have packages of their own, such as `crates/oxyde-archive-io-worker`: they are default members too, so that `cargo run` shares its compiled crates with the build above, but `cargo run` alone does not rebuild them. Each of these packages embeds its own Windows icon (`crates/platform-native/helper_build.rs`); only `crates/oxyde/build.rs` copies PDFium next to the executables. Keep the helper executables (the three workers and `oxyde-folder-launcher`) next to the main binary. On Linux, `oxyde-image-worker` and `oxyde-folder-launcher` are empty programs: previews run in a worker of `oxyde` itself. To ship: [distribution](distribution.md).

### Dialog library (Windows)

`cargo build --workspace --bins` does not build the library shown in place of the Open and Save dialogs of other applications (`shell/oxyde-file-dialog`, `oxyde_file_dialog.dll`, see [system integration](../architecture/system-integration.md#windows-dialogs-experimental)). It is a package of its own, with its own `Cargo.lock`: it is loaded by other applications and shares nothing with Oxyde's crate. Build it into the same target folder, next to `oxyde.exe` and the launcher, after any change to it, and before testing, since its tests load the library:

```powershell
cargo build --offline --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target
cargo test --offline --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target
```

An application that showed a dialog through a registered debug build keeps `target/debug/oxyde_file_dialog.dll` loaded until it ends, and the build cannot replace it meanwhile (`failed to remove file …oxyde_file_dialog.dll`): close those applications first. Uncheck the option before removing the `target` folder: a registration that points to a missing library leaves applications without a dialog until Oxyde next starts, which removes it.

## Check a change

```powershell
cargo check --offline --locked --workspace --all-targets
```

Run the relevant tests and report the scenarios actually discovered, failures and unverified targets. A filter matching no test validates nothing. Compilation, native tests and [visual checks](visual-checks.md) are different things.

The 21 packages, what each may depend on and the services to install first: [workspace](../architecture/workspace.md). Test the package that owns the code and its consumers, not one alone. After moving code between crates, adding a dependency or changing a manifest, check the graph on the current system:

```powershell
python scripts/workspace/crate_graph.py --check
python scripts/workspace/worker_graph.py
```

`crate_graph.py` prints one line per violation. `crate_graph.py --self-test` and `worker_graph.py --self-test` check the tools themselves.

For native file operations, use `cargo test --offline --locked -p oxyde-fs --lib systems::file_ops:: -- --test-threads=1`. Its tests install the native platform and `WithoutArchives`. Exercise the same engine with real archives through `cargo test --offline --locked -p oxyde-archive --lib systems::archive_operations:: -- --test-threads=1`. The [worker tests](../../crates/oxyde-integration-tests/tests/README.md) cover production dispatch.

Use [the worker launcher](../../scripts/test_workers.py) for tests and benchmarks that launch one of the executables: the integration tests, archive indexing, and the PDF, image, video, media and thumbnail sessions of both platforms. It builds binaries and validates the absolute paths reported by Cargo for the selected target, profile and output directory. With a direct `cargo test` or `cargo run` command, put `--target`, `--profile` and `--target-dir` before the separator. Use `python3` on Linux.

```powershell
python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-search --lib commands::search:: -- --test-threads=1
python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-integration-tests --test archive_listing_worker
python scripts/test_workers.py --offline --profile release -- cargo run --offline --locked -p oxyde-archive --example archive_compression_benchmark -- <folder> zip
```

`crates/oxyde/examples/preview_benchmark.rs` times grid thumbnails and icons on Windows, without the interface: `preview_benchmark <images|pdf|video|icons> <folder> [limit] [rounds] [threads]`, with `oxyde-image-worker.exe`, `pdfium.dll` and a `data` folder beside it.

The launcher supplies `OXYDE_TEST_OXYDE`, `OXYDE_TEST_IMAGE_WORKER`, `OXYDE_TEST_ARCHIVE_LIST_WORKER` and `OXYDE_TEST_ARCHIVE_IO_WORKER`. The application never reads them. A missing or invalid path fails the test or benchmark. Go through the launcher after each change to a worker: with paths exported by hand, `cargo test` alone does not rebuild the executables. The native suites already prepare the four paths.

The full Windows suite uses a private TEMP/TMP, compiles all targets, builds binaries explicitly, then runs tests serially, documentation examples last, and prints the time of each phase:

```powershell
./scripts/test-windows.ps1 -Offline
```

`.github/workflows/tests.yml` uses the same script. On Linux, `bash scripts/test-linux.sh --offline` runs the passes of `linux.yml` and the media tests: see [Linux development](linux-development.md), which also covers `scripts/check-windows.sh` for compiling the Windows target from Linux.

Native CI uses current stable Rust and the dev profile, with Cargo dependencies restored by a pinned `Swatinem/rust-cache`. This cache is separate from the release distribution cache and saved only after success on the default branch. An Oxyde-only change keeps the dependency key; compiler, manifests, lockfile and Rust configuration are part of it.

## Measure performance

The measurement tools of the workspace migration are no longer in the tree. They remain in Git at commit `f9d06b1e`, under `scripts/migration`, with their instructions in `docs/migration/README.md`: release builds and imports, workers and engines, real GPUI frames, build times, and the test inventory. They build exports of a given commit, so run them from a checkout of `f9d06b1e` and adapt their entry points to the code measured.

Link-time optimization was measured with them and is **not enabled**. Clean release builds, `oxyde` executable and time spent drawing a frame compared with 2.3.3 (two series each), on an i9-13900HX, Linux under WSL2:

| | None (current) | Thin | Fat |
| --- | ---: | ---: | ---: |
| Build, Windows / Linux | 184 / 120 s | 220 / 110 s | 423 / 401 s |
| Size, Windows / Linux (stripped) | 55.95 / 69.47 MB | 56.98 / 70.39 MB | 51.20 / 60.87 MB |
| Drawing, Windows | -2.1, +3.3 % | -2.5, -1.0 % | -6.7, -2.7 % |
| Drawing, Linux | -1.0, +2.3 % | -0.8, 0.0 % | -7.3, -8.8 % |

Fat LTO saves 0.1 to 0.2 ms per frame of about 2.5 ms and leaves startup, scrolling and previews unchanged, for builds two to three times longer. Copying, archives and search were not measured with LTO. To try it without editing the manifest, set `CARGO_PROFILE_RELEASE_LTO` to `thin` or `fat`.

## Split without changing behavior

A facade declares private submodules and assembles their results. Name children by responsibility (`details`, `validation`, `thumbnails`), without catch-all modules or circular dependencies. Spread `impl` blocks across children when that keeps state private. Keep helpers local and use targeted re-exports.

When extracting, preserve action types, captures, GPUI identifiers, focus, event propagation, overlay order, geometry, virtualization and task/subscription owners. Work in verifiable steps, within the change's scope.

## Where unit tests go

The native packages compile only for their own OS. Each has a test constructor for the platform. Run tests of sessions that spawn workers through [the launcher](#check-a-change). The other OS must discover zero tests. `crates/platform-native/contract_tests` holds the tests of the shared contract that need an installed service: each native package runs them with its own. `oxyde-ui`, `oxyde-archive` and `oxyde-fs` each group consumer tests under `native_tests`. The target-specific development dependency enables `test-support` for native fixtures. Keep readers, archive creation and engine tests with those consumers to avoid a dependency cycle.

New tests go in a `tests/` subfolder of the module. The [`oxyde-integration-tests`](../../crates/oxyde-integration-tests/tests/README.md) package holds public-interface integration tests. Keep fixtures and helpers near their scenarios.

Moving a file keeps the Rust parent and module name:

```rust
#[cfg(test)]
#[path = "search/tests/content_tests.rs"]
mod content_tests;
```

The extracted file holds the former module's body directly, with no added `mod tests`. Keep target conditions, attributes (`ignore`, Tokio, `should_panic`), assertions, synchronization and cleanup. Do not widen visibility; conditional helpers may stay in the parent.

Check the paths of `include_str!`, `include_bytes!`, `file!` and `#[path]`. Compare test discovery before and after, then compile and run the same available configurations. Do not migrate every small existing block as part of a local task.
