# Grammar notices

Syntax highlighting searches two grammar packs in order: Syntect's own, then
bat's through the `two-face` crate for the languages Syntect lacks, PowerShell
included. This folder holds the notices of the two-face grammars and the license
of the Oniguruma regex engine that runs them. No grammar is vendored and no YAML
is parsed at run time.

- `two-face-NOTICES.md`: the licenses two-face embeds for its grammars, those
  that require a notice (MIT, Apache-2.0, BSD), PowerShell's included. Its full
  listing, including the Sublime Text package license and the Unlicense, is
  published for each release; for 0.5.3:
  https://codeberg.org/CosmicHarper/two-face/src/tag/v0.5.3+bat-0.27.0/generated/acknowledgements_full.md
- `PowerShell-NOTICES.txt`: the third-party notices of PowerShell EditorSyntax
  (https://github.com/PowerShell/EditorSyntax), which bat converted for Sublime
  Text 3 and two-face ships with the Oniguruma engine only.
- `bat-LICENSE-MIT.txt`: the MIT license of bat, whose conversion two-face ships.
- `Oniguruma-LICENSE.txt`: the BSD-2-Clause license of the Oniguruma C library,
  copied unchanged from `oniguruma/COPYING` in `onig_sys` 69.9.3, which compiles
  and links it statically. The `onig` and `onig_sys` crates themselves are MIT
  and listed in the dependency notices.

These notices cover the grammars and Oniguruma only.
