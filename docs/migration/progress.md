# Journal de migration

Branche : `t3/reorganiser-en-crates` · Base : main `f7650f6c` (v2.3.3) · Plan : [plan.md](plan.md)

## État des lots

Statuts : à faire, en cours, en revue, validé, suspendu. Un lot n'est validé qu'avec sa revue et ses preuves sur chaque OS concerné.

| Lot | Statut | SHA de départ | SHA validé | Windows | Linux | Revue | Transformations retirées |
|---|---|---|---|---|---|---|---|
| 0 — Référence | à faire | | | | | | |
| 1 — Pilotes | à faire | | | | | | C01 |
| 2 — Workspace | à faire | | | | | | |
| 2b — Noyau | à faire | | | | | | T03 |
| 3 — Contrat archives | à faire | | | | | | C02, C03, C20, T02 |
| 4 — Codecs archives | à faire | | | | | | C04, C05, T01 |
| 5a — Protocole des aperçus | à faire | | | | | | |
| 5b — Décodage des aperçus | à faire | | | | | | |
| 6a — Contrats et chemins | à faire | | | | | | C06 à C10, C12, C14, T05 |
| 6b — Processus auxiliaires | à faire | | | | | | C13 |
| 6c — Lecteurs hors natives | à faire | | | | | | C11 |
| 6d — Implémentations natives | à faire | | | | | | T06 |
| 7a — Renommage et configuration | à faire | | | | | | C15 |
| 7b — Séparation du moteur | à faire | | | | | | C16 à C18 |
| 7c — Moteur de fichiers | à faire | | | | | | T04 |
| 7d — Archives et recherche | à faire | | | | | | |
| 8 — Intégrations | à faire | | | | | | |
| 9 — Interface et outils | à faire | | | | | | C19 |
| 10 — Exécutables | à faire | | | | | | |
| 11 — Racine virtuelle | à faire | | | | | | registre vide |
| 12 — Recette | à faire | | | | | | |

## Alertes ouvertes

Identifiant du risque (R1 à R8 du plan), lot, reproduction, lots suspendus. Déplacer l'alerte dans l'entrée du journal qui la résout, avec la preuve.

| Alerte | Risque | Lot | Description et reproduction | Lots suspendus |
|---|---|---|---|---|
| | | | | |

## Entrées

Une entrée par sous-lot ou événement, la plus récente en haut, selon ce modèle :

~~~markdown
### AAAA-MM-JJ — Lot N — titre

- Responsable, modèle et effort :
- SHA de départ → SHA de fin :
- Travail fait :
- Graphe : `crate_graph.py --check` (compteurs), rapport régénéré
- Windows : commandes, résultats, effectifs de tests
- Linux : commandes, résultats, effectifs de tests
- Preuves : emplacement des captures, tests.json, perf.json
- Écarts et décisions :
- Revue : SHA examiné, avis, corrections
- Point de reprise et prochaine action :
~~~

### 2026-12-19 — Préparation — revue indépendante des corrections

- Responsable, modèle et effort : Claude Opus 5.5, conversation distincte de celle des corrections ; revue en lecture seule, puis corrections à la demande de l'utilisateur (« fais au mieux »).
- SHA examiné : diff `3e64c3ea..36aef927`, sources de `f7650f6c`.
- Vérifié sans écart : rapport régénéré identique à celui commité ; comptes 79/192/271 ; arêtes révélées réelles dans le code (`Source` et `listing` dans `number_duplicates`, `WORKER` dans `receive`, `platform()` de l'arrêt du worker) ; les noms nus n'ajoutent que ces références ; `[unreached]` conforme à tests/README.md ; la règle des éléments nommés dans un découpage ne change que `plain_path` et `drive_letter` ; plan, carte et journal cohérents (C10 au lot 6a, prérequis 2b du lot 5a, C20).
- Avis : (1) une référence compilée sur les deux OS vers un nom défini une fois par OS allait à la crate commune : `Platform::pdf_thumbnail` → `get_pdf_thumbnail_raw` et `Platform::video_frames` → `stream_video_frames_sync` (platform-api → les deux natives), et 10 références de tests vers `expect_native`, manquaient à l'inventaire ; C08 et T05 les couvraient déjà par motif. (2) Le self-test laissait passer, par mutation, l'abandon de `#![cfg]`, de `not(unix)`, de `target_family`, du `cfg` d'instruction pour la destination, de la règle des éléments nommés, de l'égalité de lot dans le contrôle d'ordre et de l'OS de l'élément source. (3) Avec l'évaluation des `cfg`, les lectures ZIP de `thumbnails.rs` (fonctions propres à chaque OS) passaient aux implémentations natives sans être vérifiées, contrairement au texte de C10. (4) Les chemins nus donnés à serde (`default = "default_true"`) restaient invisibles. (5) Un chemin traversant un autre module ne suivait que la dernière variante d'un `use` sous `cfg`.
- Corrections : `crates_for` compte une destination par OS ; `resolve_all` suit chaque variante compatible ; chemins de fonctions des clés serde lus (remplace la règle `crate::…`) ; `unix` lu comme valeur de `cfg` ; self-test étendu d'un cas par règle, chaque mutation ci-dessus le fait échouer. Carte : ZIP interdit dans platform-windows et platform-linux, C10 couvre ses fonctions propres à chaque OS (sans `from`), C09 couvre la variante Windows `trash_listing::list_trash_unsorted` révélée par (5).
- Graphe : `--self-test` OK ; `--check` sans violation, 26 transformations couvrant 288 références (86 de production, 202 de tests), refigées ; 342 éléments à rendre publics (1 451 références) ; rapport régénéré.
- Revue de ces corrections : chacune est prouvée par une mutation qui fait échouer le self-test, et l'écart d'inventaire (+22/−5) est entièrement expliqué ci-dessus ; aucune ne touche le code d'Oxyde ni une décision de découpage hors C09 et C10. Pas de nouvelle revue distincte, sauf demande contraire.
- Point de reprise : lot 0.

### 2026-12-19 — Préparation — revue de l'outil et du plan, corrections

- Responsable, modèle et effort : Claude Opus 5.5 (le plan prévoyait GPT-6.3 Astra high), revue en lecture seule puis corrections dans la même conversation, à la demande de l'utilisateur.
- SHA de départ : `3e64c3ea`, à jour avec main `f7650f6c` (5 commits d'avance, aucun de retard).
- Revue : l'outil annonçait 0 violation, mais l'analyse en masquait. (A) `cfg(target_os = "linux")` et `not(target_os = "linux")` n'étaient pas reconnus, `not(unix)` était lu comme Linux, `#![cfg]` de fichier et `cfg` d'instruction hors `test` étaient ignorés. (B) Les noms nus d'éléments du même module n'étaient jamais suivis, ce qui cachait 8 arêtes interdites. (C) Les `use` du même nom sous des `cfg` différents s'écrasaient, ce qui cachait le `CurrentPlatform` Linux. (D) Les transformations définies par arête ou par dossier (C16, C17, C19, T01, T02, T04 à T06) couvraient toute référence future. (E) Rien ne vérifiait qu'une transformation précède l'extraction de sa crate source ; C10 était prévu au lot 6c pour platform-api, extrait au lot 6a. (F) Les fichiers hors de l'arbre ne faisaient pas échouer le contrôle. (G) Le self-test ne couvrait qu'une partie des cas d'échec. Les chemins des attributs `serde(with = "…")` étaient aussi invisibles. L'affirmation de C01 a été vérifiée : les lanceurs Windows visent les exécutables dédiés.
- Travail fait : évaluation complète des `cfg` (Windows et Linux, avec et sans test) sur éléments, fichiers, instructions et variantes de `use` ; références par nom nu et par chemin d'attribut ; contrôle d'ordre des transformations ; inventaire figé `scripts/migration/planned-references.tsv` (`--freeze`) ; liste `[unreached]` ; self-test couvrant chaque cas d'échec, un arbre propre et des mutations ; sortie UTF-8 sur la console Windows.
- Décisions de découpage pour les 8 arêtes révélées : `directory_entries` et `DIRECTORY_NOT_FOUND` → archive-protocol (parent et codec) ; `receive` renvoie le secret au lieu de remplir `WORKER` (nouvelle C20, lot 3) ; `ShownEntries` et `WalkAttributes` → platform-api avec `DirectoryAttributes` ; `plain_path` et `drive_letter` restent dans platform-api (un élément nommé dans un découpage garde sa crate malgré son `cfg`) ; `Contents` suit ShellNewTemplate dans platform-api ; `Cover` → preview-protocol, qui dépend désormais d'oxyde-core pour `base64_bytes` (prérequis du lot 5a : 2b) ; C15 couvre aussi `Source` et `listing` dans `number_duplicates` ; C06 couvre LinuxPlatform ; C13 couvre l'appel à `platform()` de `finish_archive_worker_shutdown`. C10 passe au lot 6a.
- Graphe : `--self-test` OK, et il échoue si l'on retire l'évaluation des `cfg` ou les noms nus ; `--check` sans violation sur 1 475 fichiers, 26 transformations couvrant 271 références (79 de production, 192 de tests), toutes figées ; 334 éléments à rendre publics (1 443 références) ; 31 fichiers découpés ; rapport régénéré.
- Revue des corrections : en attente, dans une conversation distincte, sur le diff depuis `3e64c3ea`.
- Point de reprise : revue des corrections, puis lot 0.

### 2026-12-19 — Préparation — plan vérifié par l'outil de graphe

- SHA de départ : `b7f5a441`.
- Travail fait : création de `scripts/migration/crate_graph.py` et `crate-map.toml`, réécriture du plan à partir de leur relevé, création de ce dossier de suivi.
- Graphe : `--self-test` OK ; `--check` sans violation sur 1 475 fichiers, 25 transformations couvrant 265 références, 295 éléments à rendre publics (1 324 références).
- Décisions : core extrait au lot 2b avant les protocoles ; preview sans dépendance à Platform, extrait au lot 5b avant la plateforme ; modes archives d'oxyde.exe retirés au lot 1 (C01) ; instance Platform installée par oxyde, tests via la crate `ctor` en dépendance de développement (C06) ; le worker de liste Linux dépend de platform-linux, qu'il utilise déjà pour ouvrir l'archive ; copy_diagnostics, copy_stages et copy_durability passent tels quels dans platform-api.
- Revue : aucune revue indépendante de l'outil ni du plan réécrit.
- Point de reprise : revue indépendante du plan et de l'outil, puis lot 0.
