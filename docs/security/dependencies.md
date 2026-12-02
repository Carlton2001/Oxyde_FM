# Retained dependencies and audit

User decision: keep `paste 1.0.15`, `ttf-parser 0.25.1`, `bincode 1.3.3`, `zvariant 5.15.0`, `zvariant_derive 5.15.0`, `zbus_names 4.3.4` and `chrono 0.4.45` until a concrete reason justifies migrating. A maintenance advisory does not prove a vulnerability; it stays visible.

| Dependency | Use | Migration path |
| --- | --- | --- |
| `paste` | Compile-time macro in `lofty` (Oxyde's audio metadata, `utils/audio_metadata.rs`) and in OpenEXR through `pulp` | A `lofty` release that drops it (0.25.5 still uses it); `exr` 1.74.3 drops `pulp`, which removes the OpenEXR path but not the advisory. Do not remove OpenEXR or audio metadata to hide it |
| `ttf-parser` | GPUI glyph checks, and `fontdb` 0.23 through GPUI's `cosmic-text` | Fontations/`skrifa`, with a GPUI update that adopts it, checking API and rendering changes |
| `bincode` | Syntect's bundled syntax dumps (`default-syntaxes`), two-face's and Oxyde's PowerShell dump | A Syntect release that drops it, which two-face would follow; Oxyde does not call it directly |
| `zvariant`, `zvariant_derive`, `zbus_names` | zbus 5 on Linux only: Oxyde's D-Bus calls (UDisks2, single instance, FileManager1, the portal's file chooser) and GPUI's Linux backend (ashpd, AccessKit, oo7) | zbus 6, which merges them as its `wire` module, once GPUI's Linux backend adopts it; moving Oxyde alone would add a second zbus. A broad `cargo update` does the same through `notify-rust` 4.19, which takes zbus 6: keep `notify-rust` 4.18 until then |
| `chrono` | Oxyde's dates: file times, date groups, advanced search filters and calendar, ZIP times, Linux trash; also GPUI, Zed crates and `zip` through the feature Oxyde enables | `jiff`, already in the graph through `env_logger` and `trash` (5.4 dropped `chrono`), once GPUI drops `chrono`; `zip` offers a `jiff` feature instead. Migrating Oxyde alone would keep both |

Adding an alternative to the manifest does not replace an indirect dependency. Do not implicitly introduce a GPUI fork or Git source to clear advisories. The lockfile may contain packages absent from the active graph: do not confuse the two inventories.

The decision rests on the RustSec report of 2026-10-09: three maintenance advisories, no published vulnerability for the Windows x86_64 filters. `chrono` was added after the RustSec audit of 2026-12-01: nine maintenance advisories, no published vulnerability for the Windows and Linux x86_64 filters. `rustybuzz 0.20.1` left the graph with resvg/usvg 0.49 (commit `3602fff2`), which shape SVG text with `harfrust`; `yaml-rust 0.4.5` left it when the vendored grammars became a dump compiled ahead of time by `scripts/syntax-dump`, a package of its own that alone keeps Syntect's `yaml-load` (`two-face`, added next, ships precompiled grammars and adds no advisory); the audit of 2026-12-02 then shows seven maintenance advisories and no published vulnerability. The 2026-10-09 report stays in Git history (`docs/security/rustsec-windows-2026-10-09.json`, removed after commit `afa2999f`); the audit workflow keeps the current one as an artifact.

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

The RustSec database and yanked index refresh at each audit, and nothing is cached by the workflow. It applies Windows x86_64 filters, blocks `yanked` versions, shows maintenance advisories and keeps the JSON report as an artifact, even after failure, through `.github/workflows/security.yml`. It does not migrate dependencies.

To test the installer offline with an intact copy of the official ZIP:

```powershell
./scripts/tests/install-cargo-audit.tests.ps1 -ArchivePath C:\path\cargo-audit-x86_64-pc-windows-msvc-v0.22.2.zip
```
