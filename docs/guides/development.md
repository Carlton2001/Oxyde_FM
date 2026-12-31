# Developing and checking Oxyde

Windows needs Rust MSVC x64 and the Visual C++ Build Tools; Linux setup is in [Linux development](linux-development.md). Drop `--offline` the first time, to download dependencies.

## Build and run

Close Oxyde before rebuilding its executables.

```powershell
cargo build --offline --workspace --bins
cargo run --offline
```

- The root manifest is virtual; `crates/oxyde` is the application.
- `cargo run` alone does not rebuild the helper executables (three workers and `oxyde-folder-launcher`). Keep them next to the main binary.
- Each helper embeds its own icon (`crates/platform-native/helper_build.rs`); only `crates/oxyde/build.rs` copies PDFium.
- On Linux, `oxyde-image-worker` and `oxyde-folder-launcher` are empty. To ship: [distribution](distribution.md).

### Dialog library (Windows)

`shell/oxyde-file-dialog` ([Windows dialogs](../architecture/system/file-dialogs.md#windows-dialogs-experimental)) has its own `Cargo.lock` and is not built by the workspace. Build it into the same target folder after any change and before testing, since its tests load it:

```powershell
cargo build --offline --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target
cargo test --offline --manifest-path shell/oxyde-file-dialog/Cargo.toml --target-dir target
```

- Applications that loaded a debug build keep the DLL locked: close them first.
- Uncheck the option before deleting `target`, or applications have no dialog until Oxyde next starts.

## Check a change

```powershell
cargo check --offline --locked --workspace --all-targets
```

Report the scenarios actually run, failures and unverified targets. A filter matching no test validates nothing. Compilation, native tests and [visual checks](visual-checks.md) are different things.

Test the package that owns the code and its consumers ([workspace](../architecture/workspace.md)). After moving code, adding a dependency or changing a manifest:

```powershell
python scripts/workspace/crate_graph.py --check
python scripts/workspace/worker_graph.py
```

Both tools have `--self-test`.

| Scope | Command |
| --- | --- |
| Native file operations | `cargo test --offline --locked -p oxyde-fs --lib systems::file_ops:: -- --test-threads=1` |
| Same engine with real archives | `cargo test --offline --locked -p oxyde-archive --lib systems::archive_operations:: -- --test-threads=1` |
| Production dispatch | [worker tests](../../crates/oxyde-integration-tests/tests/README.md) |

### Tests that launch an executable

Use [`scripts/test_workers.py`](../../scripts/test_workers.py) (`python3` on Linux) for integration tests, archive indexing and preview sessions. It builds the binaries and supplies `OXYDE_TEST_OXYDE`, `OXYDE_TEST_IMAGE_WORKER`, `OXYDE_TEST_ARCHIVE_LIST_WORKER` and `OXYDE_TEST_ARCHIVE_IO_WORKER`. The application never reads them.

- Put `--target`, `--profile`, `--target-dir` before the `--`.
- Go through it after each worker change: `cargo test` alone does not rebuild them.

```powershell
python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-search --lib commands::search:: -- --test-threads=1
python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-integration-tests --test archive_listing_worker
python scripts/test_workers.py --offline --profile release -- cargo run --offline --locked -p oxyde-archive --example archive_compression_benchmark -- <folder> zip
```

`crates/oxyde/examples/preview_benchmark.rs` times grid thumbnails and icons on Windows: `preview_benchmark <images|pdf|video|icons> <folder> [limit] [rounds] [threads]`, with `oxyde-image-worker.exe`, `pdfium.dll` and a `data` folder beside it.

### Full suite

```powershell
./scripts/test-windows.ps1 -Offline
```

It uses a private `TEMP`, compiles all targets, builds binaries, runs tests serially and documentation examples last, with timings; `tests.yml` uses it. On Linux: `bash scripts/test-linux.sh --offline` ([Linux development](linux-development.md)).

Native CI uses current stable Rust and the dev profile, with a dependency cache saved only on the default branch.

## Measure performance

- For the interface, compare instructions per frame while scrolling, on a release build: the same list gives the same number within 2 %. Milliseconds and frames per second follow the processor's frequency and vary by a third between two runs.
- Check a drawing change by comparing screenshots before and after, pixel for pixel, at a fractional scale.
- Link-time optimization is **not enabled**: fat LTO saves 0.1 to 0.2 ms per frame and about 4 to 9 MB, for builds two to three times longer. To try it, set `CARGO_PROFILE_RELEASE_LTO` to `thin` or `fat`.

## Split without changing behavior

- A facade declares private submodules and assembles results. Name children by responsibility, without catch-all modules or cycles.
- Spread `impl` blocks when that keeps state private.
- Preserve action types, captures, GPUI ids, focus, event propagation, overlay order, geometry, virtualization and task owners.

## Where unit tests go

- New tests go in the module's `tests/` folder. Public-interface tests go in `oxyde-integration-tests`.
- Native packages compile only for their OS; the other OS must discover zero tests.
- `crates/platform-native/contract_tests` holds shared contract tests, run by each native package.
- `oxyde-ui`, `oxyde-archive`, `oxyde-fs` group consumer tests under `native_tests`, with `test-support` as a target-specific dev dependency. Keep reader, creation and engine tests there to avoid cycles.

Moving tests keeps the Rust parent and module name:

```rust
#[cfg(test)]
#[path = "search/tests/content_tests.rs"]
mod content_tests;
```

The file holds the module body directly, without `mod tests`. Keep conditions, attributes, assertions and cleanup, and do not widen visibility. Check `include_str!`, `include_bytes!`, `file!` and `#[path]`, and compare test discovery before and after.
