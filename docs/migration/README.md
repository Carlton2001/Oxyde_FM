# Migration vers un workspace Cargo

Suivi de la migration du package racine vers 21 crates. Ce dossier est temporaire : il sera supprimé à la clôture du lot 12, une fois les contrats durables reportés dans `docs/architecture/` et le guide de développement. Par exception aux règles de `docs/README.md`, il est rédigé en français et contient un journal daté.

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
| [`worker_graph.py`](../../scripts/migration/worker_graph.py) | Contrôle de GPUI dans les dépendances de production des packages déjà extraits | Avec la matrice des dépendances |
| [`release_probe.py`](../../scripts/migration/release_probe.py) et [client Rust](../../scripts/migration/runtime_probe.rs) | Compilation des binaires de distribution, relevé des imports et préparation du client de mesure | À chaque changement des exécutables ou de leur résolution |
| [`runtime_perf.py`](../../scripts/migration/runtime_perf.py), [contrôle](../../scripts/migration/runtime_check.py) et [tests](../../scripts/migration/runtime_perf_checks.py) | Mesures des workers et moteurs sur corpus vérifié | Avec le protocole de performances |
| [`build_perf.py`](../../scripts/migration/build_perf.py) | Constructions propres et incrémentales | Avec le protocole de performances |
| [`ui_perf.py`](../../scripts/migration/ui_perf.py) et [sonde GPUI](../../scripts/migration/ui_probe.rs) | Premier lancement, relance, défilement et aperçu | Avec le protocole de performances |
| [`baseline_check.py`](../../scripts/migration/baseline_check.py) et [tests](../../scripts/migration/baseline_checks.py) | Contrôle des mesures de compilation et d'interface du lot 0 | Avec les deux sondes |

Les captures brutes, `tests.json` et les mesures de performances restent hors de Git (artefacts CI et copie durable hors de `target/`). Le journal donne leur emplacement et leur SHA.

## Commandes

~~~sh
python scripts/migration/crate_graph.py --self-test
python scripts/migration/crate_graph.py --check --report docs/migration/crate-graph.md
python scripts/migration/worker_graph.py --self-test
python scripts/migration/worker_graph.py
python scripts/migration/test_inventory_checks.py
python scripts/migration/crate_graph.py --items src/chemin/fichier.rs   # utilisateurs et besoins de chaque élément
python scripts/migration/crate_graph.py --freeze --report docs/migration/crate-graph.md   # refige l'inventaire des références couvertes
~~~

`--check` analyse tout l'arbre et sort avec le code 1 s'il reste une violation ; `--dump FICHIER` liste chacune. Le compteur `visibility` est informatif : il diminue à mesure que les extractions élargissent les visibilités.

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

Les scripts préparent les exécutables et appellent `test_inventory.py capture`. Ce mode exécute la suite cible par cible. Sous Windows, il conserve le TEMP privé, l'exécution en série et le manifest séparé de la DLL. Sous Linux, il exclut `preview_jobs` de la passe ordinaire et rejoue ce filtre seul sur chaque cible concernée. Les doctests ont leur propre entrée. Les exemples sans tests sont vérifiés en compilation. Les programmes auxiliaires lancés par les scénarios restent rattachés à leur test appelant.

Chaque invocation laisse ses arguments, son code de sortie et ses flux dans les fichiers numérotés `.json`, `.stdout` et `.stderr`. Une erreur interrompt la capture sans publier de `tests.json`. Conserver cette tentative à part. Pour une deuxième passe, remplacer `run1` et `native1.log` par `run2` et `native2.log`.

~~~sh
python scripts/migration/test_inventory.py compare LOT0/tests.json PRECEDENT/tests.json CANDIDAT/tests.json
~~~

Au lot 0, utiliser la première capture pour les deux références et la seconde comme candidat. Comparer uniquement à OS, cible Rust, toolchain, profil et fonctionnalités identiques. Pour déclarer un déplacement, ajouter dans `test-inventory.toml` une table `[moves.<SHA complet de la référence>.<os>]` par référence distincte. Chaque clé et chaque valeur désigne un scénario par `package/genre/cible/nom_qualifié`. Les autres noms sont conservés à l'identique. Toute collision, modification inexpliquée ou référence absente bloque la comparaison.

### Mesures des workers et moteurs

Utiliser une copie propre des sources au SHA retenu, Python 3.11 ou ultérieur, Rust et les dépendances en cache. Préparer PDFium sous Windows. Les imports exigent `dumpbin` sous Windows ou `readelf` et `strip` sous Linux. Pour chaque OS, définir `preuves` comme dans la section précédente et déposer dans `perf-environment.txt` le relevé de la machine, du volume de travail, de l'alimentation, du système et des versions des outils. Exécuter un seul banc à la fois, sans compilation concurrente. Prévoir au moins 3 Gio libres sur le volume de travail en plus du cache Cargo.

~~~sh
python scripts/migration/runtime_perf_checks.py
python scripts/migration/release_probe.py "$preuves/dist"
python scripts/migration/runtime_perf.py "$preuves/dist" "$preuves/dist" --out "$preuves/runtime" --scratch target --environment "$preuves/perf-environment.txt"
python scripts/migration/runtime_check.py "$preuves/runtime/perf.json"
~~~

Sous Fedora, utiliser `python3`. Chaque répertoire de sortie doit être neuf. `release.json` associe le SHA, la toolchain et les empreintes des verrous aux tailles, empreintes et imports directs des fichiers. Les copies Linux sont dépouillées des symboles comme lors de l'installation dans les paquets. Le client Rust est compilé avec les artefacts fournis par Cargo et reste hors des cibles du projet.

Au lot 0, passer deux fois le même répertoire. Les copies A et B ont chacune leur dossier. Chaque demande part d'un processus neuf, avec un profil portable jetable. Pour chaque scénario, une chauffe par copie puis sept paires A/B alternées, sans vider le cache disque. Plus tard, passer les trois répertoires dans l'ordre lot 0, dernier état validé et candidat. Le contrôle `runtime_check.py` est réservé à la répétition du lot 0.

| Scénario | Travail vérifié |
|---|---|
| `list`, `image`, `office` | Lancement confiné et réponse validée par le parent. Vérification du nom et de la taille du membre ZIP, des pixels de l'image PNG et du texte du document DOCX |
| `copy-small`, `copy-large` | Copie de 10 000 fichiers de 128 octets puis d'un fichier de 1 Gio. Noms et SHA-256 contrôlés après le chronométrage |
| `search` | Recherche du contenu dans les 10 000 fichiers, liste exacte des 100 résultats attendus, sans troncature |
| `compress`, `extract` | Création et extraction de ZIP via les workers, 128 fichiers de 4 Kio. Comparaison des noms et des contenus hors chronométrage |

La latence des workers part de l'appel dans le client et s'arrête à la première réponse vérifiée. Le débit des moteurs utilise les octets du corpus non compressé. La vérification des fichiers intervient ensuite, avec huit lecteurs sous Windows pour les grands dossiers. Tous les lecteurs terminent avant la mesure suivante.

Sous Windows, les pics indiquent la mémoire engagée du job et le maximum individuel parmi ses processus, client compris. Sous Linux, ils indiquent le pic RSS du client et, en cas de lancement, le maximum des enfants terminés vu par `getrusage`, lanceur de confinement compris. Ces compteurs ne distinguent pas le décodeur seul. Comparer uniquement à OS identique.

`samples.jsonl` conserve les mesures validées jusqu'à une éventuelle interruption. Seule une série terminée produit `perf.json`. Le contrôle recalcule la médiane et l'écart absolu médian (MAD) sans la chauffe. Code 1 pour une capture invalide, 2 si l'écart absolu des médianes ou le MAD relatif dépasse 5 %, 0 sinon. Pour répéter un sous-ensemble, ajouter les mêmes options `--scenario NOM` à la collecte et au contrôle. Consigner les deux séries et isoler la variabilité avant de retenir un seuil. Ces mesures n'incluent ni le bureau ni les compilations chronométrées.

Sur une répétition, ajouter `--previous CHEMIN/DU/PREMIER/perf.json` à `runtime_check.py` pour contrôler aussi l'écart des médianes entre séries, A avec A et B avec B. Ce contrôle exige les mêmes binaires, le même script de mesure, les mêmes empreintes de corpus et le même relevé d'environnement. Une paire peut être stable à l'intérieur d'une série et varier entre séries.

### Constructions et interface

Utiliser le même relevé d'environnement que pour les workers. Les deux scripts exportent le **HEAD commité** avec `git archive` dans des dossiers temporaires sous `--scratch`. Les sources locales non commitées sont exclues, sauf les scripts eux-mêmes et PDFium sous Windows. Prévoir trois cibles Cargo de développement simultanées sur ce volume. Conserver les sorties hors de `target/`. Chaque commande doit terminer avant de lancer la suivante. Utiliser Python 3.11 ou ultérieur et un dossier `target` existant.

~~~sh
python scripts/migration/baseline_checks.py
python scripts/migration/build_perf.py "$preuves/build1" --scratch target --machine "$preuves/perf-environment.txt"
python scripts/migration/baseline_check.py "$preuves/build1/perf.json" --inventory "$preuves/run1/tests.json"
python scripts/migration/ui_perf.py --scratch target --out "$preuves/ui-bin"
python scripts/migration/ui_perf.py "$preuves/ui-bin" "$preuves/ui-bin" --scratch target --out "$preuves/ui1" --environment "$preuves/perf-environment.txt"
python scripts/migration/baseline_check.py "$preuves/ui1/perf.json"
~~~

**Construction.** Chaque copie A, B, C part d'une cible vide, dépendances téléchargées et compilation incrémentale activée. Dans cet ordre, chronométrer `cargo check`, `cargo build --bins`, `cargo test --no-run --lib --bin oxyde`, puis l'exécution directe des deux harnais filtrés sur le protocole de liste des archives et la barre d'actions. Les phases partagent la cible de leur copie. La durée du build est donc celle qui suit le check. Les filtres identiques à chaque passe servent à isoler le coût de lancement et d'exécution de tests déterministes. L'inventaire natif reste la preuve de couverture.

Sur A et B, ajouter puis retirer en alternance une constante anonyme privée en fin de module, sans effet fonctionnel. Procéder successivement dans l'interface, la copie, le protocole et la copie native. Une chauffe et sept mesures par copie pour chaque module, en alternant A et B. Les 67 passages conservent temps, tailles, noms des tests réussis et sorties Cargo. Les sources retrouvent leur état initial après chaque groupe.

**Interface.** La première commande compile une copie release instrumentée dans `target/ui-target`. La seconde utilise une session graphique active. Elle ouvre de vraies fenêtres sans demander le focus, dans des dossiers portables, sans transfert à l'instance habituelle, actualisation des intégrations système ou recherche de mise à jour. Pour chaque paire de lancements, le premier processus crée le profil, le second le réutilise. Aucune purge du cache disque. Deux copies du même binaire, une paire de chauffe et sept paires mesurées pour chacune.

- Du début de `main` au premier rappel GPUI où la liste de 10 000 fichiers du corpus `copy-small` est chargée, dimensionnée et défilable.
- 24 défilements de 200 pixels logiques. Durées entre la demande et le rappel de trame suivant avec déplacement effectif, médiane et maximum. Il s'agit du rythme des trames GPUI, sans mesure du délai physique de l'écran.
- Sélection du premier fichier et ouverture du Viewer jusqu'au rappel suivant le rendu du texte exact de `00000.txt`. Pic de mémoire résidente du processus principal jusqu'au retour de la boucle GPUI.

Garder `logs/` avec `perf.json`. Le contrôle du lot 0 vérifie l'ordre des mesures, les échantillons, les résultats et le recalcul des résumés. Pour la construction, `--inventory` compare aussi les noms à l'inventaire natif réussi du même SHA et du même compilateur. Adapter le chemin à la capture retenue.

Le contrôle renvoie 1 si la capture est invalide, 2 si le MAD relatif ou l'écart entre médianes A et B dépasse 10 % en construction ou 5 % pour l'interface, 0 sinon. La série propre a une seule médiane calculée sur trois constructions. Refaire une série bruyante dans un nouveau dossier et conserver les deux. Passer `--previous CHEMIN/DU/PREMIER/perf.json` au contrôle de la seconde série pour comparer également les médianes à méthode, binaires d'interface et environnement identiques. Une exécution sous WSLg caractérise ce bureau virtualisé.

### Règles du graphe

- Appliquer une transformation, même en partie, fait disparaître des références couvertes : relancer `--freeze` dans le même commit et justifier l'écart dans le journal. Quand elle n'en couvre plus aucune, retirer son `[[change]]` de crate-map.toml dans ce commit, sinon `--check` la signale comme périmée.
- L'inventaire figé ne retient pas les numéros de ligne : déplacer du code à l'intérieur d'un fichier ne demande pas `--freeze`, le déplacer vers un autre fichier si.
- Toute règle d'analyse ajoutée ou modifiée dans crate_graph.py reçoit un cas dans `--self-test`, et l'on vérifie que ce cas échoue quand on neutralise la règle (mutation à la main, non commitée). Un compteur à zéro sur le vrai arbre ne prouve pas que la règle fonctionne.

## Reprendre le travail

1. Lire l'état des lots et les alertes ouvertes dans [progress.md](progress.md), puis la dernière entrée.
2. Vérifier branche, SHA et changements locaux par rapport au dernier état validé.
3. Lire la section du lot dans [plan.md](plan.md) et ses transformations dans [crate-graph.md](crate-graph.md).
4. Ne pas commencer un lot dont un prérequis n'est pas validé ou qui dépend d'une alerte ouverte.
