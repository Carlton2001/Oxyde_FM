# Graphe des crates cibles — rapport généré

Généré par `scripts/migration/crate_graph.py` sur b7da0e2b avec `scripts/migration/crate-map.toml`. Ne pas modifier à la main.

| Contrôle | Résultat |
|---|---:|
| Fichiers Rust suivis sous src, tests, examples et crates | 1599 |
| Fichiers hors de l'arbre des modules / non autorisés | 2 / 0 |
| Fichiers de production sans crate cible | 0 |
| Fichiers découpés avec éléments non affectés | 0 |
| Arêtes de production hors matrice | 0 |
| Arêtes autorisées vers une crate extraite plus tard | 0 |
| Impl contraires à la règle orpheline ou inhérentes hors crate | 0 |
| Usages interdits de GPUI | 0 |
| Arêtes de tests à déplacer ou à autoriser | 0 |
| Références de production vers un élément non public d'une autre crate | 1109 |
| Transformations planifiées / références couvertes | 0 / 0 |
| Transformations sans référence correspondante | 0 |
| Transformations prévues après l'extraction de leur crate source | 0 |
| Références couvertes absentes de l'inventaire figé / disparues | 0 / 0 |

## Transformations planifiées

Chaque référence qui franchit une frontière interdite doit relever d'une transformation ci-dessous. Une référence sans transformation apparaît dans les sections de violations.

| Id | Lot | Transformation | Références (prod/tests) | Exemples |
|---|---|---|---:|---|

## Fichiers hors de l'arbre des modules

| Fichier |
|---|
| `crates/oxyde-integration-tests/tests/support/forged_tar_worker.rs` |
| `crates/oxyde-integration-tests/tests/support/sandbox_probe.rs` |

## Fichiers de production sans crate cible

Aucun.

## Fichiers découpés incomplets

Aucun.

## Arêtes de production hors matrice

Aucun.

## Arêtes vers une crate extraite plus tard

Aucun.

## Impl à déplacer (règle orpheline, impl inhérentes)

Aucun.

## Usages interdits de bibliothèques tierces

Aucun.

## Tests dépendant d'une crate consommatrice ou non déclarée

Aucun.

## Dépendances internes de production

Arêtes de la matrice effectivement utilisées par le code actuel, hors transformations planifiées. Une arête autorisée mais inutilisée est à retirer de la matrice ou à justifier.

| Crate | Utilisées | Introduites par une transformation | Autorisées sans usage |
|---|---|---|---|
| core | — | — | — |
| archive-protocol | core | — | — |
| archive-codec | archive-protocol, core | — | — |
| preview-protocol | core | — | — |
| platform-api | archive-protocol, core, preview-protocol | — | — |
| worker-runtime | — | — | — |
| platform-windows | archive-protocol, core, platform-api, preview-protocol, worker-runtime | — | — |
| platform-linux | archive-protocol, core, platform-api, preview-protocol, worker-runtime | — | — |
| preview | core, preview-protocol | — | — |
| rename | core | — | — |
| config | core, platform-api, rename | — | — |
| fs | core, platform-api, rename | — | — |
| archive | archive-protocol, core, fs, platform-api | — | — |
| search | archive, core, platform-api | — | — |
| integration-tests | — | — | — |
| ui | archive, archive-protocol, config, core, fs, platform-api, preview, preview-protocol, rename, search, worker-runtime | — | — |
| archive-io-worker | archive-codec, archive-protocol, worker-runtime | — | — |
| archive-list-worker | archive-codec, archive-protocol, core, platform-api, platform-linux, worker-runtime | — | — |
| image-worker | preview, preview-protocol, worker-runtime | — | — |
| folder-launcher | platform-windows | — | — |
| oxyde | archive, config, core, fs, platform-api, platform-linux, platform-windows, preview-protocol, ui, worker-runtime | — | — |

## Visibilités à élargir

Références de production entre crates distinctes vers un élément ou un module non `pub`. Chaque ligne exige d'élargir la visibilité, de déplacer l'élément ou de passer par une API existante.

| Source → destination | Éléments distincts | Exemples |
|---|---:|---|
| archive → fs | 3 | `commands::ops::linux_trash::list_trash_unsorted`, `commands::ops::trash_listing::list_trash_unsorted`, `systems::file_ops::item_outcomes::ItemOutcome` |
| archive-io-worker → worker-runtime | 1 | `linux::initialize_preview_worker` |
| archive-list-worker → platform-api | 1 | `platform::service::platform` |
| archive-list-worker → platform-linux | 2 | `platform::linux_impl::archive_platform`, `platform::linux_impl::install_archive` |
| archive-list-worker → worker-runtime | 1 | `linux::initialize_preview_worker` |
| config → rename | 2 | `commands::batch_rename::recipe::Draft`, `commands::batch_rename::recipe::SavedRecipe` |
| folder-launcher → platform-windows | 1 | `platform::windows_folder_launcher::run` |
| fs → platform-api | 6 | `platform::file_names::FileNameRules`, `platform::thread_priority::RestoreNormalPriority`, `platform::thread_priority::ThreadPriority`, `platform::thread_priority::apply_thread_priority`, `platform::thread_priority::current_thread_priority`, `platform::thread_priority::follow_turbo_priority` |
| fs → rename | 13 | `commands::batch_rename::assessment::Assessment`, `commands::batch_rename::assessment::Captured`, `commands::batch_rename::assessment::Entry`, `commands::batch_rename::assessment::Progress`, `commands::batch_rename::assessment::Request`, `commands::batch_rename::assessment::assess`, `commands::batch_rename::assessment::steps`, `commands::batch_rename::conflicts::Conflict` … |
| image-worker → worker-runtime | 1 | `windows::finish_failed_worker_shutdown` |
| oxyde → platform-api | 1 | `platform::service::platform` |
| oxyde → platform-linux | 1 | `platform::linux_impl::install` |
| oxyde → platform-windows | 1 | `platform::windows_impl::install` |
| oxyde → ui | 1 | `format::volume_names::VolumeNames` |
| oxyde → worker-runtime | 2 | `windows::finish_process_shutdown`, `windows::initialize_preview_worker` |
| platform-linux → platform-api | 29 | `platform::archive_workers::listing_override`, `platform::desktop::DocumentTemplate`, `platform::desktop::DocumentTemplates`, `platform::desktop::KdeLimitAction`, `platform::desktop::KdeTrashLimits`, `platform::desktop::TrashRetention`, `platform::file_clipboard::FileClipboard`, `platform::file_names::FileNameRules` … |
| platform-linux → worker-runtime | 2 | `linux::finish_process_shutdown`, `linux::initialize_preview_worker` |
| platform-windows → platform-api | 24 | `platform::archive_workers::listing_override`, `platform::file_clipboard::FileClipboard`, `platform::file_names::FileNameRules`, `platform::media::MediaPlatform`, `platform::media::PdfPageText`, `platform::media::PdfSession`, `platform::media::ThumbnailReaders`, `platform::media::thumbnail_readers` … |
| platform-windows → worker-runtime | 2 | `windows::finish_process_shutdown`, `windows::initialize_preview_worker` |
| ui → config | 1 | `models::config::viewer_applications::viewer_application_name` |
| ui → fs | 21 | `commands::batch_rename::batch::Cache`, `commands::batch_rename::batch::Evaluation`, `commands::batch_rename::batch::evaluate`, `commands::batch_rename::batch::explain`, `commands::batch_rename::execution::Change`, `commands::batch_rename::execution::Failure`, `commands::batch_rename::execution::Registered`, `commands::batch_rename::execution::cancel_running_batches` … |
| ui → platform-api | 19 | `platform::desktop::DocumentTemplate`, `platform::desktop::KdeLimitAction`, `platform::desktop::KdeTrashLimits`, `platform::desktop::TrashRetention`, `platform::media::PdfPageText`, `platform::media::PdfSession`, `platform::media::ThumbnailReaders`, `platform::media::install_thumbnail_readers` … |
| ui → preview-protocol | 3 | `preview_protocol::Reply`, `preview_protocol::decode_owned_with`, `preview_protocol::encode` |
| ui → rename | 22 | `commands::batch_rename::assessment::Progress`, `commands::batch_rename::assessment::Request`, `commands::batch_rename::assessment::RowProblem`, `commands::batch_rename::assessment::RowResult`, `commands::batch_rename::assessment::numbers`, `commands::batch_rename::media::Media`, `commands::batch_rename::media::readable`, `commands::batch_rename::recipe::Action` … |
| ui → search | 1 | `commands::search::criteria::ArchiveSearchLimitation` |
| ui → worker-runtime | 4 | `linux::finish_process_shutdown`, `linux::initialize_preview_worker`, `windows::finish_process_shutdown`, `windows::initialize_preview_worker` |

## Réexportations entre crates

| Crate qui réexporte → crate d'origine | Réexportations |
|---|---|
| archive → archive-codec | 10 : `crates/oxyde-archive/src/commands/archive_io_codec.rs:10` oxyde_archive_codec.commands.archive_io_codec.run, `crates/oxyde-archive/src/commands/archive_io_codec.rs:12` oxyde_archive_codec.commands.archive_io_codec.zip_time, `crates/oxyde-archive/src/commands/archive_metadata.rs:10` oxyde_archive_codec.commands.archive_metadata.indexed_file, `crates/oxyde-archive/src/commands/archive_seven_open.rs:14` oxyde_archive_codec.commands.archive_seven_open.archive_error, `crates/oxyde-archive/src/commands/archive_seven_open.rs:16` oxyde_archive_codec.commands.archive_seven_open.indexed_file, `crates/oxyde-archive/src/commands/archive_seven_open.rs:18` oxyde_archive_codec.commands.archive_seven_open.validate_entry_type (+4) |
| archive → archive-protocol | 9 : `crates/oxyde-archive/src/utils/mod.rs:6` oxyde_archive_protocol.utils.archive_io_state, `crates/oxyde-archive/src/utils/mod.rs:6` oxyde_archive_protocol.utils.archive_limits, `crates/oxyde-archive/src/utils/mod.rs:16` oxyde_archive_protocol.utils.archive_listing_protocol, `crates/oxyde-archive/src/utils/mod.rs:18` oxyde_archive_protocol.utils.archive_io_failure, `crates/oxyde-archive/src/utils/mod.rs:18` oxyde_archive_protocol.utils.archive_io_stream, `crates/oxyde-archive/src/utils/archive_password.rs:5` oxyde_archive_protocol.utils.archive_password.receive (+3) |
| archive → core | 8 : `crates/oxyde-archive/src/commands/archive.rs:11` crate.utils.archive.is_archive, `crates/oxyde-archive/src/commands/archive.rs:11` crate.utils.archive.split_virtual_path, `crates/oxyde-archive/src/commands/archive.rs:11` crate.utils.archive.ArchiveFormat, `crates/oxyde-archive/src/utils/mod.rs:8` oxyde_core.utils.base64_bytes, `crates/oxyde-archive/src/utils/mod.rs:9` oxyde_core.utils.archive, `crates/oxyde-archive/src/utils/mod.rs:9` oxyde_core.utils.path_security (+2) |
| archive → fs | 10 : `crates/oxyde-archive/src/commands/mod.rs:4` oxyde_fs.commands.ops, `crates/oxyde-archive/src/commands/io.rs:5` oxyde_fs.commands.io, `crates/oxyde-archive/src/systems/mod.rs:15` oxyde_fs.systems.destination_tree, `crates/oxyde-archive/src/systems/mod.rs:16` oxyde_fs.systems.file_ops, `crates/oxyde-archive/src/systems/mod.rs:17` oxyde_fs.systems.archive_move_sources, `crates/oxyde-archive/src/systems/mod.rs:17` oxyde_fs.systems.archive_recovery (+4) |
| archive → platform-api | 4 : `crates/oxyde-archive/src/systems/mod.rs:21` oxyde_platform_api.systems.path_parents.HeldParents, `crates/oxyde-archive/src/utils/mod.rs:10` oxyde_platform_api.utils.archive_io_protocol, `crates/oxyde-archive/src/utils/mod.rs:10` oxyde_platform_api.utils.archive_security, `crates/oxyde-archive/src/platform/mod.rs:1` oxyde_platform_api.platform |
| archive → platform-linux | 1 : `crates/oxyde-archive/src/platform/mod.rs:3` oxyde_platform_linux.platform.fixtures |
| archive-codec → core | 1 : `crates/oxyde-archive-codec/src/utils/archive_codec.rs:4` oxyde_core.utils.archive_codec.Codec |
| archive-io-worker → archive-protocol | 2 : `src/commands/archive_io_worker.rs:2` crate.utils.archive_io_failure.error_frame, `src/commands/archive_io_worker.rs:3` crate.utils.archive_io_protocol.FLAG |
| archive-list-worker → archive-protocol | 1 : `src/commands/archive_handle_worker.rs:14` crate.utils.archive_listing_protocol.HANDLE_FLAG |
| archive-protocol → core | 1 : `crates/oxyde-archive-protocol/src/utils/archive_io_protocol.rs:83` oxyde_core.utils.archive_volumes.MAX_VOLUMES |
| config → core | 1 : `crates/oxyde-config/src/models/preferences.rs:171` oxyde_core.models.preferences.Language |
| fs → core | 8 : `crates/oxyde-fs/src/models/mod.rs:5` oxyde_core.models.error, `crates/oxyde-fs/src/models/mod.rs:5` oxyde_core.models.permissions, `crates/oxyde-fs/src/models/mod.rs:5` oxyde_core.models.CommandError, `crates/oxyde-fs/src/systems/history_delete.rs:3` crate.models.error.history_delete_failure, `crates/oxyde-fs/src/lib.rs:18` oxyde_core.utils.compare_natural, `crates/oxyde-fs/src/lib.rs:18` oxyde_core.utils.path_security (+2) |
| fs → platform-api | 15 : `crates/oxyde-fs/src/lib.rs:13` oxyde_platform_api.app_paths, `crates/oxyde-fs/src/commands/mod.rs:6` oxyde_platform_api.commands.volume_format, `crates/oxyde-fs/src/commands/io.rs:7` oxyde_platform_api.commands.io.is_network_server, `crates/oxyde-fs/src/commands/ops.rs:200` oxyde_platform_api.commands.ops.TrashSystemConfig, `crates/oxyde-fs/src/models/mod.rs:6` oxyde_platform_api.models.file_entry, `crates/oxyde-fs/src/models/transaction.rs:119` oxyde_platform_api.models.transaction (+9) |
| fs → platform-windows | 1 : `crates/oxyde-fs/src/platform/mod.rs:7` oxyde_platform_windows.platform.fixtures |
| fs → rename | 1 : `crates/oxyde-fs/src/commands/batch_rename/mod.rs:4` oxyde_rename.commands.batch_rename |
| image-worker → preview-protocol | 10 : `src/commands/audio_handle_worker.rs:9` oxyde_preview_protocol.modes.audio.FLAG, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.FIELDS_KIND, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.FIELDS_REQUESTS, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.FLAG, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.SESSION_FLAG, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.SESSION_REQUESTS (+4) |
| oxyde → archive | 4 : `src/commands/mod.rs:1` oxyde_archive.commands.archive, `src/commands/mod.rs:1` oxyde_archive.commands.archive_probe, `src/commands/mod.rs:1` oxyde_archive.commands.io, `src/systems/mod.rs:1` oxyde_archive.systems.archive_operations |
| oxyde → archive-codec | 1 : `src/commands/mod.rs:3` oxyde_archive_codec.commands.archive_io_codec |
| oxyde → fs | 7 : `src/commands/mod.rs:21` oxyde_fs.commands.batch_rename, `src/commands/mod.rs:21` oxyde_fs.commands.ops, `src/commands/mod.rs:21` oxyde_fs.commands.sidebar, `src/commands/mod.rs:21` oxyde_fs.commands.system, `src/systems/mod.rs:2` oxyde_fs.systems.copy_benchmark, `src/systems/mod.rs:2` oxyde_fs.systems.file_ops (+1) |
| oxyde → platform-api | 2 : `src/app_paths.rs:1` oxyde_platform_api.app_paths, `src/systems/mod.rs:2` oxyde_fs.systems.quick_access_watcher |
| oxyde → preview-protocol | 4 : `src/commands/icon_session_worker.rs:5` oxyde_preview_protocol.modes.icon.FLAG, `src/commands/icon_session_worker.rs:5` oxyde_preview_protocol.modes.icon.MAX_INPUT, `src/commands/icon_session_worker.rs:5` oxyde_preview_protocol.modes.icon.MAX_REPLY, `src/commands/icon_session_worker.rs:5` oxyde_preview_protocol.modes.icon.MAX_REQUESTS |
| oxyde → search | 2 : `src/commands/mod.rs:14` oxyde_search.commands.duplicates, `src/commands/mod.rs:14` oxyde_search.commands.search |
| platform-api → archive | 2 : `src/utils/mod.rs:6` oxyde_archive.utils.archive_mutation_test, `src/utils/mod.rs:7` oxyde_archive.utils.archive_password |
| platform-api → archive-codec | 1 : `src/utils/mod.rs:8` oxyde_archive_codec.utils.archive_codec |
| platform-api → archive-protocol | 8 : `crates/oxyde-platform-api/src/utils/archive_io_protocol.rs:1` oxyde_archive_protocol.utils.archive_io_protocol, `crates/oxyde-platform-api/src/utils/archive_security.rs:8` oxyde_archive_protocol.utils.archive_security.relative_archive_path, `crates/oxyde-platform-api/src/utils/archive_security.rs:8` oxyde_archive_protocol.utils.archive_security.reserved_windows_name, `src/utils/mod.rs:9` oxyde_archive_protocol.utils.archive_io_failure, `src/utils/mod.rs:10` oxyde_archive_protocol.utils.archive_io_state, `src/utils/mod.rs:11` oxyde_archive_protocol.utils.archive_io_stream (+2) |
| platform-api → config | 3 : `src/models/mod.rs:1` oxyde_config.models.config, `src/models/mod.rs:1` oxyde_config.models.custom_theme, `src/models/mod.rs:1` oxyde_config.models.preferences |
| platform-api → core | 39 : `crates/oxyde-platform-api/src/lib.rs:26` oxyde_core.utils.archive, `crates/oxyde-platform-api/src/lib.rs:26` oxyde_core.utils.path_text, `crates/oxyde-platform-api/src/lib.rs:47` oxyde_core.utils.change_signal, `crates/oxyde-platform-api/src/utils/visibility.rs:1` oxyde_core.utils.visibility.is_visible, `crates/oxyde-platform-api/src/lib.rs:54` oxyde_core.models.application.ApplicationChoice, `crates/oxyde-platform-api/src/lib.rs:54` oxyde_core.models.permissions (+33) |
| platform-api → fs | 2 : `src/models/mod.rs:6` oxyde_fs.models.history, `src/models/mod.rs:6` oxyde_fs.models.transaction |
| platform-api → platform-linux | 3 : `src/platform/mod.rs:3` oxyde_platform_linux.platform.archive_platform, `src/platform/mod.rs:5` oxyde_platform_linux.platform.install, `src/platform/mod.rs:5` oxyde_platform_linux.platform.install_archive |
| platform-api → platform-windows | 10 : `src/commands/volume_format.rs:3` oxyde_platform_windows.commands.volume_format.capacity, `src/commands/volume_format.rs:3` oxyde_platform_windows.commands.volume_format.fat32, `src/platform/mod.rs:7` oxyde_platform_windows.platform.clipboard, `src/platform/mod.rs:7` oxyde_platform_windows.platform.icons, `src/platform/mod.rs:7` oxyde_platform_windows.platform.install, `src/platform/mod.rs:7` oxyde_platform_windows.platform.network (+4) |
| platform-api → preview | 6 : `src/utils/mod.rs:24` oxyde_preview.utils.audio_metadata, `src/utils/mod.rs:25` oxyde_preview.utils.file_metadata, `src/utils/mod.rs:26` oxyde_preview.utils.preview, `src/utils/mod.rs:53` oxyde_preview.utils.image_preview_decode, `src/utils/mod.rs:54` oxyde_preview.utils.office_document, `src/utils/mod.rs:55` oxyde_preview.utils.office_preview |
| platform-api → worker-runtime | 2 : `src/platform/mod.rs:11` oxyde_worker_runtime.finish_archive_worker_shutdown, `src/platform/mod.rs:13` oxyde_worker_runtime.finish_failed_worker_shutdown |
| platform-linux → archive-protocol | 2 : `crates/oxyde-platform-linux/src/lib.rs:17` oxyde_archive_protocol.utils.archive_io_failure, `crates/oxyde-platform-linux/src/lib.rs:17` oxyde_archive_protocol.utils.archive_listing_protocol |
| platform-linux → core | 9 : `crates/oxyde-platform-linux/src/lib.rs:9` oxyde_core.models.application.ApplicationFit, `crates/oxyde-platform-linux/src/lib.rs:9` oxyde_core.models.application.ApplicationIcon, `crates/oxyde-platform-linux/src/lib.rs:9` oxyde_core.models.error, `crates/oxyde-platform-linux/src/lib.rs:18` oxyde_core.utils.archive, `crates/oxyde-platform-linux/src/lib.rs:18` oxyde_core.utils.compare_natural, `crates/oxyde-platform-linux/src/lib.rs:18` oxyde_core.utils.disk_image (+3) |
| platform-linux → platform-api | 11 : `crates/oxyde-platform-linux/src/platform/mod.rs:1` oxyde_platform_api.platform, `crates/oxyde-platform-linux/src/platform/mod.rs:6` service.platform, `crates/oxyde-platform-linux/src/platform/mod.rs:68` super.archive_workers.ArchiveWorkers, `crates/oxyde-platform-linux/src/platform/mod.rs:70` super.super.thumbnails.cached_thumbnail, `crates/oxyde-platform-linux/src/platform/mod.rs:70` super.super.thumbnails.decode_thumbnail_image, `crates/oxyde-platform-linux/src/platform/mod.rs:70` super.super.thumbnails.load_cached_thumbnail (+5) |
| platform-linux → preview-protocol | 1 : `crates/oxyde-platform-linux/src/lib.rs:16` crate.preview_protocol |
| platform-windows → archive-protocol | 2 : `crates/oxyde-platform-windows/src/lib.rs:21` oxyde_archive_protocol.utils.archive_io_failure, `crates/oxyde-platform-windows/src/lib.rs:21` oxyde_archive_protocol.utils.archive_listing_protocol |
| platform-windows → core | 8 : `crates/oxyde-platform-windows/src/lib.rs:13` oxyde_core.models.application.ApplicationFit, `crates/oxyde-platform-windows/src/lib.rs:13` oxyde_core.models.application.ApplicationIcon, `crates/oxyde-platform-windows/src/lib.rs:13` oxyde_core.models.error, `crates/oxyde-platform-windows/src/lib.rs:22` oxyde_core.utils.disk_image, `crates/oxyde-platform-windows/src/lib.rs:22` oxyde_core.utils.path_security, `crates/oxyde-platform-windows/src/lib.rs:22` oxyde_core.utils.path_text (+2) |
| platform-windows → platform-api | 17 : `crates/oxyde-platform-windows/src/platform/mod.rs:1` oxyde_platform_api.platform, `crates/oxyde-platform-windows/src/platform/mod.rs:107` service.platform, `crates/oxyde-platform-windows/src/platform/hardware.rs:1` oxyde_platform_api.platform.hardware_paths.is_network_path, `crates/oxyde-platform-windows/src/platform/windows_preview_quota.rs:13` super.preview_cache_names.recognized, `crates/oxyde-platform-windows/src/platform/mod.rs:124` super.archive_workers.ArchiveWorkers, `crates/oxyde-platform-windows/src/platform/mod.rs:126` super.super.thumbnails.cached_thumbnail (+11) |
| platform-windows → preview-protocol | 6 : `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.AUDIO_KIND, `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.AUDIO_THUMBNAIL_KIND, `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.IMAGE_KIND, `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.THUMBNAIL_KIND, `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.VIEWER_KIND, `crates/oxyde-platform-windows/src/lib.rs:20` crate.preview_protocol |
| preview → preview-protocol | 11 : `crates/oxyde-preview/src/utils/audio_metadata.rs:10` oxyde_preview_protocol.audio.AudioFormat, `crates/oxyde-preview/src/utils/audio_metadata.rs:10` oxyde_preview_protocol.audio.AudioMetadata, `crates/oxyde-preview/src/utils/audio_metadata.rs:10` oxyde_preview_protocol.audio.Cover, `crates/oxyde-preview/src/utils/audio_metadata.rs:10` oxyde_preview_protocol.audio.MAX_REPLY, `crates/oxyde-preview/src/utils/image_preview_decode.rs:9` oxyde_preview_protocol.policy.Policy, `crates/oxyde-preview/src/utils/image_preview_decode.rs:9` oxyde_preview_protocol.policy.MAX_NATURAL_SIDE (+5) |
| search → archive-protocol | 1 : `crates/oxyde-search/src/lib.rs:25` oxyde_archive_protocol.utils.archive_io_protocol |
| search → core | 7 : `crates/oxyde-search/src/lib.rs:19` oxyde_core.models.error, `crates/oxyde-search/src/lib.rs:26` oxyde_core.utils.char_is_mark, `crates/oxyde-search/src/lib.rs:26` oxyde_core.utils.legacy_text, `crates/oxyde-search/src/lib.rs:26` oxyde_core.utils.open_regular, `crates/oxyde-search/src/lib.rs:26` oxyde_core.utils.remove_accents, `crates/oxyde-search/src/lib.rs:27` oxyde_platform_api.utils.archive (+1) |
| search → platform-api | 4 : `crates/oxyde-search/src/lib.rs:20` oxyde_platform_api.models, `crates/oxyde-search/src/lib.rs:27` oxyde_platform_api.utils.hardware, `crates/oxyde-search/src/lib.rs:27` oxyde_platform_api.utils.visibility, `crates/oxyde-search/src/lib.rs:31` oxyde_platform_api.platform |
| search → platform-linux | 1 : `crates/oxyde-search/src/lib.rs:33` oxyde_platform_linux.platform.fixtures |
| search → platform-windows | 1 : `crates/oxyde-search/src/lib.rs:35` oxyde_platform_windows.platform.fixtures |
| ui → config | 5 : `crates/oxyde-ui/src/format.rs:3` oxyde_config.models.preferences.DateFormat, `crates/oxyde-ui/src/theme.rs:7` oxyde_config.models.custom_theme.CustomTheme, `crates/oxyde-ui/src/theme.rs:7` oxyde_config.models.custom_theme.ThemeChoice, `crates/oxyde-ui/src/theme.rs:8` oxyde_config.models.preferences.ColorVision, `crates/oxyde-ui/src/theme.rs:8` oxyde_config.models.preferences.ThemeId |
| ui → core | 2 : `crates/oxyde-ui/src/app/mod.rs:7` oxyde_platform_api.models.FileEntry, `crates/oxyde-ui/src/i18n.rs:9` oxyde_config.models.preferences.Language |
| ui → platform-api | 1 : `crates/oxyde-ui/src/platform.rs:4` oxyde_platform_api.platform |
| ui → platform-linux | 1 : `crates/oxyde-ui/src/platform.rs:16` oxyde_platform_linux.platform.fixtures |
| ui → platform-windows | 1 : `crates/oxyde-ui/src/platform.rs:18` oxyde_platform_windows.platform.fixtures |

## Bibliothèques tierces par crate cible

| Crate | Production | Tests seulement |
|---|---|---|
| core | base64, libc, serde, serde_json, tokio, windows | futures, tempfile |
| archive-protocol | log, serde, serde_json, zeroize | — |
| archive-codec | blake3, bzip2, chrono, flate2, lz4_flex, lzma_rust2, rars, sevenz_rust2, tar, zip, zstd | — |
| preview-protocol | image | serde_json |
| platform-api | blake3, dirs, futures, image, log, notify, raw_window_handle, serde_json, tempfile, tokio, trash, windows | — |
| worker-runtime | rustix, windows | — |
| platform-windows | blake3, futures, image, log, raw_window_handle, roxmltree, serde_json, tempfile, trash, uuid, windows, zeroize | lazy_static, lofty, once_cell |
| platform-linux | async_io, base64, blake3, blocking, chrono, dirs, flate2, futures, glob, image, libc, libloading, log, percent_encoding, raw_window_handle, rustix, serde, tar, tempfile, trash, uuid, wayland_client, wayland_protocols, zbus, zeroize | walkdir |
| preview | blake3, chrono, exif, flate2, image, lofty, log, regex, roxmltree, usvg, zip | tempfile |
| rename | chrono, regex, serde_json | — |
| config | log, serde, serde_json, tempfile | — |
| fs | blake3, chrono, futures, jwalk, log, rayon, rustix, serde_json, tokio, trash, uuid, walkdir | dirs, env_logger, libc, tempfile, windows |
| archive | blake3, libc, log, rustix, serde_json, tar, tempfile, tokio, uuid, walkdir | bzip2, env_logger, flate2, lzma_rust2, rars, sevenz_rust2, windows, zip, zstd |
| search | blake3, dashmap, glob, jwalk, log, regex, regex_automata, tempfile, tokio, unicode_normalization, walkdir | bzip2, flate2, lzma_rust2, rars, sevenz_rust2, tar, zip, zstd |
| integration-tests | — | bzip2, flate2, image, lz4_flex, lzma_rust2, rars, sevenz_rust2, tar, tempfile, tokio, walkdir, windows, zip, zstd |
| ui | blake3, chrono, dirs, fluent_bundle, futures, glob, gpui, image, log, mden_syntax, notify, percent_encoding, pulldown_cmark, raw_window_handle, regex, rustix, serde_json, tempfile, tokio, unic_langid, uuid, zeroize | env_logger, flate2, gpui_platform, libc, lofty, syntect, two_face, windows, zip |
| archive-io-worker | uuid | — |
| archive-list-worker | — | — |
| image-worker | gpui, image, serde_json | — |
| folder-launcher | — | — |
| oxyde | base64, env_logger, gpui_platform, log, minisign_verify, serde_json, tempfile, tokio, walkdir | gpui, image |

## Chemins relatifs au package dans le code de production

Inclusions et `#[path]` qui sortent de `src/` ou visent un fichier d'une autre crate, et variables de Cargo propres au package. Chacune change avec le manifest de sa crate.

| Emplacement | Crate cible | Code |
|---|---|---|
| `crates/oxyde-archive/src/systems/archive_open_cache.rs:317` | archive | `#[path = "archive_open_cache/linux_base.rs"]` |
| `crates/oxyde-archive/src/systems/archive_open_cache/recovery.rs:249` | archive | `#[path = "recovery/reclaim.rs"]` |
| `crates/oxyde-archive/src/systems/archive_workspace.rs:3` | archive | `#[path = "archive_workspace/native_commit.rs"]` |
| `crates/oxyde-archive-codec/src/commands/archive_io_codec/encode.rs:2` | archive-codec | `#[path = "parallel.rs"]` |
| `crates/oxyde-archive-codec/src/commands/archive_iso_open.rs:10` | archive-codec | `#[path = "archive_iso_open/rock_ridge.rs"]` |
| `crates/oxyde-platform-api/src/platform/mod.rs:1851` | platform-api | `#[path = "hardware.rs"]` |
| `crates/oxyde-platform-linux/src/lib.rs:5` | platform-linux | `#[path = "../../platform-native/preview_protocol.rs"]` |
| `crates/oxyde-platform-linux/src/platform/mod.rs:4` | platform-linux | `#[path = "../../../platform-native/service.rs"]` |
| `crates/oxyde-platform-linux/src/platform/mod.rs:8` | platform-linux | `#[path = "../../../platform-native/thumbnails.rs"]` |
| `crates/oxyde-platform-linux/src/platform/mod.rs:12` | platform-linux | `#[path = "../../../platform-native/archive_workers.rs"]` |
| `crates/oxyde-platform-linux/src/platform/linux_signature.rs:10` | platform-linux | `const PACKAGE_KEY: &str = include_str!("../../../../packaging/linux/signing/oxyde-packages.asc");` |
| `crates/oxyde-platform-windows/src/lib.rs:5` | platform-windows | `#[path = "../../platform-native/preview_protocol.rs"]` |
| `crates/oxyde-platform-windows/src/platform/mod.rs:14` | platform-windows | `#[path = "../../../platform-native/service.rs"]` |
| `crates/oxyde-platform-windows/src/platform/mod.rs:109` | platform-windows | `#[path = "../../../platform-native/thumbnails.rs"]` |
| `crates/oxyde-platform-windows/src/platform/mod.rs:118` | platform-windows | `#[path = "../../../platform-native/archive_workers.rs"]` |
| `crates/oxyde-platform-windows/src/platform/windows_pointer.rs:57` | platform-windows | `include_bytes!("../../../../assets/cursors/hand-grab.cur")` |
| `crates/oxyde-platform-windows/src/platform/windows_pointer.rs:59` | platform-windows | `include_bytes!("../../../../assets/cursors/search.cur")` |
| `crates/oxyde-platform-windows/src/platform/windows_shell_delete_tracked.rs:16` | platform-windows | `#[path = "windows_shell_delete_tracked/effects.rs"]` |
| `crates/oxyde-platform-windows/src/platform/windows_shell_selection.rs:10` | platform-windows | `#[path = "windows_shell_selection/controls.rs"]` |
| `crates/oxyde-platform-windows/src/platform/windows_shell_selection.rs:12` | platform-windows | `#[path = "windows_shell_selection/thread.rs"]` |
| `crates/oxyde-ui/src/lib.rs:24` | ui | `#[path = "../../platform-native/preview_protocol.rs"]` |
| `crates/oxyde-ui/src/app/shortcuts_page.rs:11` | ui | `Language::French => include_str!("../../../../docs/guides/shortcuts/fr.md"),` |
| `crates/oxyde-ui/src/app/shortcuts_page.rs:12` | ui | `Language::English => include_str!("../../../../docs/guides/shortcuts/en.md"),` |
| `crates/oxyde-ui/src/app/shortcuts_page.rs:13` | ui | `Language::German => include_str!("../../../../docs/guides/shortcuts/de.md"),` |
| `crates/oxyde-ui/src/app/shortcuts_page.rs:14` | ui | `Language::Spanish => include_str!("../../../../docs/guides/shortcuts/es.md"),` |
| `crates/oxyde-ui/src/app/shortcuts_page.rs:15` | ui | `Language::Italian => include_str!("../../../../docs/guides/shortcuts/it.md"),` |
| `crates/oxyde-ui/src/date_groups.rs:1` | ui | `#[path = "date_groups/families.rs"]` |
| `crates/oxyde-ui/src/i18n.rs:12` | ui | `const FRENCH: &str = include_str!("../../../locales/fr.ftl");` |
| `crates/oxyde-ui/src/i18n.rs:13` | ui | `const ENGLISH: &str = include_str!("../../../locales/en.ftl");` |
| `crates/oxyde-ui/src/i18n.rs:14` | ui | `const GERMAN: &str = include_str!("../../../locales/de.ftl");` |
| `crates/oxyde-ui/src/i18n.rs:15` | ui | `const SPANISH: &str = include_str!("../../../locales/es.ftl");` |
| `crates/oxyde-ui/src/i18n.rs:16` | ui | `const ITALIAN: &str = include_str!("../../../locales/it.ftl");` |
| `src/commands/volume_format.rs:5` | platform-api | `#[path = "../../crates/oxyde-platform-windows/src/commands/volume_format/capacity.rs"]` |
| `src/commands/volume_format.rs:8` | platform-api | `#[path = "../../crates/oxyde-platform-windows/src/commands/volume_format/fat32.rs"]` |

## Affectation des fichiers de production

| Crate | Fichiers | Lignes |
|---|---:|---:|
| core | 19 | 2675 |
| archive-protocol | 10 | 2857 |
| archive-codec | 17 | 3755 |
| preview-protocol | 9 | 788 |
| platform-api | 44 | 5980 |
| worker-runtime | 3 | 101 |
| platform-windows | 145 | 35289 |
| platform-linux | 84 | 17129 |
| preview | 18 | 2922 |
| rename | 11 | 2530 |
| config | 6 | 1217 |
| fs | 68 | 18660 |
| archive | 29 | 8701 |
| search | 8 | 2308 |
| ui | 454 | 125527 |
| archive-io-worker | 2 | 188 |
| archive-list-worker | 3 | 293 |
| image-worker | 5 | 330 |
| folder-launcher | 1 | 8 |
| oxyde | 10 | 1049 |
| découpé | 2 | 235 |

Fichiers découpés : `crates/oxyde-platform-linux/src/platform/mod.rs`, `crates/oxyde-platform-windows/src/platform/mod.rs`.

