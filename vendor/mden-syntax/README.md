# mden-syntax

Syntax highlighting by category, shared by MDen and Oxyde. It finds the grammar
of a file or a code block language, colours text line by line or as a whole,
and frees each compiled grammar 30 s after its last use.

- **Grammars.** Syntect's pack is searched first, then bat's through `two-face`
  for the languages Syntect lacks, PowerShell included. Sass and Fish take bat's.
  Lookup goes by extension, file name, aliases (`pwsh`, `shell`, `csharp`,
  `golang`, `docker`, `objc`, `jsonc`, `batch`, XAML and MSBuild projects as
  XML), then the first line (shebang). The crate vendors no grammar and parses
  no YAML at run time.
- **Memory.** Each grammar compiles in a pack copy of its own, so that it is
  freed alone. The crate makes no system call: applications receive an `Event`
  through `observe` and hand freed pages back to the system themselves.
- **Categories.** Spans carry a `Kind`, which each application maps to its theme.
- **Limits.** Texts over 2 MiB stay plain; colouring stops before a line over
  16 KiB and after a million spans.

The applications keep what is theirs: MDen the incremental colouring of the
Markdown source and the code blocks found by its document parser, Oxyde the
fenced code blocks of Markdown files through `Embeds`.

## Regex engine

Syntect and two-face run on Oniguruma, a C library compiled and linked
statically by `onig_sys`, archived upstream since April 2025. Compared with
`fancy-regex`, it uses 7 to 15 times less memory per language and colours a
language's first block about 10 times faster. To switch back, replace the
`regex-onig` feature of `syntect` with `regex-fancy` and the `syntect-onig`
feature of `two-face` with `syntect-fancy` in `Cargo.toml`: two-face then
leaves out PowerShell, whose `unicodeEscape` rule uses the subroutine call
`\g<1>`, and TypeScript compiles to about 70 MiB of automata.

## Notices

`notices/` ships with both applications; `notices/README.md` describes it.
two-face is pinned in `Cargo.toml`. After updating it, regenerate the notices
with `MDEN_SYNTAX_WRITE_NOTICES=1 cargo test -p mden-syntax notices`; the same
test without the variable fails while they are out of date.

## Oxyde

Oxyde builds a copy of this folder, `vendor/mden-syntax`, synchronized by its
`scripts/sync-mden-syntax.ps1`. `Cargo.toml` therefore inherits nothing from
the MDen workspace.
