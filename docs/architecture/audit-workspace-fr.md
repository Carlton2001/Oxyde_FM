# Oxyde — audit architectural et migration Cargo

Relevés sur ac71f984, vérifiés sur f7650f6c (v2.3.3) · Plan révisé à partir de 1dfe0eb7 · 19 décembre 2026 · Proposition sans modification du code

## Architecture cible

Le Cargo.toml racine devient un **workspace virtuel**. Le package racine et oxyde_lib servent uniquement à la transition. Les 21 packages du projet principal auront chacun leur Cargo.toml et leur src/ dans crates/. À terme, aucun src/, tests/, examples/ ni build.rs applicatif ne subsiste à la racine.

Hypothèses retenues

- Garder les noms des exécutables, leur disposition relative, les formats persistés, les messages IPC et les comportements propres à chaque OS.
- Conserver shell/oxyde-file-dialog comme crate indépendante avec son propre workspace et son verrou. Exclure les sources vendored.
- Documenter les changements de commandes avant chaque bascule. Mesurer les gains éventuels de compilation et de mémoire. Conserver le confinement des workers.

### Carte des 21 packages

| Packages sous crates/ | Responsabilité |
|---|---|
| oxyde | Assemblage natif, démarrage, arrêt, coordination des mises à jour et outils. Entrée des aperçus via oxyde-ui sur les deux OS, sessions d’icônes, archives et formatage sous Windows |
| oxyde-ui | GPUI, vues, état des interactions, tâches, thème et cinq catalogues |
| oxyde-core | Types fondamentaux indépendants, erreurs et validation lexicale des chemins, sans accès système |
| oxyde-config | Persistance, migrations et recettes sauvegardées dans les répertoires fournis par le contrat de stockage |
| oxyde-platform-api | Trait Platform, capacités, paramètres natifs, chemins applicatifs résolus, contrats des gardes et des preuves |
| oxyde-platform-windows, oxyde-platform-linux | Implémentations par cible, appels système, intégration Shell et lancement confiné |
| oxyde-worker-runtime | Côté processus auxiliaire, par cible : initialisation confinée et arrêt. Sans GPUI, moteur ni implémentation Platform |
| oxyde-fs | FileOperationManager, ordonnanceur, contrat des opérations d’archives, copie, déplacement, suppression, collisions, publication, récupération des fichiers et historique |
| oxyde-search | Recherche, parcours, doublons et orchestration de la lecture Office |
| oxyde-rename | Recettes, règles, calcul des noms et des conflits, type Media. oxyde-fs prépare et exécute les mutations. L’appelant fournit les métadonnées. |
| oxyde-archive | Implémentation des opérations d’archives pour oxyde-fs, orchestration parent, stockage des mots de passe en mémoire, espace virtuel, validation, mutations et récupération des archives |
| oxyde-archive-codec | Lecture et écriture des formats sur les flux fournis, adaptation aux bibliothèques de compression et conversion de leurs erreurs |
| oxyde-archive-protocol | Trames, identifiants de formats, représentation des secrets en transit, limites, erreurs de transport et validation lexicale |
| oxyde-preview | Décodage, politiques, lecteurs de métadonnées fichier, audio et Office, adaptateur SVG optionnel. Cache et sessions de vue restent dans oxyde-ui |
| oxyde-preview-protocol | Messages et limites de transport des aperçus et des modes spécialisés |
| oxyde-archive-io-worker, oxyde-archive-list-worker | Entrées des processus confinés pour les flux et les listes |
| oxyde-image-worker | Modes image, Office et audio sous Windows. Conserver le comportement actuel sur Linux |
| oxyde-folder-launcher | Lanceur du gestionnaire de fichiers |
| oxyde-integration-tests | Neuf suites publiques, fixtures et sondes. Aucune dépendance de production vers ce package |

### Sens des dépendances

Une flèche signifie « dépend de ». Ces chemins décrivent les frontières principales.

~~~text
oxyde → oxyde-ui → services métier → oxyde-platform-api → oxyde-core
oxyde → implémentation native de la cible → oxyde-platform-api
oxyde-archive → oxyde-fs
oxyde-ui → oxyde-worker-runtime (aperçus Windows et Linux)
oxyde-archive → oxyde-archive-protocol ← oxyde-archive-codec ← workers archives
oxyde-image-worker → oxyde-preview → oxyde-preview-protocol
workers → oxyde-worker-runtime → oxyde-core
oxyde-search → oxyde-archive
oxyde-config → oxyde-rename → oxyde-core
~~~

L’application fournit les services natifs aux consommateurs. Les implémentations ne remontent ni vers l’interface ni vers les moteurs. Les protocoles restent indépendants de GPUI, du lancement des processus et du stockage. La CI contrôle les imports natifs des workers livrés dès la référence et le graphe de chaque package dès sa création.

Chaque extraction livre un README court indiquant API, dépendances autorisées, invariants et filtres de test. Ajouter un AGENTS.md local seulement pour les consignes propres au domaine. Garder les règles communes à la racine.

## Périmètre et méthode

Inventaire des sources Rust du projet, recherche des références entre modules, lecture ciblée des points de couplage, des manifests, des guides et des scripts. Cargo metadata --offline --no-deps --format-version 1 identifie au niveau racine 64 déclarations de dépendances toutes catégories et cibles confondues, une bibliothèque, six binaires, cinq exemples, neuf suites d’intégration et un script de construction. Le sixième binaire est copy_benchmark. Le dossier vendor reste hors du découpage. La DLL possède son propre workspace et son verrou.

Les lignes ci-dessous comprennent commentaires, blancs et tests incorporés. La catégorie tests séparés regroupe les chemins contenant un dossier tests ou un fichier finissant par _tests.rs. Ces volumes indiquent où chercher, sans mesurer la complexité. Les imports groupés, alias, macros et cfg limitent le relevé textuel. Aucun graphe compilé par cible, chronométrage, test natif ou contrôle des DLL chargées n’a été réalisé. Cet audit ne certifie pas les garanties de sécurité.

| Zone de src | Fichiers | Lignes | Responsabilité et décision |
|---|---:|---:|---|
| ui | 453 | 126 187 | Vues GPUI, état, tâches, sessions, miniatures. Garder dans le binaire jusqu’au lot 9 |
| platform | 245 | 57 803 | Contrats et implémentations natives. Découpler les retours vers les commandes avant extraction |
| systems | 67 | 21 167 | Copie, publication, historique, volumes, archives, mises à jour. Séparer par opération |
| commands | 51 | 16 886 | Orchestration, codecs, recherche, renommage et entrées des workers. Distinguer métier et transport |
| utils | 39 | 8 237 | Protocoles, chemins, politique de décodage, matériel. Redistribuer par propriétaire |
| models | 11 | 4 014 | Valeurs, configuration, identité et effets. Ne pas déplacer en bloc |
| Racines, app_paths et bin | 8 | 783 | Assemblage, démarrage, arrêt, exécutables |
| Tests séparés selon la convention ci-dessus | 573 | 63 849 | Suivre le module testé |

## Dépendances qui déterminent l’ordre

1. **Modèles et effets.** Dans src/models/config.rs, la configuration importe Draft et SavedRecipe du renommage. Dans transaction.rs, les preuves utilisent FileIdentity, DirectoryAttributes et Change. Dans history.rs, l’historique appelle remove_verified_output_identity. Extraire uniquement les données sérialisées nécessaires. Garder l’obtention des preuves et le nettoyage dans les opérations, avec tests de durée de vie. Une crate core reprenant models importerait le moteur.
2. **Plateforme et opérations.** src/platform/mod.rs conserve HeldParents de systems/path_parents. Dans l’autre sens, systems/transfer_naming.rs utilise platform().file_identity. Linux utilise aussi quick_access_watcher, TrashSystemConfig et la constante FLAG du worker. Déplacer les constantes dans le contrat concerné, les paramètres de corbeille près du contrat natif et la surveillance générique chez son appelant si possible. Conserver les gardes avec leurs ressources jusqu’à la fin des effets. Éviter un deuxième singleton Platform. Les workers appellent aujourd’hui platform().initialize_preview_worker(), finish_process_shutdown et les fonctions pub(crate) finish_archive_worker_shutdown et finish_failed_worker_shutdown de platform/mod.rs. Les déplacer dans oxyde-worker-runtime, utilisé par les workers, par les modes auxiliaires d’oxyde et d’oxyde-ui et par les implémentations natives, sans seconde implémentation. path_security, pure, rejoint oxyde-core.
3. **Commandes et systèmes.** Le relevé trouve neuf fichiers de commands citant directement systems et sept dans le sens inverse, hors tests séparés. Exemple concret, batch_rename/execution.rs mobilise historique, parents retenus et espace virtuel des archives. Séparer calcul des noms, validation et application. L’appelant résout les sources virtuelles avant la mutation. Garder l’annulation et les preuves avec l’exécuteur.
4. **Archives.** archive_security.rs mélange validation lexicale et maintien des dossiers par Platform. archive_listing_protocol.rs importe FileEntry et CommandError. archive_io_protocol.rs contient aussi la recherche du binaire et une substitution pour les tests. Isoler d’abord la validation pure, les trames, limites et erreurs de transport. Les adaptateurs vers les modèles, la sélection du processus et les effets restent dans le parent. Conserver la validation du parent même si le worker utilise le même code.
5. **Aperçus.** src/bin/oxyde-image-worker.rs inclut par chemin ui/image_preview/svg.rs. Ce rendu dépend de GPUI, image et de la politique de décodage. preview_protocol.rs emprunte des limites à image_preview_decode. Déplacer les limites communes avant le décodeur. Garder le rendu SVG dans un adaptateur partagé distinct si deux consommateurs persistent. Préserver le chargement tardif des polices. Sur les deux OS, main.rs appelle ui/preview_worker.rs dans oxyde. Windows utilise aussi oxyde-image-worker pour les modes image, Office et audio, ainsi qu’une session d’icônes distincte. La recherche Office conserve sa réponse dédiée.
6. **Interface.** main.rs possède déjà mod ui, hors de lib.rs. Les références explicites vers platform apparaissent dans 106 fichiers UI et vers systems dans 24, hors tests séparés. Distinguer types, appels rapides et opérations coûteuses avant de déplacer du code. Garder les tâches, abonnements, identifiants GPUI, focus et ordre des overlays avec leurs vues. Aucune justification actuelle pour extraire components ou elements. Conserver les cinq catalogues et la traduction des erreurs au rendu.
7. **Autres domaines.** Garder recherche, doublons, mises à jour, accès rapide, configuration et intégration Shell dans la façade tant qu’ils utilisent les mêmes services. Pour la recherche, distinguer lecture bornée et extraction Office du parcours. Pour le renommage, isoler les recettes des métadonnées et de l’exécution. Le type Media reste dans oxyde-rename. read_media de batch_rename/media.rs passe chez l’appelant, qui utilise les lecteurs de oxyde-preview. La recherche indexe le contenu des archives par archive::index_archive_contents et dépend donc de oxyde-archive. Le contrat de stockage et les filtres de tests associés changent au lot 6. Le lot 9 termine le raccordement au démarrage et aux mises à jour.

## Sécurisation de la migration

Les cinq dispositifs suivants sont à mettre en place au lot 0. Ils ne sont pas encore exécutés. Aucun déplacement de code avant validation des références natives Windows et Linux et des tests négatifs des contrôles.

**Base Git.** La branche t3/reorganiser-en-crates part de main f7650f6c (v2.3.3) et n’y ajoute que ce plan. L’écart avec la révision auditée ac71f984 ne touche que la version et les notices. Les relevés chiffrés restent valables. Avant les mesures, vérifier git status et git rev-list --left-right --count HEAD...main. Si main a avancé, fusionner main dans la branche de migration et isoler les changements amont avant de reprendre. Consigner le SHA réellement testé.

Créer docs/migration/progress.md avec responsable, lot, SHA de départ et de fin, OS, commandes, preuves, écarts, décision et dernier état validé. Conserver les captures brutes par SHA et cible dans les artefacts internes et une copie durable hors de target/. Toute synchronisation ultérieure avec main exige une nouvelle comparaison isolant les changements amont. Garder la référence initiale.

### 1. Registre des risques

P et G désignent probabilité et gravité estimées. Le responsable du lot consigne chaque alerte avec son identifiant, la reproduction et la preuve de résolution. Suspendre les lots dépendants jusqu’à résolution. Aucune tolérance pour perte de données, confinement affaibli ou scénario perdu.

| Risque et lots | P / G | Prévention et signal d’arrêt |
|---|---|---|
| R1 · 4, 6, 7 | Faible / critique | Sur fixtures isolées, vérifier identité, liens, jonctions, collisions, Drop des gardes, annulation et récupération. Arrêt si un fichier étranger change ou si une preuve est perdue. |
| R2 · 3 à 7, 10 | Moyenne / critique | Comparer trames, imports natifs et lancement réel sous LPAC et bubblewrap/seccomp. Arrêt si permission supplémentaire, secret divulgué, message invalide accepté ou contrôle parent perdu. |
| R3 · tous | Élevée / critique | Diff automatique des scénarios par OS. Refuser toute suite absente, filtre vide inattendu ou nouvel ignoré inexpliqué. |
| R4 · 2 à 11 | Élevée / forte | Contrôler graphe et API. Refuser cycle, dépendance hors matrice, visibilité élargie sans justification ou duplication. |
| R5 · 6 à 11 | Élevée / forte | Vérifier DLL, ressources, chemins personnalisés, PDFium, paquets et notices sur les OS concernés. Bloquer si artefact manquant ou mauvais binaire lancé. |
| R6 · 5b, 6, 7, 9 | Moyenne / forte | Relire des copies de profils antérieurs. Vérifier historique, paramètres, focus, sessions et arrêt. Bloquer toute perte d’état. |
| R7 · tous | Moyenne / forte | Mesurer performances et mémoire selon le protocole ci-dessous. Isoler les régressions reproductibles. |
| R8 · tous | Élevée / forte | Un responsable des manifests et du verrou, commits autonomes, journal à jour. Suspendre si la base change ou si le retour arrière devient ambigu. |

### 2. Inventaire automatisé des tests

Créer scripts/migration/test_inventory.py avec modes capture et comparaison, appelé par les scripts natifs. Préparer PDFium, les exécutables et la DLL avant les vérifications.

1. Lire `cargo metadata --offline --locked --no-deps --format-version 1`. Parcourir tous les membres du workspace, même hors de `default-members`. Pour chaque cible à harnais, lancer `cargo test --offline --locked -p <package> <sélecteur> -- --list --format terse`, puis la même commande avec `--ignored` après `--`. Choisir `--lib`, `--bin <nom>`, `--test <nom>` ou `--example <nom>`. Distinguer les exemples seulement compilés par la suite native des tests effectivement exécutés. Traiter séparément doctests, DLL via son manifest, scripts et lanceurs personnalisés.
2. Produire tests.json par OS, architecture, toolchain, profil et fonctionnalités. Conserver SHA, package, genre et nom de cible, nom qualifié, statut ignoré et résultat réel de la suite native. Vérifier codes de sortie, correspondance découverte/exécution et passage isolé de preview_jobs. Versionner les cibles volontairement vides par OS, package et cible Cargo avec la raison liée à `cfg`. Refuser un filtre inattendu à zéro et toute disparition sur l’OS propriétaire. Tester les deux cas dans le comparateur.
3. Comparer les ensembles au lot 0 et au dernier lot validé. Versionner une correspondance bijective ancien → nouveau pour les déplacements. Signaler ajouts, suppressions, doublons, nouveaux ignorés et tests découverts non exécutés. Échouer sur anomalie non résolue, sortie illisible ou référence manquante. Les 2 789 annotations statiques ne constituent pas un seuil.
4. Tester sur deux inventaires identiques puis simuler disparition, nouvel ignoré, renommage déclaré, collision et substitution à effectif constant. Vérifier les codes de sortie. Réserver les passages complets aux validations transversales et jalons CI. En itération, contrôler uniquement les cibles touchées.

### 3. Protocole de performances

Comparer par OS le lot 0, le dernier état validé et le candidat sur la même machine. Consigner processeur, mémoire, stockage, alimentation, versions OS/Rust, profil, options, état des caches, empreinte du verrou et corpus. Figer les versions tierces. Utiliser des dossiers distincts et des profils jetables.

Appliquer le protocole complet au lot 0, à la sortie des lots 7 et 10 et au lot 12. Entre ces jalons, mesurer la compilation incrémentale et les scénarios touchés, par exemple lancement des workers au lot 6 ou rendu au lot 9. Consigner ce périmètre et étendre les mesures en cas d’écart. Cette cadence ne modifie ni les suites natives requises après un changement transversal ni les contrôles de confinement.

| Groupe | Scénarios | Indicateurs |
|---|---|---|
| Construction | Cible neuve avec dépendances téléchargées, puis même petite modification réversible dans UI, copie et protocole | Durée de check, build, compilation des tests, exécution et taille des binaires |
| Interface | Premier lancement et relance, dossier de 10 000 entrées, défilement et aperçu du même corpus | Temps avant interaction, latence des images, pic mémoire |
| Moteurs | Copie de 10 000 petits fichiers puis d’un fichier de 1 Gio, recherche, création et extraction sur corpus déterministe | Durée, débit, mémoire maximale et vérification des résultats |
| Workers | Lancement réel et première réponse valide sur archive, image et document Office selon OS | Latence, taille, mémoire du processus et imports natifs |

Faire trois constructions propres. Pour les scénarios réchauffés, une passe de chauffe et sept mesures alternées par version. Distinguer cache applicatif vide et cache disque OS. Conserver valeurs brutes, médiane et dispersion dans perf.json. Vérifier d’abord l’identité des résultats. Au lot 0, répéter sur le même SHA pour quantifier le bruit.

Seuils initiaux proposés, à calibrer avant le lot 1. Une dégradation de plus de 5 % en exécution, mémoire ou débit, ou de 10 % en construction ou taille, déclenche une seconde série. Si l’écart persiste au-delà du bruit de référence, suspendre le lot et isoler le commit. Si le bruit dépasse le seuil, stabiliser le banc avant décision.

### 4. Matrice des dépendances internes autorisées

Plafond des dépendances directes de production, préfixe oxyde- omis sauf pour oxyde. Les dépendances tierces sont contrôlées séparément.

| Package | Dépendances autorisées |
|---|---|
| oxyde | ui, core, config, platform-api, platform-windows ou platform-linux selon cible, worker-runtime, fs, archive, archive-codec et archive-protocol pour les modes Windows, preview, preview-protocol, search, rename |
| ui | core, config, platform-api, worker-runtime pour les aperçus Windows et Linux, fs, archive, archive-protocol, preview, preview-protocol, search, rename |
| core | aucune |
| config | core, rename, platform-api |
| platform-api | core, archive-protocol, preview-protocol |
| platform-windows | core, platform-api, worker-runtime, archive-protocol, preview-protocol |
| platform-linux | core, platform-api, worker-runtime, archive-protocol, preview-protocol |
| worker-runtime | core |
| fs | core, platform-api, rename |
| search | core, platform-api, archive, preview-protocol |
| rename | core |
| archive | core, platform-api, fs, archive-protocol |
| archive-codec | archive-protocol |
| archive-protocol | aucune |
| preview | core, platform-api, preview-protocol |
| preview-protocol | aucune |
| archive-io-worker | core, worker-runtime, archive-codec, archive-protocol |
| archive-list-worker | core, worker-runtime, archive-codec, archive-protocol |
| image-worker | core, worker-runtime, preview, preview-protocol |
| folder-launcher | platform-api, platform-windows sous Windows, core |
| integration-tests | aucune en production. En test, bibliothèques publiques nécessaires aux neuf suites |

Au lot 0, encoder cette matrice dans un fichier versionné et tester le contrôle sur un graphe fictif avec un cycle de production, une arête interdite et une dérogation expirée. Dès le lot 2, vérifier les arêtes déclarées et résolues par cible avec cargo metadata et cargo tree. Examiner séparément dépendances de build, de test et fonctionnalités. Refuser toute dépendance de production vers integration-tests, tout retour des extractions vers oxyde_lib et toute dépendance de worker-runtime vers une implémentation Platform. Motiver toute évolution de matrice avant modification du code.

**Contrôle de GPUI selon l’état de chaque exécutable**

| Étape | Contrôle obligatoire |
|---|---|
| Dès le lot 0, sur les deux OS | Relever les imports natifs des binaires livrés et vérifier le lancement confiné. Répéter après chaque changement concerné. Tant qu’un worker appartient au package racine, son graphe Cargo est partagé avec l’application qui utilise GPUI. |
| Dès chaque extraction de bibliothèque | Refuser GPUI direct ou transitif dans les protocoles, le codec d’archives et worker-runtime. Vérifier le graphe de production par cible avec `cargo tree --offline --locked -p <package> --target <triple> -e normal`. |
| Lot 10, worker par worker | Dès la création de chaque package de worker d’archives, lui appliquer aussi l’interdiction de GPUI et maintenir le contrôle des imports du binaire livré. Vérifier le worker image séparément avec ses fonctionnalités réelles, dont le rendu SVG sous Windows. |

Tester le passage d’un binaire racine à un package autonome sur un graphe fictif. Une dépendance indirecte à GPUI doit bloquer le premier worker d’archives extrait, même si le second appartient encore à la racine.

Dès le lot 2, identifier la façade de transition par son manifest racine, distinct du futur crates/oxyde. Pour chaque dépendance temporaire hors matrice, enregistrer source, destination, catégorie, cible, justification et dernier sous-lot autorisé. Refuser toute exception absente du registre ou encore active après son échéance. Aucune exception ne peut autoriser un cycle de production, un retour vers oxyde_lib ou un contournement des interdictions ci-dessus. Vider le registre à la sortie du lot 11.

### 5. Retour arrière par lot

Avant chaque lot, vérifier Git, préserver les travaux locaux et enregistrer le dernier SHA validé. Séparer déplacement mécanique et adaptation de comportement. Découper les lots 4 par lecteur puis écriture, 6 et 7 selon les sous-lots détaillés plus bas, 10 par exécutable. Chaque sous-lot possède son propre point de reprise.

En cas d’échec, arrêter les lots dépendants, conserver les preuves et reproduire sur le dernier SHA valide dans un worktree de contrôle si nécessaire. Pour des commits déjà intégrés, annuler les seuls commits concernés en ordre inverse avec git revert, dépendants d’abord. Éviter toute réinitialisation destructive. Restaurer ensemble sources, tests, manifests, verrou, scripts et ressources. Recompiler dans une cible propre avant de rejouer le contrôle défaillant et la validation précédente.

| Lot | Périmètre à restaurer et preuve de reprise |
|---|---|
| 0 | Conserver les captures invalides à part, corriger la collecte et reproduire deux fois sur le même SHA |
| 1 | Rétablir chemins et déclarations mod, comparer les noms qualifiés |
| 2 | Restaurer manifest, verrou, scripts de version, registre des exceptions et CI antérieurs, vérifier les cibles et la version Cargo |
| 3 | Rétablir trames, types de transport, adaptateurs et chemins des fixtures. Rejouer les trames de référence et vérifier la découverte des tests consommateurs |
| 4 | Restaurer le codec et ses conversions, reconstruire les deux workers et vérifier extraction, mutation et erreurs de mot de passe |
| 5a | Rétablir limites, types audio, messages Office et adaptateurs des deux côtés, rejouer les trames de référence |
| 6 | Restaurer ensemble contrat, chemins, filtres release, conditions de compilation par OS, sondes, runtime des workers et implémentations compatibles, retester mode portable, gardes, lancement natif et arrêt des workers |
| 5b | Revenir aux lecteurs précédents et au raccordement transitoire du lot 6, vérifier aperçu, Office et cache sur les deux OS |
| 7 | Rétablir ensemble contrats et implémentations, y compris préparation des renommages, secrets et indexation. Rejouer conflits de noms, recherche en archive, transferts mixtes, annulation, historique, récupération et chargement des profils |
| 8 | Rétablir les suites, les chemins des fixtures et les anciens lanceurs. Garder la découverte nécessaire à la recherche du lot 7d. Vérifier les neuf cibles et les deux benchmarks d’archives |
| 9 | Restaurer interface, démarrage, exemples, filtres CI et chemin de la clé de mise à jour, vérifier focus, arrêt et signature sur fixture |
| 10 | Restaurer le binaire et ses ressources dans le package précédent. Réappliquer les contrôles correspondant à ce package, reconstruire et vérifier les imports natifs et le confinement |
| 11 | Rétablir le package racine et les chemins antérieurs en gardant la version partagée du lot 2, valider la distribution sans publication |
| 12 | Refuser la livraison, isoler le premier lot fautif puis appliquer sa procédure et refaire la recette |

Répéter la procédure sur le pilote du lot 1 dans un espace jetable. Git ne restaure ni les données utilisateur ni les inscriptions système. Utiliser exclusivement des profils de test et consigner le nettoyage des modifications système temporaires.

## Agents IA et budget de raisonnement

**Un seul agent actif à la fois.** Utiliser GPT-6.3 Astra en medium par défaut. Le tableau des lots indique l’effort recommandé pour la tâche principale. Le budget réel dépend du contexte et des reprises. Au pilote, relever la consommation si elle est visible, la durée et les corrections nécessaires pour ajuster le découpage.

| Travail | Modèle | Effort |
|---|---|---|
| Documentation et inventaire simple | GPT-6.2 Sol | low |
| Déplacement mécanique sans changement de comportement | GPT-6.2 Sol | medium |
| Développement courant et tests ciblés | GPT-6.3 Astra | medium |
| Architecture, sécurité, revue sensible et recette finale | GPT-6.3 Astra | high |

### Ajuster l’effort au risque

- Passer à **high** pour les décisions touchant au confinement, aux protocoles IPC, à la durée de vie des gardes, à la publication de fichiers ou à la récupération, même dans un lot medium.
- En cas de blocage, isoler le scénario, reproduire l’échec et réduire le changement. Réserver **xhigh** à une question précise qui résiste encore en high. Revenir au niveau du lot dès sa résolution.
- Les contrôles natifs, critères d’arrêt et procédures de reprise restent identiques. Une preuve absente reste à obtenir, quel que soit l’effort utilisé.

### Travail séquentiel et passage de relais

1. **Ouverture** — une conversation par sous-lot cohérent. Relire les consignes applicables, le dernier état de docs/migration/progress.md et les sections pertinentes du plan. Vérifier branche, SHA et changements locaux. Limiter l’analyse au périmètre touché et à ses consommateurs.
2. **Exécution** — préparer un changement atomique. Automatiser les comparaisons répétitives et consulter les écarts en priorité. Conserver les sorties brutes pour investigation. Réserver les audits globaux aux jalons prévus ou à une anomalie transversale.
3. **Revue** — après l’implémentation, effectuer la revue indépendante en lecture seule dans une conversation distincte, sans agent en parallèle. Examiner chaque lot et chaque sous-lot des lots 4, 6, 7 et 10. Fournir l’objectif, les invariants, le diff depuis le dernier SHA validé, les nouveaux fichiers et les preuves ciblées. Faire revoir les corrections critiques. Au lot 12, effectuer la revue globale en high.
4. **Transmission** — consigner modèle et effort réellement utilisés, SHA examiné, décisions, commandes et résultats par OS, limites, avis de revue, point de reprise et prochaine action. Marquer toute revue manquante comme en attente. Suspendre les lots dépendants en présence d’une alerte ouverte.

## Migration proposée par lots

Chaque lot est révisable séparément. Un déplacement mécanique et une modification de comportement ne doivent pas partager un commit. Avant chaque extraction, vérifier les usages de pub(crate), super, include_str!, include_bytes!, file!, env! et #[path]. Réexporter temporairement par le chemin historique si nécessaire. Éviter les dépendances des nouveaux packages vers oxyde_lib, y compris via les utilitaires de test.

| Lot | Effort | Prérequis | Travail et condition de sortie |
|---|---|---|---|
| 0 — Référence | `high` | Aucun | Préparer les cinq contrôles, archiver les références natives Windows et Linux et vérifier les cas négatifs. Valider le journal et les points de reprise avant le pilote. |
| 1 — Tests pilotes | `medium` | 0 | Déplacer le bloc interne de windows_preview_cache.rs vers windows_preview_cache/tests/cache.rs en conservant mod tests. Renommer physiquement file_copy/tests/tests.rs en scenarios.rs en conservant son module. Comparer les noms qualifiés et exécuter les filtres. |
| 2 — Workspace | `medium` | 0 | Ajouter [workspace] avec resolver = "2", membres explicites, default-members = ["."] et exclusions de la DLL et des packages vendored. Conserver [package], default-run, profils, patch GPUI et build.rs à la racine. Centraliser la version et adapter ses consommateurs dès ce lot. Activer le registre des exceptions et la vérification de tous les membres en CI avant le premier membre. Vérifier workspace_members et les versions avec Cargo. |
| 3 — Contrat archives | `high` | 1, 2 | Préparer les fixtures partagées avant le premier déplacement. Dans utils/archive_security.rs séparer les fonctions de validation des objets ExtractionRoot et ExtractionDestination. Créer crates/oxyde-archive-protocol, publish = false. Déplacer validation, limites, identifiants, types de transport et trames par petits commits. Séparer les conversions FileEntry et CommandError, la résolution des exécutables et les aides de test. Comparer des trames de référence avant/après, y compris erreurs et entrées tronquées. |
| 4 — Codecs archives | `high` | 3 | Déplacer les parties indépendantes de commands/archive_io_codec et des lecteurs dans oxyde-archive-codec. Déplacer les conversions propres aux formats. Fournir les flux déjà ouverts. Conserver lancement, confinement, vérification, publication, annulation et récupération côté hôte. Vérifier les deux workers et les mutations sur les deux OS, y compris les archives protégées. |
| 5a — Protocole des aperçus | `high` | 2 | Extraire vers oxyde-preview-protocol les politiques et limites partagées, les types audio sérialisés et leur validation, les constantes de modes et les réponses Office, dont la recherche. Garder les lecteurs hors du protocole. Comparer les trames valides, tronquées et en erreur, y compris les anciennes réponses audio. |
| 6 — Contrats et plateforme | `high` | 3, 5a | Suivre les sous-lots 6a à 6d ci-dessous. Extraire oxyde-core, oxyde-platform-api, oxyde-worker-runtime et les deux implémentations natives. Compiler tout le workspace sur chaque OS. Vérifier les chemins, les sondes, les gardes et les processus sur chaque OS sans dépendance de la plateforme vers la façade ou les lecteurs portables. |
| 5b — Décodage des aperçus | `medium` | 6 | Remplacer les lecteurs transitoires par oxyde-preview. Déplacer le décodage, les lecteurs de métadonnées et le traitement ICO. Remplacer le #[path] SVG par un adaptateur commun sans oxyde_lib. Vérifier cache, budgets et modes réels sur les deux OS. |
| 7 — Moteurs et configuration | `high` | 4, 5b, 6 | Suivre les sous-lots 7a à 7d. Valider la séparation de FileOperationManager avant de déplacer oxyde-fs. Vérifier préférences, ordonnanceur, historique, collisions, mutations, recherche en archive et recherche Office. |
| 8 — Intégrations | `medium` | 7 | Étendre la découverte des exécutables du lot 7d aux neuf suites et aux benchmarks d’archives. Déplacer les suites, support et README dans oxyde-integration-tests et actualiser les inclusions des fixtures. Remplacer les imports oxyde_lib par les API propriétaires. Vérifier la découverte et les exécutions natives avant de déplacer le premier binaire. |
| 9 — Interface et outils | `high` | 8 | Extraire oxyde-ui, injecter les services de démarrage, d’arrêt et de mise à jour. Adapter le contrôle de signature et le filtre preview_jobs. Déplacer les exemples métier auprès de leurs moteurs. Garder copy_benchmark et generate_application_icons dans oxyde. Adapter distribution-icon.ps1. Vérifier les cinq exemples, le benchmark, les parcours visuels et l’arrêt. |
| 10 — Exécutables | `high` | 9 | Créer les deux packages workers d’archives, puis oxyde-image-worker et oxyde-folder-launcher, un à la fois. Déplacer leurs ressources et adapter les listes de livraison Windows/Linux. Scinder build.rs : chaque package exécutable compile sa propre ressource Windows, oxyde.rc ou worker.rc, et un seul build.rs, celui d’oxyde, copie PDFium près des exécutables. Après chaque déplacement, vérifier le graphe du nouveau package, les deux compilations natives, le lancement réel, le confinement, PDFium et les imports natifs. |
| 11 — Racine virtuelle | `medium` | 10 | Déplacer le package applicatif restant et son build.rs dans crates/oxyde. Retirer oxyde_lib après contrôle de tous ses consommateurs. Conserver la version partagée. Finaliser chemins, profils, scripts et documentation. Vérifier les 21 membres attendus et l’absence de cible à la racine. |
| 12 — Recette | `high` | 11 | Comparer au lot 0 la découverte, les résultats, les temps de build, les importations natives et les artefacts livrés. Tester la DLL séparément, les paquets Linux, les ressources Windows et les scénarios visuels. Documenter chaque écart avant clôture. |

L’ordre recommandé est 0 → 1 → 2 → 3 → 4 → 5a → 6 → 5b → 7 → 8 → 9 → 10 → 11 → 12. Le lot 5a peut aussi suivre directement le lot 2. Pour annuler une extraction, rétablir ensemble le module, ses tests, les scripts, le manifest et le verrou du lot. Ne pas maintenir deux implémentations en parallèle.

### Lots 3 et 4 — isoler le protocole et les codecs d’archives

**Fixtures avant le premier déplacement du lot 3.** Une dépendance n’est pas compilée avec le `cfg(test)` de son consommateur. Recenser les aides privées utilisées par plusieurs futurs packages, dont `test_iso_image`, `windows_reparse_tests` et les auxiliaires du simulateur de flux de archive_io_codec.rs. Pour chaque aide, identifier ses consommateurs et distinguer les données de test des fonctions de production à tester.

- Réutiliser tests/support/iso.rs après comparaison des images produites. Inclure la source commune dans les modules de tests concernés par `#[path]`, sous `#[cfg(test)]`. Garder les noms des scénarios, leur parent Rust et les éventuels adaptateurs privés locaux.
- Pour les jonctions, isoler les utilitaires Windows dans tests/support avec `#[cfg(all(test, target_os = "windows"))]` côté consommateur. Fournir depuis le test le service natif ou le chemin de PowerShell requis par l’aide. Garder les dépendances Windows en développement sous condition de cible.
- Ne pas exporter de fonction privée pour les besoins d’un autre package. Si un scénario exige des détails internes de deux modules, conserver les assertions privées chez leur propriétaire et tester leur interaction via le contrat public. Compiler et exécuter les filtres de chaque consommateur séparément dès son extraction, puis après le transfert de tests/support au lot 8.

**Répartition des responsabilités**

| Élément actuel | Destination et transition |
|---|---|
| `Format::Stream(Codec)` et `Operation::{Decode, Encode}` | Au lot 3, oxyde-archive-protocol définit les identifiants sérialisés, les champs optionnels, les limites et la validation. Garder la compatibilité des messages existants. |
| `ArchiveSecret` | Le protocole porte la valeur de transport bornée, sa sérialisation et les trames de liste. Conserver la limite de 1 024 octets UTF-8, le masquage de Debug et l’effacement à la libération. Le processus auxiliaire reçoit uniquement le secret de sa requête. |
| `Codec::decoder`, `Codec::encoder` et adaptations ZIP, 7z et RAR | Au lot 3, détacher ces opérations des types déplacés sous forme de fonctions ou de traits locaux. Au lot 4, oxyde-archive-codec prend les flux ouverts, adapte les valeurs aux bibliothèques et convertit leurs erreurs vers les erreurs du protocole. Le parent traduit ensuite vers CommandError. |
| Mots de passe mémorisés | Le parent conserve le stockage en mémoire dans la façade, puis dans oxyde-archive au lot 7d. Il associe chemin affiché et chemin résolu hors du fil UI. Dès le lot 6, fournir au transport natif la valeur nécessaire à la requête sans lui faire consulter le stockage. |

Comparer en mémoire les trames avec et sans secret factice. Pour les trames sensibles, ne conserver que les résultats des contrôles. Vérifier les erreurs distinctes de mot de passe manquant ou incorrect, les limites et les trames tronquées. Tester lecture et extraction ZIP, 7z et RAR, création et reconstruction protégées ZIP et 7z. Exclure les secrets des arguments, journaux, profils et artefacts de mesure. Conserver le contrôle du parent et le confinement en cas d’échec.

**Point de décision après le lot 3.** Tester oxyde-archive-protocol seul sur chaque OS. Contrôler ses dépendances normales et de développement. Il ne doit nécessiter ni GPUI, ni implémentation native, ni moteur de fichiers, ni oxyde, ni bibliothèque de compression. En cas d’échec, corriger la séparation interne avant de poursuivre.

### Lots 5a, 6 et 5b — préparer les consommateurs avant les lecteurs

**6a — Contrats et chemins.** Après les deux protocoles, extraire oxyde-core puis oxyde-platform-api. Le tableau fixe le propriétaire de chaque responsabilité avant de déplacer les implémentations.

| Domaine | Contrat ou données | Exécution |
|---|---|---|
| Stockage | oxyde-platform-api expose les répertoires résolus, le temporaire système et le mode portable | oxyde initialise une seule fois les chemins avec les services natifs. Les consommateurs, dont oxyde-config et le journal de récupération, reçoivent ce contexte. |
| Parents et preuves | oxyde-platform-api porte les gardes, les identités natives et les contrats de vérification. Les données sérialisables indépendantes vont dans oxyde-core | Les implémentations natives gardent les ressources vivantes. oxyde-fs décide de la publication, de l’annulation et du nettoyage. |
| Volumes | oxyde-platform-api possède les types communs de volume, requête, progression et erreur, ainsi que les règles de validation partagées | oxyde-platform-windows porte le verrouillage, les accès disque et l’écriture FAT32. Conserver les tests hors Windows des calculs purs. |
| Copie | oxyde-platform-api définit les événements de progression et de vidage des tampons | Le code natif les émet. Le moteur collecte étapes et chronométrages sans rappel direct vers systems/copy_stages ou copy_diagnostics. |
| Corbeille et surveillance | oxyde-platform-api possède TrashSystemConfig et les contrats d’énumération et de notification | Confier à l’appelant métier le repli de stream_trash_entries qui appelle actuellement commands/ops. Garder les opérations natives par OS et la surveillance générique chez l’appelant. |
| Aperçus | oxyde-preview-protocol possède les échanges du lot 5a. Les interfaces natives ne dépendent d’aucun lecteur | Séparer dans linux_preview.rs le lancement parent des lectures Office et audio du processus auxiliaire. Déléguer aussi le traitement ICO de thumbnails.rs au lecteur. |

Garder la sélection de l’implémentation dans la façade, puis dans oxyde. Fournir une seule instance de Platform par processus aux consommateurs qui en ont besoin. Conserver l’aiguillage des modes auxiliaires avant la préparation du profil normal. Pour ce profil, résoudre les chemins depuis l’exécutable et préparer le mode portable avant le runtime et les threads. Tester répertoire lié, temporaire système, profil non inscriptible et absence de repli silencieux. Basculer le filtre release de _distribution.yml dès le déplacement de chaque groupe de tests app_paths. Exiger un effectif positif par filtre attendu.

**6b — Processus auxiliaires.** Extraire oxyde-worker-runtime par cible. Inscrire dans AGENTS.md l’exception à la règle Platform pour les appels système d’initialisation confinée et d’arrêt de ces processus. Garder le contrôle de démarrage avant toute ouverture de document et les codes de sortie existants. Les workers autonomes ne doivent initialiser ni profil utilisateur ni implémentation complète de Platform.

**6c — Adaptateurs avant extraction native.** Raccorder les lecteurs existants depuis la façade au point de traitement des requêtes confinées. Les implémentations natives gardent transport, lancement et services propres à l’OS. Vérifier que les lecteurs portables ne sont plus importés par les futurs packages natifs. Préserver les parcours de src/ui/preview_worker.rs sur les deux OS, notamment PDF, vidéo et médias sous Windows. Tester séparément les modes d’oxyde-image-worker et les sessions d’icônes.

**6d — Une implémentation à la fois.** Extraire oxyde-platform-windows puis oxyde-platform-linux. Adapter immédiatement les chemins des sondes et des fixtures de packaging. Tester la durée de vie des gardes, la copie, la corbeille et la surveillance sur chaque OS. Le lot 5b remplace ensuite les lecteurs raccordés en 6c sans déplacer leur exécution hors du processus confiné.

**Compilation des membres sur les deux OS, lots 6 et 10.** `--workspace` sélectionne aussi la bibliothèque de l’autre OS. Placer `#![cfg(target_os = "windows")]` ou `#![cfg(target_os = "linux")]` à la racine de chaque bibliothèque native. Conditionner aussi les dépendances normales, de développement et de build, les cibles de tests autonomes et les ressources natives. Dans build.rs, déterminer la cible avec `CARGO_CFG_TARGET_OS`. Conserver un `main` valide pour les binaires inactifs sous Linux, notamment le lanceur et le worker image.

À chaque extraction, vérifier `cargo check --offline --locked --workspace --all-targets` dans les validations natives Windows et Linux. Contrôler dans tests.json que la bibliothèque de l’autre OS ne découvre aucun test et que la bibliothèque native exécute les scénarios attendus. Vérifier aussi les cibles binaires inactives déclarées dans l’inventaire.

**Tests et outils dès le lot 6.** Les tests des consommateurs de Platform injectent une implémentation de test ou, si nécessaire, l’implémentation native de la cible via une dépendance de développement. Les suites publiques et les exemples qui utilisent le système initialisent explicitement les mêmes services sur un profil jetable. Les scénarios qui nécessitent les vraies archives et le moteur ensemble se testent chez le consommateur du contrat avec les API publiques. Conserver les tests privés du moteur près de leur module en injectant les opérations requises. Garder copy_benchmark dans oxyde pour assembler ces services sans imposer une dépendance native de production à oxyde-fs. Vérifier chaque entrée seule dans un processus neuf, sans dépendre de l’ordre des tests.

### Lot 7 — séparer les opérations mixtes en gardant 21 packages

1. **7a — Renommage et configuration.** Extraire oxyde-rename puis oxyde-config. Garder dans oxyde-rename le calcul des noms et des conflits à partir de données fournies. Utiliser le principe de `order_by` dans conflicts.rs en injectant la fonction de normalisation des noms. Laisser `FileNameRules`, la capture des sources, la lecture des dossiers, `prepare` et les preuves dans la façade jusqu’au lot 7c. Scinder en conséquence l’évaluation de batch.rs. L’appelant lit les métadonnées via oxyde-preview. Placer la découpe pure des suffixes TAR composés, également utilisée par oxyde-fs, dans oxyde-core. Vérifier qu’oxyde-rename ne dépend directement que d’oxyde-core parmi les membres du workspace. Tester recettes, collisions de casse, cycles, suffixes et persistance des profils.
2. **7b — Séparation interne avant extraction.** FileOperationManager et son ordonnanceur restent ensemble dans le futur oxyde-fs. Définir côté moteur un contrat limité aux opérations d’archives. L’appelant fournit son implémentation, d’abord dans la façade puis dans oxyde-archive. Déplacer derrière ce contrat la détection des sources et destinations virtuelles, les conflits associés, les transferts, la compression, l’extraction et la récupération propre aux archives. Remplacer les références directes à OwnedTree par des gardes opaques conservées jusqu’à la fin des effets. Remplacer aussi le champ concret `FileOperation::archive_password` par un contexte opaque fourni par l’implémentation du contrat. Préserver le secret lors des reconstructions sous chemin temporaire et des reprises autorisées, sans exposer `ArchiveSecret` à oxyde-fs. Transmettre progression, annulation et effets partiels au gestionnaire, qui reste responsable de l’historique.
3. **7c — Moteur de fichiers.** Extraire oxyde-fs avec la préparation native et l’exécuteur de renommage, les primitives de publication et la récupération générique. Vérifier que l’ordre proposé et les noms affichés sont respectés, que les identités sont revérifiées avant mutation et que les sources virtuelles restent refusées pour le renommage direct. Tester son fonctionnement seul avec un substitut du contrat, puis avec l’implémentation réelle encore assemblée dans la façade.
4. **7d — Archives et recherche.** Extraire oxyde-archive avec l’implémentation du contrat et le stockage des mots de passe, puis oxyde-search. Assembler le gestionnaire dans oxyde et le fournir aux vues, puis à oxyde-ui au lot 9. Vérifier le sens unique oxyde-archive → oxyde-fs. Préparer la découverte du worker de liste avant de déplacer les tests de recherche. Tester l’indexation des archives et la recherche Office.

**Condition de passage de 7b à 7c.** Examiner notamment `file_ops/{execution,copy,extract,compress,scheduler}.rs` et l’état de FileOperation. Vérifier l’absence de dépendance directe du moteur vers oxyde-archive, oxyde-archive-protocol et les codecs. Tester les deux sens de transfert, les collisions, la pause, l’annulation après publication partielle, la reprise et la libération des gardes. Vérifier UndoAndRedo pour une opération ordinaire, UndoOnly pour une copie depuis une archive vers un dossier et Barrier pour les autres transferts impliquant une archive. En cas d’échec, corriger la séparation interne avant extraction, sans ajouter de package.

**Condition de sortie de 7d.** Dans commands/archive.rs, `index_archive_contents` utilise le parseur local sous `cfg(test)`. Une fois oxyde-archive compilé comme dépendance d’oxyde-search, l’appel suit le chemin de production. Exposer une API d’indexation avec contrôle d’annulation et injecter l’indexeur dans les tests de recherche. Garder les tests des lecteurs locaux chez leur propriétaire. Pour les scénarios portant sur de vrais formats, fournir au lanceur de test les chemins absolus du worker de liste et, pour les volumes RAR, du worker d’E/S. Propager ces chemins aux tâches de fond. Vérifier les résultats, archives illisibles, avertissements, filtres et annulations sur les deux OS. Faire échouer le contrôle si le worker manque, sans repli sur le parseur local.

### Bascule des exécutables, des ressources et du workspace

1. **Lot 2 — version unique.** Définir `version` dans `[workspace.package]` à la valeur actuelle et utiliser `version.workspace = true` dans le package racine puis chaque membre. Adapter ensemble bump-version.ps1, detect-release-commit.ps1, ses tests et build-linux-packages.sh. Lire la version dans la section TOML concernée, même si une autre clé `version` la précède. Tester sur des fixtures l’ancien format, la transition à version constante et un changement de version. Vérifier par Cargo la version de tous les membres, notamment pour les ressources Windows, le contrôle des mises à jour, les agents HTTP et la fenêtre À propos. Ne pas modifier le verrou de la DLL.
2. **Lots 6 et 8 — sondes.** Dès le déplacement de windows_process_launch.rs, corriger son `#[path]` vers native_probe.rs et la résolution de sandbox_probe.rs compilé par cette sonde. Utiliser une base explicite commune aux consommateurs. Adapter aussi les chemins des tests linux_signature et linux_update vers packaging/linux. Au lot 8, déplacer tests/support et actualiser toutes les inclusions des fixtures des lots 3 à 7 et les deux consommateurs de la sonde dans le même commit. Exécuter les tests natifs et les suites publiques depuis un répertoire courant différent.
3. **Lots 7d et 8 — exécutables et benchmarks.** Dès le lot 7d, les scripts construisent les workers requis pour la recherche et collectent les chemins `executable` des messages Cargo `compiler-artifact` au format JSON pour le profil, la cible et le `target-dir` demandés. Au lot 8, étendre cette collecte à tous les exécutables nécessaires, y compris oxyde sur les deux OS. Transmettre les chemins absolus via des variables `OXYDE_TEST_*` documentées, lues uniquement par les lanceurs de tests et d’exemples. Contrôler le nom et l’existence de chaque fichier, comparer aux `CARGO_BIN_EXE_*` avant le déplacement et conserver les substitutions de sondes propres à chaque scénario. Remplacer la recherche ascendante de platform/built_binary.rs pour les tests natifs concernés.

   Dès le lot 8, alimenter aussi archive_compression_benchmark et archive_extraction_benchmark avec le chemin du worker d’E/S issu de cette collecte. Supprimer le chemin fixe `target/debug/oxyde-archive-io-worker.exe` des deux exemples. Tester sous Windows en debug et en release avec un `target-dir` personnalisé, puis sans chemin fourni. Vérifier le binaire effectivement utilisé et l’échec explicite si le chemin manque. Rejouer après déplacement des exemples au lot 9 et du worker au lot 10.
4. **Lot 9 — mises à jour.** Laisser la coordination dans oxyde. Définir dans oxyde-ui le contrat de vérification, de téléchargement, de lancement et de nettoyage. L’implémenter dans oxyde et l’injecter au démarrage. Au déplacement de src/systems/updates.rs, adapter dans le même commit scripts/check-updater-signature.sh à la source unique de PUBLIC_KEY. Rejouer localement l’étape de release.yml sur un artefact signé de référence et sa signature, puis vérifier le rejet d’une copie altérée. Ne rien publier. Refaire le contrôle si le chemin change au lot 11.
5. **Lots 9 et 10 — ressources.** Adapter les chemins relatifs aux manifests, y compris assets/, vendor/pdfium, les ressources, les exemples et les tests de syntaxe. Coordonner la copie de PDFium près des exécutables pour éviter les écritures concurrentes. Conserver les ressources propres à chaque exécutable. Vérifier un build propre et un build incrémental.
6. **Lot 11** — supprimer [package] et [lib] à la racine. Définir [workspace] avec resolver = "2", membres explicites et default-members = ["crates/oxyde"]. Conserver la version du lot 2, centraliser édition et licence dans [workspace.package] et les versions communes dans [workspace.dependencies]. Garder les fonctionnalités spécifiques et dépendances natives dans les membres concernés. Maintenir à la racine Cargo.lock, profils, correctifs GPUI et exception zlib-rs. Vérifier les lints hérités et publish = false.
7. **Commandes finales** — depuis la racine, cargo run --offline lance oxyde. Dès la première séparation de binaire, fermer Oxyde puis utiliser cargo build --offline --workspace --bins pour reconstruire tous les exécutables. Un simple cargo build --bins ne sélectionne plus tous les workers. Mettre à jour AGENTS.md et le guide de développement au même moment. Pour la distribution, sélectionner explicitement les packages avec `-p` et les binaires livrés avec `--bin` sur chaque OS. Exclure copy_benchmark.
8. **Validation finale** — cargo metadata --offline --locked --no-deps --format-version 1 doit retrouver exactement les 21 membres attendus, les six cibles binaires, les cinq exemples et les neuf suites d’oxyde-integration-tests sans inclure la DLL ni vendor. Les scripts natifs préparent les chemins des workers avant les tests du workspace. Une invocation isolée de cargo test --workspace sans cette préparation ne suffit pas pour la recette.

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

- **Unité et comportement interne** — au plus près du module, dans son sous-dossier tests/. Nommer le fichier d’après le comportement. Garder le parent Rust, les imports privés, les attributs de cible et les fixtures. Quand le module change de package, ses tests le suivent dans le même commit.
- **Contrat public autonome** — dans crates/<package>/tests/ si le scénario vérifie réellement la frontière publique sans l’application. Les tests de fonctions privées restent locaux. Les tests binaires de compatibilité interprocessus rejoignent oxyde-integration-tests.
- **Application et processus** — garder les neuf cibles de tests/ et leurs noms. Un fichier racine est un binaire Cargo. Ne pas multiplier les binaires pour classer les scénarios. Utiliser des sous-modules dans un dossier de la suite et garder tests/support/ pour les ressources partagées. Les modules de fixtures inclus par les tests unitaires ne créent ni cible supplémentaire ni dépendance Cargo vers oxyde-integration-tests. Les programmes auxiliaires compilés séparément gardent leurs chemins jusqu’à mise à jour des références.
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
| search_content_memory | Les deux | Mémoire de recherche. Garder un binaire isolé pour les compteurs d’allocation |
| transfer_destination_collisions | Windows | Planification et collisions de destination |

Avant le lot 8, les suites utilisent notamment CARGO_BIN_EXE_oxyde-archive-io-worker, CARGO_BIN_EXE_oxyde-image-worker et CARGO_BIN_EXE_oxyde. Déplacer les cibles binaires hors du package de ces tests oblige à revoir leur localisation. Appliquer les deux bascules de sondes des lots 6 et 8, y compris les références à CARGO_MANIFEST_DIR. Éviter la recherche implicite dans PATH ou un ancien target/debug.

### Ordre de rangement

1. Compléter tests/README.md avec les filtres locaux, les deux plateformes et les prérequis. Le guide de développement reste l’autorité pour les tests unitaires. Ne pas maintenir une seconde liste manuelle des milliers de fonctions.
2. Appliquer le pilote du lot 1. Les 20 annotations de windows_preview_cache.rs offrent un cas isolé. Comparer les noms avant/après, sous Windows. Sur Linux un filtre vide ne vaut pas validation.
3. Revoir les 27 annotations de file_copy/tests/tests.rs par thèmes de publication, identité, reprise et jonctions. Pour history_file_undo/tests/tests.rs, 37 annotations, distinguer preuves, dossiers, corbeille et reprise après erreur. Si une séparation physique modifie le parent Rust ou impose de publier des helpers, garder un fichier thématique unique et des sections internes. Éviter les déplacements de masse.
4. Au lot 3, distinguer tests de noms dans archive_security/tests/names.rs et scénarios natifs de rétention des dossiers aujourd’hui dans le module. Préparer les fixtures ISO et de jonctions selon les lots 3 et 4. Conserver les sondes externes et la suite lente ensemble jusqu’au transfert du lot 8. Avant de déplacer les helpers doc(hidden), vérifier leur usage par les tests d’intégration qui lient la bibliothèque sans cfg(test).
5. Ranger les autres exceptions au fil des changements de domaine. Le critère de succès est qu’un contributeur sache où tester une modification et que chaque scénario reste découvert. Le nombre de fichiers ne constitue pas un objectif.

### Contrôles de migration et de livraison

- **Inventaire initial, intermédiaire et final** — utiliser exclusivement la collecte par cible de la section « Inventaire automatisé des tests » après construction des exécutables. Conserver stdout et stderr par invocation. Comparer les résultats exécutés, les ignorés et les échecs par OS au lot 0 et au dernier état validé. Réserver les commandes globales des scripts natifs à l’exécution des suites complètes.
- **Itération locale** — avant le lot 2, cargo check --offline puis cargo test --offline --lib windows_preview_cache ou cargo test --offline --lib file_copy selon le lot. Pour l’interface, cargo test --offline --bin oxyde preview_jobs. Dès le lot 2, cibler les packages concernés, y compris les consommateurs. Après extraction, utiliser cargo check --offline -p <package> puis le filtre du package propriétaire, par exemple cargo test --offline -p oxyde-ui --lib preview_jobs ou cargo test --offline -p oxyde-archive-protocol --lib avec le filtre concerné. Vérifier un nombre de tests strictement positif. Compiler les exécutables avant les intégrations concernées. Exécuter cargo fmt --all et cargo fmt --all --check avant commit.
- **Windows** — dès le lot 2, dans scripts/test-windows.ps1 ajouter --workspace aux phases check, build --bins et test du projet principal. Garder la construction explicite de tous les binaires requis, le TEMP privé, les tests en série, le build et les tests séparés de la DLL. Fournir les chemins des workers dès le lot 7d pour la recherche et au lot 8 pour les autres consommateurs. Lancer la suite complète après changement transversal et avant push. Au lot 6, cibler les propriétaires des tests app_paths en release dans _distribution.yml et vérifier les effectifs.
- **Linux** — dès le lot 2, étendre scripts/check-linux.sh, la vérification principale de scripts/check-windows.sh et les étapes de construction des binaires et de tests de linux.yml à tous les membres. Conserver la deuxième passe isolée de preview_jobs et vérifier qu’aucun nouveau package ne perd des tests via le filtre --skip. Passer les chemins dès le lot 7d pour la recherche, généraliser au lot 8 et cibler oxyde-ui --lib pour preview_jobs au lot 9. Contrôler les paquets DEB et RPM.
- **Distribution** — garder les noms des exécutables et les ressources Windows de build.rs. Dès le lot 2, vérifier les scripts de version et les filtres de chemins de la CI pour `crates/**` et ses manifests. tests.yml, linux.yml et distribution.yml ne suivent aujourd’hui que le Cargo.toml racine. Contrôler aussi security.yml et les workflows réutilisables appelés, dont _tests.yml. Inclure les nouveaux manifests dans l’invalidation des notices de licences. Vérifier les dépendances résolues dans les scripts de notices Linux et Windows, les caches et le verrou racine. Inclure le contrôle de signature du lot 9 dans la recette finale. Garder les réglages zlib-rs et les correctifs GPUI.
- **Mesures** — appliquer la cadence du protocole de performances et conserver les résultats par SHA et cible.

### Références du dépôt

Au lot 8, actualiser les liens vers tests/README.md dans ce rapport et les guides.

[Développement](../guides/development.md) · [Suites publiques](../../tests/README.md) · [Archives](archives.md) · [Limites de sécurité](../security/status.md) · [Aperçus](previews.md) · [Interface](interface.md) · [Intégration système](system-integration.md) · [Arrêt](../diagnostics/shutdown.md)
