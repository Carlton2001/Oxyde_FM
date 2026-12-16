# Grammar notices

The Viewer searches two grammar packs in order: Syntect's own, then bat's through
the `two-face` crate for the languages Syntect lacks, PowerShell included. This
folder holds the notices of the two-face grammars and the license of the Oniguruma
regex engine that runs them. Oxyde vendors no grammar and parses no YAML at run
time.

After updating two-face, regenerate the notices:

```sh
cargo run --offline --manifest-path scripts/syntax-notices/Cargo.toml --target-dir target
```

`-- --check` only verifies them. The tool pins Oxyde's two-face release: update
them together. The tests in `src/ui/app/viewer/tests/syntax.rs` refuse notices
that miss a two-face license or name another release.

## two-face

- `two-face-NOTICES.md`: the licenses two-face embeds for its grammars, those
  that require a notice (MIT, Apache-2.0, BSD), PowerShell's included. Its full
  listing, including the Sublime Text package license and the Unlicense, is
  published for each release; for 0.5.3:
  https://codeberg.org/CosmicHarper/two-face/src/tag/v0.5.3+bat-0.27.0/generated/acknowledgements_full.md

## PowerShell

bat's Sublime Text 3 conversion of https://github.com/PowerShell/EditorSyntax,
shipped by two-face with the Oniguruma engine only: its `unicodeEscape` rule uses
the subroutine call `\g<1>`, which `fancy-regex` lacks.

- `PowerShell-NOTICES.txt`: the third-party notices of PowerShell EditorSyntax.
- `bat-LICENSE-MIT.txt`: the MIT license of bat, whose conversion two-face ships.

Distribution copies this README and the license/notice files under
`licenses/syntaxes/`. These notices cover the grammars and Oniguruma only, not
every third-party component in Oxyde.

## Oniguruma

- `Oniguruma-LICENSE.txt`: the BSD-2-Clause license of the Oniguruma C library,
  copied unchanged from `oniguruma/COPYING` in `onig_sys` 69.9.3, which compiles
  and links it statically. The `onig` and `onig_sys` crates themselves are MIT
  and listed in the dependency notices.
- Why Oniguruma and how to switch back to `fancy-regex`: see the Oniguruma
  section of `docs/architecture/previews.md`.
