# Documentation rules

English. One rule lives in one page; the others link to it. Update the [index](README.md) when adding, moving or removing a page.

## Layout and names

| Folder | Content |
| --- | --- |
| `guides/` | Procedures a person follows |
| `architecture/<domain>/` | Current contracts: `interface`, `files`, `content`, `system` |
| `diagnostics/` | Investigating a problem |
| `security/` | Guarantees, limits, decisions |

- File names are `kebab-case`, without repeating the folder. A platform goes in the name only when the whole page is about it.
- One page, one subject. Past about 150 lines, consider splitting; never split only to meet the number.

## Page structure

1. `#` title, then one or two sentences: what the page covers.
2. `##` sections by topic, in sentence case. No level below `###`.
3. Code entry points next to the behavior they implement.

## Writing

- One idea per paragraph or bullet; 400 characters at most.
- Bullets for rules, numbered lists for sequences, tables for variants by platform or case.
- State the current behavior, its limits, and the reason when it prevents a mistake.
- Do not paraphrase code: leave out what reading the named function tells at once.
- Quote a value (delay, size, limit) only when it is part of a contract or guarantee; otherwise name the constant, as copied values drift.
- No history, dated results or exhaustive test lists; Git keeps them.
- Backticks for code, paths and commands. Paths start at `crates/oxyde-ui/src/` for the interface, at `crates/oxyde/` for the application, or at the repository root.
- Keys are written `Ctrl+Shift+N`.

Run `python scripts/check-docs.py` after editing.
