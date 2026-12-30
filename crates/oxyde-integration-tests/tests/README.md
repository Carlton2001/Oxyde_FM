# Integration tests

Tests of public interfaces, each file its own Cargo test binary. Unit tests live in the `tests/` folder of their module: see the [development guide](../../../docs/guides/development.md#where-unit-tests-go).

They link the engine crates without `cfg(test)`, so they exercise the production path, and most launch real workers. Run them through [`scripts/test_workers.py`](../../../scripts/test_workers.py): it builds the executables and passes their absolute paths, as reported by Cargo, in `OXYDE_TEST_OXYDE`, `OXYDE_TEST_IMAGE_WORKER`, `OXYDE_TEST_ARCHIVE_LIST_WORKER` and `OXYDE_TEST_ARCHIVE_IO_WORKER`. A missing or invalid path fails the test; nothing is searched for on disk. Only tests and benchmarks read these variables. On Windows, `./scripts/test-windows.ps1 -Offline` prepares them for the whole suite.

## Focused archive checks

Run on the target OS with its native toolchain and a writable temporary directory. Windows fixtures that change ownership or case sensitivity need full control of the temporary directory, as configured in `scripts/test-windows.ps1`. On Linux, use a filesystem that supports Unix permissions and symlinks, such as ext4 inside WSL2.

After `cargo check --offline --locked --workspace --all-targets`, run the relevant commands from the repository root (`python3` on Linux).

```sh
# Both platforms
cargo test --offline --locked -p oxyde-archive-protocol
cargo test --offline --locked -p oxyde-archive-codec
python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-archive --lib -- --test-threads=1
cargo test --offline --locked -p oxyde-ui --lib archive -- --test-threads=1

# Windows
python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-platform-windows --lib sandbox -- --test-threads=1
python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-integration-tests --test archive_io_worker --test archive_listing_worker --test archive_path_resolution --test archive_io_pipeline -- --test-threads=1

# Linux
python3 scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-platform-linux --lib sandbox -- --test-threads=1
python3 scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-integration-tests --test linux_archive_workers -- --test-threads=1
```

For a single scenario, put its name after the test target and before `--`. Check that the filter ran at least one test. A target built for the wrong OS can report zero tests.

## Archive fixtures

- The archive, ISO reader, framed codec, search, workspace, file operation and Windows disk image tests share the image from `support/iso.rs`. Unit tests use the private `test_iso_image` adapter and include the same source with `#[cfg(test)]` and `#[path]`: a fixture never creates a Cargo dependency on this package.
- Windows platform, file engine and archive tests share `support/windows_reparse.rs`. The Windows-only test adapter resolves PowerShell through Platform. Consumers need the Windows APIs only on that target.
- `oxyde-archive-codec` and `oxyde-archive` include the same in-memory broker from `support/archive_broker.rs` under `cfg(test)`. Round trips and admission checks run in the codec. Disk-backed ISO, 7z CRC, password and large ZIP fixtures stay in `oxyde-archive` and call the public framed entry point.
- `support/archive_index.rs`, `support/archive_conflicts.rs` and `support/rar_sets.rs` hold the kept index, conflict check and split RAR scenarios of both native harnesses. An index is only kept on a local file system with change times (NTFS and ReFS; ext4, Btrfs, XFS, F2FS, bcachefs, ZFS and tmpfs): the temporary directory must lie on one, and not on a container's overlay.
- `support/tree_handles.rs`, for both harnesses too, decodes archives of thousands of tiny files and folders, and lowers the ceiling of the handles they keep by setting most of it aside. Its counters belong to the process: each of its tests runs alone (`test_slots::alone`).
- `support/protected_archives.rs` exercises the installed worker protocols through both native integration harnesses. The harnesses supply the executable and operation helpers.

## Integration targets

| File | Target | Covers |
| --- | --- | --- |
| `archive_io_pipeline.rs` | Windows | Production extraction, creation and mutation through real workers |
| `archive_io_worker.rs` | Windows | Decode/Encode worker protocol, transport and hostile processes |
| `archive_listing_worker.rs` | Windows | Listing worker |
| `archive_path_resolution.rs` | Windows | Resolution of paths inside archives |
| `archive_views.rs` | All | Copies into a stand-in for the view of an archive: its limits, its refusals |
| `linux_archive_workers.rs` | Linux | Production archive path: confined workers, effects in the parent |
| `preview_worker.rs` | Windows | Preview worker transport |
| `search_content_memory.rs` | All | Text search memory; separate binary so allocator counters exclude other suites |
| `search_office.rs` | Windows | Public Office search with its real LPAC worker |
| `transfer_destination_collisions.rs` | Windows | Production transfer planning |

`support/` holds what these binaries pull in with `#[path]`: shared fixtures (`iso.rs`, `seven_crc.rs`), scenario groups, and standalone adversarial programs compiled by the tests and never shipped (`forged_tar_worker.rs`, `sandbox_probe.rs`). `crates/oxyde-platform-windows/src/platform/windows_process_launch.rs` also uses `native_probe.rs`.
