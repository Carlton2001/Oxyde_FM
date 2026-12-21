# Integration tests

Tests of public interfaces, each file its own Cargo test binary. Unit tests live in the `tests/` folder of their module: see the [development guide](../docs/guides/development.md#where-unit-tests-go).

Most link the library without `cfg(test)` and launch real workers, so rebuild first: `cargo build --offline --bins`. On Windows, prefer `./scripts/test-windows.ps1 -Offline`.

## Focused archive checks

Run on the target OS with its native toolchain and a writable temporary directory. Keep the workers beside the application. Windows fixtures that change ownership or case sensitivity need full control of the temporary directory, as configured in `scripts/test-windows.ps1`. On Linux, use a filesystem that supports Unix permissions and symlinks, such as ext4 inside WSL2.

After `cargo check --offline --locked` and the binary build, run the relevant commands from the repository root.

```sh
# Both platforms
cargo test --offline --locked -p oxyde-archive-protocol
cargo test --offline --locked -p oxyde-archive-codec
cargo test --offline --locked --lib archive -- --test-threads=1
cargo test --offline --locked --lib sandbox -- --test-threads=1
cargo test --offline --locked --bin oxyde archive -- --test-threads=1

# Windows
cargo test --offline --locked --test archive_io_worker --test archive_listing_worker --test archive_path_resolution --test archive_io_pipeline -- --test-threads=1

# Linux
cargo test --offline --locked --test linux_archive_workers -- --test-threads=1
```

For a single scenario, put its name after the test target and before `--`. Check that the filter ran at least one test. A target built for the wrong OS can report zero tests.

## Archive fixtures

- The archive, ISO reader, framed codec, search, workspace, file operation and Windows disk image tests share the image from `support/iso.rs`. Unit tests use the private `test_iso_image` adapter. Include the same source with `#[cfg(test)]` and `#[path]` as consumers leave the root package.
- Windows platform, file engine and archive tests share `support/windows_reparse.rs`. The Windows-only test adapter resolves PowerShell through Platform. Consumers need the Windows APIs only on that target.
- The codec and the façade include the same in-memory broker from `support/archive_broker.rs` under `cfg(test)`. Round trips and admission checks run in the codec. Disk-backed ISO, 7z CRC, password and large ZIP fixtures stay in the façade and call the public framed entry point.
- `support/protected_archives.rs` exercises the installed worker protocols through both native integration harnesses. The harnesses supply the executable and operation helpers.

## Integration targets

| File | Target | Covers |
| --- | --- | --- |
| `archive_io_pipeline.rs` | Windows | Production extraction, creation and mutation through real workers |
| `archive_io_worker.rs` | Windows | Decode/Encode worker protocol, transport and hostile processes |
| `archive_listing_worker.rs` | Windows | Listing worker |
| `archive_path_resolution.rs` | Windows | Resolution of paths inside archives |
| `linux_archive_workers.rs` | Linux | Production archive path: confined workers, effects in the parent |
| `preview_worker.rs` | Windows | Preview worker transport |
| `search_content_memory.rs` | All | Text search memory; separate binary so allocator counters exclude other suites |
| `search_office.rs` | Windows | Public Office search with its real LPAC worker |
| `transfer_destination_collisions.rs` | Windows | Production transfer planning |

`support/` holds what these binaries pull in with `#[path]`: shared fixtures (`iso.rs`, `seven_crc.rs`), scenario groups, and standalone adversarial programs compiled by the tests and never shipped (`forged_tar_worker.rs`, `sandbox_probe.rs`). `crates/oxyde-platform-windows/src/platform/windows_process_launch.rs` also uses `native_probe.rs`.
