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
| 3 — Contrat archives | à faire | | | | | | C02, C03, T02 |
| 4 — Codecs archives | à faire | | | | | | C04, C05, T01 |
| 5a — Protocole des aperçus | à faire | | | | | | |
| 5b — Décodage des aperçus | à faire | | | | | | |
| 6a — Contrats et chemins | à faire | | | | | | C06 à C09, C12, C14, T05 |
| 6b — Processus auxiliaires | à faire | | | | | | C13 |
| 6c — Lecteurs hors natives | à faire | | | | | | C10, C11 |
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

### 2026-12-19 — Préparation — plan vérifié par l'outil de graphe

- SHA de départ : `b7f5a441`.
- Travail fait : création de `scripts/migration/crate_graph.py` et `crate-map.toml`, réécriture du plan à partir de leur relevé, création de ce dossier de suivi.
- Graphe : `--self-test` OK ; `--check` sans violation sur 1 475 fichiers, 25 transformations couvrant 265 références, 295 éléments à rendre publics (1 324 références).
- Décisions : core extrait au lot 2b avant les protocoles ; preview sans dépendance à Platform, extrait au lot 5b avant la plateforme ; modes archives d'oxyde.exe retirés au lot 1 (C01) ; instance Platform installée par oxyde, tests via la crate `ctor` en dépendance de développement (C06) ; le worker de liste Linux dépend de platform-linux, qu'il utilise déjà pour ouvrir l'archive ; copy_diagnostics, copy_stages et copy_durability passent tels quels dans platform-api.
- Revue : aucune revue indépendante de l'outil ni du plan réécrit.
- Point de reprise : revue indépendante du plan et de l'outil, puis lot 0.
