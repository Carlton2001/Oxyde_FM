# Distributing Oxyde on Windows

To build and run for development: [development guide](development.md). Linux: [Linux distribution](linux-distribution.md).

## Logo, icons and cursors

The source logo is `assets/icons/logo_oxyde.svg`. The title bar shows `logo_title.png` (40 px), rendered for 2x screens: GPUI downscales in a single pass and aliases oversized sources. After changing the SVG, regenerate before rebuilding:

```powershell
./scripts/distribution-icon.ps1
```

It uses GPUI's SVG engine to generate `assets/icons/logo.png` for native icons and `assets/icons/oxyde.ico` (16–256 px) for the executable, Explorer, taskbar and installer. Both are kept in Git. Worker icons are independent.

The Viewer cursors (`assets/cursors/search.cur`, `hand-grab.cur`, 32–96 px) come from the Lucide `search` and `hand-grab` SVGs, tinted white with unmodified paths, and are kept in Git. To regenerate, with Node.js and `sharp` (`npm install --no-save sharp`):

```powershell
node scripts/generate-viewer-cursors.cjs
```

## Building

Use Rust MSVC x64 and the Visual C++ Build Tools. Install the license generator once, from the official Windows x64 binary:

```powershell
./scripts/install-cargo-about.ps1
```

This installs `cargo-about` 0.9.2 into `$CARGO_HOME/bin` (or `~/.cargo/bin`), which must be on PATH. It checks pinned SHA-256 hashes of the archive before extraction and of the binary before running it, then its version. A binary with the expected hash is reused without network access. Building locally also works: `cargo install cargo-about --version 0.9.2 --locked --features cli`.

PDF pages are rendered by PDFium, shipped as `pdfium.dll` next to the executables: [vendor/pdfium](../../vendor/pdfium/README.oxyde.md). Fetch the pinned prebuilt library once, online; it is checked against pinned SHA-256 hashes and reused afterwards, and `crates/oxyde/build.rs` copies it next to the executables of each build, so `cargo run` finds it:

```powershell
./scripts/fetch-pdfium.ps1
```

At each release, bump PDFium to the latest `chromium/<build>` of [pdfium-binaries](https://github.com/bblanchon/pdfium-binaries/releases): its security fixes reach users only this way. Change `$build` and both hashes in the script (the archive's from the release asset's digest, the library's after extraction).

Then build:

```powershell
./scripts/build-distribution.ps1 -PortableOnly
```

The script:

- fetches PDFium and regenerates crate licenses from `Cargo.lock` before compiling, even with `-SkipBuild` ([notices](../../licenses/dependencies/README.md); needs network for missing upstream notices);
- builds the dialog library, shipped in the installer only;
- links the C runtime statically and refuses an executable importing a Microsoft DLL;
- prints timings and checks the ZIP's required files.

| Option | Effect |
| --- | --- |
| `-PortableOnly` | ZIP only; otherwise Inno Setup 6.3+ builds the installer from [`oxyde.iss`](../../packaging/README.md) |
| `-SkipBuild` | Reuses release executables |
| `-IsccPath` | Locates Inno Setup |

Executables are not signed.

## Portable version

Extract `target/distribution/output/Oxyde_FM-<version>-x64-portable.zip`, then run `Oxyde_FM/Oxyde_FM.exe`. Keep the three workers, `oxyde-folder-launcher.exe` and `pdfium.dll` next to the executable.

The archive has no `oxyde_file_dialog.dll`: only an installed copy answers the dialogs of other applications. `licenses/syntaxes`, `licenses/dependencies` and `licenses/pdfium` hold grammar, crate, GPUI/Zed, Lucide and PDFium notices, in both distribution formats.

A `data` folder next to the executable turns on portable mode, whatever the working directory. It ships in the ZIP and holds:

- `config.json`: preferences and session state
- `themes.json`: custom themes, kept when preferences are reset or `config.json` is removed
- `volumes.json` and `rename-recipes.json`: names given to volumes, saved rename recipes and the last draft, kept the same way
- `oxyde.log`, possibly `oxyde.previous.log`: diagnostics
- `cache/icons`, `cache/thumbnails`: generated caches and their control files
- `temp`: temporary files and archive/worker workspaces

- `TEMP`, `TMP`, `TMPDIR` point to `data/temp`, children included.
- Installed and Tauri data are neither imported nor modified. An unusable `data` shows an error, with no fallback to AppData.
- Move the whole `Oxyde_FM` folder; stored paths to user files are not rewritten. Removing `data` leaves portable mode.
- A `data` link to a missing target still selects portable mode and refuses to start.
- On FAT32 or exFAT, the sandbox and the archive open cache use the system temporary folder.
- Windows, external tools and requested operations may still leave traces.

## Installer

`Oxyde_FM_<version>_x64-setup.exe` installs per user into `%LOCALAPPDATA%\Programs\Oxyde_FM`, with a Start shortcut, an optional desktop one and an uninstall entry. Identity `Oxyde.GPUI.Windows`; no `data` folder, file association or PATH change.

- Uninstall removes `%LOCALAPPDATA%\Oxyde`, offers to remove `%APPDATA%\Oxyde` (not when silent), and first runs `--restore-folder-handler` to give back folders, menus and dialogs.
- `/UPDATE` skips the pages and restarts Oxyde.
- Temporary: after installing, the Setup removes the Tauri edition and its `com.oxyde.desktop` folders.

## System integration

The default file manager, the Open and Save dialogs and the menus of folders and of the taskbar: [system integration](../architecture/system/integration.md). For packaging: `oxyde-folder-launcher.exe` ships next to the executable in both formats, `oxyde_file_dialog.dll` in the installer only, so a portable copy offers neither option unless it already is the default.

**Updating the dialog library.** A loaded library cannot be replaced but can be renamed: the Setup renames it `.old<date>`, puts a copy back at once, installs the new one, and later setups delete unused copies. Uninstalling while it is loaded leaves one file.

## In-app updates

`crates/oxyde/src/updates.rs` reads `latest.json` of the latest release and verifies the Setup's minisign signature before writing it. Downloads use `Platform::download` (WinHTTP, HTTPS only, bounded). `Platform::installation` names the manifest entry (`windows-x86_64`).

- A check runs 30 s after start; a release is announced at each start until installed, never in portable mode.
- Preferences › About installs: the Setup runs with `/UPDATE /WAITPID=<pid>`, waits up to 60 s for Oxyde to close, then restarts it.
- Portable mode opens the releases page. Linux: [updates](linux-distribution.md#updates).

## Version and tag

```powershell
./scripts/bump-version.ps1 -Version <x.y.z>
```

Bump PDFium first ([Building](#building)), in its own commit. From a clean `main`, the script checks that the version exceeds the current one and that tag `v<x.y.z>` exists neither locally nor on `origin`.

It updates `Cargo.toml` and `Cargo.lock`, commits `Release v<x.y.z>` and creates the annotated tag, without pushing. Publish by hand: `git push origin main v<x.y.z>`. Existing `v1.x` tags belong to the Tauri edition.

## winget

The package `Oxyde.Oxyde` lives in [winget-pkgs](https://github.com/microsoft/winget-pkgs/tree/master/manifests/o/Oxyde/Oxyde). Manifests point to the release Setup (`Scope: user`, `ProductCode: Oxyde.GPUI.Windows_is1`, `PrivacyUrl`: [PRIVACY.md](../../PRIVACY.md)). Each version needs a pull request.

Publishing a release by hand runs `.github/workflows/winget.yml` (not prereleases; `release.yml` cannot, as draft files are not public):

- It runs `komac update Oxyde.Oxyde` with a pinned, hash-checked [Komac](https://github.com/russellbanks/Komac).
- The PR comes from the fork of the `WINGET_TOKEN` account (`release` environment), a classic token with `public_repo` and `workflow`: without `workflow`, GitHub refuses the branch when the fork lags upstream.
- To retry, run the workflow by hand with the tag.

## Automation

| Reusable workflow | Content |
| --- | --- |
| `_tests.yml` | Native suite |
| `_audit.yml` | RustSec audit |
| `_distribution.yml` | Portable tests, Setup, ZIP (artifacts kept 90 days) |

- On `main`, `tests.yml`, `security.yml` (also weekly) and `distribution.yml` call them by changed files. `distribution.yml` runs automatically only on manifest, lockfile, `.cargo/` or distribution action changes.
- The `bump-version.ps1` commit triggers nothing on `main`; its tag runs everything.
- `.github/actions/setup-distribution` pins Rust **1.100.0** and `cargo-about` **0.9.2**, in a dedicated `RUSTUP_HOME`. Update the toolchain there after validating it, and `cargo-about` in its script and the cache key.
- The cache is saved only on the default branch; the release uses none.

### Release

Pushing `v<x.y.z>` starts `release.yml`:

1. Checks the tag against `Cargo.toml`, then runs tests, audit and distribution in parallel.
2. Signs the Setup with minisign (`TAURI_SIGNING_PRIVATE_KEY`, `_PASSWORD`) and verifies it against the compiled-in public key.
3. Signs Linux files and `SHA256SUMS` with GPG ([signatures](linux-distribution.md#signatures)).
4. Writes `latest.json` (the three Windows keys point to the Setup) and creates a **draft** release.

Publishing the draft by hand makes it visible to updaters. If a check fails, re-run the failed jobs of that run.

## Tests

```powershell
./scripts/tests/detect-release-commit.tests.ps1
./scripts/tests/install-cargo-about.tests.ps1 -ArchivePath <cargo-about-0.9.2-x86_64-pc-windows-msvc.tar.gz>
./scripts/tests/setup-distribution.tests.ps1
./scripts/tests/setup-distribution.tests.ps1 -RealToolchain   # real isolated install under target/
```

The installer tests use an unmodified official archive as a local fixture and cover installation, reuse, hash rejection, corrupted caches, interrupted or tampered extraction and cleanup, without touching the user's Cargo install. The setup tests leave the machine's Rustup alone.

Run both `cargo test -p oxyde-platform-api --lib app_paths::tests::` and `cargo test -p oxyde --bin oxyde portable_storage_tests::`. Each filter must run at least one test. The second runs the assembled application, with its configuration and caches, in a separate portable process. Also manually test session, previews, archives and shutdown from a moved folder and a Windows 10/11 USB stick.
