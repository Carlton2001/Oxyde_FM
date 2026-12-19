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

À venir, au lot 0 : `scripts/migration/test_inventory.py`, l'inventaire des tests par cible, puis `tests.json` et `perf.json` par SHA et OS. Les captures brutes et les mesures restent hors de Git (artefacts CI et copie durable hors de `target/`) ; le journal donne leur emplacement et leur SHA.

## Commandes

~~~sh
python scripts/migration/crate_graph.py --self-test
python scripts/migration/crate_graph.py --check --report docs/migration/crate-graph.md
python scripts/migration/crate_graph.py --items src/chemin/fichier.rs   # utilisateurs et besoins de chaque élément
python scripts/migration/crate_graph.py --freeze --report docs/migration/crate-graph.md   # refige l'inventaire des références couvertes
~~~

`--check` analyse tout l'arbre et sort avec le code 1 s'il reste une violation ; `--dump FICHIER` liste chacune. Le compteur `visibility` est informatif : il diminue à mesure que les extractions élargissent les visibilités.

### Règles de l'outil

- Appliquer une transformation, même en partie, fait disparaître des références couvertes : relancer `--freeze` dans le même commit et justifier l'écart dans le journal. Quand elle n'en couvre plus aucune, retirer son `[[change]]` de crate-map.toml dans ce commit, sinon `--check` la signale comme périmée.
- L'inventaire figé ne retient pas les numéros de ligne : déplacer du code à l'intérieur d'un fichier ne demande pas `--freeze`, le déplacer vers un autre fichier si.
- Toute règle d'analyse ajoutée ou modifiée dans crate_graph.py reçoit un cas dans `--self-test`, et l'on vérifie que ce cas échoue quand on neutralise la règle (mutation à la main, non commitée). Un compteur à zéro sur le vrai arbre ne prouve pas que la règle fonctionne.

## Reprendre le travail

1. Lire l'état des lots et les alertes ouvertes dans [progress.md](progress.md), puis la dernière entrée.
2. Vérifier branche, SHA et changements locaux par rapport au dernier état validé.
3. Lire la section du lot dans [plan.md](plan.md) et ses transformations dans [crate-graph.md](crate-graph.md).
4. Ne pas commencer un lot dont un prérequis n'est pas validé ou qui dépend d'une alerte ouverte.
