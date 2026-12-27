# Examples

Development tools, not API samples. Each lives with the package it exercises and runs with `cargo run --offline -p <package> --example <name>`. None ships in a distribution.

| Example | Package | Purpose | Guide |
| --- | --- | --- | --- |
| `archive_compression_benchmark` | `oxyde-archive` | Production compression against the same codec used directly | [Archive compression](../diagnostics/archive-compression.md) |
| `archive_extraction_benchmark` | `oxyde-archive` | Production extraction without and with Turbo | [Archive compression](../diagnostics/archive-compression.md) |
| `content_search_benchmark` | `oxyde-search` | Content search on a generated corpus, name search in any folder | [Content search](../architecture/interface/content-search.md) |
| `copy_concurrency_benchmark` | `oxyde-fs` | Normal mode and Turbo copy worker counts | [Copy](../diagnostics/copy.md) |
| `delete_tree_benchmark` | `oxyde-fs` | Permanent deletion without and with Turbo | [Deletion](../diagnostics/delete.md) |
| `generate_application_icons` | `oxyde` | Regenerate raster icons from the SVG logo, through `scripts/distribution-icon.ps1` | [Distribution](distribution.md) |
| `preview_benchmark` | `oxyde` | Grid thumbnails and icons timing on Windows | [Development](development.md#tests-that-launch-an-executable) |
