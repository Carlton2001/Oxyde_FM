# Graphe des crates cibles — rapport généré

Généré par `scripts/migration/crate_graph.py` sur 88d9c79f avec `scripts/migration/crate-map.toml`. Ne pas modifier à la main.

| Contrôle | Résultat |
|---|---:|
| Fichiers Rust suivis sous src, tests et examples | 1475 |
| Fichiers hors de l'arbre des modules / non autorisés | 2 / 0 |
| Fichiers de production sans crate cible | 0 |
| Fichiers découpés avec éléments non affectés | 0 |
| Arêtes de production hors matrice | 0 |
| Arêtes autorisées vers une crate extraite plus tard | 0 |
| Impl contraires à la règle orpheline ou inhérentes hors crate | 0 |
| Usages interdits de GPUI | 0 |
| Arêtes de tests à déplacer ou à autoriser | 0 |
| Références de production vers un élément non public d'une autre crate | 1451 |
| Transformations planifiées / références couvertes | 26 / 288 |
| Transformations sans référence correspondante | 0 |
| Transformations prévues après l'extraction de leur crate source | 0 |
| Références couvertes absentes de l'inventaire figé / disparues | 0 / 0 |

## Transformations planifiées

Chaque référence qui franchit une frontière interdite doit relever d'une transformation ci-dessous. Une référence sans transformation apparaît dans les sections de violations.

| Id | Lot | Transformation | Références (prod/tests) | Exemples |
|---|---|---|---:|---|
| C01 | 1 | Retirer de main.rs les modes archives Windows d'oxyde.exe, sans appelant depuis 35a0db3e (commit de comportement isolé) | 2/0 | `src/main.rs:201` oxyde → archive-io-worker : commands::archive_io_worker::run_if_requested, `src/main.rs:205` oxyde → archive-list-worker : commands::archive_worker::run_if_requested |
| C02 | 3 | Remplacer ArchiveSecret::seven par une conversion dans oxyde-archive-codec | 2/0 | `src/utils/archive_password.rs:52` archive-protocol → sevenz_rust2, `src/utils/archive_password.rs:53` archive-protocol → sevenz_rust2 |
| C03 | 3 | Codec reste un identifiant dans oxyde-core ; decoder et encoder deviennent des fonctions d'oxyde-archive-codec | 1/0 | `src/utils/archive_codec.rs:35` impl inherent Codec (archive-codec) |
| C04 | 4 | Les lecteurs reçoivent un fichier déjà ouvert ; l'ouverture par HeldParents et Platform::open_archive_source passe chez l'appelant (worker de liste Linux, tests du parent) | 6/0 | `src/commands/archive_iso_open.rs:486` archive-codec → platform-api : systems::path_parents::HeldParents, `src/commands/archive_iso_open.rs:490` archive-codec → platform-api : platform::platform, `src/commands/archive_metadata.rs:104` archive-codec → platform-api : systems::path_parents::HeldParents, `src/commands/archive_metadata.rs:106` archive-codec → platform-api : platform::platform (+2) |
| C05 | 4 | Les lecteurs reçoivent le secret de la requête au lieu de consulter le stockage des mots de passe ; WORKER disparaît | 4/0 | `src/commands/archive_rar.rs:97` archive-codec → archive : utils::archive_password::for_archive, `src/commands/archive_rar.rs:162` archive-codec → archive : utils::archive_password::for_archive, `src/commands/archive_seven_open.rs:123` archive-codec → archive : utils::archive_password::for_archive, `src/commands/archive_verify.rs:19` archive-codec → archive : utils::archive_password::for_archive |
| C06 | 6a | platform() lit une instance installée une fois par oxyde avant l'aiguillage des modes ; les tests l'installent par dépendance de développement | 4/0 | `src/platform/mod.rs:2208` platform-api → platform-linux : platform::linux_impl::LinuxPlatform, `src/platform/mod.rs:2208` platform-api → platform-windows : platform::windows_impl::WindowsPlatform, `src/platform/mod.rs:2209` platform-api → platform-linux : platform::linux_impl::LinuxPlatform, `src/platform/mod.rs:2209` platform-api → platform-windows : platform::windows_impl::WindowsPlatform |
| C07 | 6a | FileNameRules expose un constructeur public ; chaque implémentation native fournit sa fonction de normalisation | 3/0 | `src/platform/file_names.rs:19` platform-api → platform-windows : platform::windows_file_names::fold, `src/platform/file_names.rs:26` platform-api → platform-linux : platform::linux_file_names::upcase, `src/platform/file_names.rs:33` platform-api → platform-linux : platform::linux_file_names::casefold_key |
| C08 | 6a | Les méthodes par défaut du trait Platform qui appellent du code natif deviennent des méthodes implémentées par chaque cible | 6/0 | `src/platform/mod.rs:1031` platform-api → platform-linux : platform::linux_held::rename_batch_item, `src/platform/mod.rs:1515` platform-api → platform-linux : platform::thumbnails::get_pdf_thumbnail_raw, `src/platform/mod.rs:1515` platform-api → platform-windows : platform::thumbnails::get_pdf_thumbnail_raw, `src/platform/mod.rs:1524` platform-api → platform-windows : platform::thumbnails::get_pdf_grid_thumbnail_raw (+2) |
| C09 | 6a | Le repli de stream_trash_entries passe chez l'appelant métier | 2/0 | `src/platform/mod.rs:1292` platform-api → fs : commands::ops::linux_trash::list_trash_unsorted, `src/platform/mod.rs:1292` platform-api → fs : commands::ops::trash_listing::list_trash_unsorted |
| C10 | 6a | Le traitement ICO et la lecture Office de thumbnails.rs, ZIP compris (aussi dans ses fonctions propres à chaque OS), passent aux lecteurs d'oxyde-preview, appelés par la façade | 4/0 | `src/platform/thumbnails.rs:92` platform-api → preview : utils::image_preview_decode::ico_mask::apply_legacy_mask, `src/platform/thumbnails.rs:310` platform-linux → zip, `src/platform/thumbnails.rs:766` platform-windows → zip, `src/platform/thumbnails.rs:823` platform-api → preview : utils::office_preview::text |
| C11 | 6c | Les implémentations natives n'appellent plus les lecteurs portables ; la façade les raccorde au traitement des requêtes confinées | 3/0 | `src/platform/linux_preview.rs:137` platform-linux → preview : utils::office_preview::document, `src/platform/linux_preview.rs:166` platform-linux → preview : utils::office_document::search::extract, `src/platform/linux_preview.rs:184` platform-linux → preview : utils::audio_metadata::read_cover |
| C12 | 6a | Le transport natif reçoit le secret de la requête au lieu de consulter le stockage | 2/0 | `src/platform/linux_archive_list.rs:140` platform-linux → archive : utils::archive_password::for_archive, `src/platform/windows_archive_worker.rs:142` platform-windows → archive : utils::archive_password::for_archive |
| C13 | 6b | oxyde-worker-runtime porte l'initialisation confinée et l'arrêt des workers, appelés par les implémentations natives sans seconde copie | 4/0 | `src/commands/archive_io_worker.rs:146` archive-io-worker → platform-api : platform::platform, `src/platform/mod.rs:2217` worker-runtime → platform-windows : platform::windows_impl::WindowsPlatform, `src/platform/mod.rs:2221` worker-runtime → platform-api : platform::platform, `src/platform/mod.rs:2230` worker-runtime → platform-windows : platform::windows_impl::shutdown_with |
| C14 | 6a | Le vidage du cache d'icônes et la copie de texte passent par des méthodes du trait Platform | 3/0 | `src/commands/system.rs:23` fs → platform-windows : platform::icons::pause_cache_writes, `src/commands/system.rs:26` fs → platform-windows : platform::icons::purge_icon_cache, `src/ui/components/top_bar.rs:585` ui → platform-windows : platform::clipboard::set_clipboard_text |
| C15 | 7a | Scinder l'évaluation de batch.rs : oxyde-rename reçoit la normalisation des noms ; l'appelant prépare les sources et fournit à number_duplicates les noms pris de chaque dossier | 5/0 | `src/commands/batch_rename/batch.rs:635` rename → fs : commands::batch_rename::execution::prepare, `src/commands/batch_rename/conflicts.rs:22` rename → platform-api : platform::file_names::FileNameRules, `src/commands/batch_rename/execution.rs:270` rename → fs : commands::batch_rename::execution::Source, `src/commands/batch_rename/execution.rs:284` rename → fs : commands::batch_rename::execution::Source (+1) |
| C16 | 7b | Contrat des opérations d'archives défini par oxyde-fs et implémenté par oxyde-archive : sources et destinations virtuelles, gardes opaques à la place d'OwnedTree | 12/0 | `src/commands/batch_rename/execution.rs:104` fs → archive : systems::archive_workspace::virtual_source, `src/commands/ops.rs:170` fs → archive : systems::archive_workspace, `src/systems/file_ops.rs:118` fs → archive : systems::archive_owned_tree::OwnedTree, `src/systems/file_ops/copy.rs:157` fs → archive : systems::archive_workspace::virtual_destination (+8) |
| C17 | 7b | FileOperation porte un contexte opaque à la place d'ArchiveSecret ; limites et budgets d'archives restent derrière le contrat | 4/0 | `src/systems/file_ops.rs:109` fs → archive-protocol : utils::archive_password::ArchiveSecret, `src/systems/file_ops/copy.rs:261` fs → archive-protocol : utils::archive_limits::ArchiveBudget, `src/systems/file_ops/copy.rs:261` fs → archive-protocol : utils::archive_limits::ArchiveLimits, `src/systems/file_ops/copy.rs:467` fs → archive-protocol : utils::archive_io_protocol::MAX_NAME |
| C18 | 7b | Les méthodes d'archives de FileOperationManager (compress, extract, archive_transfer) deviennent l'implémentation du contrat dans oxyde-archive | 3/0 | `src/systems/file_ops/archive_transfer.rs:8` impl inherent FileOperationManager (archive), `src/systems/file_ops/compress.rs:28` impl inherent FileOperationManager (archive), `src/systems/file_ops/extract.rs:11` impl inherent FileOperationManager (archive) |
| C20 | 3 | receive renvoie le secret reçu ; l'entrée du worker le conserve dans WORKER (façade) jusqu'à C05 | 1/0 | `src/utils/archive_password.rs:150` archive-protocol → archive : utils::archive_password::WORKER |
| C19 | 9 | Mises à jour et traçage de l'arrêt injectés dans oxyde-ui au démarrage | 15/0 | `src/ui/app/main_windows/lifecycle.rs:320` ui → oxyde : trace_shutdown_request, `src/ui/app/mod.rs:850` ui → oxyde : trace_shutdown_request, `src/ui/app/mod.rs:858` ui → oxyde : trace_shutdown_stage, `src/ui/app/mod.rs:862` ui → oxyde : trace_shutdown_stage (+11) |
| T01 | 4 | Les tests des lecteurs qui écrivent sur disque ou lisent par chemin restent dans la façade, puis rejoignent les tests d'oxyde-archive au lot 7d | 0/57 | `src/commands/archive_io_codec.rs:1086` archive-codec → archive : commands::archive::test_iso_image, `src/commands/archive_iso_open.rs:531` archive-codec → platform-api : utils::archive_security::ExtractionRoot, `src/commands/archive_iso_open.rs:547` archive-codec → platform-api : platform::platform, `src/commands/archive_iso_open.rs:550` archive-codec → platform-api : platform::platform (+53) |
| T02 | 3 | Les tests du stockage des mots de passe et d'ExtractionRoot suivent leur code (oxyde-archive, oxyde-platform-api) | 0/24 | `src/utils/archive_password/tests/password_tests.rs:35` archive-protocol → archive : utils::archive_password::for_archive, `src/utils/archive_password/tests/password_tests.rs:36` archive-protocol → archive : utils::archive_password::remember, `src/utils/archive_password/tests/password_tests.rs:37` archive-protocol → archive : utils::archive_password::for_archive, `src/utils/archive_password/tests/password_tests.rs:38` archive-protocol → archive : utils::archive_password::for_archive (+20) |
| T03 | 2b | Les tests de construction de FileEntry et d'attributs suivent ces fonctions dans oxyde-platform-api | 0/15 | `src/models/file_entry/tests/cloud_placeholders.rs:9` core → platform-api : models::file_entry::get_file_entry_from_path, `src/models/file_entry/tests/cloud_placeholders.rs:28` core → platform-api : models::file_entry::get_file_entry_from_path, `src/models/file_entry/tests/content_stamps.rs:13` core → platform-api : models::file_entry::get_file_entry_from_path, `src/models/file_entry/tests/content_stamps.rs:16` core → platform-api : models::file_entry::get_file_entry_from_path (+11) |
| T04 | 7c | Les tests du moteur qui créent ou lisent de vraies archives rejoignent les tests d'oxyde-archive | 0/53 | `src/commands/io.rs:980` fs → archive : commands::io::list_dir, `src/commands/io.rs:994` fs → archive : commands::io::list_dir, `src/commands/io.rs:1011` fs → archive : systems::archive_workspace::mutation_operation, `src/commands/io.rs:1017` fs → archive : commands::io::list_dir (+49) |
| T05 | 6a | Les tests de platform-api qui utilisent le moteur ou des fonctions Windows suivent leur consommateur ou leur cible | 0/25 | `src/app_paths/tests/storage.rs:95` platform-api → fs : commands::system::clear_app_cache, `src/commands/volume_format/tests/plan.rs:93` platform-api → platform-windows : commands::volume_format::capacity, `src/commands/volume_format/tests/plan.rs:94` platform-api → platform-windows : commands::volume_format::capacity, `src/platform/thread_priority/tests/transitions.rs:34` platform-api → platform-linux : platform::thread_priority::tests::expect_native (+21) |
| T06 | 6d | Les tests natifs qui exercent le moteur, les archives ou les lecteurs rejoignent les tests de leur consommateur, avec l'implémentation native en dépendance de développement | 0/28 | `src/platform/linux_archive_list/tests/passwords.rs:37` platform-linux → archive : utils::archive_password::remember, `src/platform/linux_archive_list/tests/passwords.rs:43` platform-linux → archive : utils::archive_password::remember, `src/platform/linux_archive_list/tests/passwords.rs:54` platform-linux → archive : utils::archive_password::forget, `src/platform/linux_archive_list/tests/passwords.rs:72` platform-linux → archive : utils::archive_password::remember (+24) |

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
| platform-windows | archive-protocol, core, platform-api, preview-protocol | worker-runtime (C13) | — |
| platform-linux | archive-protocol, core, platform-api, preview-protocol | worker-runtime (C13) | — |
| preview | core, preview-protocol | — | — |
| rename | core | — | — |
| config | core, platform-api, rename | — | — |
| fs | core, platform-api, rename | — | — |
| archive | archive-protocol, core, fs, platform-api | — | — |
| search | archive, core, platform-api | — | — |
| integration-tests | — | — | — |
| ui | archive, archive-protocol, config, core, fs, platform-api, preview, preview-protocol, rename, search | worker-runtime (C13) | — |
| archive-io-worker | archive-codec, archive-protocol, worker-runtime | — | — |
| archive-list-worker | archive-codec, archive-protocol, core, platform-api, worker-runtime | platform-linux (C06) | — |
| image-worker | preview, preview-protocol, worker-runtime | — | — |
| folder-launcher | platform-windows | — | — |
| oxyde | config, core, fs, platform-api, platform-windows, preview-protocol, ui | archive (C16), platform-linux (C06), worker-runtime (C13) | — |

## Visibilités à élargir

Références de production entre crates distinctes vers un élément ou un module non `pub`. Chaque ligne exige d'élargir la visibilité, de déplacer l'élément ou de passer par une API existante.

| Source → destination | Éléments distincts | Exemples |
|---|---:|---|
| archive → archive-protocol | 4 | `commands::archive::directory_entries`, `utils::archive_io_state::name_key`, `utils::archive_limits::ArchiveBudget`, `utils::archive_limits::ArchiveLimits` |
| archive → core | 1 | `utils::base64_bytes` |
| archive → fs | 17 | `commands::io::read_local_entries`, `commands::io::sort_file_entries`, `commands::ops::linux_trash::list_trash_unsorted`, `commands::ops::trash_listing::list_trash_unsorted`, `systems::archive_move_sources::ArchiveMoveSources`, `systems::archive_recovery::published`, `systems::archive_recovery::retained`, `systems::archive_recovery::scope` … |
| archive → platform-api | 1 | `systems::path_parents::HeldParents` |
| archive-codec → archive-protocol | 5 | `commands::archive::DIRECTORY_NOT_FOUND`, `commands::archive::directory_entries`, `utils::archive_limits::ArchiveBudget`, `utils::archive_limits::ArchiveLimits`, `utils::archive_limits::BudgetReader` |
| archive-codec → platform-api | 1 | `systems::path_parents::HeldParents` |
| archive-io-worker → worker-runtime | 1 | `platform::finish_archive_worker_shutdown` |
| archive-list-worker → archive-codec | 6 | `commands::archive::index_archive_contents_local`, `commands::archive::list_archive_contents_local`, `commands::archive_iso_open::indexed_file`, `commands::archive_metadata::indexed_file`, `commands::archive_seven_open::indexed_file`, `commands::archive_verify::verify_file` |
| archive-list-worker → archive-protocol | 2 | `commands::archive::DIRECTORY_NOT_FOUND`, `utils::archive_limits::ArchiveLimits` |
| archive-list-worker → worker-runtime | 1 | `platform::finish_archive_worker_shutdown` |
| archive-protocol → archive | 1 | `utils::archive_password::WORKER` |
| config → rename | 2 | `commands::batch_rename::batch::Draft`, `commands::batch_rename::batch::SavedRecipe` |
| folder-launcher → platform-windows | 1 | `platform::windows_folder_launcher::run` |
| fs → archive | 4 | `systems::archive_owned_tree::OwnedTree`, `systems::archive_workspace`, `systems::archive_workspace::virtual_destination`, `systems::archive_workspace::virtual_source` |
| fs → archive-protocol | 2 | `utils::archive_limits::ArchiveBudget`, `utils::archive_limits::ArchiveLimits` |
| fs → core | 3 | `models::file_entry::is_directory_link`, `systems::history_delete::failure`, `utils::visibility::is_visible` |
| fs → platform-api | 22 | `models::file_entry::file_entry_from_metadata`, `platform::file_names::FileNameRules`, `platform::thread_priority::RestoreNormalPriority`, `platform::thread_priority::ThreadPriority`, `platform::thread_priority::apply_thread_priority`, `platform::thread_priority::current_thread_priority`, `platform::thread_priority::follow_turbo_priority`, `platform::thumbnails::pause_thumbnail_writes` … |
| fs → rename | 4 | `commands::batch_rename::batch::Progress`, `commands::batch_rename::batch::directory_order`, `commands::batch_rename::batch::replay`, `commands::batch_rename::execution::Refusal` |
| image-worker → preview | 2 | `svg::svg`, `utils::office_document::search::extract` |
| image-worker → worker-runtime | 2 | `platform::finish_archive_worker_shutdown`, `platform::finish_failed_worker_shutdown` |
| oxyde → ui | 17 | `ui::app::OxydeApp`, `ui::app::main_windows::follow_window_scope`, `ui::app::main_windows::lifecycle::end_when_unused`, `ui::app::main_windows::lifecycle::end_with_last_window`, `ui::app::main_windows::lifecycle::open`, `ui::app::shutdown::finish_pending_cleanup`, `ui::assets::EmbeddedAssetSource`, `ui::components::icons::prepare_system_folder_icons` … |
| platform-api → archive-protocol | 1 | `utils::archive_security::unsafe_name` |
| platform-api → core | 4 | `models::file_entry::is_cloud_placeholder`, `models::file_entry::is_directory_link`, `models::file_entry::unix_mode`, `utils::visibility::is_visible` |
| platform-api → fs | 2 | `commands::ops::linux_trash::list_trash_unsorted`, `commands::ops::trash_listing::list_trash_unsorted` |
| platform-api → platform-linux | 6 | `platform::linux_file_names::casefold_key`, `platform::linux_file_names::upcase`, `platform::linux_held::rename_batch_item`, `platform::linux_impl::LinuxPlatform`, `platform::thumbnails::get_pdf_thumbnail_raw`, `platform::thumbnails::stream_video_frames_sync` |
| platform-api → platform-windows | 5 | `platform::thumbnails::get_pdf_grid_thumbnail_raw`, `platform::thumbnails::get_pdf_thumbnail_raw`, `platform::thumbnails::stream_video_frames_sync`, `platform::windows_file_names::fold`, `platform::windows_impl::WindowsPlatform` |
| platform-api → preview | 1 | `utils::image_preview_decode::ico_mask::apply_legacy_mask` |
| platform-linux → archive-protocol | 2 | `utils::archive_io_failure::cancelled`, `utils::archive_io_failure::checked_failure` |
| platform-linux → core | 1 | `utils::disk_image::mountable` |
| platform-linux → platform-api | 55 | `platform::file_clipboard::FileClipboard`, `platform::file_names::FileNameRules`, `platform::hardware::is_network_path`, `platform::linux_templates::DocumentTemplate`, `platform::linux_templates::DocumentTemplates`, `platform::linux_trash::KdeLimitAction`, `platform::linux_trash::KdeTrashLimits`, `platform::linux_trash::TrashRetention` … |
| platform-linux → preview | 1 | `utils::office_document::search::extract` |
| platform-linux → preview-protocol | 2 | `utils::office_document::search::MAX_SOURCE`, `utils::office_document::search::MAX_TEXT` |
| platform-windows → archive-protocol | 2 | `utils::archive_io_failure::cancelled`, `utils::archive_io_failure::checked_failure` |
| platform-windows → core | 1 | `systems::history_delete::failure` |
| platform-windows → platform-api | 63 | `platform::CloudStatusProbe`, `platform::file_clipboard::FileClipboard`, `platform::file_drag::DropStaging`, `platform::file_drag::FileDragFeedback`, `platform::file_drag::FileDragItems`, `platform::file_drag::FileDropEffect`, `platform::file_drag::FileDropPhase`, `platform::file_drag::NativeFileDrop` … |
| platform-windows → preview-protocol | 2 | `utils::office_document::search::MAX_SOURCE`, `utils::office_document::search::MAX_TEXT` |
| preview → preview-protocol | 6 | `utils::audio_metadata::COVER_SIDE`, `utils::audio_metadata::MAX_TAGS`, `utils::audio_metadata::MAX_TEXT_BYTES`, `utils::audio_metadata::MAX_VALUE`, `utils::office_document::search::MAX_SOURCE`, `utils::office_document::search::MAX_TEXT` |
| preview-protocol → core | 1 | `utils::base64_bytes` |
| rename → fs | 3 | `commands::batch_rename::execution::Source`, `commands::batch_rename::execution::listing`, `commands::batch_rename::execution::prepare` |
| rename → platform-api | 1 | `platform::file_names::FileNameRules` |
| search → archive | 1 | `commands::archive::index_archive_contents` |
| search → core | 4 | `models::file_entry::is_cloud_placeholder`, `models::file_entry::unix_mode`, `utils::char_is_mark`, `utils::visibility::is_visible` |
| search → platform-api | 1 | `utils::visibility::WalkAttributes` |
| ui → config | 1 | `models::config::viewer_applications::viewer_application_name` |
| ui → fs | 11 | `commands::ops::linux_trash::list_trash_fallback`, `commands::ops::linux_trash::restore_items_report`, `commands::ops::trash_listing::list_trash_fallback`, `commands::ops::trash_restore::restore_items_report`, `systems::file_ops::history_redo::RedoCopyPanel`, `systems::file_ops::item_outcomes::ItemOutcome`, `systems::file_ops::overview::compare_names`, `systems::file_ops::summaries::OperationDetail` … |
| ui → oxyde | 2 | `trace_shutdown_request`, `trace_shutdown_stage` |
| ui → platform-api | 32 | `platform::file_drag::DropStaging`, `platform::file_drag::FileDragFeedback`, `platform::file_drag::FileDragItems`, `platform::file_drag::FileDropEffect`, `platform::file_drag::FileDropPhase`, `platform::file_drag::NativeFileDrop`, `platform::file_drag::StreamedFiles`, `platform::linux_templates::DocumentTemplate` … |
| ui → preview | 1 | `ui::image_preview::svg::svg` |
| ui → rename | 28 | `commands::batch_rename::batch::Action`, `commands::batch_rename::batch::Cache`, `commands::batch_rename::batch::Condition`, `commands::batch_rename::batch::CounterStyle`, `commands::batch_rename::batch::DateFormat`, `commands::batch_rename::batch::Draft`, `commands::batch_rename::batch::Evaluation`, `commands::batch_rename::batch::Failure` … |
| ui → search | 1 | `commands::search::criteria::ArchiveSearchLimitation` |
| worker-runtime → platform-windows | 2 | `platform::windows_impl::WindowsPlatform`, `platform::windows_impl::shutdown_with` |

## Réexportations entre crates

| Crate qui réexporte → crate d'origine | Réexportations |
|---|---|
| archive → archive-codec | 3 : `src/commands/archive.rs:4` super.archive_iso_open.extract_iso_file_for_open, `src/commands/archive.rs:7` super.archive_seven_open.extract_seven_file_for_open, `src/commands/archive.rs:9` super.archive_tar_open.extract_tar_file_for_open |
| archive → core | 3 : `src/commands/archive.rs:12` crate.utils.archive.is_archive, `src/commands/archive.rs:12` crate.utils.archive.split_virtual_path, `src/commands/archive.rs:12` crate.utils.archive.ArchiveFormat |
| core → archive-protocol | 1 : `src/utils/mod.rs:13` archive_limits.ArchiveLimits |
| core → config | 2 : `src/models/mod.rs:13` config.AppConfig, `src/models/mod.rs:13` config.ConfigManager |
| core → fs | 4 : `src/models/mod.rs:19` history.HistoryManager, `src/models/mod.rs:20` transaction.Transaction, `src/models/mod.rs:20` transaction.TransactionDetails, `src/models/mod.rs:20` transaction.TransactionType |
| core → platform-api | 2 : `src/models/mod.rs:14` file_entry.get_file_entry_from_path, `src/utils/mod.rs:31` visibility.ShownEntries |
| fs → platform-api | 1 : `src/systems/file_ops.rs:23` crate.systems.copy_stages.CopyStage |
| platform-api → platform-windows | 1 : `src/platform/mod.rs:2362` windows_folder_launcher.run |
| platform-windows → platform-api | 1 : `src/platform/windows_preview_quota.rs:13` super.preview_cache_names.recognized |
| rename → fs | 1 : `src/commands/batch_rename/mod.rs:17` execution |
| ui → config | 5 : `src/ui/format.rs:3` oxyde_lib.models.preferences.DateFormat, `src/ui/theme.rs:7` oxyde_lib.models.custom_theme.CustomTheme, `src/ui/theme.rs:7` oxyde_lib.models.custom_theme.ThemeChoice, `src/ui/theme.rs:8` oxyde_lib.models.preferences.ColorVision, `src/ui/theme.rs:8` oxyde_lib.models.preferences.ThemeId |
| ui → core | 2 : `src/ui/app/mod.rs:7` oxyde_lib.models.FileEntry, `src/ui/i18n.rs:9` oxyde_lib.models.preferences.Language |

## Bibliothèques tierces par crate cible

| Crate | Production | Tests seulement |
|---|---|---|
| core | base64, image, libc, serde, serde_json, tokio, windows | futures, tempfile |
| archive-protocol | log, serde, serde_json, sevenz_rust2, zeroize | tempfile |
| archive-codec | blake3, bzip2, chrono, flate2, lz4_flex, lzma_rust2, rars, sevenz_rust2, tar, zip, zstd | tempfile |
| preview-protocol | image | — |
| platform-api | blake3, dirs, futures, image, log, notify, raw_window_handle, serde_json, tempfile, tokio, trash, windows | — |
| worker-runtime | — | — |
| platform-windows | blake3, futures, image, log, raw_window_handle, roxmltree, serde_json, tempfile, trash, uuid, windows, zeroize, zip | lazy_static, lofty, once_cell, tokio |
| platform-linux | async_io, base64, blake3, blocking, chrono, dirs, flate2, futures, glob, image, libc, libloading, log, percent_encoding, raw_window_handle, rustix, serde, tar, tempfile, trash, uuid, wayland_client, wayland_protocols, zbus, zeroize, zip | rars, serde_json, sevenz_rust2, walkdir, zstd |
| preview | blake3, chrono, flate2, gpui, image, lofty, log, regex, roxmltree, usvg, zip | serde_json, tempfile |
| rename | chrono, regex, serde_json | tempfile |
| config | log, serde, serde_json, tempfile | — |
| fs | blake3, chrono, env_logger, futures, jwalk, log, rayon, rustix, serde_json, tokio, trash, uuid, walkdir | dirs, libc, tempfile, zip |
| archive | blake3, env_logger, libc, log, rustix, serde_json, sevenz_rust2, tar, tempfile, tokio, uuid, walkdir, zip, zstd | bzip2, flate2, lzma_rust2 |
| search | blake3, dashmap, glob, jwalk, log, regex, regex_automata, tempfile, tokio, unicode_normalization, walkdir | bzip2, flate2, lzma_rust2, sevenz_rust2, tar, zip, zstd |
| integration-tests | — | bzip2, flate2, image, lz4_flex, lzma_rust2, rars, sevenz_rust2, tar, tempfile, tokio, walkdir, windows, zip, zstd |
| ui | blake3, chrono, dirs, fluent_bundle, futures, glob, gpui, image, log, mden_syntax, notify, percent_encoding, pulldown_cmark, raw_window_handle, regex, rustix, serde_json, tempfile, tokio, unic_langid, uuid, zeroize | env_logger, flate2, gpui_platform, libc, syntect, two_face, zip |
| archive-io-worker | uuid | — |
| archive-list-worker | — | — |
| image-worker | gpui, image, serde_json | — |
| folder-launcher | — | — |
| oxyde | base64, env_logger, gpui, gpui_platform, image, log, minisign_verify, serde_json, tempfile, tokio, walkdir | — |

## Chemins relatifs au package dans le code de production

Inclusions et `#[path]` qui sortent de `src/` ou visent un fichier d'une autre crate, et variables de Cargo propres au package. Chacune change avec le manifest de sa crate.

| Emplacement | Crate cible | Code |
|---|---|---|
| `src/platform/linux_signature.rs:10` | platform-linux | `const PACKAGE_KEY: &str = include_str!("../../packaging/linux/signing/oxyde-packages.asc");` |
| `src/platform/windows_pointer.rs:57` | platform-windows | `include_bytes!("../../assets/cursors/hand-grab.cur")` |
| `src/platform/windows_pointer.rs:59` | platform-windows | `include_bytes!("../../assets/cursors/search.cur")` |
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
| `src/ui/image_preview.rs:7` | ui | `#[path = "image_preview/svg.rs"]` |
| `src/bin/oxyde-image-worker.rs:3` | image-worker | `#[path = "../ui/image_preview/svg.rs"]` |

## Affectation des fichiers de production

| Crate | Fichiers | Lignes |
|---|---:|---:|
| core | 13 | 2015 |
| archive-protocol | 5 | 1912 |
| archive-codec | 11 | 5269 |
| preview-protocol | 1 | 413 |
| platform-api | 23 | 4364 |
| platform-windows | 136 | 33894 |
| platform-linux | 81 | 16446 |
| preview | 12 | 1914 |
| rename | 7 | 2433 |
| config | 3 | 958 |
| fs | 56 | 15072 |
| archive | 20 | 7278 |
| search | 7 | 2204 |
| ui | 449 | 125437 |
| archive-io-worker | 1 | 7 |
| archive-list-worker | 2 | 87 |
| image-worker | 2 | 115 |
| folder-launcher | 1 | 8 |
| oxyde | 5 | 891 |
| découpé | 31 | 12901 |

Fichiers découpés : `src/commands/archive.rs`, `src/commands/archive_handle_worker.rs`, `src/commands/archive_io_worker.rs`, `src/commands/audio_handle_worker.rs`, `src/commands/batch_rename/execution.rs`, `src/commands/batch_rename/media.rs`, `src/commands/icon_session_worker.rs`, `src/commands/image_handle_worker.rs`, `src/commands/io.rs`, `src/commands/office_handle_worker.rs`, `src/commands/ops.rs`, `src/models/file_entry.rs`, `src/models/preferences.rs`, `src/models/transaction.rs`, `src/platform/hardware.rs`, `src/platform/linux_templates.rs`, `src/platform/linux_trash.rs`, `src/platform/mod.rs`, `src/platform/windows_new_registrations.rs`, `src/platform/windows_shell/new_menu.rs`, `src/systems/history_delete.rs`, `src/systems/path_parents.rs`, `src/utils/archive_codec.rs`, `src/utils/archive_io_protocol.rs`, `src/utils/archive_password.rs`, `src/utils/archive_security.rs`, `src/utils/audio_metadata.rs`, `src/utils/image_preview_decode.rs`, `src/utils/mod.rs`, `src/utils/office_document/search.rs`, `src/utils/visibility.rs`.

