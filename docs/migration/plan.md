# Oxyde — audit architectural et migration Cargo

Relevés sur ac71f984, vérifiés sur f7650f6c (v2.3.3) · Graphe complet vérifié par `scripts/migration/crate_graph.py` · 19 décembre 2026 · Proposition sans modification du code applicatif

## Architecture cible

Le Cargo.toml racine devient un **workspace virtuel**. Le package racine et oxyde_lib servent à la transition. Chaque package a son Cargo.toml et son src/ dans crates/. À terme, aucun src/, tests/, examples/ ni build.rs applicatif ne subsiste à la racine.

La carte propose **21 packages**. Conserver cette architecture tant que les frontières servent la maintenance et l’isolation. Si une extraction impose des API artificielles, une dépendance indésirable ou une régression, comparer le coût d’une fusion, d’une séparation ou d’un changement de responsabilité. Justifier la décision dans le journal et adapter ensemble la carte, le graphe, les manifests et les contrôles concernés. Le nombre de packages peut évoluer. Les garanties de confinement et d’intégrité restent obligatoires.

Hypothèses retenues

- Garder les noms des exécutables, leur disposition relative, les formats persistés, les messages IPC et les comportements propres à chaque OS. Pour C01, vérifier que les modes archives d’oxyde.exe ne sont ni utilisés ni exposés comme contrat. Si un usage subsiste ou si la compatibilité est incertaine, les conserver et réexaminer C01 avant toute suppression.
- Conserver shell/oxyde-file-dialog comme crate indépendante avec son propre workspace et son verrou. Exclure les sources vendored.
- Documenter les changements de commandes avant chaque bascule. Préserver les fonctionnalités, les performances d’Oxyde en utilisation et le confinement des workers.

### Source de vérité du découpage

La destination de chaque élément de production, la matrice des dépendances, l'ordre des lots et les transformations nécessaires sont encodés dans [crate-map.toml](../../scripts/migration/crate-map.toml). [crate_graph.py](../../scripts/migration/crate_graph.py) relit tout l'arbre des modules (déclarations `mod`, `#[path]`, `cfg` d'élément et d'instruction, arbres `use`, réexportations, imports globaux, chemins qualifiés, blocs `impl`) et produit le [rapport](crate-graph.md).

Le contrôle `--check` échoue sur :

- un fichier ou un élément de production sans crate cible ;
- une référence de production hors matrice, ou vers une crate extraite à un lot ultérieur ;
- une référence de test qui crée un cycle, vise une crate non déclarée ou une crate extraite plus tard ;
- un `impl` inhérent hors de la crate de son type ou contraire à la règle orpheline ;
- un usage interdit de GPUI ou d'une bibliothèque de compression ;
- une arête autorisée sans usage ni transformation qui la justifie ;
- une transformation planifiée qui ne couvre plus aucune référence, ou prévue après l'extraction de sa crate source ;
- une référence couverte par une transformation absente de l'inventaire figé [planned-references.tsv](../../scripts/migration/planned-references.tsv), ou qui en a disparu ;
- un fichier hors de l'arbre des modules qui ne figure pas dans la liste `[unreached]` de crate-map.toml.

Sur 1 475 fichiers, le relevé de 36aef927 (sources de f7650f6c) ne laisse aucune violation : 288 références franchissent une frontière interdite et relèvent chacune de l'une des 26 transformations décrites plus bas. Les `cfg` sont évalués pour Windows et Linux, avec et sans test, sur les éléments, les fichiers (`#![cfg]`), les instructions et les `use` déclarés en plusieurs variantes, y compris quand un chemin traverse un autre module. Une référence compilée sur les deux OS vers un nom défini une fois par OS compte vers chacune des deux définitions. Les noms nus d'éléments du même module et les chemins de fonctions donnés aux attributs serde (`with`, `default`, `skip_serializing_if`…) comptent comme des références. `--self-test` vérifie chaque cas d'échec et chaque règle d'évaluation sur un arbre fictif, puis l'absence de faux positif sur un arbre propre. L'analyse ne développe pas les macros et ne résout pas les appels de méthode : une dépendance visible seulement par le type d'une expression apparaît à la compilation du lot, que les validations natives exécutent de toute façon.

### Carte initiale des 21 packages

| Packages sous crates/ | Responsabilité |
|---|---|
| oxyde | Assemblage natif, installation de l'implémentation Platform, démarrage, arrêt, coordination des mises à jour et outils. Modes auxiliaires : aperçus via oxyde-ui sur les deux OS, sessions d'icônes et formatage sous Windows |
| oxyde-ui | GPUI, vues, état des interactions, tâches, thème, cinq catalogues, lecture des métadonnées pour le renommage |
| oxyde-core | Types sans accès système : erreurs, FileEntry et types de liste, permissions, applications, langue, validation lexicale des chemins, identifiants de formats d'archive (ArchiveFormat, Codec), suffixes TAR et noms de volumes |
| oxyde-config | Persistance, migrations et recettes sauvegardées dans les répertoires fournis par le contrat de stockage |
| oxyde-platform-api | Trait Platform et instance installée, chemins applicatifs (app_paths), attributs de visibilité des dossiers (DirectoryAttributes, ShownEntries, WalkAttributes), gardes HeldParents et ExtractionRoot, identités et preuves d'historique, diagnostics et étapes de copie, contrats des volumes, du formatage et de la corbeille, construction de FileEntry depuis les métadonnées, résolution des exécutables auxiliaires, surveillance de l'accès rapide |
| oxyde-platform-windows, oxyde-platform-linux | Implémentations par cible, appels système, intégration Shell, lancement confiné, constructeurs de FileNameRules |
| oxyde-worker-runtime | Côté processus auxiliaire, par cible : initialisation confinée et arrêt. Sans GPUI, moteur, implémentation Platform ni dépendance interne |
| oxyde-fs | FileOperationManager, ordonnanceur, contrat des opérations d'archives, copie, déplacement, suppression, collisions, publication, récupération générique, historique, barre latérale et services système |
| oxyde-search | Recherche, parcours, doublons, indexation des archives par oxyde-archive |
| oxyde-rename | Recettes, règles, calcul des noms et des conflits, type Media. oxyde-fs prépare et exécute les mutations. L'appelant fournit les métadonnées et la normalisation des noms |
| oxyde-archive | Implémentation du contrat d'archives d'oxyde-fs, orchestration parent, stockage des mots de passe en mémoire, espace virtuel (listage et renommage compris), sonde, validation, mutations et récupération des archives |
| oxyde-archive-codec | Lecteurs et écrivains de formats sur fichiers ouverts et flux, adaptation aux bibliothèques de compression et conversion de leurs erreurs |
| oxyde-archive-protocol | Trames, identifiants de messages et d'options des workers, transport des secrets, limites, budgets, état d'extraction, erreurs de transport, validation lexicale des noms et découpage d'un index en contenu de dossier (`directory_entries`) |
| oxyde-preview | Décodage, lecteurs de métadonnées fichier, audio et Office, adaptateur SVG avec rendu fourni par l’appelant. Sans dépendance à GPUI ni à Platform. Cache et sessions de vue restent dans oxyde-ui |
| oxyde-preview-protocol | Messages, politiques et limites de décodage, types audio sérialisés (pochette comprise), constantes des modes des workers d'aperçu et d'icônes |
| oxyde-archive-io-worker, oxyde-archive-list-worker | Entrées des processus confinés pour les flux et les listes. Le worker de liste Linux ouvre l'archive dans son bac à sable par HeldParents et l'implémentation Linux, comme aujourd'hui |
| oxyde-image-worker | Modes image, Office et audio sous Windows. Conserver le comportement actuel sur Linux |
| oxyde-folder-launcher | Lanceur du gestionnaire de fichiers |
| oxyde-integration-tests | Neuf suites publiques, fixtures et sondes. Aucune dépendance de production vers ce package |

### Sens des dépendances

Une flèche signifie « dépend de ». La matrice complète figure plus bas et dans crate-map.toml.

~~~text
oxyde → oxyde-ui → services métier → oxyde-platform-api → oxyde-core
oxyde → implémentation native de la cible → oxyde-platform-api
oxyde-search → oxyde-archive → oxyde-fs → oxyde-rename → oxyde-core
oxyde-config → oxyde-rename, oxyde-platform-api
oxyde-archive-codec → oxyde-archive-protocol → oxyde-core
workers archives → oxyde-archive-codec, oxyde-worker-runtime
oxyde-image-worker → oxyde-preview → oxyde-preview-protocol → oxyde-core
implémentations natives, oxyde-ui, workers → oxyde-worker-runtime
~~~

L'application installe les services natifs pour les consommateurs. Les implémentations ne remontent ni vers l'interface ni vers les moteurs. Les protocoles restent indépendants de GPUI, des bibliothèques de compression, du lancement des processus et du stockage. L’interface et le worker image Windows fournissent le rendu SVG de GPUI à oxyde-preview. Les lecteurs restent indépendants de GPUI, même quand les fonctionnalités du workspace sont unifiées.

Chaque extraction livre un README court indiquant API, dépendances autorisées, invariants et filtres de test. Ajouter un AGENTS.md local seulement pour les consignes propres au domaine. Garder les règles communes à la racine.

## Périmètre et méthode

Inventaire des sources Rust du projet, lecture des manifests, des guides, des scripts et des workflows, puis analyse complète des références par crate_graph.py. Cargo metadata --offline --no-deps --format-version 1 identifie au niveau racine 64 déclarations de dépendances toutes catégories et cibles confondues, une bibliothèque, six binaires (oxyde, les quatre exécutables auxiliaires et copy_benchmark), cinq exemples, neuf suites d'intégration et un script de construction. Le dossier vendor reste hors du découpage. La DLL possède son propre workspace et son verrou.

Les lignes ci-dessous comprennent commentaires, blancs et tests incorporés. La catégorie tests séparés regroupe les chemins contenant un dossier tests ou un fichier finissant par _tests.rs. Aucun chronométrage, test natif ou contrôle des DLL chargées n'a été réalisé. Cet audit ne certifie pas les garanties de sécurité.

| Zone de src | Fichiers | Lignes | Responsabilité et décision |
|---|---:|---:|---|
| ui | 453 | 126 187 | Vues GPUI, état, tâches, sessions, miniatures. Dans oxyde-ui depuis le lot 9 |
| platform | 245 | 57 803 | Contrats et implémentations natives. Les éléments `cfg` d'un fichier commun suivent leur cible |
| systems | 67 | 21 167 | Copie, publication, historique, volumes, archives, mises à jour. Séparer par opération |
| commands | 51 | 16 886 | Orchestration, codecs, recherche, renommage et entrées des workers. Distinguer métier et transport |
| utils | 39 | 8 237 | Protocoles, chemins, politique de décodage, matériel. Redistribuer par propriétaire |
| models | 11 | 4 014 | Valeurs, configuration, identité et effets. Ne pas déplacer en bloc |
| Racines, app_paths et bin | 8 | 783 | Assemblage, démarrage, arrêt, exécutables |
| Tests séparés selon la convention ci-dessus | 573 | 63 849 | Suivre le module testé |

Le rapport donne la répartition cible : 31 fichiers sont découpés entre plusieurs crates (12 901 lignes). Les autres suivent leur règle de chemin, et les éléments `cfg(windows)` ou `cfg(linux)` des fichiers communs de platform rejoignent l'implémentation de leur OS, sauf ceux qu'un découpage nomme explicitement. Les réexportations entre crates cibles (`pub use` des modules façades, liste dans le rapport) disparaissent à l'extraction de la crate qui réexporte : ses consommateurs passent au chemin de la crate propriétaire, ou à la façade oxyde_lib pendant la transition.

## Décisions qui déterminent l'ordre

Le rapport liste chaque référence concernée avec son emplacement. Les identifiants renvoient au registre des transformations.

1. **Noyau d'abord.** Les protocoles, le codec et les erreurs partagent les types d'erreur et FileEntry. oxyde-core est donc extrait au lot 2b, avant tout protocole. Il ne contient rien qui appelle Platform : la construction de FileEntry depuis les métadonnées, `get_file_attributes`, le module `hardware`, ainsi que `DirectoryAttributes`, `ShownEntries` et `WalkAttributes`, qui chargent les attributs d'un dossier, rejoignent oxyde-platform-api. L'identifiant Codec rejoint oxyde-core avec ArchiveFormat, tandis que `decoder` et `encoder` deviennent des fonctions du codec (C03). `MAX_VOLUMES` et la langue (Language) vont aussi dans oxyde-core.
2. **Modes morts d'oxyde.exe.** Depuis 35a0db3e (13 octobre), les lanceurs Windows visent oxyde-archive-io-worker.exe et oxyde-archive-list-worker.exe. Les modes archives de main.rs n'ont plus d'appelant, et le mode de liste au format Linux n'en a jamais eu sous Windows. Sous réserve du contrôle de compatibilité, les retirer au lot 1 (C01) évite qu'oxyde dépende des packages workers ou duplique leur entrée. La session d'icônes et le formatage restent dans oxyde.
3. **Plateforme et opérations.** HeldParents, ExtractionRoot (aussi utilisé par le dépôt de fichiers virtuels Windows), les identités d'historique (HistoryFileIdentity, HistoryMoveIdentity, HistoryDeletedItem…), copy_diagnostics, copy_stages, copy_durability, quick_access_watcher et app_paths rejoignent oxyde-platform-api tels quels : ils n'ont aucune dépendance métier. TrashSystemConfig et `is_network_server` y vont aussi. Le reste de transaction.rs, dont Change du renommage, et les déplacements de path_parents.rs vont dans oxyde-fs. Les types affichés par l'interface pour les modèles de documents, la rétention de la corbeille et le menu Nouveau passent des fichiers natifs à oxyde-platform-api, avec `Contents`, le champ privé de ShellNewTemplate. `plain_path` et `drive_letter`, fonctions pures de platform/hardware.rs, restent dans oxyde-platform-api avec `is_network_path` qui les appelle, bien que compilées seulement sous Windows.
4. **Instance Platform (C06).** platform-api garde `platform()` mais lit une instance installée une seule fois par oxyde, avant l'aiguillage des modes auxiliaires. Les deux variantes de `CurrentPlatform` (WindowsPlatform et LinuxPlatform) disparaissent de platform-api. Les implémentations natives exposent `install()`. Les tests de chaque crate qui atteignent `platform()` l'installent par une dépendance de développement vers l'implémentation de la cible et un constructeur `#[cfg(test)]` (crate `ctor`, déjà dans Cargo.lock mais compilée seulement pour macOS, donc nouvelle pour les tests Windows et Linux). Cela évite de modifier 700 appels de production et 40 fichiers de tests. À défaut, un appel explicite en tête de chaque test concerné. Le worker de liste Linux installe l'implémentation Linux, qu'il utilise déjà aujourd'hui pour ouvrir l'archive.
5. **Méthodes du trait.** Les méthodes par défaut du trait qui appellent du code natif (`pdf_grid_thumbnail`, le renommage par lots Linux, les fonctions de thumbnails.rs) deviennent des méthodes implémentées par chaque cible (C08). FileNameRules expose un constructeur public alimenté par chaque implémentation (C07). Le vidage du cache d'icônes et la copie de texte de l'interface passent par le trait (C14). Le repli de `stream_trash_entries` passe chez l'appelant (C09).
6. **Processus auxiliaires.** `finish_archive_worker_shutdown`, `finish_failed_worker_shutdown`, `initialize_preview_worker` et `finish_process_shutdown` sont fournis par oxyde-worker-runtime (C13). Les workers appellent directement les fonctions de leur cible. L’arrêt ne requiert aucune installation de Platform. Les options de ligne de commande sont définies dans les protocoles.
7. **Archives.** Le stockage des mots de passe rejoint oxyde-archive. Le protocole garde ArchiveSecret et son transport, et la conversion vers 7z passe au codec (C02). Côté worker, `receive` renvoie le secret au lieu de remplir `WORKER` (C20, lot 3) ; l'entrée du worker l'y range jusqu'à C05, qui transmet le secret aux lecteurs et supprime `WORKER`. `directory_entries` et `DIRECTORY_NOT_FOUND`, utilisés par le parent pour les volumes RAR et par les lecteurs du codec, rejoignent oxyde-archive-protocol. Les lecteurs du codec reçoivent un fichier ouvert et le secret de la requête (C04, C05), et les implémentations natives reçoivent le secret sans consulter le stockage (C12). Dans commands/archive.rs, les lecteurs locaux (`list_archive_contents_local`, `index_archive_contents_local`…) vont au codec, l'orchestration et les extractions de test au parent. tar_fidelity reste au parent, qui vérifie ses sorties TAR. archive_recovery.rs et archive_move_sources.rs n'ont aucune dépendance d'archive : ils rejoignent oxyde-fs.
8. **Moteur et archives (C16 à C18).** Le contrat d'oxyde-fs couvre exactement ce que le moteur utilise aujourd'hui d'oxyde-archive : `virtual_source`, `virtual_destination`, le verrou de mutation, la vérification des conflits, OwnedTree (remplacé par une garde opaque), ArchiveSecret dans FileOperation (contexte opaque), ArchiveLimits, ArchiveBudget et `MAX_NAME` dans copy.rs. Les méthodes `impl FileOperationManager` de compress.rs, extract.rs et archive_transfer.rs deviennent l'implémentation du contrat dans oxyde-archive. Le listage et le renommage qui tiennent compte de l'espace virtuel (`list_dir`, `rename_item_controlled…` de commands/io.rs) vont dans oxyde-archive, le reste d'io.rs dans oxyde-fs.
9. **Aperçus.** oxyde-preview ne dépend que d'oxyde-core et d'oxyde-preview-protocol. Il peut donc être extrait au lot 5b, avant la plateforme. oxyde-preview-protocol dépend d'oxyde-core pour `base64_bytes`, qui sérialise la pochette (`Cover`) de la réponse audio ; `Cover` rejoint donc le protocole avec AudioMetadata. Politiques, limites, types audio et limites Office passent au protocole. thumbnails.rs cède son traitement ICO et sa lecture Office, ZIP compris, aux lecteurs (C10), y compris dans ses fonctions propres à chaque OS, qui rejoignent sinon les implémentations natives : ZIP y est interdit. Les implémentations natives n'appellent plus de lecteurs portables : la façade les raccorde au traitement des requêtes confinées (C11).
10. **Renommage.** oxyde-rename garde le calcul ; `prepare`, `Source` et `Change` vont dans oxyde-fs avec l'exécuteur. `Refusal`, `Unit`, `single` et `number_duplicates` restent dans oxyde-rename ; `number_duplicates` reçoit les noms des sources et les noms déjà pris de chaque dossier au lieu de lire `Source` et le dossier (C15). L'évaluation de batch.rs reçoit la normalisation des noms et l'appelant prépare les sources (C15). `read_media` passe dans oxyde-ui, qui lit les métadonnées par oxyde-preview.
11. **Interface.** main.rs possède déjà mod ui, hors de lib.rs. Les mises à jour (src/updates.rs depuis le lot 9) et le traçage de l'arrêt (`trace_shutdown_*` de main.rs) sont injectés dans oxyde-ui (C19). Garder les tâches, abonnements, identifiants GPUI, focus et ordre des overlays avec leurs vues. Aucune justification actuelle pour extraire components ou elements.
12. **Tests.** 202 références de tests franchissent une frontière (T01 à T06). Ces tests restent dans la façade tant que les deux crates n'existent pas, puis rejoignent la crate qui consomme l'autre. Aucun test de production ne dépend d'oxyde_lib à la fin du lot 11.
13. **Visibilités.** 342 éléments distincts, aujourd'hui `pub(crate)` ou dans un module privé, sont utilisés par une autre crate cible (liste par paire de crates dans le rapport). Chaque extraction les rend `pub` dans la crate propriétaire, `publish = false`, et marque `#[doc(hidden)]` les aides réservées aux tests. Toute visibilité élargie hors de cette liste doit être justifiée dans le journal.

## Sécurisation de la migration

Le lot 0 fournit la référence fonctionnelle et les moyens de détecter les régressions. Le [journal](progress.md) distingue les preuves acquises, les risques bloquants et les vérifications à faire au jalon concerné.

- **Pilote mécanique** — utiliser les inventaires Windows et Linux archivés, les contrôles du graphe et leurs cas négatifs. Comparer les noms et exécuter les tests déplacés sur leur OS. Aucun banc de performances à lancer.
- **Changement transversal ou sensible** — tester les consommateurs et les garanties concernées sur les OS touchés. Pour les workers, contrôler aussi le lancement confiné, les imports et les échanges réels. La suite complète reste requise après un changement transversal et avant une poussée.
- **Recette finale** — démontrer la parité fonctionnelle et les performances d’exécution sur Windows et Linux natifs. Fedora WSL2 convient aux tests Linux qui y exercent le chemin attendu. WSLg ne valide ni le bureau natif ni les pilotes graphiques. Vérifier plus tôt sur machine native toute fonction dont le comportement dépend de ces conditions.

**Base Git.** La branche `t3/reorganiser-en-crates` part de `f7650f6c`. La référence applicative du lot 0 est `88d9c79fde8dd6d184ed072a963489c53593ac54`. Vérifier branche, SHA et changements locaux avant le travail. Synchroniser avec `main` à un point choisi, en isolant les changements amont. Une avancée de `main` seule ne remet pas en cause les preuves de la base figée.

Tenir [progress.md](progress.md) à jour avec responsable, lot, SHA de départ et de fin, OS, commandes, preuves, écarts, décision et dernier état validé. Conserver les captures brutes par SHA et cible dans les artefacts internes et une copie durable hors de target/. Toute synchronisation ultérieure avec main exige une nouvelle comparaison isolant les changements amont. Garder la référence initiale.

### 1. Registre des risques

P et G désignent probabilité et gravité estimées. Le responsable du lot consigne chaque alerte avec son identifiant, la reproduction et la preuve de résolution. Suspendre les travaux qui dépendent d’une garantie compromise ou non vérifiée à l’étape requise. Consigner séparément les limites de mesure et les vérifications différées. Aucune tolérance pour perte de données, confinement affaibli ou scénario perdu.

| Risque et lots | P / G | Prévention et signal d'arrêt |
|---|---|---|
| R1 · 4, 6, 7 | Faible / critique | Sur fixtures isolées, vérifier identité, liens, jonctions, collisions, Drop des gardes, annulation et récupération. Arrêt si un fichier étranger change ou si une preuve est perdue. |
| R2 · 1, 3 à 7, 10 | Moyenne / critique | Comparer trames, imports natifs et lancement réel sous LPAC et bubblewrap/seccomp. Arrêt si permission supplémentaire, secret divulgué, message invalide accepté ou contrôle parent perdu. |
| R3 · tous | Élevée / critique | Diff automatique des scénarios par OS. Refuser toute suite absente, filtre vide inattendu ou nouvel ignoré inexpliqué. |
| R4 · 2 à 11 | Élevée / forte | crate_graph.py --check et graphe Cargo par cible. Refuser cycle, dépendance hors matrice, visibilité élargie hors liste ou duplication. |
| R5 · 6 à 11 | Élevée / forte | Vérifier DLL, ressources, chemins personnalisés, PDFium, paquets et notices sur les OS concernés. Bloquer si artefact manquant ou mauvais binaire lancé. |
| R6 · 5b, 6, 7, 9 | Moyenne / forte | Relire des copies de profils antérieurs. Vérifier historique, paramètres, focus, sessions et arrêt. Bloquer toute perte d'état. |
| R7 · exécution | Moyenne / forte | Vérifier les performances perçues, le débit et la mémoire. Isoler toute régression reproductible. Refuser la recette en cas de régression ou de preuve insuffisante sur un parcours essentiel. |
| R8 · tous | Élevée / forte | Un responsable des manifests et du verrou, commits autonomes, journal à jour. Suspendre si la base testée devient incertaine ou si le retour arrière devient ambigu. |

### 2. Inventaire automatisé des tests

Créer scripts/migration/test_inventory.py avec modes capture et comparaison, appelé par les scripts natifs. Préparer PDFium, les exécutables et la DLL avant les vérifications.

1. Lire `cargo metadata --offline --locked --no-deps --format-version 1`. Parcourir tous les membres du workspace, même hors de `default-members`. Pour chaque cible à harnais, lancer `cargo test --offline --locked -p <package> <sélecteur> -- --list --format terse`, puis la même commande avec `--ignored` après `--`. Choisir `--lib`, `--bin <nom>`, `--test <nom>` ou `--example <nom>`. Distinguer les exemples seulement compilés par la suite native des tests effectivement exécutés. Traiter séparément doctests, DLL via son manifest, scripts et lanceurs personnalisés.
2. Produire tests.json par OS, architecture, toolchain, profil et fonctionnalités. Conserver SHA, package, genre et nom de cible, nom qualifié, statut ignoré et résultat réel de la suite native. Vérifier codes de sortie, correspondance découverte/exécution et passage isolé de preview_jobs. Versionner les cibles volontairement vides par OS, package et cible Cargo avec la raison liée à `cfg`. Refuser un filtre inattendu à zéro et toute disparition sur l'OS propriétaire. Tester les deux cas dans le comparateur.
3. Comparer les ensembles au lot 0 et au dernier lot validé. Versionner une correspondance bijective ancien → nouveau pour les déplacements, notamment ceux des transformations T01 à T06. Signaler ajouts, suppressions, doublons, nouveaux ignorés et tests découverts non exécutés. Justifier chaque ajout ou retrait par référence et OS dans le registre. Contrôler les prérequis Linux avec les flux non capturés par libtest et lancer la sélection explicite d'ignorés sur fixtures avant les lots concernés. Échouer sur anomalie non résolue, sortie illisible ou référence manquante. Les 2 789 annotations statiques ne constituent pas un seuil.
4. Tester sur deux inventaires identiques puis simuler disparition, nouvel ignoré, renommage déclaré, collision et substitution à effectif constant. Vérifier les codes de sortie. Réserver les passages complets aux validations transversales et jalons CI. En itération, contrôler uniquement les cibles touchées.

### 3. Performances d’exécution

**Objectif.** À travail et résultats identiques, conserver la réactivité, le débit et la consommation mémoire de la version de référence. La réussite de la compilation reste nécessaire. Sa durée et celle du lancement des harnais de tests sont hors des critères de migration. Aucune campagne de chronométrage Cargo n’est programmée.

**Pendant la migration**, réutiliser les captures du lot 0. Un déplacement mécanique se vérifie avec le graphe, la compilation et les tests ciblés. Mesurer un parcours si le changement affecte son exécution ou si un ralentissement est signalé, par exemple une copie supplémentaire, un décodage déplacé sur le fil UI ou une modification du lancement confiné. Limiter la mesure à ce parcours.

**À la recette**, comparer directement la référence applicative du lot 0 au candidat final sur chaque OS, avec les mêmes outils, dépendances tierces, matériel, réglages, corpus, profils jetables et politique de cache. Reconstituer la référence sur le banc choisi si nécessaire. Vérifier le résultat fonctionnel avant de comparer les temps. Inclure la version distribuée sans instrumentation pour confirmer les parcours visuels et tout écart observé avec une sonde.

| Groupe | Scénarios | Indicateurs |
|---|---|---|
| Interface | Premier lancement et relance, dossier de 10 000 entrées, défilement et aperçu du même corpus | Temps avant interaction, latence des images, pic mémoire |
| Moteurs | Copie de 10 000 petits fichiers puis d'un fichier de 1 Gio, recherche, création et extraction sur corpus déterministe | Durée, débit, mémoire maximale et vérification des résultats |
| Workers | Lancement réel et première réponse valide sur archive, image et document Office selon OS | Latence, taille, mémoire du processus et imports natifs |

Utiliser le [guide des mesures](README.md#interprétation-des-mesures). Examiner les écarts appariés, les valeurs absolues et leur dispersion. Les seuils de l’outil signalent les écarts à examiner. Même en dessous du seuil, une dégradation perceptible et reproductible appelle une correction. Le pic RSS des enfants Linux inclut le lanceur. Il ne prouve pas la consommation d’un worker individuel.

En cas d’alerte, vérifier le corpus et l’environnement, puis refaire uniquement le scénario concerné. Si la dispersion persiste, arrêter les répétitions automatiques. Utiliser une mesure indépendante sur un banc adapté ou laisser le point ouvert pour la recette. Une mesure instable sur deux copies identiques ne démontre ni régression ni parité. Une régression d’exécution confirmée suspend le lot responsable jusqu’à correction.

### 4. Matrice des dépendances internes autorisées

Dépendances directes de production, préfixe oxyde- omis sauf pour oxyde. crate-map.toml fait foi ; le tableau en est la copie lisible. Chaque arête est utilisée par le code actuel, sauf les arêtes marquées, introduites par la transformation indiquée. Les dépendances de test supplémentaires et les bibliothèques tierces interdites sont dans le même fichier.

| Package | Lot | Dépendances autorisées |
|---|---|---|
| core | 2b | aucune |
| archive-protocol | 3 | core |
| archive-codec | 4 | core, archive-protocol |
| preview-protocol | 5a | core |
| preview | 5b | core, preview-protocol |
| platform-api | 6a | core, archive-protocol, preview-protocol |
| worker-runtime | 6b | aucune |
| platform-windows, platform-linux | 6d | core, platform-api, archive-protocol, preview-protocol, worker-runtime |
| rename | 7a | core |
| config | 7a | core, rename, platform-api |
| fs | 7c | core, platform-api, rename |
| archive | 7d | core, platform-api, fs, archive-protocol |
| search | 7d | core, platform-api, archive |
| integration-tests | 8 | aucune en production. En test, bibliothèques publiques nécessaires aux neuf suites |
| ui | 9 | core, config, platform-api, fs, archive, archive-protocol, preview, preview-protocol, search, rename, worker-runtime |
| archive-io-worker | 10 | worker-runtime, archive-codec, archive-protocol |
| archive-list-worker | 10 | core, worker-runtime, archive-codec, archive-protocol, platform-api, platform-linux (C06) |
| image-worker | 10 | worker-runtime, preview, preview-protocol |
| folder-launcher | 10 | platform-windows |
| oxyde | 11 | ui, core, config, platform-api, platform-windows, preview-protocol, fs, platform-linux (C06), worker-runtime, archive |

Au lot 0, rejouer `python scripts/migration/crate_graph.py --self-test` et `--check`, archiver le rapport avec le SHA et vérifier à la main trois références tirées au hasard dans chaque section. Dès le lot 2, la CI exécute `--check` sur chaque poussée. Vérifier en plus les arêtes Cargo déclarées et résolues par cible avec cargo metadata et cargo tree, séparément pour les dépendances de build, de test et les fonctionnalités : le script contrôle le code, Cargo contrôle les manifests. Refuser toute dépendance de production vers integration-tests, tout retour des extractions vers oxyde_lib et toute dépendance de worker-runtime vers une implémentation Platform. Modifier crate-map.toml dans le même commit que le code qu'il décrit, avec la justification dans le journal.

**Contrôle de GPUI selon l'état de chaque exécutable**

| Étape | Contrôle obligatoire |
|---|---|
| Dès le lot 0, sur les deux OS | Relever les imports natifs des binaires livrés et vérifier le lancement confiné. Répéter après chaque changement concerné. Tant qu'un worker appartient au package racine, son graphe Cargo est partagé avec l'application qui utilise GPUI. crate_graph.py vérifie déjà qu'aucun code destiné aux protocoles, au codec, à worker-runtime, aux implémentations natives, aux moteurs ni aux workers d'archives n'utilise GPUI. |
| Dès chaque extraction de bibliothèque | Refuser GPUI direct ou transitif dans les protocoles, oxyde-preview, le codec, worker-runtime et les implémentations natives (le worker de liste Linux dépend de platform-linux). Vérifier le graphe de production par cible avec `cargo tree --offline --locked -p <package> --target <triple> -e normal`. |
| Lot 10, worker par worker | Dès la création de chaque package de worker d'archives, lui appliquer aussi l'interdiction de GPUI et maintenir le contrôle des imports du binaire livré. Vérifier le worker image séparément avec ses fonctionnalités réelles, dont le rendu SVG sous Windows. |

Refuser un membre inconnu de la carte. Vérifier aussi les chemins inverses vers GPUI dans le graphe unifié de production du workspace avec les fonctionnalités requises par les binaires. Une fois le worker image extrait, vérifier la présence de GPUI pour le SVG Windows et son absence pour le programme vide Linux.

Tester le passage d'un binaire racine à un package autonome sur un graphe Cargo fictif. Une dépendance indirecte à GPUI doit bloquer le premier worker d'archives extrait, même si le second appartient encore à la racine.

Dès le lot 2, identifier la façade de transition par son manifest racine, distinct du futur crates/oxyde. Les transformations du registre ci-dessous sont les seules exceptions admises : chacune nomme ses références, son lot et son action. Refuser toute référence hors registre. Une transformation doit avoir disparu du registre, et ses références du code, avant l'extraction de la crate source. Vider le registre à la sortie du lot 11.

### 5. Retour arrière par lot

Avant chaque lot, vérifier Git, préserver les travaux locaux et enregistrer le dernier SHA validé. Séparer déplacement mécanique et adaptation de comportement. Découper les lots 4 par lecteur puis écriture, 6 et 7 selon les sous-lots détaillés plus bas, 10 par exécutable. Chaque sous-lot possède son propre point de reprise.

En cas d'échec, arrêter les lots dépendants, conserver les preuves et reproduire sur le dernier SHA valide dans un worktree de contrôle si nécessaire. Pour des commits déjà intégrés, annuler les seuls commits concernés en ordre inverse avec git revert, dépendants d'abord. Éviter toute réinitialisation destructive. Restaurer ensemble sources, tests, manifests, verrou, crate-map.toml, scripts et ressources. Recompiler dans une cible propre avant de rejouer le contrôle défaillant et la validation précédente.

| Lot | Périmètre à restaurer et preuve de reprise |
|---|---|
| 0 | Conserver les captures invalides à part et reprendre uniquement le contrôle dont la preuve manque à l’étape concernée |
| 1 | Rétablir chemins et déclarations mod, comparer les noms qualifiés. Pour C01, rétablir les modes et rejouer les suites d'archives |
| 2 | Restaurer manifest, verrou, scripts de version, CI antérieurs, vérifier les cibles et la version Cargo |
| 2b | Rétablir oxyde-core dans la façade avec ses réexportations, rejouer les tests de FileEntry, d'erreurs et de chemins |
| 3 | Rétablir trames, types de transport, adaptateurs et chemins des fixtures. Rejouer les trames de référence et vérifier la découverte des tests consommateurs |
| 4 | Restaurer le codec et ses conversions, reconstruire les deux workers et vérifier extraction, mutation et erreurs de mot de passe |
| 5a | Rétablir limites, types audio, messages Office et adaptateurs des deux côtés, rejouer les trames de référence |
| 5b | Revenir aux lecteurs de la façade, vérifier aperçu, Office, SVG et cache sur les deux OS |
| 6 | Restaurer ensemble contrat, chemins, filtres release, conditions de compilation par OS, sondes, installation de Platform, runtime des workers et implémentations compatibles, retester mode portable, gardes, lancement natif et arrêt des workers |
| 7 | Rétablir ensemble contrats et implémentations, y compris préparation des renommages, secrets et indexation. Rejouer conflits de noms, recherche en archive, transferts mixtes, annulation, historique, récupération et chargement des profils |
| 8 | Rétablir les suites, les chemins des fixtures et les anciens lanceurs. Garder la découverte nécessaire à la recherche du lot 7d. Vérifier les neuf cibles et les deux benchmarks d'archives |
| 9 | Restaurer interface, démarrage, exemples, filtres CI et chemin de la clé de mise à jour, vérifier focus, arrêt et signature sur fixture |
| 10 | Restaurer le binaire et ses ressources dans le package précédent. Réappliquer les contrôles correspondant à ce package, reconstruire et vérifier les imports natifs et le confinement |
| 11 | Rétablir le package racine et les chemins antérieurs en gardant la version partagée du lot 2, valider la distribution sans publication |
| 12 | Refuser la livraison, isoler le premier lot fautif puis appliquer sa procédure et refaire la recette |

Tester le retour arrière dans un espace jetable si sa sûreté est incertaine. Git ne restaure ni les données utilisateur ni les inscriptions système. Utiliser exclusivement des profils de test et consigner le nettoyage des modifications système temporaires.

## Agents IA et budget de raisonnement

**Un seul agent actif à la fois.** Utiliser GPT-6.3 Astra en medium par défaut. Le tableau des lots indique l'effort recommandé pour la tâche principale. Le budget réel dépend du contexte et des reprises. Au pilote, relever la consommation si elle est visible, la durée et les corrections nécessaires pour ajuster le découpage.

| Travail | Modèle | Effort |
|---|---|---|
| Documentation et inventaire simple | GPT-6.2 Sol | low |
| Déplacement mécanique sans changement de comportement | GPT-6.2 Sol | medium |
| Développement courant et tests ciblés | GPT-6.3 Astra | medium |
| Architecture, sécurité, revue sensible et recette finale | GPT-6.3 Astra | high |

### Ajuster l'effort au risque

- Passer à **high** pour les décisions touchant au confinement, aux protocoles IPC, à la durée de vie des gardes, à la publication de fichiers ou à la récupération, même dans un lot medium.
- En cas de blocage, isoler le scénario, reproduire l'échec et réduire le changement. Réserver **xhigh** à une question précise qui résiste encore en high. Revenir au niveau du lot dès sa résolution.
- Les contrôles natifs, critères d'arrêt et procédures de reprise restent identiques. Une preuve absente reste à obtenir, quel que soit l'effort utilisé.

### Travail séquentiel et passage de relais

1. **Ouverture** — regrouper les changements cohérents. Relire les consignes applicables, le dernier état de docs/migration/progress.md, les sections pertinentes du plan et les transformations du lot dans le rapport. Vérifier branche, SHA et changements locaux. Limiter l'analyse au périmètre touché et à ses consommateurs : `crate_graph.py --items <fichiers>` donne pour chaque élément ses utilisateurs et ses dépendances par crate.
2. **Exécution** — préparer un changement atomique. Automatiser les comparaisons répétitives et consulter les écarts en priorité. Conserver les sorties brutes pour investigation. Réserver les audits globaux aux jalons prévus ou à une anomalie transversale.
3. **Revue** — pour un déplacement mécanique, relire le diff, comparer les tests concernés et vérifier le graphe. Réserver la revue indépendante aux changements sensibles (intégrité des fichiers, confinement, IPC, secrets, compatibilité des profils), aux corrections critiques et à la recette finale. Regrouper les sous-lots cohérents si leurs garanties sont vérifiables ensemble. Présenter le diff, les invariants et les preuves ciblées.
4. **Transmission** — consigner brièvement SHA, périmètre, contrôles et résultats par OS, limites et point de reprise. Indiquer les revues nécessaires et leur état. Une alerte suspend uniquement les travaux qui dépendent du point bloquant.

## Migration proposée par lots

Chaque lot est révisable séparément. Un déplacement mécanique et une modification de comportement ne doivent pas partager un commit. Avant chaque extraction, vérifier les usages de pub(crate), super, include_str!, include_bytes!, file!, env! et #[path] : le rapport liste les visibilités à élargir et les chemins qui sortent du package. Réexporter temporairement par le chemin historique si nécessaire. Éviter les dépendances des nouveaux packages vers oxyde_lib, y compris via les utilitaires de test. Chaque lot se termine avec `crate_graph.py --check` à zéro et les transformations de son lot retirées du registre.

| Lot | Effort | Prérequis | Travail et condition de sortie |
|---|---|---|---|
| 0 — Référence | `high` | Aucun | Archiver les inventaires fonctionnels Windows et Linux, le graphe, les tests négatifs, les contrôles des workers et les observations d’exécution disponibles. Indiquer quelles preuves restent à obtenir pour la recette. |
| 1 — Pilotes | `medium` | 0 | Déplacer le bloc interne de windows_preview_cache.rs vers windows_preview_cache/tests/cache.rs en conservant mod tests. Renommer physiquement file_copy/tests/tests.rs en scenarios.rs en conservant son module. Comparer les noms qualifiés et exécuter les filtres. Avant C01, reconfirmer l’absence d’appelant et la prise en charge par les workers dédiés. Une fois la compatibilité établie, dans un commit séparé, retirer les modes archives d'oxyde.exe (C01) et rejouer les suites d'archives sur les deux OS. |
| 2 — Workspace | `medium` | 0 | Ajouter [workspace] avec resolver = "2", membres explicites, default-members = ["."] et exclusions de la DLL et des packages vendored. Conserver [package], default-run, profils, patch GPUI et build.rs à la racine. Centraliser la version et adapter ses consommateurs dès ce lot. Brancher crate_graph.py --check et la vérification de tous les membres en CI avant le premier membre. Vérifier workspace_members et les versions avec Cargo. |
| 2b — Noyau | `medium` | 1, 2 | Déplacer vers oxyde-core les éléments affectés à core par crate-map.toml : erreurs, FileEntry et types de liste, permissions, applications, langue, chemins, ArchiveFormat, l'identifiant Codec, suffixes TAR, volumes RAR. Laisser dans la façade la construction de FileEntry depuis les métadonnées et les fonctions qui appellent Platform (T03). Détacher les opérations de compression de Codec (C03). Réexporter par les chemins historiques. Vérifier qu'oxyde-core ne dépend d'aucun membre et n'utilise ni GPUI ni bibliothèque de compression. |
| 3 — Contrat archives | `high` | 2b | Préparer les fixtures partagées avant le premier déplacement. Créer crates/oxyde-archive-protocol, publish = false. Déplacer validation lexicale, limites, budgets, état d'extraction, identifiants, options des workers, types de transport et trames par petits commits. Garder dans la façade le stockage des mots de passe, ExtractionRoot et la résolution des exécutables. Appliquer C02 et C20. Comparer des trames de référence avant/après, y compris erreurs et entrées tronquées. |
| 4 — Codecs archives | `high` | 3 | Déplacer vers oxyde-archive-codec les codecs, les lecteurs et les conversions propres aux formats, sur fichiers ouverts (C04) avec le secret de la requête (C05). Conserver lancement, confinement, vérification, publication, annulation et récupération côté hôte. Garder dans la façade les tests qui lisent par chemin ou écrivent sur disque (T01). Vérifier les deux workers et les mutations sur les deux OS, y compris les archives protégées. |
| 5a — Protocole des aperçus | `high` | 2b | Extraire vers oxyde-preview-protocol les politiques et limites partagées, les types audio sérialisés et leur validation, les constantes de modes et les réponses Office, dont la recherche. Garder les lecteurs hors du protocole. Comparer les trames valides, tronquées et en erreur, y compris les anciennes réponses audio. |
| 5b — Décodage des aperçus | `medium` | 2b, 5a | Extraire oxyde-preview : décodage, lecteurs de métadonnées, Office, audio et adaptateur SVG commun, qui remplace le #[path] du worker image sans oxyde_lib. La façade continue d'appeler les lecteurs aux mêmes endroits. Vérifier cache, budgets et modes réels sur les deux OS. |
| 6 — Contrats et plateforme | `high` | 3, 5b | Suivre les sous-lots 6a à 6d ci-dessous. Extraire oxyde-platform-api, oxyde-worker-runtime et les deux implémentations natives. Compiler tout le workspace sur chaque OS. Vérifier les chemins, les sondes, les gardes et les processus sur chaque OS sans dépendance de la plateforme vers la façade ou les lecteurs portables. |
| 7 — Moteurs et configuration | `high` | 4, 6 | Suivre les sous-lots 7a à 7d. Valider la séparation de FileOperationManager avant de déplacer oxyde-fs. Vérifier préférences, ordonnanceur, historique, collisions, mutations, recherche en archive et recherche Office. |
| 8 — Intégrations | `medium` | 7 | Étendre la découverte des exécutables du lot 7d aux neuf suites et aux benchmarks d'archives. Déplacer les suites, support et README dans oxyde-integration-tests et actualiser les inclusions des fixtures. Remplacer les imports oxyde_lib par les API propriétaires. Vérifier la découverte et les exécutions natives avant de déplacer le premier binaire. |
| 9 — Interface et outils | `high` | 8 | Extraire oxyde-ui, injecter les services de démarrage, d'arrêt et de mise à jour (C19). Adapter le contrôle de signature, le filtre preview_jobs et les inclusions des catalogues et du guide des raccourcis. Déplacer les exemples métier auprès de leurs moteurs. Garder copy_benchmark et generate_application_icons dans oxyde. Adapter distribution-icon.ps1. Vérifier les cinq exemples, le benchmark, les parcours visuels et l'arrêt. |
| 10 — Exécutables | `high` | 9 | Créer les deux packages workers d'archives, puis oxyde-image-worker et oxyde-folder-launcher, un à la fois. Déplacer leurs ressources et adapter les listes de livraison Windows/Linux. Scinder build.rs : chaque package exécutable compile sa propre ressource Windows, oxyde.rc ou worker.rc, et un seul build.rs, celui d'oxyde, copie PDFium près des exécutables. Après chaque déplacement, vérifier le graphe du nouveau package, les deux compilations natives, le lancement réel, le confinement, PDFium et les imports natifs. |
| 11 — Racine virtuelle | `medium` | 10 | Déplacer le package applicatif restant et son build.rs dans crates/oxyde. Retirer oxyde_lib après contrôle de tous ses consommateurs. Conserver la version partagée. Finaliser chemins, profils, scripts et documentation. Vérifier l’accord des membres avec la carte à jour, l'absence de cible à la racine et un registre des transformations vide. |
| 12 — Recette | `high` | 11 | Comparer au lot 0 la découverte, les résultats, les performances d’exécution, les importations natives et les artefacts livrés. Tester la DLL séparément, les paquets Linux, les ressources Windows et les scénarios visuels. Documenter chaque écart avant clôture. |

L'ordre recommandé est 0 → 1 → 2 → 2b → 3 → 4 → 5a → 5b → 6 → 7 → 8 → 9 → 10 → 11 → 12. Les lots 5a et 5b peuvent aussi précéder les lots 3 et 4. Pour annuler une extraction, rétablir ensemble le module, ses tests, les scripts, le manifest, crate-map.toml et le verrou du lot. Ne pas maintenir deux implémentations en parallèle.

### Registre des transformations

| Id | Lot | Transformation |
|---|---|---|
| C01 | 1 | Retirer de main.rs les modes archives Windows d'oxyde.exe, sans appelant depuis 35a0db3e |
| C02 | 3 | Remplacer ArchiveSecret::seven par une conversion dans oxyde-archive-codec |
| C03 | 2b | Codec reste un identifiant dans oxyde-core ; decoder et encoder deviennent des fonctions du codec |
| C04 | 4 | Les lecteurs reçoivent un fichier ouvert ; l'ouverture par HeldParents et Platform passe chez l'appelant (worker de liste Linux, tests du parent) |
| C05 | 4 | Les lecteurs reçoivent le secret de la requête au lieu de consulter le stockage ; WORKER disparaît |
| C06 | 6a | platform() lit une instance installée par oxyde ; tests et worker de liste Linux l'installent eux-mêmes |
| C07 | 6a | FileNameRules expose un constructeur public, alimenté par chaque implémentation |
| C08 | 6a | Les méthodes par défaut du trait qui appellent du code natif deviennent des méthodes implémentées par cible |
| C09 | 6a | Le repli de stream_trash_entries passe chez l'appelant métier |
| C10 | 6a | ICO et lecture Office de thumbnails.rs, ZIP compris, passent aux lecteurs d'oxyde-preview |
| C11 | 6c | Les implémentations natives n'appellent plus les lecteurs ; la façade les raccorde aux requêtes confinées |
| C12 | 6a | Le transport natif reçoit le secret de la requête |
| C13 | 6b | Réalisée dans `c11be7e2`. oxyde-worker-runtime porte l’initialisation confinée et l’arrêt des workers. Les six références temporaires ont été retirées. |
| C14 | 6a | Vidage du cache d'icônes et copie de texte par le trait Platform |
| C15 | 7a | Réalisée dans `437e16f1`. `assess` reçoit les entrées capturées, les noms pris de chaque dossier avec leur normalisation et la préparation de l'appelant ; `directory_order` reçoit la normalisation. Les cinq références temporaires ont été retirées. |
| C16 | 7b | Réalisée dans `f8fcbaf2`. Le contrat `ArchiveOperations` de `systems/file_ops/archives.rs` couvre sources et destinations virtuelles, transferts, suppressions, nouveaux dossiers, compression, extraction, conflits, gardes opaques des vues et budget des vues ; `oxyde_lib::install()` installe l'implémentation de `crates/oxyde-archive/src/systems/archive_operations.rs` depuis 7d. Les douze références temporaires ont été retirées. |
| C17 | 7b | Réalisée dans `92abfdb9` (`ArchiveContext` à la place de `archive_password`) et `f8fcbaf2` (ArchiveBudget, ArchiveLimits et `MAX_NAME` derrière le budget des vues). Les quatre références temporaires ont été retirées. |
| C18 | 7b | Réalisée dans `756742ae`. compress.rs, extract.rs et archive_transfer.rs deviennent `systems/archive_operations/{compress,extract,transfer}.rs`, en fonctions de l'implémentation. Les trois références temporaires ont été retirées. |
| C19 | 9 | Réalisée dans `1cbe68bf`. L'interface reçoit `Services` à la construction d'`OxydeApp` : le gestionnaire d'opérations commun, `Updates` et `Release` pour vérifier, télécharger, lancer et nettoyer une version, `ShutdownTrace` pour l'arrêt. `src/services.rs` les implémente dans le binaire. Les quinze références temporaires ont été retirées. |
| C20 | 3 | receive renvoie le secret reçu ; l'entrée du worker le range dans WORKER (façade) jusqu'à C05 |
| T01 | 4 | Tests des lecteurs sur disque transférés de la façade à oxyde-archive dans `96ed8ef3` |
| T02 | 3 | Tests du stockage des mots de passe et d'ExtractionRoot : suivent leur code |
| T03 | 2b | Tests de construction de FileEntry et d'attributs : suivent ces fonctions dans oxyde-platform-api |
| T04 | 7c | Réalisée dans `0649ebe0`. Tests de vraies archives et de l’espace de noms mixte transférés à oxyde-archive dans `96ed8ef3`. Les 69 références ont été retirées. |
| T05 | 6a | Tests de platform-api qui utilisent le moteur ou des fonctions Windows : leur consommateur ou leur cible |
| T06 | 6d | Tests natifs qui exercent moteur, archives ou lecteurs : leur consommateur, avec l'implémentation native en dépendance de développement |

### Lots 3 et 4 — isoler le protocole et les codecs d'archives

**Fixtures avant le premier déplacement du lot 3.** Une dépendance n'est pas compilée avec le `cfg(test)` de son consommateur. Recenser les aides privées utilisées par plusieurs futurs packages, dont `test_iso_image`, `windows_reparse_tests` et les auxiliaires du simulateur de flux de archive_io_codec.rs. Pour chaque aide, identifier ses consommateurs et distinguer les données de test des fonctions de production à tester.

- Réutiliser support/iso.rs (dans crates/oxyde-integration-tests/tests depuis le lot 8) après comparaison des images produites. Inclure la source commune dans les modules de tests concernés par `#[path]`, sous `#[cfg(test)]`. Garder les noms des scénarios, leur parent Rust et les éventuels adaptateurs privés locaux.
- Pour les jonctions, isoler les utilitaires Windows dans tests/support avec `#[cfg(all(test, target_os = "windows"))]` côté consommateur. Fournir depuis le test le service natif ou le chemin de PowerShell requis par l'aide. Garder les dépendances Windows en développement sous condition de cible.
- Ne pas exporter de fonction privée pour les besoins d'un autre package. Si un scénario exige des détails internes de deux modules, conserver les assertions privées chez leur propriétaire et tester leur interaction via le contrat public. Compiler et exécuter les filtres de chaque consommateur séparément dès son extraction, puis après le transfert de tests/support au lot 8.

**Répartition des responsabilités**

| Élément actuel | Destination et transition |
|---|---|
| `ArchiveFormat`, `Codec` | Identifiants sans accès système dans oxyde-core dès le lot 2b. `Format::Stream(Codec)` et `Operation::{Decode, Encode}` restent dans oxyde-archive-protocol avec les champs optionnels, les limites et la validation. Garder la compatibilité des messages existants. |
| `ArchiveSecret` | Le protocole porte la valeur de transport bornée, sa sérialisation et les trames de liste. Conserver la limite de 1 024 octets UTF-8, le masquage de Debug et l'effacement à la libération. La conversion vers sevenz_rust2 passe au codec (C02). Le processus auxiliaire reçoit uniquement le secret de sa requête. |
| `Codec::decoder`, `Codec::encoder` et adaptations ZIP, 7z et RAR | Au lot 2b, ces opérations deviennent des fonctions libres de la façade (C03). Rust impose de définir les méthodes inhérentes dans la crate du type. Au lot 4, oxyde-archive-codec prend les fichiers et flux ouverts, adapte les valeurs aux bibliothèques et convertit leurs erreurs vers les erreurs d'oxyde-core. |
| Mots de passe mémorisés | Depuis 7d, le parent conserve le stockage en mémoire dans oxyde-archive. Il associe chemin affiché et chemin résolu hors du fil UI. Dès le lot 4 pour le codec (C05) et le lot 6 pour le transport natif (C12), fournir la valeur nécessaire à la requête sans faire consulter le stockage. |
| `ExtractionRoot`, `ExtractionDestination` | Gardes de destination confinée, utilisées aussi par le dépôt de fichiers virtuels Windows : façade au lot 3, oxyde-platform-api au lot 6a. |
| `worker_executable` et sa substitution de test | Façade au lot 3, oxyde-platform-api au lot 6a, à côté des implémentations qui lancent les workers. |

Comparer en mémoire les trames avec et sans secret factice. Pour les trames sensibles, ne conserver que les résultats des contrôles. Vérifier les erreurs distinctes de mot de passe manquant ou incorrect, les limites et les trames tronquées. Tester lecture et extraction ZIP, 7z et RAR, création et reconstruction protégées ZIP et 7z. Exclure les secrets des arguments, journaux, profils et artefacts de mesure. Conserver le contrôle du parent et le confinement en cas d'échec.

**Point de décision après le lot 3.** Tester oxyde-archive-protocol seul sur chaque OS. Contrôler ses dépendances normales et de développement. En dehors d'oxyde-core, il ne doit nécessiter ni GPUI, ni implémentation native, ni moteur de fichiers, ni oxyde, ni bibliothèque de compression. En cas d'échec, corriger la séparation interne avant de poursuivre.

### Lots 5a, 5b et 6 — aperçus puis plateforme

**5a et 5b.** oxyde-preview-protocol ne dépend que d'oxyde-core et oxyde-preview ne dépend que d'oxyde-core et du protocole. Le worker image Windows et la façade appellent les lecteurs par leur nouveau chemin ; les implémentations natives les appellent encore jusqu'au sous-lot 6c, à travers la façade. Préserver le chargement tardif des polices et la recherche Office avec sa réponse dédiée.

**6a — Contrats et chemins.** Extraire oxyde-platform-api. Le tableau fixe le propriétaire de chaque responsabilité avant de déplacer les implémentations.

| Domaine | Contrat ou données | Exécution |
|---|---|---|
| Instance | `platform()` et `install()` (C06) | oxyde installe l'implémentation de la cible avant l'aiguillage des modes auxiliaires et le profil normal. Les tests l'installent par dépendance de développement. |
| Stockage | app_paths : répertoires résolus, temporaire système et mode portable | oxyde initialise une seule fois les chemins. Les consommateurs, dont oxyde-config et le journal de récupération, lisent ce contexte. |
| Parents et preuves | HeldParents, ExtractionRoot, FileIdentity, DirectoryAttributes, identités d'historique et contrats de vérification | Les implémentations natives gardent les ressources vivantes. oxyde-fs décide de la publication, de l'annulation et du nettoyage. |
| Volumes et formatage | Types communs de volume, requête, progression, erreur, disposition et validation | oxyde-platform-windows porte le verrouillage, les accès disque, la vérification de capacité et l'écriture FAT32. Conserver les tests hors Windows des calculs purs. |
| Copie | copy_diagnostics, copy_stages et copy_durability, déplacés tels quels | Le code natif émet étapes et chronométrages par ces collecteurs, le moteur les lit. Aucun rappel vers oxyde-fs. |
| Corbeille et surveillance | TrashSystemConfig, contrats d'énumération et de notification, quick_access_watcher | Confier à l'appelant métier le repli de stream_trash_entries (C09). Garder les opérations natives par OS. |
| Aperçus | oxyde-preview-protocol possède les échanges du lot 5a. Les interfaces natives ne dépendent d'aucun lecteur | Séparer dans linux_preview.rs le lancement parent des lectures Office et audio du processus auxiliaire. Déléguer le traitement ICO et la lecture Office de thumbnails.rs aux lecteurs (C10). |

Fournir une seule instance de Platform par processus. Conserver l'aiguillage des modes auxiliaires avant la préparation du profil normal. Pour ce profil, résoudre les chemins depuis l'exécutable et préparer le mode portable avant le runtime et les threads. Tester répertoire lié, temporaire système, profil non inscriptible et absence de repli silencieux. Basculer le filtre release de _distribution.yml dès le déplacement de chaque groupe de tests app_paths. Exiger un effectif positif par filtre attendu.

**Frontière à la sortie de 6a.** Une seule installation par processus dessert les contrats communs et `MediaPlatform<I, R>`. Dans les workers d’archives Linux, ce même registre conserve le type concret pour que l’éditeur de liens puisse éliminer les services multimédias. Les paramètres de type laissent les tampons image et les réponses de la façade hors du graphe de l’API. Les tests qui ont besoin de l’implémentation réelle restent chez le consommateur jusqu’à l’extraction des bibliothèques natives. Le raccordement des lecteurs auxiliaires de `linux_preview.rs` relève de C11 en 6c. Jusqu’à C13, le worker d’E/S Linux utilise encore la plateforme pour l’initialisation confinée et l’arrêt. Aucune de ces entrées auxiliaires ne prépare le profil normal.

**6b — Processus auxiliaires.** Extraire oxyde-worker-runtime par cible (C13). Inscrire dans AGENTS.md l'exception à la règle Platform pour les appels système d'initialisation confinée et d'arrêt de ces processus. Garder le contrôle de démarrage avant toute ouverture de document et les codes de sortie existants. Les workers d'E/S d'archives et d'images n'initialisent ni profil utilisateur ni implémentation Platform. Le worker de liste Linux installe l'implémentation Linux, qu'il utilise déjà pour ouvrir l'archive dans son bac à sable.

**Frontière à la sortie de 6b.** Après validation de l’octet de démarrage, les aperçus et les icônes Windows règlent le DPI, les workers Linux surveillent la fermeture de l’entrée standard. Les codecs Windows par handle ne préparent aucune interface. L’arrêt des workers est statique. Seul le worker de liste Linux conserve l’installation typée nécessaire aux gardes d’archives. L’application termine ses services natifs avant de déléguer la sortie finale à la même bibliothèque. Les superviseurs, les budgets et le lancement confiné restent dans les implémentations natives.

**6c — Lecteurs hors des implémentations natives.** Raccorder oxyde-preview depuis la façade au point de traitement des requêtes confinées (C11). Les implémentations natives gardent transport, lancement et services propres à l'OS. Vérifier que les lecteurs portables ne sont plus importés par les futurs packages natifs. Préserver les parcours de src/ui/preview_worker.rs sur les deux OS, notamment PDF, vidéo et médias sous Windows. Tester séparément les modes d'oxyde-image-worker et les sessions d'icônes.

**Frontière à la sortie de 6c.** La façade de transition réexporte `preview_readers::local_preview_worker_reply` sous son chemin historique `platform::local_preview_worker_reply`. Cette réexportation reste dans la façade quand les implémentations natives seront extraites. La carte affecte le traitement à ui, comme le raccordement des miniatures. Sous Linux, il ouvre le document monté pour le texte structuré Office, la recherche Office et les deux formats de pochette. Sous Windows, ces lectures restent dans le worker d’images par handle. Les deux superviseurs et les deux lecteurs partagent le délai de recherche du protocole.

**6d — Une implémentation à la fois.** Extraire oxyde-platform-windows puis oxyde-platform-linux. Déplacer d'abord les tests natifs qui exercent le moteur, les archives ou les lecteurs vers la façade (T06). Adapter immédiatement les chemins des sondes et des fixtures de packaging. Tester la durée de vie des gardes, la copie, la corbeille et la surveillance sur chaque OS.

**Frontière à la sortie de 6d.** La façade `src/platform/mod.rs` réexporte les contrats et sélectionne les services de la cible. Les deux bibliothèques natives compilent les adaptateurs de `crates/platform-native/` depuis les mêmes sources. Ce dossier ne crée aucun membre supplémentaire. Leurs seules dépendances internes sont core, platform-api, worker-runtime et les deux protocoles. Les ressources vivantes, gardes, transports, lanceurs et superviseurs restent dans les implémentations. Les tests de consommateurs T06 résident dans `src/tests/` avec les aides de la cible activées par la dépendance de développement. Les tests de publication et de décodage du cache requièrent aussi le raccordement des lecteurs dans la façade. Les inventaires identifient séparément les deux bibliothèques et exigent une cible vide sur l’autre OS.

**Compilation des membres sur les deux OS, lots 6 et 10.** `--workspace` sélectionne aussi la bibliothèque de l'autre OS. Placer `#![cfg(target_os = "windows")]` ou `#![cfg(target_os = "linux")]` à la racine de chaque bibliothèque native. Conditionner aussi les dépendances normales, de développement et de build, les cibles de tests autonomes et les ressources natives. Dans build.rs, déterminer la cible avec `CARGO_CFG_TARGET_OS`. Conserver un `main` valide pour les binaires inactifs sous Linux, notamment le lanceur et le worker image.

À chaque extraction, vérifier `cargo check --offline --locked --workspace --all-targets` dans les validations natives Windows et Linux. Contrôler dans tests.json que la bibliothèque de l'autre OS ne découvre aucun test et que la bibliothèque native exécute les scénarios attendus. Vérifier aussi les cibles binaires inactives déclarées dans l'inventaire.

**Tests et outils dès le lot 6.** Les tests des consommateurs de Platform installent l'implémentation native de la cible via une dépendance de développement (C06). Les suites publiques et les exemples qui utilisent le système l'installent explicitement sur un profil jetable. Les scénarios qui nécessitent les vraies archives et le moteur ensemble se testent chez le consommateur du contrat avec les API publiques. Conserver les tests privés du moteur près de leur module en injectant les opérations requises. Garder copy_benchmark dans oxyde pour assembler ces services sans imposer une dépendance native de production à oxyde-fs. Vérifier chaque entrée seule dans un processus neuf, sans dépendre de l'ordre des tests.

### Lot 7 — séparer les opérations mixtes

1. **7a — Renommage et configuration.** Extraire oxyde-rename puis oxyde-config. Garder dans oxyde-rename le calcul des noms et des conflits à partir de données fournies, avec `Refusal`, `Unit`, `single` et `number_duplicates`. FileNameRules appartient à oxyde-platform-api depuis le lot 6 ; conflicts.rs reçoit seulement la fonction de normalisation, sur le principe actuel de `order_by` (C15). Laisser la capture des sources, la lecture des dossiers, `prepare`, `Source`, `Change` et les preuves dans la façade jusqu'au lot 7c. Scinder en conséquence l'évaluation de batch.rs. `read_media` passe dans l'interface, qui lit les métadonnées via oxyde-preview. Vérifier qu'oxyde-rename ne dépend que d'oxyde-core parmi les membres du workspace. Tester recettes, collisions de casse, cycles, suffixes et persistance des profils.
2. **7b — Séparation interne avant extraction.** FileOperationManager et son ordonnanceur restent ensemble dans le futur oxyde-fs. Définir côté moteur un contrat limité aux opérations d'archives (C16), dont le rapport donne la surface exacte : sources et destinations virtuelles, verrou de mutation, vérification des conflits, garde de l'arbre détenu, contexte du secret, limites et budgets. L'appelant fournit son implémentation, d'abord dans la façade puis dans oxyde-archive. Les méthodes d'archives de FileOperationManager dans compress.rs, extract.rs et archive_transfer.rs deviennent cette implémentation (C18). Remplacer les références directes à OwnedTree par des gardes opaques conservées jusqu'à la fin des effets. Remplacer `FileOperation::archive_password` par un contexte opaque (C17). Préserver le secret lors des reconstructions sous chemin temporaire et des reprises autorisées (retry.rs), sans exposer `ArchiveSecret` à oxyde-fs. Transmettre progression, annulation et effets partiels au gestionnaire, qui reste responsable de l'historique.
3. **7c — Moteur de fichiers.** Extraire oxyde-fs avec la préparation native et l'exécuteur de renommage, les primitives de publication, la récupération générique, la barre latérale et les services système. Déplacer d'abord vers la façade les tests du moteur qui créent ou lisent de vraies archives (T04). Vérifier que l'ordre proposé et les noms affichés sont respectés, que les identités sont revérifiées avant mutation et que les sources virtuelles restent refusées pour le renommage direct. Tester son fonctionnement seul avec un substitut du contrat, puis avec l'implémentation réelle encore assemblée dans la façade.
4. **7d — Archives et recherche.** Extraire oxyde-archive avec l'implémentation du contrat, le stockage des mots de passe, la sonde et le listage et le renommage de l'espace virtuel, puis oxyde-search. Assembler le gestionnaire dans oxyde et le fournir aux vues, puis à oxyde-ui au lot 9. Vérifier le sens unique oxyde-archive → oxyde-fs. Préparer la découverte du worker de liste avant de déplacer les tests de recherche. Tester l'indexation des archives et la recherche Office.

**Condition de passage de 7b à 7c.** Examiner notamment `file_ops/{execution,copy,extract,compress,archive_transfer,retry,scheduler}.rs` et l'état de FileOperation. `crate_graph.py --check`, avec C16 à C18 retirés du registre, établit l'absence de dépendance du moteur vers oxyde-archive, oxyde-archive-protocol et les codecs. Tester les deux sens de transfert, les collisions, la pause, l'annulation après publication partielle, la reprise et la libération des gardes. Vérifier UndoAndRedo pour une opération ordinaire, UndoOnly pour une copie depuis une archive vers un dossier et Barrier pour les autres transferts impliquant une archive. En cas d'échec, corriger la séparation interne avant extraction et réexaminer la frontière si nécessaire.

**État initial au passage de 7c à 7d.** Le contrat reste dans `crates/oxyde-fs/src/systems/file_ops/archives.rs`. L’implémentation et ses tests restent dans `src/systems/archive_operations/`, le listage et le renommage mixtes dans `src/commands/io.rs`. Contrôler le moteur autonome sans le protocole d’archives, puis l’application avec les méthodes de workers activées sur platform-api et les hôtes natifs en test. Conserver les deux parcours dans les inventaires et la portée de l’historique après assemblage. Les [commandes du guide](README.md#commandes) distinguent ces arbres Cargo.

**Condition de sortie de 7d.** Dans commands/archive.rs, `index_archive_contents` utilise le parseur local sous `cfg(test)`. Une fois oxyde-archive compilé comme dépendance d'oxyde-search, l'appel suit le chemin de production. Exposer une API d'indexation avec contrôle d'annulation et injecter l'indexeur dans les tests de recherche. Garder les tests des lecteurs locaux chez leur propriétaire. Pour les scénarios portant sur de vrais formats, fournir au lanceur de test les chemins absolus du worker de liste et, pour les volumes RAR, du worker d'E/S. Propager ces chemins aux tâches de fond. Vérifier les résultats, archives illisibles, avertissements, filtres et annulations sur les deux OS. Faire échouer le contrôle si le worker manque, sans repli sur le parseur local.

**Sortie de 7d.** Le contrat reste dans oxyde-fs. `install` de `src/main.rs` (dans `oxyde_lib` jusqu’au lot 8) installe l’implémentation d’oxyde-archive. Le binaire construit le gestionnaire commun et le fournit aux vues. Les tests d’oxyde-search utilisent l’API annulable d’oxyde-archive, compilée comme dépendance. Le [lanceur](README.md#commandes) alimente les deux workers sur Windows et Linux. Les tests locaux sur disque restent dans oxyde-archive.

### Lot 8 — intégrations

**Sortie du lot 8.** Les neuf suites, leur support et leur README sont dans `crates/oxyde-integration-tests/tests/`. Le package n’a que des dépendances de développement. Les crates propriétaires incluent les fixtures partagées par `#[path]`, sans dépendance Cargo vers lui. `scripts/test_workers.py` fournit les quatre exécutables aux suites, aux tests natifs et aux deux benchmarks d’archives. `platform-native/built_binary.rs` ne lit que ces chemins. Aux lots 9 et 10, déplacer un exemple ou un binaire demande d’adapter les commandes et l’inclusion de ce module, pas la découverte.

### Lot 9 — interface et outils

**Sortie du lot 9.** `crates/oxyde-ui` contient les vues, les lecteurs raccordés au worker d’aperçu (`preview_readers.rs`) et aux miniatures (`thumbnail_readers.rs`), et leurs tests. Elle n’atteint en production ni les implémentations natives ni `oxyde_lib` ; ses tests installent la plateforme par une dépendance de développement. La vue du contrat propre aux tampons d’image se lit par `media_platform()` d’oxyde-platform-api, qui vérifie les types à l’installation et à la lecture. Le binaire oxyde assemble les services (`src/services.rs`), les mises à jour (`src/updates.rs`), l’arrêt et l’ordre d’installation : plateforme, lecteurs de miniatures, opérations d’archives. Les ressources (`assets/`, `assets_linux/`, `locales/`, `docs/guides/shortcuts/`) restent à la racine et sont incluses par chemin relatif au nouveau manifeste. Les quatre bancs d’essai sont dans `crates/oxyde-archive/examples/` et `crates/oxyde-fs/examples/`. `scripts/check-updater-signature.sh` lit la clé dans `src/updates.rs`, chemin à revoir au lot 11.

À la racine restent `oxyde_lib` (façade et entrées des workers), les six binaires, `generate_application_icons` et `build.rs`. Au lot 10, les entrées de `src/commands/` rejoignent leurs packages. `icon_session_worker` reste un mode d’oxyde.

### Lot 10 — exécutables

**Sortie du lot 10.** Chaque exécutable auxiliaire a son package dans `crates/`, avec son entrée. Leur icône est compilée par `crates/platform-native/helper_build.rs`. À la racine restent la façade `oxyde_lib`, `oxyde` et son mode `icon_session_worker`, `copy_benchmark`, `generate_application_icons`, et `build.rs` pour la ressource d’oxyde et la copie de PDFium. Les scripts de distribution construisent les cinq packages livrés en une seule commande, car Cargo unifie leurs fonctionnalités. `llvm-rc-crate-root.sh` part de `CARGO_MANIFEST_DIR` et trouvera `crates/oxyde` sans la racine virtuelle.

Au lot 11, déplacer aussi `build.rs`, `src/updates.rs` (chemin lu par `check-updater-signature.sh`) et `generate_application_icons` (appelé par `distribution-icon.ps1` avec le manifeste racine). Traiter le suivi 10-F avec la suppression de la façade.

### Lot 11 — racine virtuelle

**Sortie du lot 11.** La façade `oxyde_lib` n’existe plus. `crates/oxyde` contient le binaire, `icon_session_worker`, `services.rs`, `updates.rs`, `copy_benchmark`, `generate_application_icons` et `build.rs`. Le manifeste racine est virtuel : membres explicites, `crates/oxyde` seul membre par défaut, version, édition et licence communes, lints, versions des dépendances externes partagées par au moins deux membres, profils, correctifs GPUI et exception zlib-rs. Une dépendance d’un seul membre reste dans son manifeste, comme les fonctionnalités demandées par chacun. Aucun membre n’est publiable.

`oxyde` garde une arête vers `oxyde-archive-codec`, réservée aux fonctionnalités (`features_only` dans la carte). Aucun code ne l’utilise et `crate_graph.py` refuse toute référence. `worker_graph.py` compare les fonctionnalités de `cargo run` et du workspace, et vérifie que chaque membre hérite de l’édition, de la licence et des lints. Cargo ne permet pas de compléter une table de lints héritée : `crates/oxyde` recopie celle du workspace pour y ajouter son exception, et le contrôle refuse un écart.

Le lot 12 part de cette disposition. Il décide de la parité, de la LTO (7a-T) et du sort des outils propres à la migration.

### Bascule des exécutables, des ressources et du workspace

1. **Lot 2 — version unique.** Définir `version` dans `[workspace.package]` à la valeur actuelle et utiliser `version.workspace = true` dans le package racine puis chaque membre. Adapter ensemble bump-version.ps1, detect-release-commit.ps1, ses tests, build-linux-packages.sh et la lecture de version de build-distribution.ps1. Lire la version dans la section TOML concernée, même si une autre clé `version` la précède. Tester sur des fixtures l'ancien format, la transition à version constante et un changement de version. Vérifier par Cargo la version de tous les membres, notamment pour les ressources Windows, le contrôle des mises à jour, les agents HTTP et la fenêtre À propos. Ne pas modifier le verrou de la DLL.
2. **Lots 6 et 8 — sondes et inclusions.** Dès le déplacement de windows_process_launch.rs, corriger son `#[path]` vers native_probe.rs et la résolution de sandbox_probe.rs compilé par cette sonde. Utiliser une base explicite commune aux consommateurs. Adapter aussi le `include_str!` de production de linux_signature.rs, les chemins des tests linux_signature et linux_update vers packaging/linux et les `include_bytes!` des curseurs de windows_pointer.rs. Au lot 8, déplacer tests/support et actualiser toutes les inclusions des fixtures des lots 3 à 7 et les deux consommateurs de la sonde dans le même commit. Exécuter les tests natifs et les suites publiques depuis un répertoire courant différent.
3. **Lots 7d et 8 — exécutables et benchmarks.** Dès le lot 7d, les scripts construisent les workers requis pour la recherche et collectent les chemins `executable` des messages Cargo `compiler-artifact` au format JSON pour le profil, la cible et le `target-dir` demandés. Au lot 8, étendre cette collecte à tous les exécutables nécessaires, y compris oxyde sur les deux OS. Transmettre les chemins absolus via des variables `OXYDE_TEST_*` documentées, lues uniquement par les lanceurs de tests et d'exemples. Contrôler le nom et l'existence de chaque fichier, comparer aux `CARGO_BIN_EXE_*` avant le déplacement et conserver les substitutions de sondes propres à chaque scénario. Remplacer la recherche ascendante de platform/built_binary.rs pour les tests natifs concernés.

   Dès le lot 8, alimenter aussi archive_compression_benchmark et archive_extraction_benchmark avec le chemin du worker d'E/S issu de cette collecte. Supprimer le chemin fixe `target/debug/oxyde-archive-io-worker.exe` des deux exemples. Tester sous Windows en debug et en release avec un `target-dir` personnalisé, puis sans chemin fourni. Vérifier le binaire effectivement utilisé et l'échec explicite si le chemin manque. Rejouer après déplacement des exemples au lot 9 et du worker au lot 10.
4. **Lot 9 — mises à jour.** Laisser la coordination dans oxyde. Définir dans oxyde-ui le contrat de vérification, de téléchargement, de lancement et de nettoyage. L'implémenter dans oxyde et l'injecter au démarrage (C19). Au déplacement de src/systems/updates.rs, adapter dans le même commit scripts/check-updater-signature.sh à la source unique de PUBLIC_KEY. Rejouer localement l'étape de release.yml sur un artefact signé de référence et sa signature, puis vérifier le rejet d'une copie altérée. Ne rien publier. Refaire le contrôle si le chemin change au lot 11.
5. **Lots 9 et 10 — ressources.** Adapter les chemins relatifs aux manifests, y compris assets/, vendor/pdfium, les catalogues locales/ et docs/guides/shortcuts inclus par oxyde-ui, les ressources, les exemples et les tests de syntaxe. scripts/llvm-rc-crate-root.sh remonte jusqu'au premier Cargo.toml : vérifier qu'il trouve le package et non la racine virtuelle, ou lui passer la racine explicite. Coordonner la copie de PDFium près des exécutables pour éviter les écritures concurrentes. Conserver les ressources propres à chaque exécutable. Vérifier un build propre et un build incrémental.
6. **Lot 11** — supprimer [package] et [lib] à la racine. Définir [workspace] avec resolver = "2", membres explicites et default-members = ["crates/oxyde"]. Conserver la version du lot 2, centraliser édition et licence dans [workspace.package] et les versions communes dans [workspace.dependencies]. Garder les fonctionnalités spécifiques et dépendances natives dans les membres concernés. Maintenir à la racine Cargo.lock, profils, correctifs GPUI et exception zlib-rs. Vérifier les lints hérités et publish = false.
7. **Commandes finales** — depuis la racine, cargo run --offline lance oxyde. Dès la première séparation de binaire, fermer Oxyde puis utiliser cargo build --offline --workspace --bins pour reconstruire tous les exécutables. Un simple cargo build --bins ne sélectionne plus tous les workers. Mettre à jour AGENTS.md et le guide de développement au même moment. Pour la distribution, sélectionner explicitement les packages avec `-p` et les binaires livrés avec `--bin` sur chaque OS, dans build-distribution.ps1 comme dans build-linux-packages.sh. Exclure copy_benchmark.
8. **Validation finale** — cargo metadata --offline --locked --no-deps --format-version 1 doit retrouver les membres prévus par la carte à jour, les six cibles binaires, les cinq exemples et les neuf suites d'oxyde-integration-tests sans inclure la DLL ni vendor. Les scripts natifs préparent les chemins des workers avant les tests du workspace. Une invocation isolée de cargo test --workspace sans cette préparation ne suffit pas pour la recette.

## Tests — organisation et exécution

Le comptage statique porte sur les lignes commençant par #[test] ou #[tokio::test…] dans les fichiers suivis. Une annotation peut être conditionnelle ou ignorée. Les tests générés par macro peuvent manquer. Le nombre de scénarios réellement découverts doit être relevé par Cargo sur chaque OS.

| Zone | Sous un dossier tests de src | Ailleurs dans src | Total |
|---|---:|---:|---:|
| Plateforme | 701 | 166 | 867 |
| Interface | 711 | 135 | 846 |
| Systèmes | 336 | 116 | 452 |
| Commandes | 239 | 72 | 311 |
| Utilitaires | 101 | 49 | 150 |
| Modèles | 43 | 25 | 68 |
| app_paths et main | 8 | 1 | 9 |
| Total | 2 139 | 564 | 2 703 |

Dans src, 531 fichiers portent les 2 139 annotations déjà rangées. Sur les 564 restantes, 55 figurent dans 11 fichiers nommés tests.rs et 509 dans 95 autres fichiers. Le relevé trouve aussi 83 annotations dans tests/ à la racine et 3 dans shell/oxyde-file-dialog/src. Les scripts PowerShell, exemples et vérifications visuelles ont leur propre périmètre.

### Politique de classement

- **Unité et comportement interne** — au plus près du module, dans son sous-dossier tests/. Nommer le fichier d'après le comportement. Garder le parent Rust, les imports privés, les attributs de cible et les fixtures. Quand le module change de package, ses tests le suivent dans le même commit, sauf ceux que les transformations T01 à T06 renvoient au consommateur.
- **Contrat public autonome** — dans crates/<package>/tests/ si le scénario vérifie réellement la frontière publique sans l'application. Les tests de fonctions privées restent locaux. Les tests binaires de compatibilité interprocessus rejoignent oxyde-integration-tests.
- **Application et processus** — garder les neuf cibles de crates/oxyde-integration-tests/tests/ et leurs noms. Un fichier racine est un binaire Cargo. Ne pas multiplier les binaires pour classer les scénarios. Utiliser des sous-modules dans un dossier de la suite et garder tests/support/ pour les ressources partagées. Les modules de fixtures inclus par les tests unitaires ne créent ni cible supplémentaire ni dépendance Cargo vers oxyde-integration-tests. Les programmes auxiliaires compilés séparément gardent leurs chemins jusqu'à mise à jour des références.
- **DLL, scripts, visuel** — conserver les tests de la DLL dans son package autonome, les contrôles PowerShell sous scripts/tests et les parcours manuels dans le guide visuel. Un test de modèle GPUI ne vérifie pas le rendu natif.

### Cartographie des suites publiques à conserver

| Suite | Cible | À lancer en particulier après changement de |
|---|---|---|
| archive_io_pipeline | Windows | Création, extraction, mutations ou moteur partagé des archives. Suite lente |
| archive_io_worker | Windows | Trames, flux, transport ou processus auxiliaires |
| archive_listing_worker | Windows | Liste, index et erreurs |
| archive_path_resolution | Windows | Résolution des chemins virtuels |
| linux_archive_workers | Linux | Confinement, effets du parent et transport Linux |
| preview_worker | Windows | Transport des aperçus et processus associés |
| search_office | Windows | Recherche Office et mode dédié du worker |
| search_content_memory | Les deux | Mémoire de recherche. Garder un binaire isolé pour les compteurs d'allocation |
| transfer_destination_collisions | Windows | Planification et collisions de destination |

Avant le lot 8, les suites utilisaient notamment CARGO_BIN_EXE_oxyde-archive-io-worker, CARGO_BIN_EXE_oxyde-image-worker et CARGO_BIN_EXE_oxyde. Depuis, elles reçoivent les chemins `OXYDE_TEST_*` de scripts/test_workers.py, ce qui les rend indépendantes du package des binaires. Éviter la recherche implicite dans PATH ou un ancien target/debug.

### Ordre de rangement

1. Compléter crates/oxyde-integration-tests/tests/README.md avec les filtres locaux, les deux plateformes et les prérequis. Le guide de développement reste l'autorité pour les tests unitaires. Ne pas maintenir une seconde liste manuelle des milliers de fonctions.
2. Comparer les noms qualifiés et les résultats des deux modules du pilote sous Windows avec `windows/run4/tests.json` du lot 0. `platform::windows_preview_cache::tests::` compte 20 tests et `systems::file_copy::tests::` en compte 27. Les 11 tests Linux de `platform::linux_file_copy::tests::` exercent un autre module.
3. Revoir les 27 annotations de file_copy/tests/scenarios.rs, renommé au lot 1, par thèmes de publication, identité, reprise et jonctions. Pour history_file_undo/tests/tests.rs, 37 annotations, distinguer preuves, dossiers, corbeille et reprise après erreur. Si une séparation physique modifie le parent Rust ou impose de publier des helpers, garder un fichier thématique unique et des sections internes. Éviter les déplacements de masse.
4. Au lot 3, distinguer tests de noms dans archive_security/tests/names.rs et scénarios natifs de rétention des dossiers aujourd'hui dans le module. Préparer les fixtures ISO et de jonctions selon les lots 3 et 4. Conserver les sondes externes et la suite lente ensemble jusqu'au transfert du lot 8. Avant de déplacer les helpers doc(hidden), vérifier leur usage par les tests d'intégration qui lient la bibliothèque sans cfg(test).
5. Ranger les autres exceptions au fil des changements de domaine. Le critère de succès est qu'un contributeur sache où tester une modification et que chaque scénario reste découvert. Le nombre de fichiers ne constitue pas un objectif.

### Contrôles de migration et de livraison

- **Graphe** — `python scripts/migration/crate_graph.py --check` après chaque commit qui déplace du code ou modifie crate-map.toml, et en CI dès le lot 2. Quand un commit retire, ajoute ou déplace une référence couverte, régénérer l'inventaire avec `--freeze` dans le même commit et justifier l'écart dans le journal. Régénérer docs/migration/crate-graph.md à chaque fin de lot et le commiter avec le SHA.
- **Inventaire initial, intermédiaire et final** — utiliser exclusivement la collecte par cible de la section « Inventaire automatisé des tests » après construction des exécutables. Conserver stdout et stderr par invocation. Comparer les résultats exécutés, les ignorés et les échecs par OS au lot 0 et au dernier état validé. Réserver les commandes globales des scripts natifs à l'exécution des suites complètes.
- **Itération locale** — pour le pilote sous Windows, `cargo check --offline --locked` puis `cargo test --offline --locked --lib platform::windows_preview_cache::tests::` et `cargo test --offline --locked --lib systems::file_copy::tests::`. Pour l'interface jusqu'au lot 8, cargo test --offline --bin oxyde preview_jobs. Dès le lot 2, cibler les packages concernés, y compris les consommateurs. Après extraction, utiliser cargo check --offline -p <package> puis le filtre du package propriétaire, par exemple cargo test --offline -p oxyde-ui --lib preview_jobs ou cargo test --offline -p oxyde-archive-protocol --lib avec le filtre concerné. Vérifier un nombre de tests strictement positif. Compiler les exécutables avant les intégrations concernées. Exécuter cargo fmt --all et cargo fmt --all --check avant commit.
- **Windows** — dès le lot 2, dans scripts/test-windows.ps1 ajouter --workspace aux phases check, build --bins et test du projet principal. Garder la construction explicite de tous les binaires requis, le TEMP privé, les tests en série, le build et les tests séparés de la DLL. Fournir les chemins des workers dès le lot 7d pour la recherche et au lot 8 pour les autres consommateurs. Lancer la suite complète après changement transversal et avant push. Au lot 6, cibler les propriétaires des tests app_paths en release dans _distribution.yml et vérifier les effectifs.
- **Linux** — dès le lot 2, étendre scripts/check-linux.sh, la vérification principale de scripts/check-windows.sh et les étapes de construction des binaires et de tests de linux.yml à tous les membres. Conserver la deuxième passe isolée de preview_jobs et vérifier qu'aucun nouveau package ne perd des tests via le filtre --skip. Passer les chemins dès le lot 7d pour la recherche, généraliser au lot 8 et cibler oxyde-ui --lib pour preview_jobs au lot 9. Contrôler les paquets DEB et RPM.
- **Distribution** — garder les noms des exécutables et les ressources Windows de build.rs. Dès le lot 2, vérifier les scripts de version et les filtres de chemins de la CI pour `crates/**` et ses manifests. tests.yml, linux.yml et distribution.yml ne suivent aujourd'hui que le Cargo.toml racine parmi les manifests. Contrôler aussi security.yml, l'action setup-distribution et les workflows réutilisables appelés, dont _tests.yml. Inclure les nouveaux manifests dans l'invalidation des notices de licences. Vérifier les dépendances résolues dans les scripts de notices Linux et Windows, les caches et le verrou racine. Inclure le contrôle de signature du lot 9 dans la recette finale. Garder les réglages zlib-rs et les correctifs GPUI.
- **Mesures** — contrôler les parcours touchés en cas de risque et la parité d’exécution à la recette. Conserver les preuves par SHA et OS.

### Références du dépôt

[Développement](../guides/development.md) · [Suites publiques](../../crates/oxyde-integration-tests/tests/README.md) · [Graphe des crates](crate-graph.md) · [Archives](../architecture/archives.md) · [Limites de sécurité](../security/status.md) · [Aperçus](../architecture/previews.md) · [Interface](../architecture/interface.md) · [Intégration système](../architecture/system-integration.md) · [Arrêt](../diagnostics/shutdown.md)
