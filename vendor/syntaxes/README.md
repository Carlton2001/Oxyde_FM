# Additional Syntect grammars

The Viewer searches three grammar packs in order: Syntect's own, PowerShell from
this folder, then bat's through the `two-face` crate for the languages the first
two lack. This folder holds what Oxyde keeps itself: PowerShell, which two-face
leaves out with the `fancy-regex` backend, the notices of the two-face grammars
and the license of the Oniguruma regex engine that runs them.

These are syntax definitions, not executable plugins. PowerShell has the
compatibility adaptation documented below.

Oxyde does not parse them at run time: `extra-syntaxes.packdump` holds them
compiled by Syntect, with the BLAKE3 of each source. After changing a grammar,
or updating Syntect or two-face, regenerate the dump and the notices:

```sh
cargo run --offline --manifest-path scripts/syntax-dump/Cargo.toml --target-dir target
```

`-- --check` only verifies them. The tool pins Oxyde's Syntect release, whose
version decides the dump format, and its two-face release: update them together.

## PowerShell

- `PowerShell.sublime-syntax`: bat's Sublime Text 3 conversion.
- Source: https://github.com/sharkdp/bat/blob/f748c1a467ae161682849949a7d036ab8362f9ba/assets/syntaxes/02_Extra/PowerShell.sublime-syntax
- Original: https://github.com/PowerShell/EditorSyntax at revision
  `a08b55bf1146c210f58e844be53c2aa78fd5e610` (referenced by bat).
- MIT notices: `PowerShell-LICENSE.txt`, `PowerShell-NOTICES.txt`,
  `bat-LICENSE-MIT.txt`.
- Extensions: `.ps1`, `.psm1`, `.psd1`.
- Oxyde adaptation: in `unicodeEscape`, replace the Oniguruma subroutine call
  `\g<1>` by `[0-9a-fA-F]`, the exact character class in group 1. This preserves
  matching while avoiding a feature unsupported by the `fancy-regex` backend.

## two-face

- `two-face-NOTICES.md`: the licenses two-face embeds for its grammars, those
  that require a notice (MIT, Apache-2.0, BSD). Its full listing, including the
  Sublime Text package license and the Unlicense, is published for each release;
  for 0.5.3: https://codeberg.org/CosmicHarper/two-face/src/tag/v0.5.3+bat-0.27.0/generated/acknowledgements_full.md

Updating these definitions requires the linking and semantic tests in
`src/ui/app/viewer/tests/syntax.rs`, which also refuse a dump older than its
grammars and notices that miss a two-face license. Distribution copies this README
and the license/notice files under `licenses/syntaxes/`. These notices cover the
grammars and Oniguruma only, not every third-party component in Oxyde.

## Oniguruma

- `Oniguruma-LICENSE.txt`: the BSD-2-Clause license of the Oniguruma C library,
  copied unchanged from `oniguruma/COPYING` in `onig_sys` 69.9.3, which compiles
  and links it statically. The `onig` and `onig_sys` crates themselves are MIT
  and listed in the dependency notices.
- Why Oniguruma and how to switch back to `fancy-regex`: see the Oniguruma
  section of `docs/architecture/previews.md`.
