# Viewer and preview memory

## Capturing a session

Close Oxyde, rebuild the executables including workers, then run with diagnostics on:

```powershell
cargo build --offline --workspace --bins
$env:OXYDE_MEMORY_DIAGNOSTICS = '1'
$env:RUST_LOG = 'warn,gpui_windows::directx_atlas=debug'
cargo run --offline
```

In a fresh session: wait a few seconds, browse the same images, close the Viewer, wait 30 seconds, then repeat. Keep the same tooltip preview and grid state between passes.

`memory-sample:` lines go to `oxyde.log` next to `config.json` (`data` when portable):

- at startup, on activity (at most once a second), then idle at 5 s, 30 s and every minute;
- `last_event` is only the last one seen;
- the registry holds weak references to at most 4096 images; nothing runs when disabled.

## Reading counters

| Counter | Meaning |
| --- | --- |
| `process_bytes` | Private Bytes, Working Set, committed and reserved regions of the main process only |
| `viewer_pixels.live_bytes` | Viewer pixels still referenced; `pending_bytes` not yet published, `retired_bytes` removed but referenced |
| `preview_budget_entries_bytes` | Live pixels of the shared preview budget |
| `tooltip_cache_entries_bytes` | Image and PDF caches |
| `audio_cache_unique_entries_bytes` | Covers, deduplicated |
| `icon_cache_entries_bytes` | Parent's native icon cache |

- Values are bytes, measured sequentially. Scopes overlap: do not add or subtract them.
- `None` means unavailable, not zero. `untracked_registrations > 0` means a zero proves nothing.
- Tracked: full images, the overview and tiles of [large ones](../architecture/content/viewer.md#large-pictures), PDF pages, Markdown images, audio covers. Not every GPUI object.
- If Viewer pixels are zero and caches small, a native profile is needed to attribute the rest.

## Grammar initialization

- The search packs load off the UI thread in a few milliseconds (about 1.7 MiB of Private Bytes on Windows).
- Each grammar compiles on first use, in its own copy of its pack after the first.
- A grammar is freed 30 s after its last use, the packs 30 s after the last search; Linux then calls `malloc_trim`.

Orders of magnitude on Windows (test build, first file):

| Grammar | Oniguruma | fancy-regex |
| --- | --- | --- |
| Rust, Python, JavaScript, Bash, PowerShell, HTML | 0.3 to 2 MiB, 5 to 26 ms | 11 to 15 MiB, 45 to 125 ms |
| C++ | 3 MiB, 9 ms | 30 MiB, 120 to 200 ms |
| Svelte | 3.6 MiB, 18 ms | 22 MiB, 100 to 125 ms |
| TypeScript, TSX | 6.4 to 7 MiB, 22 to 24 ms | 92 to 100 MiB, 470 to 560 ms |
| Markdown, 43 KiB of long prose lines | 1 MiB, 370 to 510 ms | 14 MiB, 260 to 370 ms, then about 180 ms |

Measure the load, then each grammar, each in a fresh process:

```powershell
cargo test --offline --locked -p oxyde-ui --lib syntax_initialization_memory -- --ignored --test-threads=1 --nocapture
cargo test --offline --locked -p oxyde-ui --lib syntax_grammar_costs -- --ignored --test-threads=1 --nocapture
```

`syntax_grammar_costs` also prints a digest of each sample's colors, to compare regex engines.

## Windows atlas upload

The vendored GPUI Windows backend uploads pixels at creation for textures of at least 1024 px on both axes, which avoids large native buffers retained on the tested Intel GPU. Provenance: `vendor/gpui_windows/README.oxyde.md`.

The `gpu-atlas-create`, `gpu-atlas-remove` and `gpu-atlas-destroy` logs come from the `RUST_LOG` value above. Removing a key and destroying a texture differ when several keys share it. These events do not directly measure allocations the driver keeps after COM Release.

Manual probes, each run alone:

```powershell
cargo test --offline --locked -p oxyde-platform-windows --lib directx_image_upload_memory_lifecycle -- --ignored --test-threads=1 --nocapture
cargo test --offline --locked -p oxyde-platform-windows --lib directx_image_initial_data_memory_lifecycle -- --ignored --test-threads=1 --nocapture
cargo test --offline --locked -p oxyde-ui --lib native_viewer_large_image_graphics_memory -- --ignored --test-threads=1 --nocapture
```

The first two use synthetic data only and may call ClearState/Flush/Trim for diagnosis; these calls are not part of the rendering fix. The GPUI probe shows eight synthetic images, waits 30 s after removal and forces no driver purge. Measured amounts depend on the driver and are not portable assertions.

Pure tests of bounds and lengths before data reaches D3D11:

```powershell
rustc --test vendor/gpui_windows/src/atlas_upload.rs --edition 2024 -o target/atlas-upload-tests.exe
./target/atlas-upload-tests.exe
```

Direct compilation tests the production helper without enabling `gpui/test-support`, which adds Git test dependencies Oxyde does not need.
