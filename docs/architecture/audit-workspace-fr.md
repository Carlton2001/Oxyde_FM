# Oxyde — audit architectural et migration Cargo

Relevés sur ac71f984, vérifiés sur f7650f6c (v2.3.3) · 19 décembre 2026 · Proposition sans modification du code

## Architecture cible

Le Cargo.toml racine devient un **workspace virtuel**. Le package racine et oxyde_lib servent uniquement à la transition. Les 21 packages du projet principal auront chacun leur Cargo.toml et leur src/ dans crates/. À terme, aucun src/, tests/, examples/ ni build.rs applicatif ne subsiste à la racine.

Hypothèses retenues

- Garder les noms des exécutables, leur disposition relative, les formats persistés, les messages IPC et les comportements propres à chaque OS.
- Conserver shell/oxyde-file-dialog comme crate indépendante avec son propre workspace et son verrou. Exclure les sources vendored.
- Documenter les changements de commandes avant chaque bascule. Mesurer les gains éventuels de compilation et de mémoire. Conserver le confinement des workers.

### Carte des 21 packages

| Packages sous crates/ | Responsabilité |
|---|---|
| oxyde | Assemblage natif, démarrage, modes auxiliaires (sous Windows sessions d’icônes, archives et formatage, sous Linux aperçus via oxyde-ui), arrêt et coordination des mises à jour |
| oxyde-ui | GPUI, vues, état des interactions, tâches, thème et cinq catalogues |
| oxyde-core | Types fondamentaux indépendants, erreurs et validation lexicale des chemins, sans accès système |
| oxyde-config | Persistance, migrations, chemins de configuration et recettes sauvegardées |
| oxyde-platform-api | Trait Platform, capacités, paramètres natifs et contrats des gardes |
| oxyde-platform-windows, oxyde-platform-linux | Implémentations par cible, appels système, intégration Shell et lancement confiné |
| oxyde-worker-runtime | Côté processus auxiliaire, par cible : initialisation confinée et arrêt. Sans GPUI, moteur ni implémentation Platform |
| oxyde-fs | Copie, déplacement, suppression, collisions, publication, récupération et historique |
| oxyde-search | Recherche, parcours, doublons et orchestration de la lecture Office |
| oxyde-rename | Recettes, règles, plan de renommage et type Media. L’exécuteur des mutations vit dans oxyde-fs, la lecture des métadonnées chez l’appelant |
| oxyde-archive | Orchestration parent, espace virtuel, validation, mutations et récupération |
| oxyde-archive-codec | Lecture et écriture des formats sur les flux fournis |
| oxyde-archive-protocol | Trames, limites, erreurs de transport et validation lexicale |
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
oxyde-archive → oxyde-archive-protocol ← oxyde-archive-codec ← workers archives
oxyde-image-worker → oxyde-preview → oxyde-preview-protocol
workers → oxyde-worker-runtime → oxyde-core
oxyde-search → oxyde-archive
oxyde-config → oxyde-rename → oxyde-core
~~~

L’application fournit les services natifs aux consommateurs. Les implémentations ne remontent ni vers l’interface ni vers les moteurs. Les protocoles restent indépendants de GPUI, du lancement des processus et du stockage. Contrôler en CI le graphe résolu par cible et les imports natifs des workers livrés.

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
5. **Aperçus.** src/bin/oxyde-image-worker.rs inclut par chemin ui/image_preview/svg.rs. Ce rendu dépend de GPUI, image et de la politique de décodage. preview_protocol.rs emprunte des limites à image_preview_decode. Déplacer les limites communes avant le décodeur. Garder le rendu SVG dans un adaptateur partagé distinct si deux consommateurs persistent. Préserver le chargement tardif des polices. Sur Linux le processus d’aperçu est oxyde lui-même. Sous Windows, Office, audio et icônes ont des usages distincts. La recherche Office conserve sa réponse dédiée.
6. **Interface.** main.rs possède déjà mod ui, hors de lib.rs. Les références explicites vers platform apparaissent dans 106 fichiers UI et vers systems dans 24, hors tests séparés. Distinguer types, appels rapides et opérations coûteuses avant de déplacer du code. Garder les tâches, abonnements, identifiants GPUI, focus et ordre des overlays avec leurs vues. Aucune justification actuelle pour extraire components ou elements. Conserver les cinq catalogues et la traduction des erreurs au rendu.
7. **Autres domaines.** Garder recherche, doublons, mises à jour, accès rapide, configuration et intégration Shell dans la façade tant qu’ils utilisent les mêmes services. Pour la recherche, distinguer lecture bornée et extraction Office du parcours. Pour le renommage, isoler les recettes des métadonnées et de l’exécution. Le type Media reste dans oxyde-rename. read_media de batch_rename/media.rs passe chez l’appelant, qui utilise les lecteurs de oxyde-preview. La recherche indexe le contenu des archives par archive::index_archive_contents et dépend donc de oxyde-archive. Au lot 9, répartir app_paths entre configuration et démarrage puis adapter le filtre release de la distribution.

## Sécurisation de la migration

Les cinq dispositifs suivants sont à mettre en place au lot 0. Ils ne sont pas encore exécutés. Aucun déplacement de code avant validation des références natives Windows et Linux et des tests négatifs des contrôles.

**Base Git.** La branche t3/reorganiser-en-crates part de main f7650f6c (v2.3.3) et n’y ajoute que ce plan. L’écart avec la révision auditée ac71f984 ne touche que la version et les notices. Les relevés chiffrés restent valables. Avant les mesures, vérifier git status et git rev-list --left-right --count HEAD...main. Si main a avancé, fusionner main dans la branche de migration et isoler les changements amont avant de reprendre. Consigner le SHA réellement testé.

Créer docs/migration/progress.md avec responsable, lot, SHA de départ et de fin, OS, commandes, preuves, écarts, décision et dernier état validé. Conserver les captures brutes par SHA et cible dans les artefacts internes et une copie durable hors de target/. Toute synchronisation ultérieure avec main exige une nouvelle comparaison isolant les changements amont. Garder la référence initiale.

### 1. Registre des risques

P et G désignent probabilité et gravité estimées. Le responsable du lot consigne chaque alerte avec son identifiant, la reproduction et la preuve de résolution. Suspendre les lots dépendants jusqu’à résolution. Aucune tolérance pour perte de données, confinement affaibli ou scénario perdu.

| Risque et lots | P / G | Prévention et signal d’arrêt |
|---|---|---|
| R1 · 4, 6, 7 | Faible / critique | Sur fixtures isolées, vérifier identité, liens, jonctions, collisions, Drop des gardes, annulation et récupération. Arrêt si un fichier étranger change ou si une preuve est perdue. |
| R2 · 3 à 6, 10 | Moyenne / critique | Comparer trames, imports natifs et lancement réel sous LPAC et bubblewrap/seccomp. Arrêt si permission supplémentaire, message invalide accepté ou contrôle parent perdu. |
| R3 · tous | Élevée / critique | Diff automatique des scénarios par OS. Refuser toute suite absente, filtre vide inattendu ou nouvel ignoré inexpliqué. |
| R4 · 2 à 11 | Élevée / forte | Contrôler graphe et API. Refuser cycle, dépendance hors matrice, visibilité élargie sans justification ou duplication. |
| R5 · 6 à 11 | Élevée / forte | Vérifier DLL, ressources, chemins personnalisés, PDFium, paquets et notices sur les OS concernés. Bloquer si artefact manquant ou mauvais binaire lancé. |
| R6 · 5b, 7, 9 | Moyenne / forte | Relire des copies de profils antérieurs. Vérifier historique, paramètres, focus, sessions et arrêt. Bloquer toute perte d’état. |
| R7 · tous | Moyenne / forte | Mesurer performances et mémoire selon le protocole ci-dessous. Isoler les régressions reproductibles. |
| R8 · tous | Élevée / forte | Un responsable des manifests et du verrou, commits autonomes, journal à jour. Suspendre si la base change ou si le retour arrière devient ambigu. |

### 2. Inventaire automatisé des tests

Créer scripts/migration/test_inventory.py avec modes capture et comparaison, appelé par les scripts natifs. Préparer PDFium, les exécutables et la DLL avant les vérifications.

1. Lire cargo metadata --offline --locked --no-deps --format-version 1. Interroger chaque cible testable avec cargo test --offline --locked -p <package> <sélecteur> -- --list --format terse puis avec --ignored --list. Utiliser --lib, --bin <nom>, --test <nom> ou --example <nom>. Traiter à part doctests, DLL via son manifest, scripts et lanceurs personnalisés.
2. Produire tests.json par OS, architecture, toolchain, profil et fonctionnalités. Conserver SHA, package, genre et nom de cible, nom qualifié, statut ignoré et résultat réel de la suite native. Vérifier codes de sortie, correspondance découverte/exécution et passage isolé de preview_jobs. Distinguer une cible vide prévue par cfg d’un filtre inattendu à zéro.
3. Comparer les ensembles au lot 0 et au dernier lot validé. Versionner une correspondance bijective ancien → nouveau pour les déplacements. Signaler ajouts, suppressions, doublons, nouveaux ignorés et tests découverts non exécutés. Échouer sur anomalie non résolue, sortie illisible ou référence manquante. Les 2 789 annotations statiques ne constituent pas un seuil.
4. Tester sur deux inventaires identiques puis simuler disparition, nouvel ignoré, renommage déclaré, collision et substitution à effectif constant. Vérifier les codes de sortie. Réserver les passages complets aux validations transversales et jalons CI. En itération, contrôler uniquement les cibles touchées.

### 3. Protocole de performances

Comparer par OS le lot 0, le dernier état validé et le candidat sur la même machine. Consigner processeur, mémoire, stockage, alimentation, versions OS/Rust, profil, options, état des caches, empreinte du verrou et corpus. Figer les versions tierces. Utiliser des dossiers distincts et des profils jetables.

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
| ui | core, config, platform-api, worker-runtime pour le mode aperçu Linux, fs, archive, archive-protocol, preview, preview-protocol, search, rename |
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

Au lot 0, encoder cette matrice dans un fichier versionné et tester le contrôle sur un graphe fictif avec un cycle et une arête interdite. Dès le lot 2, vérifier les arêtes déclarées et résolues par cible avec cargo metadata et cargo tree. Examiner séparément dépendances de build, de test et fonctionnalités. Refuser toute dépendance de production vers integration-tests, tout retour des extractions vers oxyde_lib et toute dépendance transitive GPUI des protocoles, de worker-runtime ou des workers archives, et toute dépendance de worker-runtime vers une implémentation Platform. Vérifier le worker image isolément avec ses fonctionnalités réelles. Motiver toute évolution de matrice avant modification du code. Documenter les liens temporaires de la façade racine vers les membres extraits avec leur lot de retrait.

### 5. Retour arrière par lot

Avant chaque lot, vérifier Git, préserver les travaux locaux et enregistrer le dernier SHA validé. Séparer déplacement mécanique et adaptation de comportement. Découper les lots 4 par lecteur puis écriture, 6 par contrat, runtime des workers puis OS, 7 par moteur, 10 par exécutable. Chaque sous-lot possède son propre point de reprise.

En cas d’échec, arrêter les lots dépendants, conserver les preuves et reproduire sur le dernier SHA valide dans un worktree de contrôle si nécessaire. Pour des commits déjà intégrés, annuler les seuls commits concernés en ordre inverse avec git revert, dépendants d’abord. Éviter toute réinitialisation destructive. Restaurer ensemble sources, tests, manifests, verrou, scripts et ressources. Recompiler dans une cible propre avant de rejouer le contrôle défaillant et la validation précédente.

| Lot | Périmètre à restaurer et preuve de reprise |
|---|---|
| 0 | Conserver les captures invalides à part, corriger la collecte et reproduire deux fois sur le même SHA |
| 1 | Rétablir chemins et déclarations mod, comparer les noms qualifiés |
| 2 | Restaurer manifest, verrou et CI antérieurs, vérifier les cibles Cargo |
| 3 | Rétablir protocoles et adaptateurs des deux côtés, rejouer les trames de référence |
| 4 | Restaurer le codec concerné et reconstruire les deux workers, vérifier extraction et mutation |
| 5a | Rétablir limites et messages des deux côtés, rejouer les trames d’aperçu de référence |
| 5b | Revenir aux décodeurs et politiques précédents, vérifier aperçu, Office et cache |
| 6 | Restaurer ensemble contrat, runtime des workers et implémentations compatibles, retester gardes, lancement natif et arrêt des workers |
| 7 | Annuler le dernier moteur et ses consommateurs, vérifier profils copiés, identité et récupération |
| 8 | Rétablir suites, sondes et anciens chemins Cargo, retrouver les neuf cibles |
| 9 | Restaurer interface, démarrage, exemples et filtres CI, vérifier focus et arrêt |
| 10 | Restaurer le binaire et ses ressources dans le package précédent, reconstruire et tester le confinement |
| 11 | Rétablir le package racine et les scripts de version, valider la distribution sans publication |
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
| 2 — Workspace | `medium` | 0 | Ajouter [workspace] avec resolver = "2", membres explicites, default-members = ["."] et exclusions explicites de la DLL et des packages vendored. Garder package, version, default-run, profils, patch GPUI et build.rs à la racine. Vérifier workspace_members avec Cargo. Mettre à jour la CI, y compris ses filtres de chemins, avant le premier membre. |
| 3 — Contrat archives | `high` | 1, 2 | Dans utils/archive_security.rs séparer les fonctions de validation des objets ExtractionRoot et ExtractionDestination. Créer crates/oxyde-archive-protocol, publish = false. Déplacer validation, limites et trames par petits commits. Séparer les conversions FileEntry et CommandError, la résolution des exécutables et les aides de test. Comparer des trames de référence avant/après, y compris erreurs et entrées tronquées. |
| 4 — Codecs archives | `high` | 3 | Déplacer les parties indépendantes de commands/archive_io_codec et des lecteurs dans oxyde-archive-codec. Fournir les flux déjà ouverts. Conserver lancement, confinement, vérification, publication, annulation et récupération côté hôte. Vérifier les deux workers et les mutations sur les deux OS. |
| 5a — Protocole des aperçus | `high` | 2 | Déplacer les limites communes hors de image_preview_decode. Isoler politiques, limites et messages dans oxyde-preview-protocol pour les échanges entre processus. Comparer des trames de référence avant/après, y compris erreurs et entrées tronquées. |
| 5b — Décodage des aperçus | `medium` | 6 | Extraire le décodage indépendant et les lecteurs de métadonnées dans oxyde-preview. Remplacer le #[path] SVG par un adaptateur commun après suppression de son import oxyde_lib. Vérifier cache, budgets, Office et rôle Linux. |
| 6 — Contrats et plateforme | `high` | 3, 5a | Défaire les retours décrits ci-dessus. Extraire oxyde-core et oxyde-platform-api, puis oxyde-worker-runtime, puis oxyde-platform-windows et oxyde-platform-linux. Inscrire dans AGENTS.md l’exception à la règle Platform : worker-runtime est le seul autre point d’appel système, réservé aux processus auxiliaires. Garder un seul point de sélection de Platform. Vérifier compilation par cible, gardes, corbeille, surveillance et lancement des workers. |
| 7 — Moteurs et configuration | `high` | 4, 5b, 6 | Extraire successivement oxyde-rename, oxyde-config, oxyde-fs, oxyde-archive et oxyde-search. Garder la résolution des sources virtuelles et la lecture des métadonnées chez l’appelant. Tester compatibilité des préférences, historique, collisions, mutations et recherche Office. |
| 8 — Intégrations | `medium` | 7 | Préparer la découverte explicite des exécutables avant de déplacer les neuf suites, support et README dans oxyde-integration-tests. Remplacer les imports oxyde_lib par les API propriétaires. Vérifier la découverte et les exécutions natives avant de déplacer le premier binaire. |
| 9 — Interface et outils | `high` | 8 | Extraire oxyde-ui. Injecter les services de démarrage et d’arrêt. Basculer les filtres preview_jobs et app_paths. Déplacer copy_benchmark et les exemples métier auprès de leurs moteurs, réserver generate_application_icons à oxyde. Adapter distribution-icon.ps1. Vérifier les cinq exemples, le benchmark, les parcours visuels et l’arrêt. |
| 10 — Exécutables | `high` | 9 | Créer les deux packages workers d’archives, puis oxyde-image-worker et oxyde-folder-launcher, un à la fois. Déplacer leurs ressources et adapter les listes de livraison Windows/Linux. Scinder build.rs : chaque package exécutable compile sa propre ressource Windows, oxyde.rc ou worker.rc, et un seul build.rs, celui d’oxyde, copie PDFium près des exécutables. Tester lancement réel, confinement, PDFium et imports natifs après chaque déplacement. |
| 11 — Racine virtuelle | `medium` | 10 | Déplacer le package applicatif restant et son build.rs dans crates/oxyde. Retirer oxyde_lib après contrôle de tous ses consommateurs. Basculer version, chemins, profils, scripts et documentation. Vérifier les 21 membres attendus et l’absence de cible à la racine. |
| 12 — Recette | `high` | 11 | Comparer au lot 0 la découverte, les résultats, les temps de build, les importations natives et les artefacts livrés. Tester la DLL séparément, les paquets Linux, les ressources Windows et les scénarios visuels. Documenter chaque écart avant clôture. |

Le lot 5a peut avancer après le lot 2. Le lot 5b attend le lot 6. Pour annuler une extraction, rétablir ensemble le module, ses tests, les scripts, le manifest et le verrou du lot. Ne pas maintenir deux implémentations en parallèle.

**Point de décision après le lot 3.** Le package de protocole doit se tester seul, sans GPUI, implémentation native, moteur de fichiers ni dépendance vers oxyde. Vérifier avec cargo tree -p oxyde-archive-protocol -e normal sur chaque cible. Si cette condition échoue, garder la séparation interne et corriger les dépendances avant de poursuivre. Une crate de codec légère ne garantit pas à elle seule un exécutable léger tant que le binaire dépend de la façade racine.

### Bascule des exécutables et du workspace

1. **Lot 8** — les scripts construisent les binaires avec Cargo et collectent les chemins executable des messages compiler-artifact au format JSON pour le profil et la cible demandés. Transmettre les chemins absolus aux tests via des variables OXYDE_TEST_* documentées, y compris oxyde pour Linux. Vérifier les noms et l’existence des fichiers requis, échouer si un chemin manque. Comparer aux CARGO_BIN_EXE_* avant le déplacement. Tester aussi un target-dir personnalisé. Garder les substitutions de sondes propres à chaque scénario.
2. **Lots 9 et 10** — adapter les chemins relatifs aux manifests, y compris assets/, vendor/pdfium, les ressources, les exemples et les sondes. Coordonner la copie de PDFium près des exécutables pour éviter les écritures concurrentes. Conserver les ressources propres à chaque exécutable. Vérifier un build propre et un build incrémental.
3. **Lot 11** — supprimer [package] et [lib] à la racine. Définir [workspace] avec resolver = "2", membres explicites et default-members = ["crates/oxyde"]. Centraliser version, édition et licence dans [workspace.package], les versions communes dans [workspace.dependencies]. Garder les fonctionnalités spécifiques et dépendances natives dans les membres concernés. Maintenir à la racine Cargo.lock, profils, correctifs GPUI et exception zlib-rs. Vérifier les lints hérités et publish = false.
4. **Commandes finales** — depuis la racine, cargo run --offline lance oxyde. Dès la première séparation de binaire, fermer Oxyde puis utiliser cargo build --offline --workspace --bins pour reconstruire tous les exécutables. Un simple cargo build --bins ne sélectionne plus tous les workers. Mettre à jour AGENTS.md et le guide de développement au même moment. La distribution conserve sa liste explicite de cibles par OS.
5. **Validation finale** — cargo metadata --offline --locked --no-deps --format-version 1 doit retrouver les membres, les six cibles binaires et les cinq exemples sans inclure la DLL ni vendor. Les scripts natifs préparent les chemins des workers avant les tests du workspace. Une invocation isolée de cargo test --workspace sans cette préparation ne suffit pas pour la recette.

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
- **Application et processus** — garder les neuf cibles de tests/ et leurs noms. Un fichier racine est un binaire Cargo. Ne pas multiplier les binaires pour classer les scénarios. Utiliser des sous-modules dans un dossier de la suite et garder tests/support/ pour les ressources partagées. Les programmes auxiliaires compilés séparément gardent leurs chemins jusqu’à mise à jour des références.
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

Avant le lot 8, les suites utilisent notamment CARGO_BIN_EXE_oxyde-archive-io-worker, CARGO_BIN_EXE_oxyde-image-worker et CARGO_BIN_EXE_oxyde. Déplacer les cibles binaires hors du package de ces tests oblige à revoir leur localisation. Les programmes de tests/support sont aussi référencés par CARGO_MANIFEST_DIR et le test natif de lancement utilise native_probe.rs. Éviter la recherche implicite dans PATH ou un ancien target/debug.

### Ordre de rangement

1. Compléter tests/README.md avec les filtres locaux, les deux plateformes et les prérequis. Le guide de développement reste l’autorité pour les tests unitaires. Ne pas maintenir une seconde liste manuelle des milliers de fonctions.
2. Appliquer le pilote du lot 1. Les 20 annotations de windows_preview_cache.rs offrent un cas isolé. Comparer les noms avant/après, sous Windows. Sur Linux un filtre vide ne vaut pas validation.
3. Revoir les 27 annotations de file_copy/tests/tests.rs par thèmes de publication, identité, reprise et jonctions. Pour history_file_undo/tests/tests.rs, 37 annotations, distinguer preuves, dossiers, corbeille et reprise après erreur. Si une séparation physique modifie le parent Rust ou impose de publier des helpers, garder un fichier thématique unique et des sections internes. Éviter les déplacements de masse.
4. Lors du lot archives, distinguer tests de noms dans archive_security/tests/names.rs et scénarios natifs de rétention des dossiers aujourd’hui dans le module. Conserver les sondes externes et la suite lente ensemble jusqu’au transfert du lot 8. Avant de déplacer les helpers doc(hidden), vérifier leur usage par les tests d’intégration qui lient la bibliothèque sans cfg(test).
5. Ranger les autres exceptions au fil des changements de domaine. Le critère de succès est qu’un contributeur sache où tester une modification et que chaque scénario reste découvert. Le nombre de fichiers ne constitue pas un objectif.

### Contrôles de migration et de livraison

- **Inventaire initial et final**, dans les étapes dédiées de validation complète sur chaque OS, après construction des binaires. Avant workspace, utiliser cargo test --offline --locked --all-targets -- --list puis la variante avec --ignored --list. Après migration ajouter --workspace. Conserver stdout et stderr pour associer les noms aux exécutables. Comparer par OS, package, cible et nom qualifié, avec une table de correspondance pour les changements intentionnels. Relever les doctests séparément si présents. Comparer aussi les résultats exécutés, les ignorés et les échecs. Refuser toute disparition inexpliquée.
- **Itération locale** — avant extraction, cargo check --offline puis cargo test --offline --lib windows_preview_cache ou cargo test --offline --lib file_copy selon le lot. Pour l’interface, cargo test --offline --bin oxyde preview_jobs. Après extraction, utiliser cargo check --offline -p <package> puis le filtre du package propriétaire, par exemple cargo test --offline -p oxyde-ui --lib preview_jobs ou cargo test --offline -p oxyde-archive-protocol --lib avec le filtre concerné. Vérifier un nombre de tests strictement positif. Compiler les exécutables avant les intégrations concernées. Exécuter cargo fmt --all et cargo fmt --all --check avant commit.
- **Windows** — dans scripts/test-windows.ps1 ajouter --workspace aux phases check et test du projet principal. Garder la construction explicite de tous les binaires requis, le TEMP privé, les tests en série, le build et les tests séparés de la DLL. Lancer la suite complète après changement transversal et avant push. Conserver la vérification release de app_paths dans _distribution.yml.
- **Linux** — étendre scripts/check-linux.sh, la vérification principale de scripts/check-windows.sh et le job de tests de linux.yml à tous les membres. Conserver la deuxième passe isolée de preview_jobs et vérifier qu’aucun nouveau package ne perd des tests via le filtre --skip. Passer les chemins construits au lot 8 et cibler oxyde-ui --lib pour preview_jobs au lot 9. Contrôler les paquets DEB et RPM.
- **Distribution** — garder les noms des exécutables et les ressources Windows de build.rs. Au lot 11, adapter bump-version.ps1, detect-release-commit.ps1 et build-linux-packages.sh à workspace.package.version. Tester la détection sur les commits historiques et le nouveau format. Vérifier les filtres de chemins de la CI pour crates/** et ses manifests. tests.yml, linux.yml et distribution.yml ne suivent aujourd’hui que le Cargo.toml racine. Contrôler aussi security.yml et les workflows réutilisables appelés, dont _tests.yml. Inclure les nouveaux manifests dans l’invalidation des notices de licences. Vérifier les dépendances résolues dans les scripts de notices Linux et Windows, les caches et le verrou racine. Garder les réglages zlib-rs et les correctifs GPUI.
- **Mesures** — appliquer le protocole du lot 0 et conserver les résultats par SHA et cible.

### Références du dépôt

Au lot 8, actualiser les liens vers tests/README.md dans ce rapport et les guides.

[Développement](../guides/development.md) · [Suites publiques](../../tests/README.md) · [Archives](archives.md) · [Limites de sécurité](../security/status.md) · [Aperçus](previews.md) · [Interface](interface.md) · [Intégration système](system-integration.md) · [Arrêt](../diagnostics/shutdown.md)
