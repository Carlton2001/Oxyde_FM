# Scripts

| Script | Purpose |
| --- | --- |
| `check-before-push.py` | The quick checks of CI, in about half a minute: format, Clippy, RustSec audit, license notices, crate boundaries, `mden-syntax`, documentation. Run it before every push |
| `test-windows.ps1` | Full native Windows suite, also used by CI |
| `test-linux.sh` | Full native Linux suite: the passes of CI, plus the media tests its runner cannot run |
| `test-linux-prerequisites.sh` | Linux tests that return early where a tool is missing, failing if one did |
| `check-linux.sh` | Warning-free `cargo check` on Linux |
| `check-windows.sh`, `llvm-rc-crate-root.sh` | Compile the Windows target from Linux |
| `show-file-chooser.sh` | Show the running Oxyde's Open and Save chooser through its portal interface, without another application |
| `install-linux-desktop.sh` | Install the desktop entry and icon for the user |
| `build-distribution.ps1` | Windows portable ZIP and installer |
| `build-linux-packages.sh`, `linux-third-party-notices.py`, `rpm-license.py` | RPM and DEB packages |
| `bump-version.ps1`, `detect-release-commit.ps1`, `write-update-manifest.ps1` | Version commit and tag, CI detection, updater manifest |
| `sign-linux-release.sh`, `check-updater-signature.sh` | Release job: GPG signatures of Linux files and `SHA256SUMS`, check of the Setup's minisign signature |
| `distribution-icon.ps1`, `generate-viewer-cursors.cjs` | Regenerate icons and cursors kept in Git |
| `check-mden-syntax.py` | Compare `vendor/mden-syntax` with its commit of MDen on GitHub and announce a newer crate; both full suites start with it |
| `sync-mden-syntax.ps1` | Copy MDen's `mden-syntax` crate into `vendor/mden-syntax` |
| `install-cargo-about.ps1`, `update-third-party-licenses.ps1`, `third-party-notices.hbs` | License notices |
| `check-docs.py` | Links, anchors and paragraph length of the documentation ([rules](../docs/STYLE.md)) |
| `audit-security.ps1`, `install-cargo-audit.ps1` | RustSec audit |
| `workspace/crate_graph.py`, `workspace/worker_graph.py`, `workspace/crate-map.toml` | Check the references of the code and the packages Cargo resolves against the [workspace boundaries](../docs/architecture/workspace.md) |

`tests/` holds PowerShell tests of these scripts, and `tests/install-sim/` simulates `packaging/linux/install.sh` on chosen systems.

Guides: [development](../docs/guides/development.md), [Linux development](../docs/guides/linux-development.md), [Windows distribution](../docs/guides/distribution.md), [Linux distribution](../docs/guides/linux-distribution.md), [audit](../docs/security/dependencies.md).

`update-third-party-licenses.ps1` and `third-party-notices.hbs` are hashed in `licenses/dependencies/inputs.json`: changing them requires regenerating the notices.
