# Distributing Oxyde on Linux

RPM and DEB packages and a per-user archive are built and tested in CI. The Windows side has [its own guide](distribution.md). Packaging sources: [`packaging/`](../../packaging/README.md).

## Build

```bash
bash scripts/build-linux-packages.sh --rpm   # on Fedora
bash scripts/build-linux-packages.sh --deb   # anywhere: podman outside Ubuntu 24.04
bash scripts/build-linux-packages.sh --tar   # per-user archive, same image as the DEB
```

Files and their SHA-256 land in `target/linux-packages/output`.

- Beyond the [development dependencies](linux-development.md#setup-on-fedora-workstation), Fedora needs `rpm-build`, `desktop-file-utils`, `appstream`, `python3` and `cargo-about` 0.9.2 (`--features cli`).
- The DEB and archive build in `packaging/linux/debian/Containerfile` (`target/ubuntu-24.04`). `lintian` errors stop the build.
- `--skip-build` reuses executables; `--offline` keeps previous notices, as a Linux cache lacks other targets' crates.
- Packages need a system at least as recent as the builder: Fedora 44+ (RPM), Ubuntu 24.04+ and Debian 13+ (DEB), glibc 2.39+ (archive).
- x86-64 only, no repository, by choice.

## Signatures

Linux files are signed with Oxyde's own GPG key: `Oxyde (package signing) <carlton2001@gmail.com>`, Ed25519, fingerprint `F9D7 6B9E 3BED D5EA CC9C  FE7D AC2E 961F 3202 9706`, public key in `packaging/linux/signing/oxyde-packages.asc`. The release job runs `scripts/sign-linux-release.sh` (`OXYDE_GPG_PRIVATE_KEY`, `OXYDE_GPG_PASSPHRASE`):

- signs the RPM header;
- writes detached `.asc` files for the archive, DEB and RPM, carried by `latest.json`;
- writes one `SHA256SUMS` of all release files and signs it, which covers the DEB;
- checks every signature before the release is created.

To verify by hand:

```bash
gpg --import oxyde-packages.asc
gpg --verify SHA256SUMS.asc SHA256SUMS && sha256sum --ignore-missing -c SHA256SUMS
```

The key is also compiled into Oxyde (`crates/oxyde-platform-linux/src/platform/linux_signature.rs`, fingerprint pinned) and written into `install.sh`; tests check both copies against the committed file.

## Per-user installation

`packaging/linux/install.sh` is the single entry point, published with each release:

```bash
curl -fsSL https://github.com/Carlton2001/Oxyde_FM/releases/latest/download/install.sh | bash
```

The script downloads and checks `SHA256SUMS` and its signature with `gpgv` (checksums alone without it), then each file.

| System | What it installs |
| --- | --- |
| Debian, Ubuntu | The DEB through `apt`, which alone gets the AppArmor profile |
| Others, image-based included | `~/.local/lib/oxyde/<version>`, `current` link, `~/.local/bin/oxyde`, desktop entry (`X-Oxyde-Install=user`), icons, metadata; no root |

Per-user rules:

- The replaced version and any version still running are kept. Reinstalling moves the old one to `.retired-*`, removed once unused.
- No `data` folder, which would make Oxyde portable.
- It then lists missing dependencies with their feature and command, and offers to run it. Codecs are left to the user.
- Blocking problems (platform, download tool, release, signature) are checked before any question.

### Menu and options

On a terminal, an arrow-key menu offers install, update, reinstall, uninstall or quit; the last choice of each question is harmless. `--yes`, `--set-default`, `--update`, `--uninstall` act without menu. Without a terminal, questions are answered no unless `--yes`. Colors never with `NO_COLOR`.

On Ubuntu, an archive install first proposes the DEB instead (AppArmor).

| Option | Effect |
| --- | --- |
| `--version X.Y.Z` | Version offered |
| `--archive FILE` or folder | Offline install |
| `--set-default` | Default application for folders |
| `--uninstall` | Also removes cache and associations; asks about `~/.config/Oxyde` (`--purge` deletes it), never while a system package shares it |
| `--update` | Used by Oxyde |

Uninstalling waits until no Oxyde of the user runs (after 15 s it names processes; `q` cancels), then takes the lock `~/.local/lib/oxyde/.lock` and checks again, since an update restarts Oxyde.

Before publishing a change to the script, run `scripts/tests/install-sim/`.

## Updates

The flow is Windows' ([in-app updates](distribution.md#in-app-updates)); `crates/oxyde-platform-linux/src/platform/linux_update.rs` tells installations apart from the resolved executable:

| Executable | `Platform::installation` | Notification and Preferences › About |
| --- | --- | --- |
| `~/.local/lib/oxyde/<version>/bin/oxyde`, beside a `current` link | `SelfUpdating`, entry `linux-x86_64` | installs |
| `/usr/bin/oxyde`, listed by dpkg | `Package`, entry `linux-x86_64-deb` | downloads the DEB in the browser |
| `/usr/bin/oxyde`, another package | `Package`, entry `linux-x86_64-rpm` | downloads the RPM in the browser |
| anything else, such as `target/` | `Unmanaged` | no check, no row |

`latest.json` carries the three Linux entries with the base64 of each file's `.asc`; Tauri clients ignore them. A release without a Linux entry is no update for a per-user installation, and a package without its entry gets the release page.

Installing:

1. Downloads the archive with `curl` or `wget` (`linux_download.rs`: HTTPS only, `~/.curlrc` ignored, bounded).
2. Verifies the GPG signature and fingerprint with `gpgv` and a private keyring; without `gpgv`, the update fails.
3. Extracts the new `install.sh` and runs `install.sh --archive <file> --update` with `HOME` of the running copy. These two options are a contract between releases.
4. A detached `sh` waits for Oxyde to exit, then starts `current/bin/oxyde`.

## Package contents

- `/usr/bin`: `oxyde`, `oxyde-archive-list-worker`, `oxyde-archive-io-worker`, side by side because Oxyde looks for them next to its executable. `oxyde-image-worker` and `oxyde-folder-launcher` are empty on Linux and not shipped.
- Desktop entry, hicolor icons (SVG and PNG 16–512), AppStream metadata. PNGs are kept in Git and regenerated with the other logo variants: `cargo run --offline --locked -p oxyde --example generate_application_icons`.
- License and third-party notices, regenerated at each build by `scripts/linux-third-party-notices.py`, the counterpart of `update-third-party-licenses.ps1`; the file in Git stays the Windows one. The RPM `License` field is computed by `scripts/rpm-license.py` from crates linked on Linux and embedded resources.
- `StartupNotify=false`: GPUI does not consume the startup token, and GNOME would keep the busy cursor until its timeout.

No RPM scriptlets: Fedora's package triggers refresh the desktop and icon caches, including on Silverblue where only `/usr` is delivered.

## Dependencies

GIO, libseccomp, Vulkan, Wayland, Fontconfig, poppler and GStreamer load at runtime, so packaging tools only find `libxcb`, `libxkbcommon` and libc. The rest is declared by hand:

| Role | Fedora | Debian/Ubuntu | Level |
| --- | --- | --- | --- |
| Decoder confinement | `bubblewrap`, `libseccomp` | `bubblewrap`, `libseccomp2` | required |
| GIO and trash settings | `libgio-2.0.so.0` (`glib2`) | `libglib2.0-0t64`, `libglib2.0-bin` | required |
| Rendering | `vulkan-loader`, `mesa-vulkan-drivers` (lavapipe fallback) | `libvulkan1`, `mesa-vulkan-drivers` | required |
| Windows and fonts | `libwayland-client`, `libfontconfig`, `default-fonts-core-sans` | `libwayland-client0`, `libfontconfig1`, a system font | required |
| Opening in another application | `xdg-utils` | `xdg-utils` | required |
| PDF | `poppler-glib` | `libpoppler-glib8t64` | recommended |
| Video and audio | `gstreamer1-plugins-base`, `-good` | `gstreamer1.0-plugins-base`, `-good`, `libgstreamer-plugins-base1.0-0` | recommended |
| Network | `gvfs`, `gvfs-fuse`, `gvfs-smb` | `gvfs`, `gvfs-fuse`, `gvfs-backends` | recommended |
| Phones and cameras | `gvfs-mtp`, `gvfs-gphoto2`, `gvfs-afc` (iPhone) | `gvfs-backends` | recommended |
| Volumes | `udisks2` | `udisks2` | recommended |

Confinement is required because Oxyde otherwise decodes without it, with only a log warning. Each recommended item removes only its own feature.

## Ubuntu and AppArmor

Ubuntu 23.10+ denies user namespaces to programs without an AppArmor profile allowing them: bubblewrap fails and decoders would run unconfined. As Ubuntu does for Nautilus, the DEB installs `/etc/apparmor.d/io.github.Carlton2001.Oxyde`, an `unconfined` profile attached to `/usr/bin/oxyde` that only adds `userns`.

It applies to that path only: an Oxyde run from elsewhere stays unconfined on Ubuntu. The profile is unloaded on removal and the file deleted on purge. A system without the restriction (Debian) does not need it.

Without the profile the log shows `bwrap: loopback: Failed RTM_NEWADDR` and "Preview workers run without a sandbox".

## Opening a folder

`Exec=oxyde %U` and `MimeType=inode/directory` put Oxyde in "Open With" without making it the default handler. Received locations are parsed in `crates/oxyde-platform-linux/src/platform/linux_startup.rs`: a file stands for its folder, `file://` URIs are decoded, other schemes stay URIs for GIO.

The single instance, the default file manager (`org.freedesktop.FileManager1`) and the portal's file chooser: [system integration](../architecture/system/integration.md). `install.sh --uninstall`, and removing the DEB from its menu, give folders and dialogs back as unchecking the options does.

## Continuous integration

`.github/workflows/linux.yml`, on `main` and its PRs:

- **tests** on `ubuntu-24.04`: warning-free compile, full suite, then the `preview_jobs` tests of `oxyde-ui` separately, whose 2 s timeouts fail when the whole suite loads the machine. The AppArmor restriction is lifted so confinement tests run.
- **distribution**, `_linux-distribution.yml`, also run by `release.yml`: on `ubuntu-24.04`, builds the DEB and the archive from the same executables, installs the DEB, installs the archive twice for a user then removes it; in a `fedora:44` container, builds and installs the RPM. Signing happens only in the release job.

Rust is pinned to 1.100.0 and `cargo-about` verified by hash. Containers forbid bubblewrap, so they do not exercise confinement.
