# Examples

Development tools, not API samples. Each lives with the package it exercises and runs with `cargo run --offline -p <package> --example <name>`. None ships in a distribution.

| Example | Package | Purpose | Guide |
| --- | --- | --- | --- |
| `archive_compression_benchmark` | `oxyde-archive` | Production compression against the same codec used directly | [Archive compression](../docs/diagnostics/archive-compression.md) |
| `archive_extraction_benchmark` | `oxyde-archive` | Production extraction without and with Turbo | [Archive compression](../docs/diagnostics/archive-compression.md) |
| `copy_concurrency_benchmark` | `oxyde-fs` | Turbo copy worker counts | [Copy](../docs/diagnostics/copy.md) |
| `delete_tree_benchmark` | `oxyde-fs` | Permanent deletion without and with Turbo | [Deletion](../docs/diagnostics/delete.md) |
| `generate_application_icons` | `oxyde` | Regenerate raster icons from the SVG logo, through `scripts/distribution-icon.ps1` | [Distribution](../docs/guides/distribution.md) |
