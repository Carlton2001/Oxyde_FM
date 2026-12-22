# Migration vers un workspace Cargo

La carte initiale propose 21 crates. Les frontières peuvent évoluer selon les besoins du produit. Ce dossier est temporaire : il sera supprimé à la clôture du lot 12, une fois les contrats durables reportés dans `docs/architecture/` et le guide de développement. Par exception aux règles de `docs/README.md`, il est rédigé en français et contient un journal daté.

**Au quotidien**, compiler et tester les modules et consommateurs touchés, puis vérifier le graphe. Pour le pilote, reprendre les inventaires du [journal](progress.md) et comparer les tests déplacés. Les commandes ci-dessous sont des outils à choisir selon le [plan](plan.md#sécurisation-de-la-migration), pas une suite à exécuter en bloc.

**À la recette**, vérifier les fonctionnalités et les performances d’exécution d’Oxyde par rapport à `88d9c79f` sur Windows et Linux natifs. Entre les deux, réserver les mesures aux changements qui risquent de ralentir un parcours. La durée de compilation est hors critères.

| Fichier | Rôle | Mise à jour |
|---|---|---|
| [plan.md](plan.md) | Plan de migration : architecture cible, ordre des lots, contrôles, retour arrière | Quand une décision change le plan, dans le même commit que le journal qui la justifie |
| [progress.md](progress.md) | Journal : état des lots, alertes ouvertes, entrées datées par sous-lot | À chaque ouverture, fin, revue ou suspension d'un lot |
| [crate-graph.md](crate-graph.md) | Rapport généré du graphe des crates cibles. Ne pas modifier à la main | Régénéré à chaque fin de lot et après toute modification de `crate-map.toml` |
| [`scripts/migration/crate-map.toml`](../../scripts/migration/crate-map.toml) | Source de vérité : destination de chaque élément, matrice des dépendances, registre des transformations | Dans le même commit que le code qu'il décrit |
| [`scripts/migration/planned-references.tsv`](../../scripts/migration/planned-references.tsv) | Inventaire figé des références couvertes par les transformations. Ne pas modifier à la main | Par `--freeze`, dans le même commit que le code ou la carte qui le change |
| [`scripts/migration/crate_graph.py`](../../scripts/migration/crate_graph.py) | Analyse et contrôle du graphe | Avec ses auto-tests |
| [`test_inventory.py`](../../scripts/migration/test_inventory.py) et [ses tests](../../scripts/migration/test_inventory_checks.py) | Découverte, exécution et comparaison des scénarios par cible Cargo | Avec les scripts natifs |
| [`test-inventory.toml`](../../scripts/migration/test-inventory.toml) | Cibles vides justifiées par OS et correspondances de noms par référence | Avec chaque déplacement de tests |
| [`worker_graph.py`](../../scripts/migration/worker_graph.py) | Contrôle des membres et des dépendances Cargo, dont GPUI et les bibliothèques interdites aux protocoles | Avec la matrice des dépendances |
| [`release_probe.py`](../../scripts/migration/release_probe.py) et [client Rust](../../scripts/migration/runtime_probe.rs) | Compilation des binaires de distribution, relevé des imports et préparation du client de mesure | À chaque changement des exécutables ou de leur résolution |
| [`runtime_perf.py`](../../scripts/migration/runtime_perf.py), [contrôle](../../scripts/migration/runtime_check.py) et [tests](../../scripts/migration/runtime_perf_checks.py) | Mesures des workers et moteurs sur corpus vérifié | Selon le risque et à la recette |
| [`build_perf.py`](../../scripts/migration/build_perf.py) | Constructions propres et incrémentales | Diagnostic facultatif hors migration, coûteux |
| [`ui_perf.py`](../../scripts/migration/ui_perf.py) et [sonde GPUI](../../scripts/migration/ui_probe.rs) | Premier lancement, relance, défilement et aperçu | Selon le risque et à la recette |
| [Protocole](../../scripts/migration/perf_protocol.py), [carte des fichiers](../../scripts/migration/perf-layout.toml) et [tests](../../scripts/migration/protocol_checks.py) | Ordre, entrées et décision communs aux trois bancs | Vérifier les chemins et les points d’instrumentation avant une mesure |
| [Comparaison des distributions](../../scripts/migration/release_check.py) | Fichiers, tailles et imports | Avec les exécutables livrés |
| [`baseline_check.py`](../../scripts/migration/baseline_check.py) et [tests](../../scripts/migration/baseline_checks.py) | Contrôle des mesures d’interface et relecture des constructions archivées | Avec les captures correspondantes |

Les captures brutes, `tests.json` et les mesures de performances restent hors de Git (artefacts CI et copie durable hors de `target/`). Le journal donne leur emplacement et leur SHA.

## Commandes

~~~sh
python scripts/migration/crate_graph.py --self-test
python scripts/migration/crate_graph.py --check
python scripts/migration/worker_graph.py --self-test
python scripts/migration/worker_graph.py
python scripts/migration/test_inventory_checks.py
~~~

Pour une analyse ciblée, utiliser `python scripts/migration/crate_graph.py --items crates/oxyde-fs/src/chemin/fichier.rs`. L’option `--freeze` modifie l’inventaire. Ne l’utiliser qu’après examen des références dont le changement est justifié, puis vérifier le diff et rejouer `--check`.

`--check` analyse tout l'arbre et sort avec le code 1 s'il reste une violation ; `--dump FICHIER` liste chacune. Le compteur `visibility` est informatif : il diminue à mesure que les extractions élargissent les visibilités.

Pour les aperçus, distinguer la carte des sources du graphe Cargo. Le package `oxyde-preview-protocol` manipule uniquement des pixels bruts. L’adaptateur des tampons de `image::Frame`, `crates/platform-native/preview_protocol.rs`, est compilé par chaque crate native. La clé `forbid_resolved` de la carte permet à `worker_graph.py` de refuser `image` dans le package même si l’adaptateur en a besoin. Le contrôle inclut les dépendances de construction et de test et les fonctionnalités activées par les autres membres. Pour rejouer les trames de référence, utiliser `cargo test --offline --locked -p oxyde-preview-protocol` puis `cargo test --offline --locked -p oxyde-platform-windows --lib contract_tests::preview_protocol::` pour l’adaptateur (`-p oxyde-platform-linux` sous Linux).

Tester les lecteurs séparément avec `cargo test --offline --locked -p oxyde-preview`. Le rendu GPUI est fourni par les appelants. Les tests de la crate contrôlent le contrat du tampon SVG. Les scénarios `image_preview_svg` d’oxyde-ui et les workers natifs exercent le rendu lui-même. `worker_graph.py` contrôle les deux crates d’aperçu en isolation et après unification, y compris les dépendances de construction et de test.

Pour les contrats et le stockage, exécuter `cargo test --offline --locked -p oxyde-platform-api` avec un compte ordinaire. Le test d’écriture refusée Linux exige un utilisateur sans privilège de contournement des permissions. Exécuter séparément `cargo test --offline --locked -p oxyde --bin oxyde portable_storage_tests::` pour la configuration et les caches du processus assemblé. Rejouer les deux filtres en release, en vérifiant un effectif positif dans chaque package. Sous Windows, reprendre la cible et la sérialisation de `_distribution.yml`.

Depuis 6b, `worker_graph.py` contrôle les bibliothèques extraites en isolation et après unification. Il inclut la construction, puis le développement. L’API de plateforme ne peut atteindre que le noyau et les deux protocoles parmi les membres internes. Pour une nouvelle sonde autonome, appeler `install()` de la crate native de la cible (`oxyde_platform_windows::platform` ou `oxyde_platform_linux::platform`) avant tout accès au système, puis initialiser les chemins dans une copie jetable du profil si la sonde en a besoin. Depuis le lot 9, `install` de `crates/oxyde/src/main.rs` assemble le processus interactif : la plateforme, les lecteurs de miniatures (`oxyde_ui::thumbnail_readers::install()`), puis les opérations d’archives du moteur (`systems::archive_operations::install()`). Une sonde, un test d’intégration ou un exemple qui lance une opération de fichiers l’appelle après la plateforme ; un exemple sans archive installe le substitut `systems::file_ops::archives::WithoutArchives`, qui refuse toute archive. Le moteur lit le contrat par `archive_operations()` et s’arrête s’il n’est pas installé.

Pour C13, exécuter `cargo test --offline --locked -p oxyde-worker-runtime` sur chaque OS. Le test démarre un sous-processus pour exercer la sortie native. Sous Linux, garder le canal d’entrée ouvert pendant la requête, même après le dernier octet envoyé. Tester séparément la rupture du canal pendant un décodage bloqué. Sous Windows, garder les contrôles LPAC des codecs et les tests de sessions natives. Comparer aussi les imports et les tailles des exécutables livrés. Depuis le lot 10, chaque worker a son package et `worker_graph.py` contrôle son arbre propre.

Pour 7a, exécuter `cargo test --offline --locked -p oxyde-rename` puis `-p oxyde-config` sur chaque OS, doctests compris. oxyde-rename ne lit aucun fichier : oxyde-fs capture les sources, liste les dossiers, prépare et publie (`commands/batch_rename/batch.rs` et `execution.rs`, testés par `cargo test --offline --locked -p oxyde-fs --lib commands::batch_rename::`), et l'interface lit les métadonnées par le worker d'aperçu. Les tests d'oxyde-config installent la plateforme native par un constructeur de test, car une configuration absente prend la langue du système. Un test propre à Windows se déclare dans `windows_names` de `[packages.config]` de `test-inventory.toml`. Rouvrir des copies de profils antérieurs avec recettes, thèmes et noms de volumes, puis vérifier leur persistance après fermeture.

Depuis 7d, tester séparément le moteur avec `cargo test --offline --locked -p oxyde-fs --lib systems::file_ops:: -- --test-threads=1` et son assemblage réel avec `cargo test --offline --locked -p oxyde-archive --lib systems::archive_operations:: -- --test-threads=1`. Les tests du moteur installent `WithoutArchives`. La bibliothèque d’archives utilise `test-support` en développement pour examiner une copie de l’historique et les métadonnées de corbeille de l’opération en cours.

Vérifier `cargo tree --offline --locked -p oxyde-fs -e normal,build` puis `-e normal,build,dev`. Le moteur seul désactive la fonctionnalité `archive-workers` de platform-api. L’application et les plateformes natives l’activent, ce qui réintroduit le protocole dans l’arbre unifié et les tests. Les hôtes de test natifs apportent aussi `flate2` et, sous Linux, `tar`. `worker_graph.py` vérifie que ces bibliothèques disparaissent quand on retire les branches des hôtes de test et que le moteur autonome reste indépendant du protocole.

Pour la recherche, utiliser `python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-search --lib commands::search:: -- --test-threads=1` (`python3` sous Linux). Le lanceur lit les messages `compiler-artifact` de la construction demandée, y compris les résultats réutilisés par Cargo. Les options `--profile`, `--target` et `--target-dir` se placent avant `--` et valent aussi pour la commande directe `cargo test`. Sans commande, le lanceur renvoie le JSON des chemins. Le script Windows les installe puis rétablit l’environnement. La CI Linux utilise `--github-env`.

Les chemins absolus `OXYDE_TEST_ARCHIVE_LIST_WORKER` et `OXYDE_TEST_ARCHIVE_IO_WORKER` sont obligatoires pour les tests d’indexation sur archives réelles. Le second permet de lire les volumes RAR. Les tests capturent les deux chemins avant de créer le fil de recherche et les installent sur ce fil pendant l’appel. Depuis le lot 8, le lanceur fournit aussi `OXYDE_TEST_OXYDE` et `OXYDE_TEST_IMAGE_WORKER`. Les neuf suites d’oxyde-integration-tests, les tests natifs qui lancent un exécutable et les deux benchmarks d’archives n’utilisent que ces chemins, sans recherche sur le disque. La production conserve ses chemins voisins de l’exécutable et ignore ces variables.

Depuis le lot 9, tester l’interface avec `python scripts/test_workers.py --offline -- cargo test --offline --locked -p oxyde-ui --lib <filtre>`. Le lanceur n’est nécessaire que pour les scénarios `native_tests::`, qui lancent un exécutable. Lancer les bancs d’essai avec le package propriétaire, `-p oxyde-archive --example archive_compression_benchmark` par exemple. Leur sortie reste dans `target/` à la racine, même avec un `--target-dir` différent.

Lors de chaque extraction, déclarer la licence du nouveau package dans `about.toml`, régénérer les notices et contrôler les empreintes des manifests, y compris celles des membres déjà extraits.

### Inventaire natif

Depuis la racine, avec Python 3.11 ou ultérieur et les dépendances en cache, choisir la commande de l'OS. Chaque passe demande un dossier neuf hors de `target/`. Garder aussi le journal du script natif pour les préparatifs, notamment PDFium et la DLL sous Windows.

~~~powershell
$preuves = Join-Path $HOME "Oxyde-migration/$(git rev-parse HEAD)/windows"
New-Item -ItemType Directory -Force $preuves | Out-Null
./scripts/test-windows.ps1 -Offline -Inventory "$preuves/run1" *> "$preuves/native1.log"
~~~

~~~bash
preuves="$HOME/Oxyde-migration/$(git rev-parse HEAD)/linux"
mkdir -p "$preuves"
bash scripts/migration/test-linux.sh "$preuves/run1" > "$preuves/native1.log" 2>&1
~~~

Les scripts préparent les exécutables et appellent `test_inventory.py capture`. Ce mode exécute la suite cible par cible. Sous Windows, il conserve le TEMP privé, l'exécution en série et le manifest séparé de la DLL. Sous Linux, il exclut `preview_jobs` de la passe ordinaire et rejoue ce filtre seul dans oxyde-ui, comme `linux.yml`. Un test de ce nom dans une autre cible arrête la capture. Les doctests ont leur propre entrée. Sous Windows, les exemples du workspace passent par leur harnais comme avec `--all-targets`. Les autres exemples sans tests restent classés comme compilés. Sous Linux, les scénarios contenant `linux_sandbox::`, `linux_media::` ou `linux_video::` passent séparément avec `--nocapture` et un seul thread. Un message `skipped:` sur l'un des deux flux invalide la capture. Ce contrôle couvre les sauts signalés par ces modules. Un retour silencieux sans message reste à contrôler en revue. Les programmes auxiliaires lancés par les scénarios restent rattachés à leur test appelant.

Chaque invocation laisse ses arguments, son code de sortie et ses flux dans les fichiers numérotés `.json`, `.stdout` et `.stderr`. Une erreur interrompt la capture sans publier de `tests.json`. Conserver cette tentative à part. Pour une deuxième passe, remplacer `run1` et `native1.log` par `run2` et `native2.log`.

~~~sh
python scripts/migration/test_inventory.py compare LOT0/tests.json PRECEDENT/tests.json CANDIDAT/tests.json
~~~

Au lot 0, utiliser la première capture pour les deux références et la seconde comme candidat. Comparer uniquement à OS, cible Rust, toolchain, profil et fonctionnalités identiques. Pour déclarer un déplacement, ajouter dans `test-inventory.toml` une table `[moves.<SHA complet de la référence>.<os>]` par référence distincte. Chaque clé et chaque valeur désigne un scénario par `package/genre/cible/nom_qualifié`. Les autres noms sont conservés à l'identique. Toute collision, modification inexpliquée ou référence absente bloque la comparaison.

Les sections `[integrations]` (lot 8), `[interface]` (lot 9) et `[executables]` (lot 10) déplacent des cibles ou des espaces de noms entiers pour les références qu’elles listent, après les règles par test. Les règles plus anciennes gardent ainsi l’ancien nom et leurs ajouts suivent la nouvelle cible. La comparaison reste exacte : chaque test doit se retrouver sous le nouveau préfixe avec la fin de son nom, et aucun ne peut rester sous l’ancien. `[facade]` (lot 11) associe chaque module de test d’`oxyde_lib` à la crate qui le porte désormais, et exige que les deux cibles de la façade, `lib` et `doc`, soient absentes et vides après ces déplacements.

Les tables `[added.<SHA de référence>.<os>]` et `[removed.<SHA de référence>.<os>]` exigent une justification non vide par nom complet. Déclarer les déplacements dans `moves`. Un ajout ignoré, une collision ou une exception périmée échoue. Le schéma 2 inventorie aussi le nom et le SHA-256 du texte normalisé LF des quatre scripts PowerShell sous Windows et des scénarios install-sim sous Linux. Une modification déclenche une revue séparée. Cette découverte ne compte aucun succès. Conserver à part les sorties de PowerShell (les deux tests des installateurs exigent `-ArchivePath`) et les verdicts manuels des [simulations interactives](../../scripts/tests/install-sim/README.md). Les captures de schéma 1 restent comparables entre elles. Refaire les références avec le même outillage avant une comparaison de schéma 2.

Pour la passe complémentaire des ignorés, utiliser une session de test isolée, avec des exécutables fraîchement construits et `OXYDE_TEST_SECOND_VOLUME` pointant sur un répertoire absolu accessible en écriture sur un autre système de fichiers que le répertoire temporaire. Sous Windows, définir aussi `OXYDE_TEST_PDF_WORKER` avec le chemin absolu de l’exécutable Oxyde. La sélection de `[fixtures]` utilise des fichiers générés, y compris dans la corbeille Windows. Lancer `python scripts/migration/test_inventory.py fixtures "$preuves/fixtures1"`. Chaque scénario doit être découvert comme ignoré puis réussir seul avec `--ignored --exact`. Garder `fixtures.json` et les flux à part, sans changer le statut de la suite ordinaire.

### Mesures des workers et moteurs

Utiliser une copie propre des sources au SHA retenu, Python 3.11 ou ultérieur, Rust et les dépendances en cache. Préparer PDFium sous Windows. Les imports exigent `dumpbin` sous Windows ou `readelf` et `strip` sous Linux. Pour chaque OS, définir `preuves` comme dans la section précédente et déposer dans `perf-environment.txt` le relevé de la machine, du volume de travail, de l'alimentation, du système et des versions des outils. Le fichier texte UTF-8 doit contenir huit lignes `clé=valeur` non vides. Renseigner `cpu`, `ram`, `storage` (volume et système de fichiers), `power` (secteur ou batterie et mode), `gpu` (modèle et pilote), `display` (fréquence, échelle, bureau), `defender` (état et exclusions concernant le banc) et `wslconfig` (limites de la VM). Indiquer « sans objet » uniquement si le réglage ne s'applique pas. Joindre les relevés bruts. Les scripts enregistrent les variables Cargo et Rust, dont `RUSTFLAGS` et `RUSTC_WRAPPER`. Exécuter un seul banc à la fois, sans compilation concurrente. Prévoir au moins 3 Gio libres sur le volume de travail en plus du cache Cargo.

Pour une comparaison directe, définir `candidat` au SHA à évaluer et `preuves` au dossier des captures. Les commandes suivantes construisent deux distributions release. Vérifier au préalable que le client, le choix des exécutables et les chemins de la sonde conviennent aux deux arbres. Si une extraction les modifie, adapter les points d’entrée de l’outil et vérifier l’équivalence du travail mesuré avant de lancer les mesures.

~~~sh
python scripts/migration/release_probe.py "$preuves/A" --sha 88d9c79f --scratch "$scratch"
python scripts/migration/release_probe.py "$preuves/C" --sha "$candidat" --scratch "$scratch"
python scripts/migration/release_check.py --direct "$preuves/A/release.json" "$preuves/C/release.json"
python scripts/migration/runtime_perf.py --direct "$preuves/A" "$preuves/C" --out "$preuves/runtime" --scratch target --environment "$preuves/perf-environment.txt"
python scripts/migration/runtime_check.py "$preuves/runtime/perf.json"
~~~

Sous Fedora, utiliser `python3`. `scratch` désigne un dossier existant hors du dépôt : Cargo refuse de construire `88d9c79f`, sans table `[workspace]`, sous la racine actuelle. Le client se compile contre `88d9c79f` et contre les crates finales, pas contre les états intermédiaires des lots 1 à 10. Chaque répertoire de sortie doit être neuf. `release.json` associe le SHA, la toolchain et les empreintes des verrous aux tailles, empreintes et imports directs des fichiers. Les copies Linux sont dépouillées des symboles comme lors de l'installation dans les paquets. Le client Rust est compilé avec les artefacts fournis par Cargo et reste hors des cibles du projet.

Avec `--direct`, A désigne la référence et C le candidat, de SHA distincts. Chaque lancement du client utilise un profil jetable. Sans cette option, deux dossiers servent à estimer le bruit sur une même version A/B. Trois dossiers A/B/C permettent de rajouter le dernier état validé pour localiser un écart. Le contrôleur lit le mode dans la capture et refuse une référence manquante.

Le contrôle de distribution vérifie l’ensemble des fichiers et signale les imports ajoutés ou retirés pour chaque binaire. Il intervient aussi dans la comparaison des moteurs. Réserver `release_check.py --historical` aux anciens manifestes.

| Scénario | Travail vérifié |
|---|---|
| `list`, `image`, `office` | Lancement confiné et réponse validée par le parent. Vérification du nom et de la taille du membre ZIP, des pixels de l'image PNG et du texte du document DOCX |
| `copy-small`, `copy-large` | Copie de 10 000 fichiers de 128 octets puis d'un fichier de 1 Gio. Noms et SHA-256 contrôlés après le chronométrage |
| `search` | Recherche du contenu dans les 10 000 fichiers, liste exacte des 100 résultats attendus, sans troncature |
| `compress`, `extract` | Création et extraction de ZIP via les workers, 128 fichiers de 4 Kio. Comparaison des noms et des contenus hors chronométrage |

La latence des workers part de l'appel dans le client et s'arrête à la première réponse vérifiée. Le débit des moteurs utilise les octets du corpus non compressé. La vérification des fichiers intervient ensuite, avec huit lecteurs sous Windows pour les grands dossiers. Tous les lecteurs terminent avant la mesure suivante.

Sous Windows, les pics indiquent la mémoire engagée du job et le maximum individuel parmi ses processus, client compris. Sous Linux, ils indiquent le pic RSS du client et, en cas de lancement, le maximum des enfants terminés vu par `getrusage`, lanceur de confinement compris. Ces compteurs ne distinguent pas le décodeur seul. Le pic des enfants Linux reste informatif, faute d'attribution fiable au worker. Le pic du client Linux et les compteurs Windows participent à la décision. Comparer uniquement à OS identique.

`samples.jsonl` conserve les mesures validées avant interruption. Seule une série terminée produit `perf.json`. Pour répéter un sous-ensemble, ajouter les mêmes options `--scenario NOM` à la collecte et au contrôle.

### Interface

Utiliser le même relevé d’environnement que pour les workers, avec `hz` à la fréquence du moniteur. `--sha` exporte le commit demandé avec `git archive`. Les sources locales non commitées sont exclues, sauf les scripts eux-mêmes et PDFium sous Windows. Les sources de `88d9c79f` n’ont pas de table `[workspace]` : Cargo refuse de les construire dans un sous-dossier du dépôt. Choisir un dossier `scratch` hors du dépôt, existant, sur le même disque que `target`. `ui_perf.py` reconnaît la disposition d’avant et d’après le lot 9 et place les mêmes points de mesure dans les deux exports. Chaque commande doit terminer avant de lancer la suivante.

~~~sh
python scripts/migration/ui_perf.py --scratch "$scratch" --out "$preuves/ui-A" --sha 88d9c79f
python scripts/migration/ui_perf.py --scratch "$scratch" --out "$preuves/ui-C" --sha "$candidat"
python scripts/migration/ui_perf.py --direct "$preuves/ui-A" "$preuves/ui-C" --scratch "$scratch" --out "$preuves/ui" --refresh-hz "$hz" --environment "$preuves/perf-environment.txt"
python scripts/migration/baseline_check.py "$preuves/ui/perf.json"
~~~

**Interface.** La commande sans dossier de distribution compile une copie release instrumentée dans `target/ui-target`. La capture utilise une session graphique active. Elle ouvre de vraies fenêtres sans demander le focus, dans des dossiers portables, sans transfert à l'instance habituelle, actualisation des intégrations système ou recherche de mise à jour. Pour chaque paire de lancements, le premier processus crée le profil, le second le réutilise. Aucune purge du cache disque. Conserver le même écran et la même échelle.

- Du début de `main` au premier rappel GPUI où la liste de 10 000 fichiers du corpus `copy-small` est chargée, dimensionnée et défilable.
- 24 défilements de 200 pixels logiques. La sonde suit la première ligne visible dans le rendu de la grille du profil neuf et attend sa progression à chaque pas. Elle relève le temps écoulé dans `draw_roots` (préparation et peinture, hors présentation) et le délai jusqu'au rappel suivant. Ce chronomètre inclut les interruptions du thread. Les délais de défilement et d'aperçu restent dans les traces en ms et sont comparés en périodes d’affichage arrondies, au minimum une. Il s'agit du rythme des trames GPUI, sans mesure du délai physique de l'écran.
- Sélection du premier fichier et ouverture du Viewer jusqu'au rappel suivant le rendu du texte exact de `00000.txt`. Pic de mémoire résidente du processus principal jusqu'au retour de la boucle GPUI.

Garder `logs/` avec `perf.json`. Le contrôle vérifie l’ordre des mesures, les échantillons, les résultats et le recalcul des résumés. Confirmer tout écart avec les binaires livrés, sans sonde.

La sonde compte les erreurs des deux sessions. Seul le code Windows `0x80070578` aux lignes 480 et 494 de `gpui_windows/src/platform.rs` et 129 de `dispatcher.rs`, déjà relevées sur la référence, après la demande de fermeture de la sonde, est classé à part. Toute autre erreur invalide la série. Une exécution sous WSLg caractérise ce bureau virtualisé.

### Interprétation des mesures

Le protocole 2 conserve les mesures brutes et les résumés. Après la chauffe, il utilise sept tours par scénario. En comparaison directe, l’ordre des paires alterne AC, CA, CA, AC. Pour chaque paire, l’outil calcule `100 × (candidat / référence − 1)`, puis la médiane des écarts et leur écart absolu médian (MAD). Il signale les ralentissements et les hausses de mémoire. En répétition sur un même SHA, il examine les deux sens. Le débit est dérivé du volume fixe et de la durée.

| Mesure | Seuil relatif | Plancher absolu proposé |
|---|---:|---:|
| Taille d’un binaire | 10 % | 64 Kio |
| Latence des moteurs, workers et démarrage | 5 % | 0,5 ms |
| Mémoire | 5 % | 256 Kio |
| Préparation et peinture | 5 % | 0,2 ms |
| Défilement et aperçu | 5 % | 0,5 période |

Le dépassement simultané du seuil et du plancher signale un écart à examiner. La taille d’un binaire est indicative. Le code 1 indique une preuve invalide, 2 une alerte et 0 l’absence d’alerte sur le périmètre demandé. Les seuils aident à trier les résultats. Vérifier aussi les écarts perceptibles et les anomalies fonctionnelles.

Pour confirmer un écart, limiter la reprise au parcours concerné dans un dossier neuf. Utiliser `--previous PREMIER/perf.json` avec le même environnement et la même méthode. Conserver les deux rapports. En cas de bruit persistant, consigner la limite et changer de moyen de vérification avant la recette. Ne pas répéter jusqu’à obtenir un résultat favorable. La [décision](plan.md#3-performances-dexécution) dépend des preuves produit.

L’ancien banc `build_perf.py` sert uniquement au diagnostic du temps de développement. Il compile la bibliothèque du package `oxyde` et ne lit donc aucun commit à partir du lot 11. Il n’intervient ni dans le pilote ni dans la recette. Pour relire une ancienne capture de compilation, `baseline_check.py` accepte `--inventory` avec l’inventaire du SHA de référence et le même compilateur.

### Règles du graphe

- Appliquer une transformation, même en partie, fait disparaître des références couvertes : relancer `--freeze` dans le même commit et justifier l'écart dans le journal. Quand elle n'en couvre plus aucune, retirer son `[[change]]` de crate-map.toml dans ce commit, sinon `--check` la signale comme périmée.
- L'inventaire figé ne retient pas les numéros de ligne : déplacer du code à l'intérieur d'un fichier ne demande pas `--freeze`, le déplacer vers un autre fichier si.
- Tester les nouvelles règles de `crate_graph.py` avec des cas négatifs dans `--self-test` et un cas valide. Réserver les mutations manuelles aux doutes sur la portée du test.

## Reprendre le travail

1. Lire l'état des lots et les alertes ouvertes dans [progress.md](progress.md), puis la dernière entrée.
2. Vérifier branche, SHA et changements locaux par rapport au dernier état validé.
3. Lire la section du lot dans [plan.md](plan.md) et ses transformations dans [crate-graph.md](crate-graph.md).
4. Vérifier les prérequis et les alertes bloquantes du travail envisagé. Les limites de mesure consignées pour la recette ne suspendent pas le pilote.
