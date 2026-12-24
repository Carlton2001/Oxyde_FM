# Workspace

Oxyde is a Cargo workspace of 21 packages in `crates/`, all private (`publish = false`). The boundaries keep the interface, the file engine, the codecs and the system code apart, so that a confined worker links neither GPUI nor code it has no use for, and so that a change is built and tested with its real consumers only. Commands: [development](../guides/development.md).

## Packages

| Package | Responsibility |
| --- | --- |
| `oxyde` | The application: installs the services, starts, stops, coordinates updates. Its auxiliary modes serve previews (both systems), Shell icons and formatting (Windows) |
| `oxyde-ui` | GPUI views, their state and tasks, themes, the five catalogs |
| `oxyde-fs` | File operations, scheduler, collisions, publication, recovery, history |
| `oxyde-archive` | Archives on the parent's side: operations, virtual namespace, passwords in memory, checks, mutations |
| `oxyde-search` | Name, content and duplicate searches |
| `oxyde-rename` | Batch rename recipes, names and conflicts, computed from data the caller provides. Reads no file |
| `oxyde-config` | Preferences, themes, volume names, saved recipes, and reading earlier profiles |
| `oxyde-core` | Types without system access: errors, entries, languages, lexical path checks, archive formats |
| `oxyde-platform-api` | The `Platform` trait and its installed instance, application paths, guards of held folders, identities |
| `oxyde-platform-windows`, `oxyde-platform-linux` | The implementation for one system, confined launches included |
| `oxyde-worker-runtime` | Start and final exit of a worker process |
| `oxyde-archive-protocol`, `oxyde-preview-protocol` | Messages between the parent and its workers, limits and budgets, validation of replies |
| `oxyde-archive-codec`, `oxyde-preview` | Decoders and encoders on open files and streams |
| `oxyde-archive-io-worker`, `oxyde-archive-list-worker`, `oxyde-image-worker`, `oxyde-folder-launcher` | One helper executable each. The last two are empty programs on Linux |
| `oxyde-integration-tests` | Suites on public interfaces, with development dependencies only |

`crates/platform-native/` is no package: the two native crates include its sources by path, for code that is the same on both systems but needs their types. The dialog library in `shell/oxyde-file-dialog` stays outside the workspace, with its own lock file.

## Dependencies

~~~text
oxyde → oxyde-ui → oxyde-search → oxyde-archive → oxyde-fs → oxyde-rename → oxyde-core
oxyde → native crate of the target → oxyde-platform-api → protocols → oxyde-core
archive workers → oxyde-archive-codec → oxyde-archive-protocol
oxyde-image-worker → oxyde-preview → oxyde-preview-protocol
native crates, oxyde-ui, workers → oxyde-worker-runtime
~~~

[`crate-map.toml`](../../scripts/workspace/crate-map.toml) holds the exact matrix: the members each package may use, those its tests may add, and the libraries it must not reach. [`crate_graph.py`](../../scripts/workspace/crate_graph.py) checks every reference of the code against it, [`worker_graph.py`](../../scripts/workspace/worker_graph.py) the packages Cargo resolves for each target. The rules that carry a guarantee:

- **The implementations of a system depend on neither the interface nor an engine.** What they need from above is installed or passed by the caller.
- **The protocols and the archive workers never reach GPUI**, build dependencies included. The image worker does on Windows only, for the SVG renderer.
- **The parent decodes no untrusted format in process**: `oxyde-ui` and `oxyde-archive` talk to workers through the protocols ([security](../security/status.md)). One exception: to check what the worker decoded from an uncompressed TAR, `oxyde-archive` reads its headers itself (`utils/tar_fidelity.rs`). The codecs reach their tests only.
- **`oxyde-fs` never opens an archive.** It calls the `ArchiveOperations` contract (`systems/file_ops/archives.rs`), which `oxyde-archive` implements.
- **`oxyde-preview-protocol` handles raw pixels only.** The conversion to `image::Frame` is `crates/platform-native/preview_protocol.rs`, compiled by each native crate: with `image` in the package, Cargo would unify in every decoder the application enables.
- **`oxyde-worker-runtime` depends on no member**, so that a worker ends without any application service.

## Installed services

Three services are installed once, before anything uses them. `install` in `crates/oxyde/src/main.rs` keeps this order, ahead of the auxiliary modes:

1. the native platform (`install()` of the native crate), read through `platform()`;
2. the thumbnail readers (`oxyde_ui::thumbnail_readers::install()`);
3. the archive operations (`oxyde_archive::systems::archive_operations::install()`), read through `archive_operations()`.

A missing service stops the process rather than choosing a fallback. A test, a benchmark or a probe installs what it uses in the same order, then calls `app_paths::initialize()` if it needs folders, on a disposable profile.

Code that runs file operations without archives installs `WithoutArchives`, which refuses them. The confined workers install nothing, except the Linux listing worker, which opens the archive itself and installs the platform.

The interface receives the rest when it is built: `Services` carries the operation manager, updates and the shutdown trace (`crates/oxyde/src/services.rs`).

## Features and shared settings

- `test-support` opens fixtures of a crate to the tests of others. Only development dependencies enable it.
- `archive-workers` of `oxyde-platform-api`, on by default, adds the worker methods. `oxyde-fs` alone turns it off, which keeps the engine buildable without the archive protocol.
- The default members are `oxyde` and its helper executables. Cargo unifies the features of the packages it selects together, so `cargo run` resolves those of `cargo build --workspace --bins` and still builds `oxyde` alone; otherwise each command would compile many of the same crates again with other features. `cargo run -p oxyde` selects the application alone and loses this.
- Distribution scripts build the shipped packages in one command for the same reason: Cargo unifies the features of what it builds together.
- Version, edition, license, lints and the versions of external crates that several members use live in the root manifest.

## Changing a boundary

Keep a boundary while it serves isolation or maintenance. Merge or move it when it would need an API made for it alone. In one commit: the code, its tests, the manifests, `crate-map.toml` and this page. A new package also needs:

- `publish = false`, the inherited version, edition, license and lints, and its line in the root `members`;
- its license in `about.toml` and regenerated [notices](../../licenses/dependencies/README.md), whose hashes cover every manifest;
- a crate documentation comment stating what it does and what the caller must provide;
- for an executable, its line in the root `default-members`, its name in the distribution scripts, `scripts/test_workers.py` and `worker_graph.py`, and its own Windows icon (`crates/platform-native/helper_build.rs`).
