# Renommer par lots dans Oxyde

Proposition fonctionnelle pour Windows et Linux · Décembre 2026 · Périmètre initial validé

**Objectif** — Pouvoir renommer 300 photos sans connaître une seule variable, comprendre pourquoi quatre posent problème et repartir avec un seul geste d’annulation. Le même outil doit permettre à un utilisateur régulier de composer et de conserver ses propres règles.

## 1. Le premier usage

Camille sélectionne 300 photos, ouvre **Renommer par lots…** et choisit **Photos par date**. Le premier exemple utilise une vraie photo de la sélection. Camille remplace le préfixe proposé par « Bretagne », choisit une date courte et garde le compteur à trois chiffres.

L’aperçu indique **296 dates de prise de vue trouvées sur 300**. Un clic sur « 4 dates manquantes » isole quatre captures d’écran. Camille peut les décocher ensemble ou choisir « Utiliser la date de modification si la prise de vue manque ». Dans ce second cas, les quatre lignes gardent un indicateur de provenance. Le compteur suit l’ordre annoncé, même lorsque seules ces quatre lignes sont visibles.

Camille valide **Renommer 300 fichiers**. Les fichiers restent sélectionnés sous leurs nouveaux noms. La notification propose **Annuler le renommage**. Aucun fichier n’a changé de dossier et les photos n’ont pas été réencodées.

**Hypothèses proposées**

- Usage occasionnel en priorité. Les opérations courantes doivent être accessibles sans expression régulière et sans saisie de syntaxe.
- Même expérience et mêmes recettes sur les deux systèmes. Les noms autorisés dépendent du dossier réel.
- Traitement local, sans compte, indexeur de bureau, service en ligne ou installation séparée. Seuls les noms changent.
- Cette proposition reste séparée de la documentation technique qui décrit le produit livré.

## 2. Ce que les autres outils apportent

Comparaison documentaire ciblée, sans essai chronométré. Les liens renvoient aux fonctionnalités étudiées. Les décisions de la dernière colonne sont des propositions pour Oxyde.

| Référence | Ce qui mérite d’être repris | Choix pour Oxyde |
|---|---|---|
| [PowerRename, Microsoft](https://learn.microsoft.com/en-us/windows/powertoys/powerrename) | Recherche, captures, portée nom ou extension, casse, récursion, compteurs, dates, aléatoire, EXIF/XMP, aperçu filtrable et annulation | Garder deux champs au départ. Montrer les valeurs réelles avant insertion et expliquer les résultats ligne par ligne. |
| [Fichiers de GNOME, définition de la fenêtre](https://sources.debian.org/src/nautilus/43.2-1/src/resources/ui/nautilus-batch-rename-dialog.ui) | Construction du nom à partir de champs, choix de l’ordre de numérotation | Séparer explicitement l’ordre du compteur du tri visuel. |
| [KRename, KDE](https://github.com/KDE/krename) | Composition à partir de fragments du nom, numérotation et informations des fichiers | Rendre ces données disponibles sur les deux systèmes, même en dehors de KDE. |
| [Advanced Renamer, paramètres de projet](https://advancedrenamer.com/user_guide/project_settings) | Fichiers appariés, compteurs nommés, validation et projets réutilisables | Proposer les associations détectées et montrer les ambiguïtés. Une recette suffit pour reprendre les règles. |
| [Bulk Rename Utility](https://www.bulkrenameutility.co.uk/) | Nombreuses transformations, EXIF et correspondances importées depuis un fichier | Afficher seulement les règles choisies. Garder l’import pour un usage ultérieur. |

La lecture EXIF/XMP et les associations existent déjà sur le marché. **Le gain visé est de rendre les exceptions faciles à trouver et à réparer**. Trois interactions structurent le produit.

1. **Choisir avec un exemple.** Le menu propose « Date de prise de vue · 14 août 2025 · 296/300 ». Pendant la lecture, il indique « 120 analysés sur 300 ». Une valeur inconnue n’est jamais comptée comme absente.
2. **Comprendre un nom.** Un clic sur le résultat affiche les étapes, par exemple `IMG_0042` → `2025-08-14` → `Bretagne 2025-08-14 007`. Chaque fragment renvoie à sa règle ou à sa source. Un clic sur une collision montre ensemble les deux candidats ou le fichier déjà présent.
3. **Réparer sur place.** Corriger un résultat à la main, choisir un champ de secours ou exclure un groupe. Les règles générales restent intactes. L’utilisateur peut à tout moment revenir au résultat calculé.

## 3. Où l’intégrer

### Ouverture retenue

La commande **Renommer** s’adapte à la sélection du panneau actif. Le menu **Outils** de la barre de titre propose aussi **Renommer par lots…**, à côté de la recherche avancée et de la recherche de doublons. Cet accès reste disponible sans sélection et lorsque la barre d’actions est masquée. Aucun bouton permanent supplémentaire dans la barre de titre.

| Sélection admissible | F2 et clic principal sur le crayon | Menu contextuel | Outils → Renommer par lots… |
|---|---|---|---|
| Aucune | Aucun effet | Commande absente | Ouvre un lot vide à compléter |
| Un élément | Renommage simple en place | **Renommer** | Ouvre les règles pour cet élément |
| Deux éléments ou plus | Ouvre l’aperçu du lot | **Renommer par lots… (N)** puis **Renommer cet élément** | Ouvre le même aperçu |

- Le bouton conserve son emplacement et son icône. Adapter son infobulle et son libellé accessible à la portée réelle, avec le nombre d’éléments. Le raccourci F2 s’affiche uniquement à côté de la commande qu’il déclenche. Aucun nouveau raccourci nécessaire.
- **Renommer cet élément** cible l’élément entouré selon la convention existante, y compris après un clic droit dans la sélection. Aucun élément du panneau opposé n’est ajouté. F2 dans le tableau de l’outil reste réservé à la correction d’une ligne.
- Appliquer les restrictions d’écriture existantes aux actions de sélection. Masquer les commandes de renommage dans la corbeille, les archives virtuelles, les emplacements accessibles uniquement par URI et les sélections connues en lecture seule. Exclure les volumes et emplacements virtuels. Accepter les résultats de recherche avec chemins réels. **Outils** reste disponible pour constituer un autre lot. Si la sélection est inadmissible, même partiellement, expliquer pourquoi elle n’a pas été reprise et ouvrir un lot vide. Ne jamais traiter silencieusement un sous-ensemble.
- Une fenêtre outil non modale par fenêtre d’origine. À la première ouverture, copier la sélection admissible sans la lier aux changements de sélection ultérieurs. Sans sélection, ne jamais inclure automatiquement le contenu du dossier courant. Une nouvelle invocation sans nouveaux éléments ramène le brouillon au premier plan. Si une nouvelle sélection est disponible, proposer **Ajouter les N nouveaux éléments** ou **Conserver le lot actuel**. Ne jamais remplacer implicitement le brouillon.
- Fermer la fenêtre parente ferme le brouillon. Une opération déjà lancée appartient au gestionnaire d’opérations. Aucune ouverture ni modification de la liste n’écrit sur le disque.

### Constituer et modifier le lot

Les mêmes commandes sont disponibles quel que soit le point d’entrée, sur Windows et Linux.

- **Liste vide.** Au centre de l’aperçu, afficher « Déposez ici des fichiers ou des dossiers » avec **Ajouter des fichiers…** et **Ajouter des dossiers…**. Permettre de préparer les règles ou de charger une recette. Désactiver **Renommer**.
- **Liste remplie.** Dans l’en-tête de l’aperçu, **+ Ajouter au lot ▾** ouvre ces deux commandes avec sélection multiple. À gauche, **+ Règle** agit uniquement sur les transformations. Ces contrôles restent accessibles sans glisser-déposer.
- **Glisser-déposer.** Accepter les fichiers et dossiers depuis les panneaux d’Oxyde, une autre fenêtre ou le gestionnaire de fichiers du système. Un dépôt sur le tableau ajoute des références au lot, sans copie ni déplacement. Autoriser les ajouts successifs depuis plusieurs emplacements. Afficher la colonne **Dossier parent** dès que plusieurs dossiers sources sont représentés.
- **Dossiers.** Par défaut, ajouter le dossier lui-même pour le renommer. Ne pas parcourir ses enfants. L’ajout de son contenu relève de la commande de récursion explicite prévue dès la première version. Si un dossier et son descendant sont ajoutés séparément, appliquer la règle de la section 6.
- **Ajuster la liste.** Décocher exclut temporairement une ligne du traitement. **Retirer du lot** enlève les lignes sélectionnées de la liste sans toucher aux fichiers. **Vider la liste** conserve les règles et revient à l’état vide. Préciser le nombre d’éléments concernés avant de vider une liste contenant des corrections manuelles.
- **À chaque ajout.** Ignorer les doublons par entrée de dossier, sans réactiver une ligne décochée. Conserver les homonymes de dossiers distincts. Signaler les doublons et les refus avec leur raison. Si une partie de l’ajout est inadmissible, demander explicitement si les éléments valides doivent être ajoutés. Annuler le sélecteur laisse le lot intact.
- **Mise à jour.** Conserver les règles, les corrections manuelles et les exclusions existantes. Recalculer les compteurs, les champs nécessaires et les conflits sur tout le lot. Garder la validation désactivée pendant ce calcul. Signaler les ajouts masqués par le filtre actif et proposer **Afficher tous les éléments**. Figer la liste au lancement de l’opération.

### Disposition retenue · règles en accordéon et aperçu permanent

La fenêtre redimensionnable consacre environ un tiers de sa largeur aux règles et deux tiers à la comparaison **Nom actuel / Nouveau nom**. Le tableau occupe toute la hauteur utile, avec ses en-têtes fixes, ses colonnes ajustables et sa propre barre de défilement. La liste de règles défile indépendamment. Le bilan et la validation restent visibles en bas. Sur une fenêtre étroite, permettre de réduire le volet gauche à un bouton **Règles (4)** puis de le rouvrir à sa place. Ne jamais empiler les règles au-dessus du tableau.

~~~text
 Renommer par lots                                 Images › Saint-Malo · 14 fichiers
 [Recettes ▾]   [Enregistrer…]                                 [Réinitialiser]

 Règles            [+ Règle ▾] │ Aperçu  [+ Ajouter au lot ▾]   * Date de modification · 2
                               │ [Tous 14 ▾]    Nom actuel       Nouveau nom
 ☑ 1. Retirer un préfixe    ›  │  ☑  IMG_GRAND_BE.JPG       →  grand-be-2025-08-14.JPG
      IMG_                     │  ☑  IMG_LE_SILLON.JPG      →  le-sillon-2025-08-20.JPG *
 ☑ 2. Remplacer             ›  │  ☑  IMG_PORT.JPG           →  port-2025-08-15.JPG
      « _ » → « - »            │  ☑  IMG_REMPARTS.JPG       →  remparts-2025-08-21.JPG *
 ☑ 3. Modifier la casse     ›  │  ☑  IMG_BON_SECOURS.JPG    →  bon-secours-2025-08-17.JPG
      Minuscules               │  ☑  IMG_PLAGE.JPG          →  plage-2025-08-18.JPG
 ☑ 4. Ajouter un suffixe    ⌄  │  ☑  IMG_FORT.JPG           →  fort-2025-08-18.JPG
      [-‹Prise de vue›]        │  ☑  IMG_DIGUE.JPG          →  digue-2025-08-19.JPG
      Format [2025-08-14 ▾]    │  ☑  IMG_PHARE.JPG          →  phare-2025-08-19.JPG
      Si la date est absente   │  ☑  IMG_MAREE.JPG          →  maree-2025-08-20.JPG
      [Date de modification ▾] │  ☑  IMG_ROCHERS.JPG        →  rochers-2025-08-20.JPG
      [↑] [↓]    [Supprimer]   │  …

 [Nom sans extension ▾]       14 prêts                 [Fermer] [Renommer 14 fichiers]
~~~

**Construire les règles**

- À l’ouverture, déplier **Remplacer du texte** avec deux champs vides. **+ Règle** insère une règle en fin de liste, l’ouvre et place le focus sur son premier champ. Une recette remplit la liste sans lancer l’opération. Proposer notamment **Photos par date** et **Pistes d’un album**.
- Une règle repliée affiche son numéro, sa case d’activation, son titre, un chevron et un résumé court de son effet. Cliquer sur le titre, le résumé ou le chevron déplie les réglages sur place et replie la règle précédente. Un second clic permet de tout replier. Les valeurs sont conservées. Aucune fenêtre intermédiaire ni validation par règle.
- La case agit uniquement sur l’application de la règle. Une règle désactivée reste modifiable et conserve sa position. Le glisser-déposer permet de réordonner les règles. **Monter**, **Descendre** et **Supprimer** apparaissent au bas de la règle ouverte. Après déplacement, la règle reste ouverte et les numéros suivent le nouvel ordre.
- Les champs dynamiques de la section 4 restent utilisables ensemble. Afficher les réglages du champ sélectionné dans la règle ouverte. Pour une date, proposer son format puis **Si la date est absente** avec **Date de modification**, **Ignorer ce suffixe** ou **Signaler le fichier**. Le secours doit avoir été choisi explicitement ou figurer dans la recette sélectionnée. Par défaut, signaler le fichier. Si le suffixe est ignoré, son séparateur disparaît aussi. Les autres règles continuent de s’appliquer.
- Garder les conditions complexes derrière **Ajouter une condition** dans la règle dépliée. Ne montrer les critères supplémentaires, la combinaison **Tous / Au moins un** et l’alternative **Sinon** que sur demande. Une condition non satisfaite laisse le nom reçu intact en l’absence d’alternative. Le résumé replié signale la condition.

**Comparer les fichiers**

- Toute modification effective recalcule l’aperçu en direct. Déplier une règle ne modifie ni les noms, ni la ligne active, ni la position de défilement du tableau. Utiliser une liste virtualisée. Garder les extensions visibles et indiquer les différences par le texte, le soulignement et les couleurs sémantiques.
- Le détail des étapes apparaît uniquement à la demande sur un résultat. Le bilan des valeurs de secours permet de filtrer les lignes marquées. Le marqueur de provenance est distinct du nom proposé et n’est jamais écrit sur le disque.
- Si une ligne cochée reste bloquée, désactiver **Renommer**. Cliquer sur le bilan mène au premier problème. Après correction ou exclusion, afficher le nombre de changements effectifs sur le bouton.
- Filtres **Tous**, **Modifiés**, **Inchangés**, **À corriger**, **Exclus**. La case d’en-tête précise « Cocher les 12 visibles ». Les conflits masqués restent comptés. Double-clic ou F2 dans le tableau pour corriger la ligne, action équivalente au clic simple via son menu.
- Tab parcourt les commandes, Espace coche la ligne, Entrée valide le champ courant, Ctrl+Entrée applique si le bilan le permet. Échap ferme d’abord le menu ou l’édition, puis le brouillon. Dans un champ, Ctrl+Z annule la saisie. Dans l’explorateur, il annule le lot. Prévoir des libellés accessibles, des actions Monter/Descendre et les cinq catalogues de langues.

## 4. Contrat des transformations

Chaque recalcul repart du nom d’origine. Les règles activées s’appliquent de haut en bas. On peut les réordonner, les désactiver et les supprimer. Une correction manuelle remplace le résultat final de sa ligne, porte la mention **Manuel** et reste épinglée même si les règles changent. La commande **Recalculer cette ligne** l’efface. Les corrections sont toujours revalidées.

| Règle | Comportement attendu |
|---|---|
| Remplacer | Texte littéral par défaut, casse ignorée, première occurrence ou toutes. Recherche vide inactive, remplacement vide pour supprimer. Les caractères spéciaux restent littéraux hors mode regex. |
| Expression régulière | Moteur Rust commun, captures numérotées ou nommées dans le remplacement, exemple interactif. Signaler les syntaxes incompatibles, notamment les assertions avant/arrière et les références arrière dans le motif. Aucune conversion silencieuse de motifs PowerRename. |
| Ajouter ou retirer | Préfixe, suffixe, insertion à une position, retrait de caractères depuis le début ou la fin, avant ou après un délimiteur. Compter les graphèmes pour préserver les caractères composés. Délimiteur absent, ligne inchangée pour cette règle. |
| Casse et nettoyage | Minuscules, majuscules, initiale de chaque mot, première lettre, espaces répétés, espaces aux extrémités, remplacement de séparateurs. Suppression des accents uniquement sur demande. |
| Composer | Mélanger texte libre, nom initial, résultat précédent, extension sans point, dossier parent, dates, compteur et métadonnées. Les champs sont accessibles aussi dans Remplacer par. Une valeur extraite reste du texte, même si elle ressemble à une variable. |
| Numéroter | Départ 1, pas 1, largeur minimale paramétrable, sans troncature. Ordre initial du panneau, nom naturel, date ou piste. Compteur global ou remis à zéro par dossier. |

**Portée.** Par défaut, modifier le nom sans extension. Autres choix explicites, extension seule ou nom complet. Conserver le suffixe original à l’identique en mode protégé. `.bashrc` et `README` sont sans extension, `.env.local` a pour suffixe `.local`. Protéger les extensions composées reconnues comme `.tar.gz` avec option « Dernier suffixe seulement ». Un dossier garde son nom entier, points compris. Ignorer les dossiers et noms sans extension en mode extension seule. Tout changement réel d’extension demande une confirmation groupée avec exemples et rappel que le format reste inchangé.

**Ordre.** Conserver l’ordre initial du panneau puis placer chaque ajout en fin de liste dans l’ordre reçu. Un tri explicite de numérotation s’applique à tout le lot, ajouts compris. Pour un tri par champ, placer les valeurs manquantes à la fin et départager les égalités par position initiale. Attribuer le compteur aux éléments cochés entrant dans la règle, une fois par groupe lié. Décocher recalcule la série. Changer de filtre, trier le tableau ou recevoir les réponses des workers ne la renumérote pas. Une ligne corrigée conserve sa place. L’utilisateur peut choisir **Utiliser cet ordre pour numéroter**.

**Recettes.** Permettre la duplication, la modification et l’import/export JSON versionné avec aperçu obligatoire. Mémoriser les dimensions de fenêtre et les préférences indépendamment des recettes. Enregistrer localement sur demande les règles, leur ordre, les paramètres de compteur et les choix de secours. Exclure chemins sources, résultats, exclusions et exceptions individuelles. Ne jamais réactiver automatiquement la récursion. Signaler que le texte littéral saisi sera conservé. Pas d’historique implicite des recherches.

### Un même éditeur pour toutes les règles qui produisent du texte

Préfixe, suffixe, insertion, composition et « Remplacer par » acceptent librement texte et champs dynamiques. **Insérer un champ** ajoute au curseur un élément identifiable, déplaçable et supprimable en un geste. Cliquer sur un élément ouvre ses options propres. Deux occurrences d’une même date peuvent avoir des formats différents. Les séparateurs restent éditables. Un champ optionnel peut emporter son séparateur si sa valeur manque, sur choix explicite.

Exemple de suffixe, `-‹Prise de vue›_‹Dimensions›`. Pour une photo il donne `-2025-08-15_4800x2700`. La photo suivante reçoit ses propres valeurs. Proposer aussi largeur, hauteur, orientation, mégapixels, heure, jour de la semaine et paramètres de prise de vue. Préciser si les dimensions sont celles de l’image affichée après orientation ou celles des pixels stockés, avec préférence pour les premières.

Un catalogue commun, consultable par recherche et par famille, affiche un exemple pour la ligne active, la couverture du lot et la source. Inclure tous les champs disponibles de la section 5 et les captures de la règle de remplacement en cours. Les champs fichier et média lisent l’original, le champ « Résultat précédent » lit l’entrée de la règle. Une recette conserve les identifiants des champs et leurs options, jamais les valeurs de l’exemple.

## 5. Métadonnées et fichiers associés

| Source | Champs proposés | Priorité |
|---|---|---|
| Système | Nom, parent, taille, modification et création si disponible. Ne jamais utiliser le changement d’état Unix comme date de création. | Socle |
| EXIF et XMP incorporé | Prise de vue, sous-secondes, décalage horaire, marque, modèle, objectif, dimensions, orientation, auteur, titre, note | Version publique initiale, JPEG et TIFF en premier |
| Audio | ID3v2 et ID3v1 pour MP3, commentaires Vorbis pour FLAC et Ogg, tags MP4 pour M4A. Artiste, artiste de l’album, album, titre, piste, disque, année, genre | Version publique initiale, validation par format sur les deux OS |
| XMP séparé | Date, titre, créateur, note et mots-clés du fichier associé | Version publique initiale, association explicite |
| Photo avancée | RAW selon format testé, HEIF, focale, ouverture, ISO, exposition, flash, espace colorimétrique, copyright et GPS sur demande | Extension ultérieure, avertir avant d’insérer une localisation |

### Quand les données divergent

- **Prise de vue** par défaut, EXIF DateTimeOriginal puis XMP exif:DateTimeOriginal puis XMP photoshop:DateCreated. À champ XMP égal, le compagnon confirmé prime sur la valeur XMP incorporée. Si deux dates diffèrent, montrer les deux dans le détail et permettre de préférer la correction XMP. Aucune substitution implicite par la date du fichier.
- **Temps** — Garder l’heure de prise de vue telle qu’enregistrée. Ne pas inventer de fuseau. Afficher les dates du système en heure locale, avec option UTC. Proposer des formats illustrés tels que `2025-08-14_18-32-04`. Si une précision demandée manque, appliquer la politique de champ absent.
- **Musique** — Préférer le tag principal du format puis compléter les champs vides avec les autres tags. Séparer `3/12` en piste 3 et total 12. Proposer « 03 » pour la piste. Pour les auteurs multiples, proposer le premier ou tous avec séparateur réglable.
- **Absence, erreur de lecture et format non pris en charge** ont des messages distincts. Bloquer les lignes concernées jusqu’au choix d’une autre source, d’un texte fixe, d’une correction ou d’une exclusion. Proposer d’appliquer le choix à toutes les occurrences du même problème. Toujours montrer le nombre de valeurs de secours.
- **Valeur incompatible** — Pour un titre comme `AC/DC`, proposer `AC-DC` et prévisualiser toutes les corrections avant acceptation. Un champ ne crée jamais de sous-dossier. Après correction, rechercher de nouveau les doublons.

### Garder les fichiers ensemble

Proposer **Lier les fichiers associés** lorsque plusieurs éléments sélectionnés du même dossier ont une racine commune reconnue. Exemple, `DSC_42.NEF`, `DSC_42.JPG`, `DSC_42.xmp` deviennent `Voyage 007.NEF`, `Voyage 007.JPG`, `Voyage 007.xmp`. Préserver aussi la convention `DSC_42.NEF.xmp` → `Voyage 007.NEF.xmp`. Le renommage du RAW par son nom fonctionne indépendamment du décodage de ses métadonnées.

Afficher le fichier qui fournit les champs et permettre de le changer. Si plusieurs candidats sont plausibles, demander un choix ou laisser les fichiers indépendants. Une association utilise un radical et un compteur communs. Corriger le radical ou décocher agit sur le groupe. Délier pour changer une extension individuellement. Distinguer « 3 groupes » et « 8 fichiers ».

Un compagnon hors sélection peut être signalé après recherche explicite dans le dossier. Proposer **Lire seulement**, **Ajouter au lot** ou **Ignorer**. Aucun fichier externe n’est lu pour ses tags ou renommé sans ce choix. Avertir si un compagnon restera sous son ancien nom. Ne pas modifier les références internes d’un catalogue photo, d’une liste de lecture ou d’un document.

## 6. Garanties et limites

**Avant validation**

1. Constituer un instantané des entrées cochées du lot édité, dédupliqué par entrée de dossier. Deux liens physiques de noms différents restent deux entrées. Renommer un lien symbolique lui-même, sans suivre sa cible ni en lire les tags.
2. Contrôler chaque composant selon les règles réelles du dossier via `Platform`. Refuser les noms vides, NUL, séparateurs natifs, `.`, `..`, dépassements, noms réservés et terminaisons interdites sous Windows. Sous Linux, conserver la possibilité d’un antislash littéral. Proposer en option **Compatible Windows** pour les disques partagés. Ne pas normaliser les noms à l’insu de l’utilisateur.
3. Distinguer cible occupée, doublon produit, cible libérée par le lot et changement de casse. Une ligne exclue ou inchangée occupe toujours son nom. Proposer **Ajouter un numéro aux doublons** dans l’ordre figé, en sautant les noms occupés. Ne jamais choisir un suffixe à l’exécution.
4. Construire l’ordre des opérations. Pour `A → B` et `B → C`, libérer B en premier. Pour une permutation ou un changement de casse nécessitant un intermédiaire, prévoir un nom temporaire exclusif dans le même dossier uniquement si l’exécution et la récupération sont prises en charge. Sinon bloquer avec explication. Respecter en première version le refus Linux actuel sur volume insensible à la casse.
5. Si un dossier et son descendant sont tous deux à renommer, traiter les descendants en premier et reconstituer leurs chemins après chaque renommage de parent. Pour un chemin non représentable sans perte, conserver l’identité native, exclure explicitement la ligne et proposer la réparation individuelle existante. Ne jamais agir sur le texte de substitution affiché.
6. Activer le bouton uniquement avec au moins un changement, aucun blocage coché et un aperçu complet à jour. Figer les résultats affichés, y compris les dates et compteurs. Une modification externe invalidant le plan impose un nouvel aperçu.

**Pendant et après**

- Revalider dossiers parents, identités, sources des métadonnées et destinations avant le premier effet, puis vérifier chaque opération. Utiliser les primitives du moteur avec parents maintenus et publication exclusive. Si le volume ne fournit qu’une vérification suivie d’un renommage susceptible d’écraser un concurrent, refuser ce lot et expliquer la limite. Aucun remplacement, fusion ou déplacement entre dossiers.
- Suivre le lot dans les opérations existantes. À la première erreur ou sur demande d’arrêt, suspendre les nouveaux changements et tenter de restaurer les opérations déjà réalisées en ordre inverse, sans écrasement. Un lot de fichiers ne constitue pas une transaction atomique du système.
- Présenter les nombres réellement renommés, restaurés, non traités et restant à réparer. Pour chaque échec, indiquer nom initial, chemin actuel vérifié et cause. Permettre de copier ce bilan. Ne jamais annoncer une restauration complète si une identité est incertaine.
- Une entrée d’historique de session pour les changements confirmés restant en place. Ctrl+Z et Ctrl+Y réutilisent les correspondances exactes avec les mêmes contrôles, sans relire les tags. Après fermeture, l’historique ordinaire disparaît. Pour les cycles avec noms temporaires, exiger un journal de récupération durable avant activation de cette capacité. Après interruption, proposer la récupération vérifiée et conserver les cas ambigus pour résolution manuelle.
- Actualiser les panneaux, les sélections et les chemins ouverts sous les dossiers renommés. Éviter qu’un événement de surveillance réapplique un changement déjà pris en compte.

## 7. Intégration technique à prévoir

| Existant dans Oxyde | Évolution proposée |
|---|---|
| [Interface](../docs/architecture/interface.md) et [fenêtres](../docs/architecture/windows.md) | État du brouillon dans la vue appelante, composition GPUI dans les composants, fenêtre secondaire via `components::tool_window`. Conserver l’action simple et son identifiant. |
| [Aperçus](../docs/architecture/previews.md) et [lecteur audio](../crates/oxyde-preview/src/utils/audio_metadata.rs) | Réutiliser Lofty et les workers isolés. Ajouter une lecture de champs structurés sans pochette ni lecture multimédia, indépendante des libellés traduits. |
| Images | L’orientation EXIF est déjà traitée pour l’affichage. Aucun catalogue générique EXIF/XMP exploitable pour ce lot n’a été identifié. Ajouter une extraction commune bornée dans les workers, avec formats vérifiés sur les deux plateformes. |
| [Opérations](../docs/architecture/operations.md) et [historique](../docs/architecture/undo.md) | Séparer calcul des noms, validation sur le volume et exécution. Ajouter une transaction de lot au lieu d’empiler les renommages simples. |
| [Noms Linux](../docs/architecture/linux-names.md), [encodage](../docs/architecture/non-utf8-names.md) et [opérations relatives aux dossiers](../docs/architecture/linux-held-effects.md) | Réutiliser les règles par dossier et les identités natives. Vérifier la capacité de publication exclusive indépendamment de la détection de casse. |

**Réactivité.** Aucun accès disque ni calcul lourd sur le fil UI. Afficher immédiatement la sélection, calculer d’abord les lignes visibles, limiter les lectures simultanées par volume, ignorer les réponses d’une génération périmée. Ne demander que les champs utilisés ou consultés. Réutiliser les données en mémoire durant le brouillon tant que l’identité et la version restent valides. Une modification du préfixe ne doit déclencher aucune nouvelle lecture de tags.

**Budgets proposés à mesurer** sur une machine de référence par OS, dossier local déjà listé, 10 000 noms sans tags. Viser le premier écran en 200 ms et une actualisation visible en 100 ms après stabilisation de la saisie au 95e percentile. Mesurer séparément la validation disque et la lecture média. Afficher leur progression et permettre l’arrêt sans attendre la fin du lot.

**Isolation.** Bornes de taille, profondeur, durée et volume de réponse pour les métadonnées. Aucun accès réseau depuis le parseur XMP, aucune entité externe, aucun suivi de chemin indiqué par les tags. Un média invalide doit produire une erreur locale à sa ligne. Les noms et les tags ne sont transmis à aucun service.

## 8. Découpage recommandé

| Étape | Livrable et critère de sortie |
|---|---|
| A · Socle interne | Ouverture par sélection ou par Outils, ajout et retrait de fichiers et dossiers, glisser-déposer, renommage de fichiers et dossiers, remplacement et regex, casse, ajout/retrait, composition, compteurs et dates système. Aperçu, corrections, conflits, chaînes sans cycles et annulation groupée validés sur les deux OS. |
| B · Première version publique | Ajouter recettes JSON, conditions ET/OU avec alternative simple, associations, valeurs de secours et récursion volontaire avec renommage imbriqué. Lire les métadonnées EXIF/XMP, audio, vidéo et document selon les formats vérifiés, avec les bibliothèques Rust intégrées. Livrer A et B ensemble pour que le bénéfice soit visible dès la première utilisation. |
| C · Parité avancée | Conditions imbriquées, cycles récupérables, compteurs multiples, chaînes aléatoires et UUID figés dans l’aperçu, champs photo avancés. |
| D · Selon les usages | Import de correspondances CSV, collage d’une colonne de noms, sous-titres multilingues associés. |

Proposer **Dossier seul** par défaut, **Contenu uniquement** ou **Dossier et contenu**. Pour la récursion, distinguer **Renommer les dossiers**, **Renommer les fichiers** et **Inclure le contenu des dossiers**. Cette dernière option est désactivée par défaut. Afficher le nombre d’éléments ajoutés, dédupliquer les sélections imbriquées, ne traverser ni liens ni points de montage, traiter les descendants avant leurs parents et restaurer dans l’ordre inverse. Signaler les zones inaccessibles avant validation.

Hors périmètre initial, scripts arbitraires, assistant distant, réorganisation par création de dossiers, réécriture de tags et renommage à l’intérieur des archives. La compatibilité avec PowerRename est fonctionnelle et ne garantit pas la reprise littérale de ses expressions.

## 9. Recette de validation

| Essai | Résultat attendu |
|---|---|
| F2, crayon et menu contextuel sur un puis plusieurs éléments | Renommage en place sur un élément, aperçu sur plusieurs. « Renommer cet élément » reste disponible dans le menu multiple. |
| Outils sans sélection, puis ajout de deux fichiers et d’un dossier | Liste initialement vide. Trois lignes après ajout, aucun enfant du dossier. |
| Déposer deux fois le même fichier puis un homonyme d’un autre dossier | Deux lignes distinctes, parents visibles. Aucun transfert de fichiers. |
| Ajouter un fichier à un lot numéroté, en retirer un, puis vider la liste | Aperçu recalculé après chaque changement. Les règles restent disponibles, les fichiers restent intacts. |
| 10 000 lignes, sélectionner la ligne 8 000 et ouvrir successivement trois règles | Une seule règle ouverte, même ligne visible et sélectionnée. Tout replier conserve les réglages et le résultat. |
| Désactiver puis réactiver une règle repliée, déplacer une règle ouverte | La case ne déplie rien. Le déplacement conserve le focus et recalcule les noms dans le nouvel ordre. |
| Photo sans EXIF et suffixe de date | Le secours explicite marque la ligne. Ignorer le suffixe retire le séparateur. Signaler le fichier bloque la validation. |
| Remplacer les deux espaces de `Mon été final.PDF` par des tirets | `Mon-été-final.PDF`, extension intacte. |
| Inverser les deux parties de `Martin, Léa.txt` avec `^(.+), (.+)$` et `$2 $1` | `Léa Martin.txt`. Un motif invalide signale l’erreur avant toute écriture. |
| Trois photos à la même seconde, une sans date | Résultats distincts avec compteur. La quatrième ligne demande une décision. Filtrer ne modifie aucun numéro. |
| `03/12`, titre `AC/DC`, artiste absent | Proposer `03 - AC-DC.mp3` pour la recette piste et titre. Montrer la substitution avant validation. |
| RAW, JPEG et XMP, puis ajout d’un XMP ambigu | Un seul numéro pour le trio. Aucune association arbitraire du quatrième fichier. |
| Même destination dans deux dossiers, puis dans un seul | Autorisée entre dossiers distincts, bloquée dans le même dossier. Décocher une source qui devait libérer un nom recrée le conflit. |
| `Rapport` et `rapport` sur NTFS, ext4 ordinaire, ext4 casefold et exFAT | Décision selon les règles du dossier. Vérifier aussi les accents composés et les noms non Unicode. |
| Remplacement externe d’une source ou arrivée d’une cible après aperçu | Aucun écrasement. Arrêt, bilan vérifiable, restauration tentée pour les effets déjà produits. |
| Annuler après renommage de 500 fichiers, puis rétablir | Un geste par opération. Les noms rétablis sont ceux de l’aperçu, même si les tags ont changé. Une ancienne place réoccupée reste protégée. |
| Travail au clavier, double panneau, petite fenêtre, Wayland, X11 et Windows | Même sélection initiale, accès aux corrections et au bilan, retour du focus au panneau d’origine. |

**Critère produit** — Lors d’un essai avec cinq personnes peu habituées au renommage par lots, viser au moins quatre réussites sans aide sur trois tâches successives, numéroter une série, résoudre une date absente puis annuler le lot. Leur demander avant validation combien de fichiers changeront et lesquels seront exclus. Une réponse erronée doit conduire à revoir le bilan.
