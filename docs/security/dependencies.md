# Retained dependencies and audit

User decision: keep `paste 1.0.15`, `ttf-parser 0.25.1`, `bincode 1.3.3`, `zvariant 5.15.1`, `zvariant_derive 5.15.1`, `zbus_names 4.3.5` and `chrono 0.4.45` until a concrete reason justifies migrating. A maintenance advisory does not prove a vulnerability; it stays visible.

| Dependency | Use | Migration path |
| --- | --- | --- |
| `paste` | Compile-time macro in `lofty` (Oxyde's audio metadata, `crates/oxyde-preview/src/utils/audio_metadata.rs`); OpenEXR no longer takes it since `exr` 1.74.3 dropped `pulp` | A `lofty` release that drops it (0.25.5 still uses it). Do not remove audio metadata to hide it |
| `ttf-parser` | GPUI glyph checks, and `fontdb` 0.23 through GPUI's `cosmic-text` | Fontations/`skrifa`, with a GPUI update that adopts it, checking API and rendering changes |
| `bincode` | Syntect's bundled syntax dumps (`default-syntaxes`) and two-face's, through `mden-syntax` | A Syntect release that drops it, which two-face would follow; Oxyde does not call it directly |
| `zvariant`, `zvariant_derive`, `zbus_names` | zbus 5 on Linux only: Oxyde's D-Bus calls (UDisks2, single instance, FileManager1, the portal's file chooser) and GPUI's Linux backend (ashpd, AccessKit, oo7) | zbus 6, which merges them as its `wire` module, once GPUI's Linux backend adopts it; moving Oxyde alone would add a second zbus. A broad `cargo update` does the same through `notify-rust` 4.19, which takes zbus 6: keep `notify-rust` 4.18 until then |
| `chrono` | Oxyde's dates: file times, date groups, advanced search filters and calendar, ZIP times, Linux trash; also GPUI, Zed crates and `zip` through the feature Oxyde enables | `jiff`, already in the graph through `env_logger` and `trash` (5.4 dropped `chrono`), once GPUI drops `chrono`; `zip` offers a `jiff` feature instead. Migrating Oxyde alone would keep both |

Adding an alternative to the manifest does not replace an indirect dependency. Do not implicitly introduce a GPUI fork or Git source to clear advisories. The lockfile may contain packages absent from the active graph: do not confuse the two inventories.

## Accepted vulnerability

`RUSTSEC-2026-0724`, zbus 5.19.0, accepted on 2026-12-27: a D-Bus message with an unknown header field makes zbus stop reading its connection.

- **Windows**: not affected, zbus is not compiled. The audit reports it because it reads the whole `Cargo.lock`.
- **Linux**: a local program allowed to send messages to Oxyde can cut one of its D-Bus connections. The single instance, the portal's file chooser or drive tracking may then stop answering until Oxyde restarts. The advisory reports no effect on confidentiality or integrity.
- **No usable fix**: only zbus 6.9.0 corrects it, and GPUI's Linux backend requires zbus 5 (AccessKit, atspi). A backport is requested in [z-galaxy/zbus#2264](https://github.com/z-galaxy/zbus/issues/2264).

`scripts/audit-security.ps1` ignores this advisory only while 5.19.0 is the only zbus in `Cargo.lock`, and prints the exception at each audit. Any other advisory, on zbus included, still fails. Remove the exception with zbus 5.19.1, if it carries the fix, or once GPUI's Linux backend moves to zbus 6.9.0 or later.

## Basis of the decision

- Apart from the accepted vulnerability above, the audits show maintenance advisories only, for Windows and Linux x86_64.
- The audit workflow keeps the current report as an artifact.
- `onig_sys` (Oniguruma, text coloring) is archived upstream since April 2025 without a RustSec advisory: [exposure and fallback](../architecture/content/viewer.md#oniguruma).

## When to reconsider

- A published vulnerability affects a version and path actually used.
- A compatible GPUI, OpenEXR, `lofty` or Syntect version adopts the replacements.
- A concrete functional defect justifies a migration or backport.

Before a typography migration, check accents in all five languages, ligatures, complex scripts, bidirectional text, fallback fonts, emoji/missing glyphs and SVG dimensions/colors. Pixel tests do not replace these checks.

## Running the Windows audit

```powershell
./scripts/audit-security.ps1
```

On Windows the script uses the official x64 `cargo-audit` 0.22.2 binary, installed in `target/security-tools/bin`. The installer checks pinned SHA-256 hashes of the archive before extraction and of the binary before running it, then its version; a binary with the expected hash is reused. Other systems use `cargo install`.

The RustSec database and yanked index refresh at each audit, and nothing is cached by the workflow. It applies Windows x86_64 filters, blocks `yanked` versions and published vulnerabilities except the accepted one, shows maintenance advisories and keeps the JSON report as an artifact, even after failure, through `.github/workflows/security.yml`. It does not migrate dependencies.

To test the installer offline with an intact copy of the official ZIP:

```powershell
./scripts/tests/install-cargo-audit.tests.ps1 -ArchivePath C:\path\cargo-audit-x86_64-pc-windows-msvc-v0.22.2.zip
```
