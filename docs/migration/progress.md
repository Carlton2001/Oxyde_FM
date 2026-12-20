# Journal de migration

Branche : `t3/reorganiser-en-crates` · Base : main `f7650f6c` (v2.3.3) · Plan : [plan.md](plan.md)

## État des lots

La dernière décision et le tableau ci-dessous font foi. Les consignes de reprise des entrées plus anciennes décrivent l’état à leur date. Une validation couvre les garanties requises à l’étape considérée. La parité du produit final est décidée au lot 12.

| Lot | Statut | SHA de départ | SHA validé | Windows | Linux | Revue | Transformations retirées |
|---|---|---|---|---|---|---|---|
| 0 — Référence | Validé pour le pilote | `88d9c79f` | Référence produit `88d9c79f`, outillage local | 2 392 réussis, 66 ignorés | Fedora WSL2, 1 986 réussis, 17 ignorés | Revue initiale défavorable, corrections contrôlées localement | aucune |
| 1 — Pilotes | Validé | `ef73cf59` | `e479740d` | 47 réussis pour le pilote, 406 réussis et 2 ignorés pour C01 | 305 réussis, 3 ignorés | Revue indépendante favorable de C01 | C01 |
| 2 — Workspace | Validé | `f3fd1d24` | `7c1cfb95` | 2 392 réussis, 66 ignorés | Fedora WSL2, 1 986 réussis, 17 ignorés | Relecture locale | aucune |
| 2b — Noyau | Validé | `9fa571f5` | `93375c2b` | 2 393 réussis, 66 ignorés | Fedora WSL2, 1 987 réussis, 17 ignorés | Relecture locale | T03, C03 |
| 3 — Contrat archives | Validé | `e5cf8344` | `97db0827` | 2 400 réussis, 66 ignorés | Fedora WSL2, 1 991 réussis, 17 ignorés | Revue indépendante favorable | C02, C20, T02 |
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

## Points à suivre

Aucune alerte bloquante pour les deux déplacements de tests du pilote. Les risques ci-dessous restent ouverts sur leur périmètre.

| Suivi | Observation | Vérification attendue |
|---|---|---|
| 0-R7 | Bruit sur les mesures d’exécution à version identique. Le chronométrage Cargo sort du périmètre. | Vérifier les parcours touchés en cas de risque et comparer les performances à la recette sur machines natives. Un parcours essentiel sans preuve exploitable empêche la validation finale. |
| 0-R6 | Erreurs de handles GPUI après la demande de fermeture Windows. | Vérifier l’arrêt avec la distribution non instrumentée lors des changements de cycle de vie ou d’interface, au plus tard à la recette. Examiner toute erreur nouvelle ou antérieure à la fermeture. |
| 0-R5 | Avertissement historique LNK4104 de la DLL de dialogue. | Vérifier les exports COM et le fonctionnement du dialogue lors du contrôle de distribution Windows. |
| Linux natif | WSLg ne couvre pas les pilotes vidéo et le bureau natif. | Valider ces chemins sur un poste Linux dès qu’un changement en dépend et à la recette. |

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

### 2026-12-20 — Lot 3 — extraction d’oxyde-archive-protocol

Codex, GPT-6.3 Astra, high. Départ `e5cf8344`, validation sur `97db0827`. Revue indépendante favorable de `e5cf8344..6a20bdb0` et des scénarios ajoutés localement. Aucune correction demandée. Le dernier commit de validation ne change que les contrôles, les tests et leur documentation.

- `1452a758` prépare les fixtures avant extraction. Les deux générateurs ISO produisent les mêmes 65 536 octets. Source ISO commune, jonctions Windows avec chemin PowerShell fourni par le test, simulateur de flux privé au codec. Consommateurs recensés dans [tests/README.md](../../tests/README.md).
- `d7e1bdd5` traite C02 et C20. Le codec convertit le secret pour 7z. `receive` renvoie `io::Result<Option<ArchiveSecret>>`. Après le signal de démarrage, chaque entrée du worker de liste installe cette valeur une seule fois, y compris en l’absence de secret. L’adaptateur et `WORKER` disparaîtront avec C05. C03 était déjà retiré au lot 2b.
- `e2dc69c1` crée le membre non publié avec la version du workspace, les noms, limites, budgets et secrets. T02 laisse les tests du stockage et des gardes dans la façade. `6a20bdb0` déplace les trames, les options, les erreurs, les flux, l’état d’admission et `directory_entries`. Chemins historiques réexportés. La façade garde la résolution et la substitution des exécutables, `ExtractionRoot`, `ExtractionDestination` et le stockage. Les tests consommateurs passent par `checked_failure` pour garder la conversion non contrôlée privée.
- Trames v1 comparées en mémoire avant et après sur chaque OS. Les trois scénarios vérifient les octets de Decode et Encode avec et sans secret factice, les données binaires, les deux refus distincts côté broker, liste et index, la longueur UTF-8 et toutes les troncatures des exemples. Aucun tampon sensible dans les captures. Les tests existants couvrent notamment les en-têtes invalides, les seuils et les séquences.
- Graphe contrôlé après chaque déplacement. 20 transformations et 253 références, aucune violation. Le gel remplace 12 références à l’aide ISO par son alias résolu. T02 passe de 24 à 23 références avec la jonction commune avant son retrait. C02 et C20 retirent trois références. C05 suit en plus l’écriture temporaire de `WORKER`. La réaffectation du module de stockage à archive rend visibles neuf appels de tests RAR et de vérification sous T01. Aucun scénario retiré.
- `cargo fmt --all --check`, auto-tests des deux graphes et 21 contrôles du comparateur réussis. `cargo test --offline --locked -p oxyde-archive-protocol` réussit sur les deux OS avec 43 tests et un doctest. Arbres Cargo natifs de production, de développement et de construction, puis graphe de production unifié vérifiés. Seul autre membre accessible, `oxyde-core`. Aucun GPUI, moteur de fichiers, module natif d’Oxyde ou codec de compression. Le verrou n’ajoute aucun paquet tiers.
- Les imports directs des trois workers Windows et des deux workers Linux en release correspondent aux lots 0 et 2b, contrôlés avec dumpbin et readelf. Les intégrations exercent les workers confinés, la lecture et l’extraction ZIP, 7z et RAR, la création et la reconstruction protégées ZIP et 7z.
- Windows — `scripts/test-windows.ps1 -Offline -Inventory`, DLL séparée incluse. 2 400 réussites et 66 ignorés. Les trois nouveaux scénarios protégés passent seuls et dans les 36 tests du pipeline LPAC. Premier lancement interrompu par un verrou sur l’exécutable pendant les tests ciblés, suite intégralement relancée après leur arrêt. Avertissement de liaison préexistant 0-R5.
- Fedora 45 sous WSL2 — `bash scripts/migration/test-linux.sh` sur ext4. 1 991 réussites et 17 ignorés. Les 15 preview_jobs isolés et les 21 tests à prérequis surveillés passent, dont les contrôles bubblewrap et seccomp. Avertissement Vulkan dzn sous WSLg. Pas de validation du bureau Linux natif, de distribution complète ni de mesures de performances à cette étape.
- Inventaires des lots 0 (Windows run4, Linux run2) et 2b (run1) comparés avec les correspondances versionnées. Par rapport à 2b, 40 tests transférés à nom Rust constant, trois contrôles de trames et un doctest ajoutés sur chaque OS, plus trois intégrations Windows. Aucune perte ni modification du statut ignoré. Comparaison stricte réussie avec 2b sur les deux OS et avec le lot 0 sous Linux. Pour Windows, le contrôle strict du lot 0 s’arrête sur le script de détection modifié au lot 2. Vérification séparée des inventaires Rust avec `test_inventory.validate`, des empreintes des scripts contre `7c1cfb95`, des huit scénarios de détection et de setup-distribution sans téléchargement. Captures inchangées.
- Preuves hors Git dans `~/Oxyde-migration/97db08270015b2fa145e1933e69662c68ed1031f/` sous Windows. Voir `comparison.txt`, `trees.txt`, `source.txt`, `windows/native2.log`, `linux/native1.log` et les deux dossiers `run1/` avec tests.json et flux bruts. Références avant déplacement sous le SHA complet de `1452a758`, lectures après extraction et imports sous celui de `6a20bdb0`. Originaux Linux dans le même arbre sous Fedora.

**Décision.** Lot 3 validé. Reprendre au lot 4, par lecteur puis par écriture. C04 fournit les fichiers ouverts, C05 passe le secret de la requête et retire `install_worker_secret` et `WORKER`. T01 conserve dans la façade les scénarios dépendants des chemins, du stockage et des effets disque.

### 2026-12-20 — Lot 2b — extraction d’oxyde-core

Codex, GPT-6.3 Astra, medium. Relecture locale de `9fa571f5` → `93375c2b`. La façade reste le package par défaut et réexporte les types et modules historiques. Le noyau hérite de la version du workspace et ne se publie pas. Aucun nouveau paquet tiers dans le verrou.

- T03 retire 15 références de tests. La construction de FileEntry, les attributs de dossier, le matériel et leurs tests restent dans la façade jusqu’à oxyde-platform-api. Les fonctions standard de fichiers affectées au noyau par la carte, notamment `open_regular` et la détection des volumes RAR, y restent. Aucun appel à Platform dans le noyau.
- C03 a dû avancer du lot 3 au lot 2b. Rust exige que les méthodes inhérentes soient définies dans la crate du type. `Codec` garde la reconnaissance des suffixes et la capacité d’écriture. Les appels à `decoder` et `encoder` passent par les fonctions libres de `utils::archive_codec`. Aucun changement des trames, des limites ni des options des codecs.
- Pour éviter que les fonctionnalités de décodage d’`image` activées par la façade ne ramènent la compression dans le graphe unifié, `MenuIcon` conserve le tampon BGRA et ses dimensions. Ses méthodes `new`, `pixels` et `rendered` ont changé de signature. L’interface construit l’image au premier rendu. Le nouveau doctest vérifie la longueur, l’ordre des octets et le partage du cache.
- `cargo fmt --all --check`, auto-tests des deux graphes et 21 contrôles du comparateur réussis. `crate_graph.py --check` inclut les bibliothèques de crates/ et suit les réexportations. Rapport régénéré, aucune violation, 23 transformations et 270 références. Seules C03 et T03 ont quitté le registre. Le contrôle Cargo refuse aussi une compression transitive, vérifiée par un cas négatif via flate2.
- Sur les deux OS, `cargo check --offline --locked --workspace --all-targets`, construction explicite des binaires et inventaires natifs. Vérification des arbres Cargo du noyau isolé, avec dépendances de test et de construction, et dans le workspace unifié en production. Aucun autre membre, GPUI ni bibliothèque de compression. Imports directs des workers release identiques au lot 0 avec dumpbin pour les trois workers Windows et readelf pour les deux workers Linux. Lancement confiné couvert par les intégrations.
- Windows — `scripts/test-windows.ps1 -Offline -Inventory`, DLL séparée incluse. 2 393 réussites et 66 ignorés. Avertissement de liaison historique 0-R5. Le comparateur strict s’arrête sur l’empreinte de `detect-release-commit.tests.ps1`, modifié au lot 2 pour le workspace. Les empreintes des scripts correspondent toutes à `7c1cfb95`. Les huit scénarios de détection et la suite setup-distribution sans téléchargement passent séparément. Comparaison des inventaires Rust validés par `test_inventory.validate` avec la correspondance versionnée, sans modifier les captures (voir `2b-compare.py` et `comparison.txt` dans les preuves).
- Fedora 45 WSL2 — `bash scripts/migration/test-linux.sh`, 1 987 réussites et 17 ignorés. Les 15 preview_jobs isolés et les 21 scénarios à prérequis surveillés passent. Avertissement Vulkan dzn sous WSLg. Pas de validation du bureau Linux natif.
- Sur chaque OS, 43 tests changent de package en gardant leur nom Rust. Le registre de correspondance couvre le lot 0 (Windows run4, Linux run2). Le lot 2 disposait de journaux et non de tests.json. Comparaison séparée des triplets cible, nom et résultat extraits de ces journaux. Aucun scénario perdu ni nouvel ignoré. Le seul ajout est le doctest MenuIcon.
- Preuves hors Git dans `~/Oxyde-migration/93375c2b6f72ce378096cbb32cada0064cf166a0/` sous Windows, sous-dossiers windows et linux, chacun avec native1.log, run1/tests.json, flux bruts, arbres et imports. Originaux Linux au même chemin relatif sous Fedora. Ni distribution complète, ni contrôle visuel, ni mesures de performances à cette étape.

**Décision.** Lot 2b validé. Reprendre au lot 3 avec les fixtures partagées avant les déplacements, puis C02, C20 et T02. C03 est déjà traité. Prévoir la revue indépendante des changements sensibles du protocole.

### 2026-12-20 — Lot 2 — workspace Cargo

Codex, GPT-6.3 Astra, medium. Relecture locale de `f3fd1d24` → `7c1cfb95`. Aucun changement Rust ni de verrou. Cargo 1.100 inclut aussi mden-syntax si le membre explicite est « . ». La liste des membres supplémentaires reste donc vide. Le package racine implicite est le seul membre et le seul choix par défaut. Ajouter chaque nouveau chemin explicitement dès le lot 2b.

- Cargo confirme oxyde 2.3.3, six binaires, cinq exemples et neuf suites d’intégration. Les ressources Windows portent la même version. Les huit cas de détection de publication passent. Dans un dépôt temporaire, bump-version a fait passer deux membres de 2.3.3 à 2.3.4 en laissant intacte une version de dépendance antérieure dans le fichier.
- `cargo fmt --all --check`, auto-tests et contrôles des graphes réussis. Rapport régénéré, aucune violation, 25 transformations et 286 références inchangées. Vérification des membres, de la version et des dépendances internes en CI, avec contrôle du graphe natif sur chaque OS.
- Windows — `scripts/test-windows.ps1 -Offline` avec DLL séparée, 2 392 réussites et 66 tests ignorés, hors double comptage du sous-processus. Avertissement de liaison historique 0-R5. Journal local `target/lot2-windows.log`.
- Fedora WSL2 — `check-linux.sh --offline`, construction des binaires et tests du workspace hors ligne avec verrou. 1 986 réussites et 17 tests ignorés, dont 15 réussites preview_jobs isolées, confirmées avec le filtre sur tout le workspace. Journaux `~/Oxyde-migration/lot2.BFsY2n/{linux,preview}.log`.
- Fichiers YAML analysés localement. Distribution et CI distante non exécutées. Les notices générées hors ligne omettaient des mentions de droits. Conservation des notices existantes à dépendances constantes. La distribution les régénère avec les manifests des membres.

**Décision.** Lot 2 validé. Reprendre au lot 2b, extraction d’oxyde-core et traitement de T03. Garder les appels à Platform dans la façade.

### 2026-12-20 — Lot 1 — revue indépendante de C01 et clôture

Codex, GPT-6.3 Astra, medium. Revue de `38d304d0..e479740d` sur la branche à `f3a8ca13`. Aucun appelant ni contrat public identifié pour les modes archives retirés d’oxyde.exe. Les lanceurs Windows ciblent les deux workers dédiés, toujours livrés. Les protocoles IPC et le confinement restent inchangés.

- Graphe régénéré sans violation, identique au rapport versionné au SHA près (286 références planifiées).
- Windows — `cargo fmt --check`, `cargo check --offline --locked` et construction des binaires réussis. Les 47 tests déplacés et les suites ciblées de C01 ont été rejoués. Les 455 résultats correspondent au lot 0 (`run4`), dont 453 réussites et 2 tests ignorés. Sorties dans `target/review-c01-*`.
- Fedora WSL2 — contrôle des sources et des journaux existants de `~/Oxyde-migration/lot1.oGUJWr`, sans nouvelle exécution. Les 305 réussites et 3 tests ignorés correspondent au lot 0 (`run2`).

**Décision.** Avis favorable sans correction. Lot 1 validé. Reprendre au lot 2, création du workspace Cargo.

### 2026-12-20 — Lot 1 — pilote et retrait de C01

Codex, GPT-6.3 Astra, medium. Départ `ef73cf59`, déplacements `38d304d0`, retrait de C01 `e479740d`. Environ trois minutes pour la partie mécanique. Les deux modules Windows gardent leur nom Rust `tests`, leur parent et leurs accès privés. Le bloc du cache passe dans `windows_preview_cache/tests/cache.rs`. Git reconnaît le renommage de `file_copy/tests/tests.rs` en `scenarios.rs` sans changement de contenu. Les filtres du plan donnent les mêmes couples (nom qualifié, résultat) que `windows/run4/tests.json` pour les 20 tests du cache et les 27 de copie. Aucun module Linux déplacé.

**Compatibilité de C01.** Recherche des options `--oxyde-archive-*`, des constantes et des points d’entrée dans le dépôt, y compris scripts, documentation, tests et installation. Aucun appel ni contrat public trouvé pour ces modes sur l’exécutable principal. Sous Windows, `windows_archive_io_worker` utilise `archive_io_protocol::worker_executable` pour lancer `oxyde-archive-io-worker.exe`. Liste, index et vérification passent par `windows_archive_worker` et le protocole par handles de `oxyde-archive-list-worker.exe`. Les options par chemin sont émises sous Linux. Les deux workers restent livrés. Seuls les deux appels Windows de `main.rs` disparaissent. Aucun changement de trame, de confinement, de résolution ou des autres modes.

**Graphe.** Auto-tests de `crate_graph.py` et `worker_graph.py` réussis. Le contrôle utilise `git ls-files` et a signalé l’ancien fichier avant indexation. Après indexation, aucune violation sur les deux commits. Après `--freeze`, seules les deux références de C01 disparaissent. Rapport régénéré sur `e479740d`, 25 transformations et 286 références restantes.

**Contrôles ciblés.** Formatage, `cargo check --offline --locked` et construction des binaires réussis. Filtres et prérequis dans [tests/README.md](../../tests/README.md). Comparaison des noms et résultats, multiplicité comprise, avec les inventaires du lot 0 sous Windows (`run4`) et Fedora WSL2 sur ext4 (`run2`). Aucun écart sur les sélections archives et confinement.

- Windows, 406 réussites et 2 ignorés. Bibliothèque archives 309 + 2 ignorés, confinement 15, binaire 30, intégrations 33 + 12 + 4 + 3.
- Linux, 305 réussites et 3 ignorés. Bibliothèque archives 251 + 1 ignoré, confinement 12, binaire 30, intégration 12 + 2 ignorés.

Sorties locales et comparateurs dans `target/lot1-*`, copies Linux dans `~/Oxyde-migration/lot1.oGUJWr`. Aucun banc de performances. Relecture locale du diff et des lanceurs. La revue indépendante de C01 reste à obtenir sur `38d304d0..e479740d` avant de clore le lot. En cas de problème de compatibilité, annuler le commit C01 et régénérer le rapport en conservant les déplacements.

### 2026-12-20 — Lot 0 — référence retenue pour le pilote

**Décision.** Le pilote mécanique du lot 1 peut commencer. Aucun déplacement effectué. La référence applicative reste `88d9c79fde8dd6d184ed072a963489c53593ac54`. Les corrections sont locales sur `8b939711f2995e0e102fcc5181e6aec52065df78`. La revue indépendante de ce dernier SHA était défavorable. Les contrôles ci-dessous sont une vérification locale des corrections, sans nouvel avis indépendant. Point de reprise hors Git dans `v2-2014/lot0-local.zip`, avec les fichiers modifiés et nouveaux relatifs à ce HEAD et leurs empreintes.

**Périmètre.** Le [plan révisé](plan.md#sécurisation-de-la-migration) donne priorité à la parité fonctionnelle et aux performances d’exécution de la version livrée. Les 21 packages constituent la carte initiale. La durée de compilation est hors critères. La file a été arrêtée avant les 140 passages de construction du protocole 2. La dernière mesure Windows en cours a produit `runtime2/perf.json`. Ne pas reprendre cette file.

**Contrôles légers.** Codex, GPT-6.3 Astra, high. Les trois paires d’inventaires ci-dessous passent le comparateur. Les empreintes des scripts actuels correspondent à Windows `run4` et Linux `run2`. Les quatre tests complémentaires ont leurs preuves séparées. Graphe sans violation, 26 transformations couvrant 288 références, inventaire figé inchangé. Auto-tests du graphe et des workers réussis. Les 55 tests Python passent sous Windows et Fedora WSL2. Ils couvrent notamment `--direct` entre la référence A et le candidat C, les alertes d’imports et de latence, les erreurs de l’interface et le refus d’une référence manquante. Aucun candidat migré n’existe encore. Vérifier les chemins et les cibles du client avant le premier essai entre architectures différentes.

**Relecture des mesures du 19 décembre.** Les captures utilisent deux copies de la même version. Les empreintes répertoriées dans les deux `sha256.txt` ont été contrôlées. Les tailles et imports directs des sept fichiers Windows et des trois fichiers Linux sont identiques aux archives historiques `dist4` et `dist5` respectivement.

- Windows, `runtime1` couvre les huit scénarios avec résultats fonctionnels vérifiés. Dispersion sur liste, petites et grandes copies et extraction. `runtime2` reprend ces quatre scénarios et reste variable, surtout la grande copie. Les SHA-256 des deux `perf.json`, absents du relevé automatique arrêté avant sa mise à jour, sont `61c9d2166289646e95539bb5c092e4923204845b0f9b1288863800ba91896588` et `0c572075e2c6fc6d601618a45784e53fdba044b86a3ed1202415c5f08cea5c2d`.
- Fedora WSL2, retenir la distribution `grid/release.json` pour la carte corrigée. Les huit scénarios de `grid-runtime1` ont des résultats fonctionnels vérifiés. La copie de 1 Gio reste variable jusqu’à `grid-runtime4`, qui signale aussi la compression. Les premières séries `runtime1` à `runtime4` utilisent la carte antérieure.
- Interface, `linux/ui1` a expiré car la sonde attendait la vue Détails. La sonde corrigée suit la grille affichée par défaut. Sous WSLg, `ui-grid1` est bruitée, `ui-grid2` et `ui-grid3` passent individuellement et entre elles. Sous Windows, `ui-grid1` est invalide pour une erreur `0x80070578` dans `dispatcher.rs:129` après la fermeture (`7-B-application.log`). Les séries 2 et 3 sont bruitées au démarrage et sur les trames les plus lentes. La vérification hors sonde reste à faire.

**Reprise.** Comparer à `windows/run4/tests.json` les noms qualifiés et résultats de `platform::windows_preview_cache::tests::` (20) et `systems::file_copy::tests::` (27). Le filtre large `file_copy` inclut 7 autres tests Windows et trouve 11 tests Linux hors du périmètre déplacé. Traiter C01 séparément après vérification des appelants, avec les suites d’archives et le confinement sur les deux OS et une revue du changement sensible. Garder la décision sur la parité finale pour la recette.

### 2026-12-19 — Lot 0 — campagne du protocole 2

- Codex, GPT-6.3 Astra, high. Référence applicative `88d9c79fde8dd6d184ed072a963489c53593ac54`. Outillage local sur `8b939711f2995e0e102fcc5181e6aec52065df78`. Captures dans `C:\Users\Biluf\Oxyde-migration\88d9c79fde8dd6d184ed072a963489c53593ac54\v2-2014\`, sous-dossiers `windows` et `linux`. Originaux Linux sur ext4 dans `/home/biluf/Oxyde-migration/88d9c79fde8dd6d184ed072a963489c53593ac54/v2-2014/evidence`. Consulter `status.log`, les commandes, les journaux et les empreintes `sha256.txt` par OS. Les suites natives ont précédé les mesures, elles-mêmes exécutées en série sur le même hôte.
- Windows, `test-windows.ps1 -Offline -Inventory`. Deux passes sur la base (`run1`, `run2`) puis deux sur l’arbre corrigé (`run3`, `run4`). 2 458 tests dont 2 392 réussis et 66 ignorés. Fedora 45 WSL2, `test-linux.sh`, deux passes (`run1`, `run2`) sur la base. 2 003 tests dont 1 986 réussis et 17 ignorés. Les 21 tests Linux avec surveillance des sauts ont réussi. Comparaison stricte réussie dans chacune des trois paires. Mêmes cibles, noms et résultats individuels que les archives historiques pour chaque OS. Les deux OS passent les 53 auto-tests, le graphe réel des workers et ses tests négatifs.
- Les trois scripts PowerShell de détection et d’installation des outils passent. Le quatrième attendait Rust 1.98.1 malgré le passage de l’action à 1.100.0. Test corrigé et rejoué avec `-RealToolchain`, installation par défaut inchangée. Les 39 simulations Linux ont été pilotées par pseudo-terminal, y compris les refus attendus. Cela ne couvre pas une installation réelle. Les greffons GStreamer OpenH264 et bad-free et leurs six dépendances ont été installés dans Fedora. Encodage et décodage logiciels vérifiés. Le plantage du greffon VA au recensement sous WSLg laisse l’accélération vidéo hors validation.
- Ignorés rejoués séparément. Windows `fixtures1` a échoué au déplacement intervolume, le test attendait une erreur tardive alors que le contrôle d’identité de la racine refuse déjà la substitution. Le test exige maintenant l’erreur structurée `HistoryMoveIssue::Changed` avec le chemin exact et retire les répertoires étrangers créés par le test avant la nouvelle tentative. Les trois cas de `fixtures2` réussissent (corbeille, deux cycles intervolumes, session PDF). Linux `fixtures1` réussit le déplacement intervolume en plusieurs lots. Aucun changement de comportement du produit.
- Le SHA des inventaires désigne HEAD, sans les modifications locales. Conserver `windows/tests-corrections.patch` (SHA-256 `0665b576c6c41edbfbc67641c41a198cc192ac176fcfdf0e7927065f362fcfc5`) avec les preuves. Pour les noms de tests de compilation sur la base utiliser `run2`. Pour comparer les prochains inventaires Windows utiliser `run4`, qui inclut l’empreinte du script corrigé. Ne pas neutraliser le contrôle des scripts.

| Inventaire | SHA-256 de chacun des deux tests.json |
|---|---|
| Windows run1 et run2 | `2b9b51457be6b68add6f39391464f4b3fc0127611c3857ee703389dfb31db0ce` |
| Windows run3 et run4 | `ab52616a5b721cbede7b1583cc1b47c298a3aa79c5c9d69581e5f872f4497b85` |
| Fedora WSL2 run1 et run2 | `b895da3d33576f3ba734cb06a96004caea01d30682861b555bd59e0415b036ac` |

### 2026-12-19 — Lot 0 — corrections de l’outillage après revue

- Codex, GPT-6.3 Astra, high. Revue indépendante de `88d9c79f..8b939711` défavorable. Corrections locales sur `8b939711`, sans modification des sources applicatives, des workers ni du graphe. Le lot 1 reste suspendu.
- B1, M1, M6. [Protocole 2](README.md#interprétation-des-mesures) commun, export par SHA, ordre contrebalancé, comparaison du candidat avec les deux références dans une session, contrôle séparé des répétitions. Les planchers absolus sont des hypothèses à calibrer. Trois constructions propres par copie aux jalons pour disposer de trois rapports appariés. Une seule cible préparatoire par copie suffit en mode incrémental ciblé.
- B2. Le maximum RSS des enfants ne permet pas de savoir quel processus a fixé le pic. Le garder à titre diagnostique. L’attribution au lanceur reste une hypothèse. La mémoire individuelle du worker Linux reste à mesurer avant toute conclusion sur ce point.
- M2, m3 à m7. Mesure du temps écoulé dans le dessin GPUI et vérification de la progression des lignes, périodes d'affichage, erreurs par paire, relevé de machine obligatoire. Verrous lus dans Git, empreinte du client source, remappage du chemin temporaire. Inventaire des binaires et principaux chemins centralisés dans `perf-layout.toml`. Les points d'insertion textuels dans l’export privé doivent rester uniques et être revérifiés lors des extractions. Aucun changement dans GPUI livré.
- M3. Graphe de production isolé et unifié, extraction successive des workers, contrôle du worker image et refus des membres absents de la carte. Les deux graphes Cargo réels montrent encore un package partagé. La preuve de confinement et les imports restent nécessaires.
- M4, M5, m1, m2, m8. Inventaire de schéma 2, prérequis Linux contrôlés sur les flux bruts, exceptions justifiées, harnais des exemples Windows, sélection explicite d'ignorés et inventaire séparé des scripts. Les quatre scripts PowerShell et les 39 simulations sont découverts. Les trois fixtures Windows et la fixture Linux sont bien déclarées ignorées dans les archives. Pas d'exécution de ces fixtures ni des scénarios interactifs dans cette passe.
- Contrôles légers sous Windows et Fedora WSL2. `test_inventory_checks.py` (21), `protocol_checks.py` (14), `runtime_perf_checks.py` (10) et `baseline_checks.py` (8). Cas négatifs et contrôle réel de `worker_graph.py`. Sous Windows, `cargo check --offline --locked` et vérification du binaire instrumenté dans un export de `88d9c79f`, formatage, suite ciblée des cinq harnais d'exemples racine (tous vides). Auto-test et contrôle de `crate_graph.py` sans violation, 1 451 visibilités, 288 références couvertes.
- Relecture sans modification des archives du dossier `88d9c79f…` indiqué ci-dessous. Inventaires identiques pour chaque OS. Aucune différence de taille ou d’import sur Windows dist3/dist4 et Linux dist5/dist6. Aucune erreur inattendue dans les journaux applicatifs retenus. Les 32 journaux Windows de ui4/ui5 contiennent 216 erreurs de handles `0x80070578` après la demande de fermeture. Les 32 journaux WSLg de ui1/ui2 n'en contiennent aucune. Suivre ces erreurs au titre de R6 et confirmer hors sonde. LNK4104 pour les deux exports COM reste une anomalie connue de la DLL (R5).
- 0-R7. Sur les sept paires historiques de `linux/build1`, `copy/build_s` donne −2,19 % de variation médiane et 31,87 points de MAD des écarts. L’appariement seul ne résout donc pas le bruit de cette série à ordre fixe. Cette relecture ne valide pas le nouveau protocole.
- Reprise sur banc stable. Lancer `build_perf.py` puis `baseline_check.py` avec `--scenario copy`, et `runtime_perf.py` puis `runtime_check.py` avec `--scenario image --scenario compress --scenario extract`, selon le [guide](README.md). Exiger deux séries conformes par scénario et la comparaison `--previous` à méthode constante pour lever 0-R7. Refaire les références du nouveau protocole par OS, y compris les inventaires, vérifier les nouvelles sondes en fonctionnement et obtenir la validation Linux native puis une revue indépendante. Les anciens résultats restent historiques. Aucun benchmark complet, aucune compilation release ni suite native complète relancée.

#### Contrôle des tirages de la revue (m9)

Les verdicts ci-dessous complètent `windows/sample.txt` sans modifier la capture. Un verdict de cohérence porte sur le relevé de référence et les chemins examinés. Les compteurs agrégés ont été vérifiés par régénération du rapport.

| Section | Verdict par tirage |
|---|---|
| Transformations | C13 conforme pour l’arrêt du worker, C08 conforme pour le renommage et les miniatures, C12 conforme pour la lecture du secret sur les deux OS |
| Fichiers hors arbre | `forged_tar_worker.rs` et `sandbox_probe.rs` conformes, chacun compilé à part par son support de test. La section ne contient que ces deux fichiers |
| Dépendances | platform-api conforme à la carte, core sans arête interne, archive-list-worker conforme avec C06 en attente |
| Visibilités | search vers core confirmé dans la recherche et la normalisation, platform-api vers core confirmé dans le listing et la barre latérale, ui vers config confirmé dans les préférences du Viewer |
| Réexportations | Lanceur Windows, CopyStage et paire FileEntry/Language confirmés à leurs emplacements |
| Bibliothèques tierces | archive-codec, preview-protocol et oxyde conformes au rapport régénéré. Usage de `image` confirmé dans le protocole et de Tokio dans le point d'entrée |
| Chemins | Clé de signature, catalogues français et italien confirmés aux trois lignes indiquées |
| Affectation | fs 56/15 072, fichiers découpés 31/12 901 et preview-protocol 1/413 identiques à la régénération |

### 2026-12-19 — Lot 0 — compilation, interface et deuxième contrôle de la variabilité

- Codex, GPT-6.3 Astra, high. Référence applicative `88d9c79fde8dd6d184ed072a963489c53593ac54`, 7/0 face à main avant commit. Les changements du lot concernent les scripts et la documentation. Aucun déplacement de code. Revue indépendante laissée en attente pour une conversation distincte à la demande de l'utilisateur.
- [Protocole et commandes](README.md#interface). Preuves sous `$HOME/Oxyde-migration/88d9c79fde8dd6d184ed072a963489c53593ac54/`, sous-dossiers `windows` et `linux` sur le poste Windows. Exécutables Linux conservés dans le même répertoire relatif côté Fedora. Les chronométrages des deux OS sont séquentiels. Les compilations préparatoires des sondes graphiques se chevauchent et sont exclues des mesures.
- Construction Windows, `build1` : 67 passages au total, dont 3 cibles neuves et 64 passages incrémentaux (quatre modules, copies A et B, une chauffe et sept mesures par copie). Médianes propres de 133,40 s pour check, 258,61 s pour build après check et 212,16 s pour compiler les deux harnais. Les 11 tests du protocole et les 9 tests de barre d'actions correspondent à `run3/tests.json`. Aucun dépassement du seuil de 10 % au contrôle.
- Construction Fedora WSL2, `build1` : même protocole, 67 passages. Médianes propres de 78,05 s, 209,02 s et 84,76 s respectivement. `baseline_check.py build1/perf.json --inventory run2/tests.json` confirme les 20 tests et renvoie 2 pour la seule durée de build incrémental de la copie. Médianes de 7,16 et 8,48 s. Sur B, les sept valeurs s'étendent de 6,53 à 20,71 s et le MAD relatif atteint 21,94 %. Conserver les valeurs brutes pour 0-R7. Reprendre cette mesure sur un banc Linux stable avant toute comparaison de versions.
- Interface Windows : le premier essai échoue au transfert intervolume D vers C, corrigé dans le collecteur. Les séries `ui2` et `ui3` signalent une fenêtre déjà détruite pendant le rappel GPUI. Fermeture décalée de 200 ms après la dernière mesure dans la sonde. Sur `ui4` et `ui5` (binaire `ui-bin3`), les 64 lancements vont au bout et les deux contrôles internes puis `--previous` passent. Dans `ui5`, médianes A/B en ms : 160,04/158,69 au premier lancement, 158,35/158,71 à la relance, environ 33,3 par trame et 66,5 pour l'aperçu. Les erreurs « window not found » ont disparu. Le backend Windows de GPUI journalise encore des handles invalides après la demande de fermeture (`platform.rs`, lignes 480 et 494), aucun avant. Aucune modification du backend.
- Interface Fedora WSLg : 64 lancements terminés (`ui-bin2`), sans erreur de fermeture. Portail `org.freedesktop.portal.Desktop` absent. Première série `ui1` à 5,12 % sur le délai de relance. La seconde `ui2` et la comparaison à `ui1` passent. Médianes A/B en ms dans `ui2` : 1 112/1 116 au premier lancement, 1 152/1 100 à la relance, environ 16,7 par trame et 33,4 pour l'aperçu. Ces résultats caractérisent le bureau virtualisé.
- Reproduction de 0-R7 : sous Fedora, deux répétitions de `runtime_perf.py` sur `dist5` avec `taskset -c 4-7` et `affinity-environment.txt`. Depuis le dossier des preuves Linux, passer à `runtime_check.py` les arguments `runtime4/perf.json --previous runtime3/perf.json --scenario image --scenario compress --scenario extract`. Sortie 2, voir `affinity-check.log`. L'image passe. Les pics RSS des enfants sur la compression et l'extraction dépassent encore 5 % entre séries, ainsi que la durée et le débit d'extraction. Même SHA et mêmes binaires, aucune régression applicative établie. Seuil conservé.
- Contrôles : 17 tests d'inventaire, 10 des mesures de workers et moteurs et 8 des mesures de compilation et d'interface réussis par OS. Les deux inventaires de chaque OS concordent toujours. Les commandes `cargo check` des constructions propres ne signalent aucun avertissement du projet. `cargo fmt`, `cargo fmt --all --check`, rustfmt sur les deux sondes et les auto-tests des deux graphes réussis. Rapport du graphe identique à l'ouverture, aucune violation.
- Revue à préparer en lecture seule : examiner le diff depuis `88d9c79f`, les tests négatifs des contrôles, le graphe et les preuves archivées. Relire les captures avec `test_inventory.py compare`, `baseline_check.py` et `runtime_check.py`. Aucune recompilation de référence nécessaire pour cette relecture. Le lot 1 reste suspendu en attendant la revue, la résolution de 0-R7 et la validation Linux native.

| Capture | SHA-256 de `perf.json` |
|---|---|
| `windows/build1` | `4f482e63ceba36ff8c85669bbb876e4bd4f67c359e18b1c1d78d2d4da1e467ae` |
| `windows/ui4` | `dd899a9961487fbd93768dd869de74b2156f72af5ecafe2939db6d816eca4edf` |
| `windows/ui5` | `43bab0c9f36533841b244fa1649587f23d5f0b6c093a711972ebbeda436022d8` |
| `linux/build1` | `db24c25e09b772242919e0a092b442434511bd72252e8ba083020a78e5b6ff64` |
| `linux/ui1` | `900709bf9c3a1895a68428a305cbef1a6962b8d6f1cb6077f04dacd3076e2c1b` |
| `linux/ui2` | `04564e10cec8b4acab68c0d60a1c4f571e917814af1843907a76398f633035c3` |
| `linux/runtime3` | `731f18631e8b37f7da97ccdf1584df9f99d2b6e69fde39e6bf217d8b0a9b661e` |
| `linux/runtime4` | `eab65d3f9a06a930dfa7743a73ff5d4352c0238afc6cba76b2cb28dfca81452f` |

### 2026-12-19 — Lot 0 — imports de distribution, workers et moteurs

- Codex, GPT-6.3 Astra, high. Même SHA applicatif `88d9c79fde8dd6d184ed072a963489c53593ac54`, toujours 7/0 face à main. Outillage et documentation locaux. Aucun changement de code applicatif, de manifest, de verrou ni de transformation. Revue indépendante en attente.
- Preuves dans `$HOME/Oxyde-migration/88d9c79fde8dd6d184ed072a963489c53593ac54/` sous Windows, sous-dossiers `windows` et `linux`. Binaires Linux conservés côté Fedora au même chemin relatif. Les [commandes et conventions](README.md#mesures-des-workers-et-moteurs) décrivent la collecte. Les premiers essais de sonde ont permis de corriger la sélection des bibliothèques Cargo, l'initialisation du profil portable et la destination d'extraction. Les premières constructions se chevauchaient et ne constituent pas des temps de référence.
- Distribution Windows : `windows/dist3/release.json`, cinq exécutables, DLL de dialogue et PDFium. Les deux workers d'archives ont les mêmes cinq imports directs. LNK4104 persiste sur les deux exports COM de la DLL. `scripts/build-distribution.ps1 -SkipBuild` exécuté hors ligne dans une exportation isolée du SHA, avec les binaires mesurés. Inno Setup et ZIP portable construits sans installation ni publication. Les six fichiers binaires du ZIP ont les mêmes SHA-256 que ceux mesurés. Voir `distribution.log` et `distribution-hashes.txt`.
- Distribution Linux : `linux/dist5/release.json`, trois exécutables compilés sous Fedora 45 WSL2 puis traités avec `strip`. Les workers d'archives importent le chargeur ELF, libc et libgcc_s, avec libm en plus pour le worker d'E/S. Aucun paquet installé. Les mesures ne couvrent pas les paquets DEB, RPM ou le bureau natif.
- Séries complètes : `runtime1/perf.json` par OS, 128 échantillons chacun dont 16 chauffes, 8 scénarios, mêmes empreintes des corpus entre OS. Les réponses et contenus ont tous été vérifiés. Séries exécutées séparément, sur deux copies A et B des mêmes binaires, avec profil vide par appel et cache OS non purgé. Les pics de mémoire incluent le client dans le job Windows et le lanceur dans la mesure des enfants Linux. Conserver cette limite lors des comparaisons.
- Windows : seule `copy-small` dépasse le seuil interne de bruit. Médianes 21,70 et 21,07 s, MAD relatif maximal de durée 12,2 %. Pour `runtime2`, relecture des 10 000 empreintes en parallèle hors chronomètre, mêmes exécutables et corpus. Médianes 18,87 et 18,48 s. Les scripts de la première série sont conservés dans `tools-initial/`. Le changement de méthode interdit d'attribuer l'écart à Oxyde.
- Windows, confirmation à méthode constante : `runtime_check.py runtime3/perf.json --previous runtime2/perf.json --scenario copy-small` renvoie 0. Dans `runtime3`, les médianes de durée sont de 18,47 et 18,48 s, avec un MAD relatif inférieur à 1 %. L'écart maximal entre les médianes de durée des deux séries pour une même copie est de 2,1 %. Voir `windows/repeat-check.log`.
- Linux : la première série dépasse 5 % pour le pic RSS des enfants sur `image`, `compress` et `extract`. Répétition de ces trois scénarios dans `runtime2`. Contrôle interne réussi, mais `runtime_check.py runtime2/perf.json --previous runtime1/perf.json --scenario image --scenario compress --scenario extract` renvoie 2 pour ces pics et la latence image. Les pics sont proches de 2,3 à 2,6 Mo. Les mesures WSL ne justifient pas de relever le seuil.
- Contrôles finaux : les 10 tests de `runtime_perf_checks.py` passent sur chaque OS. Après les derniers ajustements du script de construction, les empreintes, tailles et imports des binaires sont identiques aux relevés initiaux (`dist3` et `dist4` sous Windows, `dist5` et `dist6` sous Linux). Sous Windows, `cargo check --offline --locked`, le formatage du projet et de la sonde, les 17 tests d'inventaire et le test du graphe des workers passent. `crate_graph.py --check` reproduit le rapport d'ouverture à l'identique.
- Reprise : lot 0, alerte 0-R7. Stabiliser les mesures sensibles sur un banc dédié et compléter la référence Linux native. Il reste les séries de constructions propres et incrémentales, les mesures d'interface et la revue indépendante. Ne pas commencer le lot 1.

| Capture | SHA-256 de `perf.json` |
|---|---|
| `windows/runtime1` | `8058b8911bea1f3bc0ea1aaa8c49e22b2249b2ce9427cd1179a4bc220b296303` |
| `windows/runtime2` | `95592e4ef01a2248381b8efb12ec3e739aeb45953153ca43dad3add658a9da31` |
| `windows/runtime3` | `37ebf131da194f7c1a76b2d6e5a6686030ce92edd7a0af464818395828317efd` |
| `linux/runtime1` | `ce1b017f2039dfbd47a99879b60fdb626652fd6da5fcf183df11c510b69d393e` |
| `linux/runtime2` | `02cb3dd2ad6511522038b2a7f9e1f500fefac97a9ba6a90d79d91dafc1c46351` |

### 2026-12-19 — Lot 0 — ouverture, graphe et inventaire par cible

- Responsable, modèle et effort : Codex, GPT-6.3 Astra, high. Revue indépendante en attente.
- Départ : `88d9c79fde8dd6d184ed072a963489c53593ac54`, arbre propre, `git rev-list --left-right --count HEAD...main` = 7/0. Aucun écart applicatif avec main `f7650f6c`. Outils et documentation en cours, aucun déplacement de code.
- Graphe : `crate_graph.py --self-test` et `--check` réussis. Rapport régénéré, seul le SHA change. 1 475 fichiers, 0 violation, 26 transformations couvrant 288 références, 1 451 références de visibilité. Aucun changement de la carte ou du registre figé.
- Sondage manuel : tirage de trois lignes par table non vide avec `random.Random("88d9c79f")`, dans l'ordre du rapport, deux lignes seulement pour les fichiers hors modules. Vérifications dans les sources et la carte, sans écart. C13, C08, C12, les deux programmes compilés séparément, dépendances de platform-api, core et archive-list-worker, visibilités search → core, platform-api → core et ui → config, réexportations de run, CopyStage et FileEntry, usages de sevenz_rust2, image et gpui_platform, chemins de la clé Linux et des catalogues fr/it, affectations fs, fichiers découpés et preview-protocol. Détail du tirage dans `windows/sample.txt`.
- Contrôles : `test_inventory_checks.py` vérifie les codes de sortie du comparateur et la lecture des résultats. `worker_graph.py --self-test` construit un workspace fictif local, extrait chacun des deux workers en premier et vérifie le rejet de GPUI transitif en production et son acceptation en dépendance de test. Sur le dépôt réel, les deux workers partagent encore le package racine.
- Les 17 tests de l'inventaire et les deux contrôles du graphe passent sur les deux OS avec Rust 1.100.0. Les rapports du graphe sont identiques (SHA-256 `80e95ccf519625adb092d344063d52fbacdac75c0ea65be917c7eaff5d4985e5`). `cargo fmt --all --check` passe sous Windows.
- Linux : Fedora 45 WSL2, copie du SHA sur le système de fichiers Linux. Deux passages de `bash scripts/migration/test-linux.sh` (run1 et run2). `compare run1/tests.json run1/tests.json run2/tests.json` réussi. 2 003 découverts, 1 986 réussis, 17 ignorés. Dont 15 tests preview_jobs isolés et 12 tests actifs de linux_archive_workers. SHA-256 commun des deux inventaires : `859ee71a250396d265b58876e8a8a3422d5861c93d691b25bad0ab75fea39148`. Les 10 tests de `platform::linux_sandbox::tests` rejoués avec `--nocapture` réussissent sans signaler de cas sauté.
- Windows : PDFium chromium/8206 vérifié hors ligne. `cargo check --offline --locked` et vérification de toutes les cibles sans avertissement. L'édition de liens de la DLL signale LNK4104 pour DllCanUnloadNow et DllGetClassObject. Première capture (run1) écartée. La bibliothèque réussit, mais `system_directories_ignore_environment_overrides` se relance avec `--exact` et imprime son bilan dans celui du parent. Le lecteur exige désormais deux succès du même nom et vérifie le nombre de tests filtrés. Relecture de `006.stdout` réussie (1 488 scénarios comptés une seule fois) et test de non-régression ajouté.
- Windows après correction : deux passages de `./scripts/test-windows.ps1 -Offline -Inventory <dossier>` (run2 et run3). `compare run2/tests.json run2/tests.json run3/tests.json` réussi. 2 458 découverts, 2 392 réussis, 66 ignorés. Les réussites comprennent les 33 tests du pipeline d'archives, les lancements réels sous LPAC et les 4 tests du package de la DLL. SHA-256 commun des deux inventaires : `91afe419a47a922d4498f2798c9f2ed08979fa852ff34c320eb680582b42a4e8`.
- Imports de développement : `dumpbin /imports` sur les cinq exécutables Windows et les deux DLL, `readelf -d` sur les trois exécutables Linux, avec empreintes dans `imports-debug/`. Ces relevés du profil dev restent distincts des preuves de distribution. Les compilations sur les deux OS se chevauchent, leurs durées ne servent pas à calibrer les performances.
- Preuves : `$HOME/Oxyde-migration/88d9c79fde8dd6d184ed072a963489c53593ac54/` dans chaque OS, sous-dossier `windows` ou `linux`. Journaux de préparation, environnement, flux bruts numérotés et rapports du graphe hors de Git et de `target/`. Copie des preuves Linux dans le même dossier côté Windows.
- Point de reprise : rester au lot 0. Compléter les mesures de performances et leur répétition, les imports des binaires de distribution et les preuves natives manquantes avant la revue. WSL ne valide ni le bureau, ni le GPU, ni les volumes Linux. Aucun pilote avant validation du lot.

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
