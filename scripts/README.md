# Scripts

| Script | Purpose |
| --- | --- |
| `test-windows.ps1` | Full native Windows suite, also used by CI |
| `check-linux.sh` | Warning-free `cargo check` on Linux |
| `check-windows.sh`, `llvm-rc-crate-root.sh` | Compile the Windows target from Linux |
| `show-file-chooser.sh` | Show the running Oxyde's Open and Save chooser through its portal interface, without another application |
| `install-linux-desktop.sh` | Install the desktop entry and icon for the user |
| `build-distribution.ps1` | Windows portable ZIP and installer |
| `build-linux-packages.sh`, `linux-third-party-notices.py`, `rpm-license.py` | RPM and DEB packages |
| `bump-version.ps1`, `detect-release-commit.ps1`, `write-update-manifest.ps1` | Version commit and tag, CI detection, updater manifest |
| `sign-linux-release.sh`, `check-updater-signature.sh` | Release job: GPG signatures of Linux files and `SHA256SUMS`, check of the Setup's minisign signature |
| `distribution-icon.ps1`, `generate-viewer-cursors.cjs` | Regenerate icons and cursors kept in Git |
| `sync-mden-syntax.ps1` | Copy MDen's `mden-syntax` crate into `vendor/mden-syntax`, or with `-Check` compare the copy |
| `install-cargo-about.ps1`, `update-third-party-licenses.ps1`, `third-party-notices.hbs` | License notices |
| `audit-security.ps1`, `install-cargo-audit.ps1` | RustSec audit |
| `migration/crate_graph.py`, `migration/crate-map.toml` | Workspace migration: target crate of every item and check of the dependency graph, see [docs/migration](../docs/migration/README.md) |
| `migration/test_inventory.py`, `migration/test-linux.sh`, `migration/worker_graph.py` | Opt-in native test inventories (Windows: `test-windows.ps1 -Offline -Inventory DIR`) and GPUI checks for extracted packages |
| `migration/release_probe.py`, `migration/runtime_perf.py`, `migration/runtime_check.py` | Native release imports and repeatable worker and engine measurements, see [migration instructions](../docs/migration/README.md) |
| `migration/build_perf.py`, `migration/ui_perf.py`, `migration/baseline_check.py` | Time clean and incremental builds and real GPUI frames in temporary exports of HEAD, see [migration instructions](../docs/migration/README.md) |

`tests/` holds PowerShell tests of these scripts, and `tests/install-sim/` simulates `packaging/linux/install.sh` on chosen systems.

Guides: [development](../docs/guides/development.md), [Linux development](../docs/guides/linux-development.md), [Windows distribution](../docs/guides/distribution.md), [Linux distribution](../docs/guides/linux-distribution.md), [audit](../docs/security/dependencies.md).

`update-third-party-licenses.ps1` and `third-party-notices.hbs` are hashed in `licenses/dependencies/inputs.json`: changing them requires regenerating the notices.
