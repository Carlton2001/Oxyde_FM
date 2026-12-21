# Graphe des crates cibles — rapport généré

Généré par `scripts/migration/crate_graph.py` sur 44542c06 avec `scripts/migration/crate-map.toml`. Ne pas modifier à la main.

| Contrôle | Résultat |
|---|---:|
| Fichiers Rust suivis sous src, tests, examples et crates | 1565 |
| Fichiers hors de l'arbre des modules / non autorisés | 2 / 0 |
| Fichiers de production sans crate cible | 0 |
| Fichiers découpés avec éléments non affectés | 0 |
| Arêtes de production hors matrice | 0 |
| Arêtes autorisées vers une crate extraite plus tard | 0 |
| Impl contraires à la règle orpheline ou inhérentes hors crate | 0 |
| Usages interdits de GPUI | 0 |
| Arêtes de tests à déplacer ou à autoriser | 0 |
| Références de production vers un élément non public d'une autre crate | 1417 |
| Transformations planifiées / références couvertes | 6 / 92 |
| Transformations sans référence correspondante | 0 |
| Transformations prévues après l'extraction de leur crate source | 0 |
| Références couvertes absentes de l'inventaire figé / disparues | 0 / 0 |

## Transformations planifiées

Chaque référence qui franchit une frontière interdite doit relever d'une transformation ci-dessous. Une référence sans transformation apparaît dans les sections de violations.

| Id | Lot | Transformation | Références (prod/tests) | Exemples |
|---|---|---|---:|---|
| C15 | 7a | Scinder l'évaluation de batch.rs : oxyde-rename reçoit la normalisation des noms ; l'appelant prépare les sources et fournit à number_duplicates les noms pris de chaque dossier | 5/0 | `src/commands/batch_rename/batch.rs:635` rename → fs : commands::batch_rename::execution::prepare, `src/commands/batch_rename/conflicts.rs:22` rename → platform-api : platform::file_names::FileNameRules, `src/commands/batch_rename/execution.rs:270` rename → fs : commands::batch_rename::execution::Source, `src/commands/batch_rename/execution.rs:284` rename → fs : commands::batch_rename::execution::Source (+1) |
| C16 | 7b | Contrat des opérations d'archives défini par oxyde-fs et implémenté par oxyde-archive : sources et destinations virtuelles, gardes opaques à la place d'OwnedTree | 12/0 | `src/commands/batch_rename/execution.rs:104` fs → archive : systems::archive_workspace::virtual_source, `src/commands/ops.rs:180` fs → archive : systems::archive_workspace, `src/systems/file_ops.rs:118` fs → archive : systems::archive_owned_tree::OwnedTree, `src/systems/file_ops/copy.rs:157` fs → archive : systems::archive_workspace::virtual_destination (+8) |
| C17 | 7b | FileOperation porte un contexte opaque à la place d'ArchiveSecret ; limites et budgets d'archives restent derrière le contrat | 4/0 | `src/systems/file_ops.rs:109` fs → archive-protocol : utils::archive_password::ArchiveSecret, `src/systems/file_ops/copy.rs:261` fs → archive-protocol : utils::archive_limits::ArchiveBudget, `src/systems/file_ops/copy.rs:261` fs → archive-protocol : utils::archive_limits::ArchiveLimits, `src/systems/file_ops/copy.rs:467` fs → archive-protocol : utils::archive_io_protocol::MAX_NAME |
| C18 | 7b | Les méthodes d'archives de FileOperationManager (compress, extract, archive_transfer) deviennent l'implémentation du contrat dans oxyde-archive | 3/0 | `src/systems/file_ops/archive_transfer.rs:8` impl inherent FileOperationManager (archive), `src/systems/file_ops/compress.rs:28` impl inherent FileOperationManager (archive), `src/systems/file_ops/extract.rs:11` impl inherent FileOperationManager (archive) |
| C19 | 9 | Mises à jour et traçage de l'arrêt injectés dans oxyde-ui au démarrage | 15/0 | `src/ui/app/main_windows/lifecycle.rs:320` ui → oxyde : trace_shutdown_request, `src/ui/app/mod.rs:850` ui → oxyde : trace_shutdown_request, `src/ui/app/mod.rs:858` ui → oxyde : trace_shutdown_stage, `src/ui/app/mod.rs:862` ui → oxyde : trace_shutdown_stage (+11) |
| T04 | 7c | Les tests du moteur qui créent ou lisent de vraies archives rejoignent les tests d'oxyde-archive | 0/53 | `src/commands/io.rs:965` fs → archive : commands::io::list_dir, `src/commands/io.rs:979` fs → archive : commands::io::list_dir, `src/commands/io.rs:996` fs → archive : systems::archive_workspace::mutation_operation, `src/commands/io.rs:1002` fs → archive : commands::io::list_dir (+49) |

## Fichiers hors de l'arbre des modules

| Fichier |
|---|
| `tests/support/forged_tar_worker.rs` |
| `tests/support/sandbox_probe.rs` |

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
| oxyde | config, core, fs, platform-api, platform-linux, platform-windows, preview-protocol, ui, worker-runtime | archive (C16) | — |

## Visibilités à élargir

Références de production entre crates distinctes vers un élément ou un module non `pub`. Chaque ligne exige d'élargir la visibilité, de déplacer l'élément ou de passer par une API existante.

| Source → destination | Éléments distincts | Exemples |
|---|---:|---|
| archive → fs | 17 | `commands::io::read_local_entries`, `commands::io::sort_file_entries`, `commands::ops::linux_trash::list_trash_unsorted`, `commands::ops::trash_listing::list_trash_unsorted`, `systems::archive_move_sources::ArchiveMoveSources`, `systems::archive_recovery::published`, `systems::archive_recovery::retained`, `systems::archive_recovery::scope` … |
| archive → platform-api | 1 | `platform::service::platform` |
| archive-io-worker → worker-runtime | 1 | `linux::initialize_preview_worker` |
| archive-list-worker → platform-api | 1 | `platform::service::platform` |
| archive-list-worker → platform-linux | 2 | `platform::linux_impl::archive_platform`, `platform::linux_impl::install_archive` |
| archive-list-worker → worker-runtime | 1 | `linux::initialize_preview_worker` |
| config → platform-api | 1 | `platform::service::platform` |
| config → rename | 2 | `commands::batch_rename::batch::Draft`, `commands::batch_rename::batch::SavedRecipe` |
| folder-launcher → platform-windows | 1 | `platform::windows_folder_launcher::run` |
| fs → archive | 4 | `systems::archive_owned_tree::OwnedTree`, `systems::archive_workspace`, `systems::archive_workspace::virtual_destination`, `systems::archive_workspace::virtual_source` |
| fs → platform-api | 8 | `platform::file_names::FileNameRules`, `platform::pause_thumbnail_writes`, `platform::service::platform`, `platform::thread_priority::RestoreNormalPriority`, `platform::thread_priority::ThreadPriority`, `platform::thread_priority::apply_thread_priority`, `platform::thread_priority::current_thread_priority`, `platform::thread_priority::follow_turbo_priority` |
| fs → rename | 4 | `commands::batch_rename::batch::Progress`, `commands::batch_rename::batch::directory_order`, `commands::batch_rename::batch::replay`, `commands::batch_rename::execution::Refusal` |
| image-worker → worker-runtime | 1 | `windows::finish_failed_worker_shutdown` |
| oxyde → platform-api | 1 | `platform::service::platform` |
| oxyde → platform-linux | 1 | `platform::linux_impl::install` |
| oxyde → platform-windows | 1 | `platform::windows_impl::install` |
| oxyde → ui | 19 | `preview_readers::local_preview_worker_reply`, `thumbnail_readers::install`, `ui::app::OxydeApp`, `ui::app::main_windows::follow_window_scope`, `ui::app::main_windows::lifecycle::end_when_unused`, `ui::app::main_windows::lifecycle::end_with_last_window`, `ui::app::main_windows::lifecycle::open`, `ui::app::shutdown::finish_pending_cleanup` … |
| oxyde → worker-runtime | 2 | `windows::finish_process_shutdown`, `windows::initialize_preview_worker` |
| platform-linux → platform-api | 27 | `platform::file_clipboard::FileClipboard`, `platform::file_names::FileNameRules`, `platform::media::DocumentTemplate`, `platform::media::DocumentTemplates`, `platform::media::KdeLimitAction`, `platform::media::KdeTrashLimits`, `platform::media::MediaPlatform`, `platform::media::PdfPageText` … |
| platform-linux → worker-runtime | 2 | `linux::finish_process_shutdown`, `linux::initialize_preview_worker` |
| platform-windows → platform-api | 21 | `platform::file_clipboard::FileClipboard`, `platform::file_names::FileNameRules`, `platform::media::Contents`, `platform::media::MediaPlatform`, `platform::media::PdfPageText`, `platform::media::PdfSession`, `platform::media::ShellNewCommand`, `platform::media::ShellNewTemplate` … |
| platform-windows → worker-runtime | 2 | `windows::finish_process_shutdown`, `windows::initialize_preview_worker` |
| rename → fs | 3 | `commands::batch_rename::execution::Source`, `commands::batch_rename::execution::listing`, `commands::batch_rename::execution::prepare` |
| rename → platform-api | 1 | `platform::file_names::FileNameRules` |
| search → archive | 1 | `commands::archive::index_archive_contents` |
| search → platform-api | 1 | `platform::service::platform` |
| ui → config | 1 | `models::config::viewer_applications::viewer_application_name` |
| ui → fs | 11 | `commands::ops::linux_trash::list_trash_fallback`, `commands::ops::linux_trash::restore_items_report`, `commands::ops::trash_listing::list_trash_fallback`, `commands::ops::trash_restore::restore_items_report`, `systems::file_ops::history_redo::RedoCopyPanel`, `systems::file_ops::item_outcomes::ItemOutcome`, `systems::file_ops::overview::compare_names`, `systems::file_ops::summaries::OperationDetail` … |
| ui → oxyde | 2 | `trace_shutdown_request`, `trace_shutdown_stage` |
| ui → platform-api | 20 | `platform::media::DocumentTemplate`, `platform::media::KdeLimitAction`, `platform::media::KdeTrashLimits`, `platform::media::PdfPageText`, `platform::media::PdfSession`, `platform::media::ShellNewCommand`, `platform::media::ShellNewTemplate`, `platform::media::TrashRetention` … |
| ui → rename | 28 | `commands::batch_rename::batch::Action`, `commands::batch_rename::batch::Cache`, `commands::batch_rename::batch::Condition`, `commands::batch_rename::batch::CounterStyle`, `commands::batch_rename::batch::DateFormat`, `commands::batch_rename::batch::Draft`, `commands::batch_rename::batch::Evaluation`, `commands::batch_rename::batch::Failure` … |
| ui → search | 1 | `commands::search::criteria::ArchiveSearchLimitation` |
| ui → worker-runtime | 4 | `linux::finish_process_shutdown`, `linux::initialize_preview_worker`, `windows::finish_process_shutdown`, `windows::initialize_preview_worker` |

## Réexportations entre crates

| Crate qui réexporte → crate d'origine | Réexportations |
|---|---|
| archive → archive-codec | 12 : `src/commands/archive.rs:28` oxyde_archive_codec.commands.archive.index_archive_contents_local, `src/commands/archive.rs:28` oxyde_archive_codec.commands.archive.list_archive_contents_local, `src/commands/archive_io_codec.rs:10` oxyde_archive_codec.commands.archive_io_codec.run, `src/commands/archive_io_codec.rs:12` oxyde_archive_codec.commands.archive_io_codec.zip_time, `src/commands/archive_iso_open.rs:3` oxyde_archive_codec.commands.archive_iso_open.indexed_file, `src/commands/archive_metadata.rs:10` oxyde_archive_codec.commands.archive_metadata.indexed_file (+6) |
| archive → archive-protocol | 5 : `src/commands/archive.rs:21` crate.utils.archive_listing_protocol.DIRECTORY_NOT_FOUND, `src/utils/archive_password.rs:4` oxyde_archive_protocol.utils.archive_password.receive, `src/utils/archive_password.rs:4` oxyde_archive_protocol.utils.archive_password.send, `src/utils/archive_password.rs:4` oxyde_archive_protocol.utils.archive_password.ArchiveSecret, `src/utils/archive_password.rs:4` oxyde_archive_protocol.utils.archive_password.MAX_BYTES |
| archive → core | 3 : `src/commands/archive.rs:11` crate.utils.archive.is_archive, `src/commands/archive.rs:11` crate.utils.archive.split_virtual_path, `src/commands/archive.rs:11` crate.utils.archive.ArchiveFormat |
| archive-codec → core | 1 : `crates/oxyde-archive-codec/src/utils/archive_codec.rs:4` oxyde_core.utils.archive_codec.Codec |
| archive-io-worker → archive-protocol | 2 : `src/commands/archive_io_worker.rs:2` crate.utils.archive_io_failure.error_frame, `src/commands/archive_io_worker.rs:3` crate.utils.archive_io_protocol.FLAG |
| archive-list-worker → archive-protocol | 1 : `src/commands/archive_handle_worker.rs:14` crate.utils.archive_listing_protocol.HANDLE_FLAG |
| archive-protocol → core | 1 : `crates/oxyde-archive-protocol/src/utils/archive_io_protocol.rs:83` oxyde_core.utils.archive_volumes.MAX_VOLUMES |
| config → core | 1 : `src/models/preferences.rs:171` oxyde_core.models.preferences.Language |
| fs → core | 1 : `src/systems/history_delete.rs:3` crate.models.error.history_delete_failure |
| fs → platform-api | 10 : `src/app_paths.rs:1` oxyde_platform_api.app_paths, `src/commands/io.rs:106` oxyde_platform_api.commands.io.is_network_server, `src/commands/ops.rs:224` oxyde_platform_api.commands.ops.TrashSystemConfig, `src/models/transaction.rs:119` oxyde_platform_api.models.transaction, `src/systems/mod.rs:17` oxyde_platform_api.systems.copy_diagnostics, `src/systems/mod.rs:18` oxyde_platform_api.systems.copy_durability (+4) |
| image-worker → preview-protocol | 10 : `src/commands/audio_handle_worker.rs:9` oxyde_preview_protocol.modes.audio.FLAG, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.FIELDS_KIND, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.FIELDS_REQUESTS, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.FLAG, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.SESSION_FLAG, `src/commands/image_handle_worker.rs:12` oxyde_preview_protocol.modes.image.SESSION_REQUESTS (+4) |
| oxyde → preview-protocol | 4 : `src/commands/icon_session_worker.rs:5` oxyde_preview_protocol.modes.icon.FLAG, `src/commands/icon_session_worker.rs:5` oxyde_preview_protocol.modes.icon.MAX_INPUT, `src/commands/icon_session_worker.rs:5` oxyde_preview_protocol.modes.icon.MAX_REPLY, `src/commands/icon_session_worker.rs:5` oxyde_preview_protocol.modes.icon.MAX_REQUESTS |
| platform-api → archive-codec | 1 : `src/utils/mod.rs:14` oxyde_archive_codec.utils.archive_codec |
| platform-api → archive-protocol | 8 : `crates/oxyde-platform-api/src/utils/archive_io_protocol.rs:1` oxyde_archive_protocol.utils.archive_io_protocol, `crates/oxyde-platform-api/src/utils/archive_security.rs:8` oxyde_archive_protocol.utils.archive_security.relative_archive_path, `crates/oxyde-platform-api/src/utils/archive_security.rs:8` oxyde_archive_protocol.utils.archive_security.reserved_windows_name, `src/utils/mod.rs:3` oxyde_archive_protocol.utils.archive_io_failure, `src/utils/mod.rs:4` oxyde_archive_protocol.utils.archive_io_state, `src/utils/mod.rs:5` oxyde_archive_protocol.utils.archive_io_stream (+2) |
| platform-api → config | 2 : `src/models/mod.rs:13` config.AppConfig, `src/models/mod.rs:13` config.ConfigManager |
| platform-api → core | 41 : `crates/oxyde-platform-api/src/lib.rs:24` oxyde_core.utils.archive, `crates/oxyde-platform-api/src/lib.rs:24` oxyde_core.utils.path_text, `crates/oxyde-platform-api/src/lib.rs:45` oxyde_core.utils.change_signal, `crates/oxyde-platform-api/src/utils/visibility.rs:1` oxyde_core.utils.visibility.is_visible, `crates/oxyde-platform-api/src/lib.rs:52` oxyde_core.models.application.ApplicationChoice, `crates/oxyde-platform-api/src/lib.rs:52` oxyde_core.models.permissions (+35) |
| platform-api → fs | 4 : `src/models/mod.rs:19` history.HistoryManager, `src/models/mod.rs:20` transaction.Transaction, `src/models/mod.rs:20` transaction.TransactionDetails, `src/models/mod.rs:20` transaction.TransactionType |
| platform-api → platform-linux | 4 : `src/platform/mod.rs:4` oxyde_platform_linux.platform.fixtures, `src/platform/mod.rs:6` oxyde_platform_linux.platform.archive_platform, `src/platform/mod.rs:8` oxyde_platform_linux.platform.install, `src/platform/mod.rs:8` oxyde_platform_linux.platform.install_archive |
| platform-api → platform-windows | 11 : `src/commands/volume_format.rs:3` oxyde_platform_windows.commands.volume_format.capacity, `src/commands/volume_format.rs:3` oxyde_platform_windows.commands.volume_format.fat32, `src/platform/mod.rs:10` oxyde_platform_windows.platform.fixtures, `src/platform/mod.rs:12` oxyde_platform_windows.platform.clipboard, `src/platform/mod.rs:12` oxyde_platform_windows.platform.icons, `src/platform/mod.rs:12` oxyde_platform_windows.platform.install (+5) |
| platform-api → preview | 6 : `src/utils/mod.rs:26` oxyde_preview.utils.audio_metadata, `src/utils/mod.rs:27` oxyde_preview.utils.file_metadata, `src/utils/mod.rs:28` oxyde_preview.utils.preview, `src/utils/mod.rs:58` oxyde_preview.utils.image_preview_decode, `src/utils/mod.rs:59` oxyde_preview.utils.office_document, `src/utils/mod.rs:60` oxyde_preview.utils.office_preview |
| platform-api → ui | 1 : `src/platform/mod.rs:1` crate.preview_readers.local_preview_worker_reply |
| platform-api → worker-runtime | 2 : `src/platform/mod.rs:19` oxyde_worker_runtime.finish_archive_worker_shutdown, `src/platform/mod.rs:21` oxyde_worker_runtime.finish_failed_worker_shutdown |
| platform-linux → archive-protocol | 2 : `crates/oxyde-platform-linux/src/lib.rs:17` oxyde_archive_protocol.utils.archive_io_failure, `crates/oxyde-platform-linux/src/lib.rs:17` oxyde_archive_protocol.utils.archive_listing_protocol |
| platform-linux → core | 9 : `crates/oxyde-platform-linux/src/lib.rs:9` oxyde_core.models.application.ApplicationFit, `crates/oxyde-platform-linux/src/lib.rs:9` oxyde_core.models.application.ApplicationIcon, `crates/oxyde-platform-linux/src/lib.rs:9` oxyde_core.models.error, `crates/oxyde-platform-linux/src/lib.rs:18` oxyde_core.utils.archive, `crates/oxyde-platform-linux/src/lib.rs:18` oxyde_core.utils.compare_natural, `crates/oxyde-platform-linux/src/lib.rs:18` oxyde_core.utils.disk_image (+3) |
| platform-linux → platform-api | 12 : `crates/oxyde-platform-linux/src/platform/mod.rs:1` oxyde_platform_api.platform, `crates/oxyde-platform-linux/src/platform/mod.rs:6` service.platform, `crates/oxyde-platform-linux/src/platform/mod.rs:11` thumbnails.ThumbnailReaders, `crates/oxyde-platform-linux/src/platform/mod.rs:11` thumbnails.READERS, `crates/oxyde-platform-linux/src/platform/mod.rs:66` super.super.thumbnails.cached_thumbnail, `crates/oxyde-platform-linux/src/platform/mod.rs:66` super.super.thumbnails.decode_thumbnail_image (+6) |
| platform-linux → preview-protocol | 1 : `crates/oxyde-platform-linux/src/lib.rs:16` crate.preview_protocol |
| platform-windows → archive-protocol | 2 : `crates/oxyde-platform-windows/src/lib.rs:21` oxyde_archive_protocol.utils.archive_io_failure, `crates/oxyde-platform-windows/src/lib.rs:21` oxyde_archive_protocol.utils.archive_listing_protocol |
| platform-windows → core | 8 : `crates/oxyde-platform-windows/src/lib.rs:13` oxyde_core.models.application.ApplicationFit, `crates/oxyde-platform-windows/src/lib.rs:13` oxyde_core.models.application.ApplicationIcon, `crates/oxyde-platform-windows/src/lib.rs:13` oxyde_core.models.error, `crates/oxyde-platform-windows/src/lib.rs:22` oxyde_core.utils.disk_image, `crates/oxyde-platform-windows/src/lib.rs:22` oxyde_core.utils.path_security, `crates/oxyde-platform-windows/src/lib.rs:22` oxyde_core.utils.path_text (+2) |
| platform-windows → platform-api | 18 : `crates/oxyde-platform-windows/src/platform/mod.rs:1` oxyde_platform_api.platform, `crates/oxyde-platform-windows/src/platform/mod.rs:107` service.platform, `crates/oxyde-platform-windows/src/platform/mod.rs:111` thumbnails.ThumbnailReaders, `crates/oxyde-platform-windows/src/platform/mod.rs:111` thumbnails.READERS, `crates/oxyde-platform-windows/src/platform/hardware.rs:1` oxyde_platform_api.platform.hardware_paths.is_network_path, `crates/oxyde-platform-windows/src/platform/windows_preview_quota.rs:13` super.preview_cache_names.recognized (+12) |
| platform-windows → preview-protocol | 6 : `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.AUDIO_KIND, `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.AUDIO_THUMBNAIL_KIND, `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.IMAGE_KIND, `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.THUMBNAIL_KIND, `crates/oxyde-platform-windows/src/platform/windows_preview_worker/image_session.rs:37` oxyde_preview_protocol.modes.image.VIEWER_KIND, `crates/oxyde-platform-windows/src/lib.rs:20` crate.preview_protocol |
| preview → preview-protocol | 11 : `crates/oxyde-preview/src/utils/audio_metadata.rs:10` oxyde_preview_protocol.audio.AudioFormat, `crates/oxyde-preview/src/utils/audio_metadata.rs:10` oxyde_preview_protocol.audio.AudioMetadata, `crates/oxyde-preview/src/utils/audio_metadata.rs:10` oxyde_preview_protocol.audio.Cover, `crates/oxyde-preview/src/utils/audio_metadata.rs:10` oxyde_preview_protocol.audio.MAX_REPLY, `crates/oxyde-preview/src/utils/image_preview_decode.rs:9` oxyde_preview_protocol.policy.Policy, `crates/oxyde-preview/src/utils/image_preview_decode.rs:9` oxyde_preview_protocol.policy.MAX_NATURAL_SIDE (+5) |
| rename → fs | 1 : `src/commands/batch_rename/mod.rs:17` execution |
| ui → config | 5 : `src/ui/format.rs:3` oxyde_lib.models.preferences.DateFormat, `src/ui/theme.rs:7` oxyde_lib.models.custom_theme.CustomTheme, `src/ui/theme.rs:7` oxyde_lib.models.custom_theme.ThemeChoice, `src/ui/theme.rs:8` oxyde_lib.models.preferences.ColorVision, `src/ui/theme.rs:8` oxyde_lib.models.preferences.ThemeId |
| ui → core | 2 : `src/ui/app/mod.rs:7` oxyde_lib.models.FileEntry, `src/ui/i18n.rs:9` oxyde_lib.models.preferences.Language |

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
| rename | chrono, regex, serde_json | tempfile |
| config | log, serde, serde_json, tempfile | — |
| fs | blake3, chrono, futures, jwalk, log, rayon, rustix, serde_json, tokio, trash, uuid, walkdir | dirs, env_logger, libc, tempfile, windows, zip |
| archive | blake3, libc, log, rustix, serde_json, tar, tempfile, tokio, uuid, walkdir | bzip2, env_logger, flate2, lzma_rust2, rars, sevenz_rust2, zip, zstd |
| search | blake3, dashmap, glob, jwalk, log, regex, regex_automata, tempfile, tokio, unicode_normalization, walkdir | bzip2, flate2, lzma_rust2, sevenz_rust2, tar, zip, zstd |
| integration-tests | — | bzip2, flate2, image, lz4_flex, lzma_rust2, rars, sevenz_rust2, tar, tempfile, tokio, walkdir, windows, zip, zstd |
| ui | blake3, chrono, dirs, fluent_bundle, futures, glob, gpui, image, log, mden_syntax, notify, percent_encoding, pulldown_cmark, raw_window_handle, regex, rustix, serde_json, tempfile, tokio, unic_langid, uuid, zeroize | env_logger, flate2, gpui_platform, libc, lofty, syntect, two_face, zip |
| archive-io-worker | uuid | — |
| archive-list-worker | — | — |
| image-worker | gpui, image, serde_json | — |
| folder-launcher | — | — |
| oxyde | base64, env_logger, gpui_platform, log, minisign_verify, serde_json, tempfile, tokio, walkdir | gpui, image |

## Chemins relatifs au package dans le code de production

Inclusions et `#[path]` qui sortent de `src/` ou visent un fichier d'une autre crate, et variables de Cargo propres au package. Chacune change avec le manifest de sa crate.

| Emplacement | Crate cible | Code |
|---|---|---|
| `crates/oxyde-archive-codec/src/commands/archive_io_codec/encode.rs:2` | archive-codec | `#[path = "parallel.rs"]` |
| `crates/oxyde-archive-codec/src/commands/archive_iso_open.rs:10` | archive-codec | `#[path = "archive_iso_open/rock_ridge.rs"]` |
| `crates/oxyde-platform-api/src/platform/mod.rs:1847` | platform-api | `#[path = "hardware.rs"]` |
| `crates/oxyde-platform-linux/src/lib.rs:5` | platform-linux | `#[path = "../../platform-native/preview_protocol.rs"]` |
| `crates/oxyde-platform-linux/src/platform/mod.rs:4` | platform-linux | `#[path = "../../../platform-native/service.rs"]` |
| `crates/oxyde-platform-linux/src/platform/mod.rs:8` | platform-linux | `#[path = "../../../platform-native/thumbnails.rs"]` |
| `crates/oxyde-platform-linux/src/platform/linux_signature.rs:10` | platform-linux | `const PACKAGE_KEY: &str = include_str!("../../../../packaging/linux/signing/oxyde-packages.asc");` |
| `crates/oxyde-platform-windows/src/lib.rs:5` | platform-windows | `#[path = "../../platform-native/preview_protocol.rs"]` |
| `crates/oxyde-platform-windows/src/platform/mod.rs:14` | platform-windows | `#[path = "../../../platform-native/service.rs"]` |
| `crates/oxyde-platform-windows/src/platform/mod.rs:109` | platform-windows | `#[path = "../../../platform-native/thumbnails.rs"]` |
| `crates/oxyde-platform-windows/src/platform/windows_pointer.rs:57` | platform-windows | `include_bytes!("../../../../assets/cursors/hand-grab.cur")` |
| `crates/oxyde-platform-windows/src/platform/windows_pointer.rs:59` | platform-windows | `include_bytes!("../../../../assets/cursors/search.cur")` |
| `crates/oxyde-platform-windows/src/platform/windows_shell_delete_tracked.rs:16` | platform-windows | `#[path = "windows_shell_delete_tracked/effects.rs"]` |
| `crates/oxyde-platform-windows/src/platform/windows_shell_selection.rs:10` | platform-windows | `#[path = "windows_shell_selection/controls.rs"]` |
| `crates/oxyde-platform-windows/src/platform/windows_shell_selection.rs:12` | platform-windows | `#[path = "windows_shell_selection/thread.rs"]` |
| `src/commands/volume_format.rs:5` | platform-api | `#[path = "../../crates/oxyde-platform-windows/src/commands/volume_format/capacity.rs"]` |
| `src/commands/volume_format.rs:8` | platform-api | `#[path = "../../crates/oxyde-platform-windows/src/commands/volume_format/fat32.rs"]` |
| `src/ui/app/shortcuts_page.rs:11` | ui | `Language::French => include_str!("../../../docs/guides/shortcuts/fr.md"),` |
| `src/ui/app/shortcuts_page.rs:12` | ui | `Language::English => include_str!("../../../docs/guides/shortcuts/en.md"),` |
| `src/ui/app/shortcuts_page.rs:13` | ui | `Language::German => include_str!("../../../docs/guides/shortcuts/de.md"),` |
| `src/ui/app/shortcuts_page.rs:14` | ui | `Language::Spanish => include_str!("../../../docs/guides/shortcuts/es.md"),` |
| `src/ui/app/shortcuts_page.rs:15` | ui | `Language::Italian => include_str!("../../../docs/guides/shortcuts/it.md"),` |
| `src/ui/i18n.rs:12` | ui | `const FRENCH: &str = include_str!("../../locales/fr.ftl");` |
| `src/ui/i18n.rs:13` | ui | `const ENGLISH: &str = include_str!("../../locales/en.ftl");` |
| `src/ui/i18n.rs:14` | ui | `const GERMAN: &str = include_str!("../../locales/de.ftl");` |
| `src/ui/i18n.rs:15` | ui | `const SPANISH: &str = include_str!("../../locales/es.ftl");` |
| `src/ui/i18n.rs:16` | ui | `const ITALIAN: &str = include_str!("../../locales/it.ftl");` |

## Affectation des fichiers de production

| Crate | Fichiers | Lignes |
|---|---:|---:|
| core | 19 | 2675 |
| archive-protocol | 10 | 2857 |
| archive-codec | 17 | 3755 |
| preview-protocol | 9 | 829 |
| platform-api | 42 | 5190 |
| worker-runtime | 3 | 101 |
| platform-windows | 145 | 35285 |
| platform-linux | 84 | 17125 |
| preview | 18 | 2922 |
| rename | 7 | 2433 |
| config | 4 | 1184 |
| fs | 61 | 17205 |
| archive | 27 | 9805 |
| search | 7 | 2204 |
| ui | 451 | 125562 |
| archive-io-worker | 2 | 188 |
| archive-list-worker | 3 | 282 |
| image-worker | 5 | 330 |
| folder-launcher | 1 | 8 |
| oxyde | 6 | 967 |
| découpé | 6 | 2626 |

Fichiers découpés : `crates/oxyde-platform-linux/src/platform/mod.rs`, `crates/oxyde-platform-windows/src/platform/mod.rs`, `crates/platform-native/thumbnails.rs`, `src/commands/batch_rename/execution.rs`, `src/commands/batch_rename/media.rs`, `src/commands/io.rs`.

