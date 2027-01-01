## Shared dialog actions
common-cancel = Annuler

## Rename (also used by inline rename)
rename-title = Renommer
rename-name-placeholder = Nom du fichier
rename-error-empty-name = Le nom ne peut pas être vide.
rename-error-already-exists = Un fichier ou un dossier portant déjà ce nom existe ici.
rename-error-case-only = Ce volume ignore la casse : renommez d’abord vers un autre nom.
rename-error-not-found = L’élément à renommer n’existe plus ou n’est plus accessible.
rename-error-access-denied = Le renommage est refusé. Vérifiez les autorisations de cet élément.
rename-error-invalid-name = Le renommage a échoué. Vérifiez le nom et réessayez.
rename-error-unavailable = Impossible de renommer cet élément pour le moment.
rename-error-task-failed = Le renommage a échoué. Réessayez.

## Copy/move conflicts.
conflict-skip-all = Tout ignorer
conflict-keep-all = Tout garder
conflict-replace-all = Tout remplacer

common-close = Fermer
common-retry = Réessayer
settings-title = Préférences
settings-shortcuts = Raccourcis clavier
settings-appearance = Apparence
settings-theme = Thèmes
theme-window-title = Thèmes
theme-color-vision = Vision des couleurs
theme-color-vision-description =
    Adapte les couleurs des icônes de fichiers et des états, dans tous les thèmes.
    Rouge-vert : protanomalie et deutéranomalie, où rouge, orange et vert se confondent.
    Bleu-jaune : tritanomalie, où bleu et vert, jaune et violet se confondent.
color-vision-typical = Standard
color-vision-red-green = Rouge-vert
color-vision-blue-yellow = Bleu-jaune
theme-follow-system = Suivre le mode du système
theme-follow-system-hint = Un thème pour le mode clair et un pour le mode sombre : Oxyde change en même temps que le système.
theme-system-light = Le système est en mode clair : Oxyde affiche le thème choisi pour ce mode.
theme-system-dark = Le système est en mode sombre : Oxyde affiche le thème choisi pour ce mode.
theme-system-unknown = Indisponible : le système n’indique pas s’il est en mode clair ou sombre.
theme-light-section = Thèmes clairs
theme-dark-section = Thèmes sombres
theme-light-mode = Mode clair
theme-dark-mode = Mode sombre
theme-current-mode = Mode actuel
theme-preview = Aperçu
theme-preview-light = Aperçu du mode clair : Oxyde reprend le thème du mode sombre à la fermeture de cette fenêtre.
theme-preview-dark = Aperçu du mode sombre : Oxyde reprend le thème du mode clair à la fermeture de cette fenêtre.
theme-use = Utiliser ce thème
theme-use-light = Utiliser en mode clair
theme-use-dark = Utiliser en mode sombre
theme-create-from = Créer un thème à partir de celui-ci…
theme-edit-command = Modifier…
theme-edit = Modifier « { $name } »
theme-intro = Un thème Oxyde tient en six couleurs. Toutes les autres en sont déduites : texte secondaire, bordures, survols, barres de défilement, ainsi que les contrastes minimaux qui gardent l’interface lisible.
theme-create = Créer à partir de « { $name } »
theme-delete = Supprimer
theme-delete-question = Supprimer le thème « { $name } » ? Cette action est définitive.
theme-unsaved-title = Modifications non enregistrées
theme-leave-question = Abandonner les modifications de « { $name } » ?
theme-discard = Abandonner
theme-save = Enregistrer
theme-name = Nom
theme-new-name = { $name } personnalisé
theme-color-background = Fond
theme-color-background-description = Panneau de fichiers inactif, quand l’affichage est divisé.
theme-color-active-background = Fond actif
theme-color-active-background-description = Panneau de fichiers actif et fenêtres secondaires.
theme-color-sidebar = Barre latérale
theme-color-sidebar-description = Barre latérale, barre de titre et barre d’onglets.
theme-color-surface = Surface
theme-color-surface-description = Menus, champs, en-têtes de fenêtre et onglet actif.
theme-color-text = Texte
theme-color-text-description = Texte principal ; le texte secondaire et les bordures en sont tirés.
theme-color-accent = Accent
theme-color-accent-description = Sélection, boutons principaux, focus et dossiers.
theme-picker-hint = Choisissez une couleur à gauche, puis réglez-la dans le carré et la bande des teintes, ou saisissez son code hexadécimal (#3d5af1 ou #fa0).
theme-contrast-low = Contraste du texte : { $ratio }:1. Visez au moins 4,5:1 pour qu’il reste lisible.
settings-scale = Échelle de l’interface
settings-scale-value = { $percentage } %
settings-scale-reset = Rétablir l’échelle à 100 %
settings-language = Langue
theme-dark = { $name } Sombre
theme-light = { $name } Clair
settings-files = Fichiers
settings-hidden = Fichiers cachés
settings-hidden-description = Afficher les fichiers et dossiers cachés ou commençant par un point
settings-system = Fichiers système
settings-system-description = Afficher les fichiers et dossiers marqués comme système par l’OS
settings-previews = Aperçus médias
settings-previews-description = Afficher les aperçus des fichiers dans les info-bulles de la liste
settings-space-viewer = Visionneuse (Espace)
settings-space-viewer-own = Visionneuse d’Oxyde
settings-space-viewer-path = Chemin d’une application à ajouter
settings-space-viewer-browse = Parcourir…
settings-space-viewer-remove = Retirer de la liste
settings-space-viewer-description = La barre d’espace ouvre l’élément sélectionné dans une fenêtre de la visionneuse, ou dans l’application choisie, qui reçoit son chemin. Les applications ajoutées, et les visionneuses rapides qu’Oxyde trouve installées, restent dans la liste pour passer de l’une à l’autre. Ce que l’application ne peut pas ouvrir, comme le contenu d’une archive, reste à la visionneuse.
settings-space-viewer-title = Choisir une application pour la barre d’espace
settings-space-viewer-accept = Choisir
settings-space-viewer-filter = Applications
settings-grid-thumbnails = Miniatures dans la vue grille
settings-grid-thumbnails-description = Afficher les miniatures des images directement dans les cartes
settings-about = À propos
settings-version = Version { $version }
settings-save-error = Préférences appliquées, mais sauvegarde impossible. Réessayez.
settings-load-error = Impossible de lire les préférences enregistrées. Les changements ne seront pas sauvegardés pour protéger ce fichier.

status-folders = { $count ->
    [one] { $number } dossier
   *[other] { $number } dossiers
    }
status-files = { $count ->
    [one] { $number } fichier
   *[other] { $number } fichiers
    }
view-details = Vue détaillée
view-grid = Vue grille
view-tiles = Vue tuiles
grid-card-size = Taille des éléments
grid-size-small = Petits éléments
grid-size-medium = Éléments moyens
grid-size-large = Grands éléments
grid-gallery = Mosaïque
selected-files = { $count ->
    [one] { $number } fichier sélectionné ({ $size })
   *[other] { $number } fichiers sélectionnés ({ $size })
    }
selected-folders = { $count ->
    [one] { $number } dossier sélectionné ({ $size })
   *[other] { $number } dossiers sélectionnés ({ $size })
    }
selected-mixed = { $folder_count ->
    [one] { $folders } dossier
   *[other] { $folders } dossiers
    } et { $file_count ->
    [one] { $files } fichier
   *[other] { $files } fichiers
    } sélectionnés ({ $size })
tooltip-type = Type : { $value }
tooltip-size = Taille : { $value }
tooltip-contains = Contenu : { $value }
tooltip-modified = Modifié le : { $value }
tooltip-permissions = Droits : { $value }
tooltip-location = Emplacement : { $value }
tooltip-original-location = Emplacement d’origine : { $value }
tooltip-deleted = Supprimé le : { $value }
cloud-status-online-only = Disponible en ligne uniquement
cloud-status-locally-available = Disponible localement
cloud-status-always-available = Toujours disponible hors connexion
cloud-status-sync-pending = Synchronisation en attente
cloud-status-syncing = Synchronisation en cours
cloud-keep-offline = Garder hors connexion
cloud-make-online-only = Rendre disponible en ligne uniquement
cloud-availability-failed = Impossible de modifier la disponibilité des éléments cloud

## Main interface and commands
menu-open = Ouvrir
menu-open-new-tab = Ouvrir dans un nouvel onglet
menu-open-terminal = Ouvrir dans la console
menu-open-terminal-windows = Ouvrir dans le Terminal
menu-pin-quick-access = Épingler à l’accès rapide
menu-unpin-quick-access = Désépingler de l’accès rapide
menu-add-favorite = Ajouter aux favoris
menu-remove-favorite = Retirer des favoris
menu-cut = Couper
menu-copy = Copier
menu-paste = Coller
menu-paste-into-folder = Coller dans le dossier
menu-rename = Renommer
menu-delete = Supprimer
menu-properties = Propriétés
menu-more-options = Plus d’options
menu-new-item = Nouveau
menu-new-empty-file = Fichier vide
menu-open-templates-folder = Ouvrir le dossier des modèles
menu-new-folder = Nouveau dossier
menu-new-file = Nouveau fichier
menu-duplicate-tab = Dupliquer l’onglet
menu-move-tab-to-new-window = Déplacer vers une nouvelle fenêtre
menu-new-window = Nouvelle fenêtre
menu-close-other-tabs = Fermer les autres onglets
menu-close-tabs-to-right = Fermer les onglets à droite
menu-close-tabs-to-left = Fermer les onglets à gauche
menu-close-duplicate-tabs = Fermer les onglets en double
menu-reopen-closed-tab = Rouvrir l’onglet fermé
menu-close-tab = Fermer l’onglet
menu-select-all = Tout sélectionner
menu-deselect-all = Tout désélectionner
menu-invert-selection = Inverser la sélection
column-name = Nom
column-type = Type
column-size = Taille
column-modified = Modifié le
column-permissions = Droits
file-type-folder = Dossier
file-type-file = Fichier
file-type-symlink = Lien symbolique
file-type-broken-link = Lien brisé
file-type-junction = Jonction
empty-filtered = Aucun élément ne correspond aux filtres.
folder-loading = Chargement du dossier…
folder-empty = Ce dossier est vide.
preview-loading = Chargement de l’aperçu…
operation-failed = Opération impossible
path-placeholder = Chemin d’accès
navigation-back = Précédent
navigation-forward = Suivant
navigation-refresh = Actualiser
navigation-undo = Annuler
navigation-redo = Rétablir
operation-copy = Copie
operation-move = Déplacement
operation-rename = Renommage
operation-delete = Suppression
operation-compress = Compression
operation-extract = Extraction
operation-extract-here = Extraire l’archive
operation-extract-to = Extraire vers…
operation-extract-to-title = Extraire vers
operation-extract-to-accept = Extraire
operation-new-folder = Nouveau dossier
operations-title = { $count ->
    [1] Opération ({ $count })
   *[other] Opérations ({ $count })
    }
operations-show-panel = Afficher les opérations
operations-queued = En attente
operations-calculating = Calcul en cours…
operations-running = En cours
operations-paused = En pause
operations-waiting = Réponse attendue
operations-answer = Répondre
operations-cancelled = Annulée
operations-completed = Terminée
operations-incomplete = Incomplète
operations-error = Échec
operations-to = Vers : { $path }
operations-from = Depuis : { $path }
operations-source-summary = { $count ->
    [1] { $name } et { $number } autre
   *[other] { $name } et { $number } autres
    }
operations-group-running = En cours
operations-group-finished = Terminées
operations-dismiss-finished = Retirer les terminées
operations-turbo = Turbo
operations-outcome-count = { $value } : { $number }
operations-items = { $count ->
    [1] { $done } / { $total } élément
   *[other] { $done } / { $total } éléments
    }
operations-found = { $count ->
    [one] { $number } élément trouvé
   *[other] { $number } éléments trouvés
    }
operations-remaining = Temps restant : { $seconds } s
operations-duration = Durée : { $duration }
operations-average = Moyenne : { $speed }
operations-speed-waiting = En attente
operations-finalizing = Finalisation…
operations-stage-writing = Écriture sur le disque…
operations-stage-writing-short = Écriture…
operations-stage-verifying = Vérification de la copie…
operations-stage-verifying-source = Vérification de la source…
operations-stage-verifying-short = Vérification… { $percent } %
operations-stage-removing-source = Suppression de la source…
operations-stage-removing-short = Suppression…
operations-verified = Vérifié : { $percent } %
operations-all-verified = Données vérifiées
operations-read-back = Relu : { $percent } %
operations-all-read-back = Copie relue
operations-pause = Pause
operations-resume = Reprendre
operations-stop = Annuler l’opération
operations-fast = Mode rapide activé. Cliquer pour passer en mode normal
operations-normal = Mode normal activé. Cliquer pour passer en mode rapide
operations-dismiss = Retirer
operations-empty = Aucune opération
name-filter-placeholder = Filtrer par nom…
filter-clear = Effacer
filter-clear-all = Effacer les filtres
filter-all = Tout
filter-custom = Personnalisé…
filter-keep = Conserver en changeant de dossier
filter-search-types = Rechercher un type
filter-from = Du
filter-to = Au
filter-min = Min.
filter-max = Max.
regex = Expression régulière
regex-help = Aide sur les expressions régulières
wildcards-help = Aide sur les jokers
pattern-space = Un espace
pattern-start = Au début
pattern-end = À la fin
pattern-group = Partie à reprendre avec $1, $2…
filter-title-name = Filtre sur le nom
filter-title-location = Filtre sur l’emplacement
filter-title-original-location = Filtre sur l’emplacement d’origine
filter-title-type = Filtre sur le type
filter-title-size = Filtre sur la taille
filter-title-permissions = Filtre sur les droits
filter-title-modified = Filtre sur la date de modification
filter-title-deleted = Filtre sur la date de suppression
filter-right-click = Clic droit pour filtrer
filter-summary-name = Nom : { $value }
filter-summary-text = Texte : { $value }
filter-hidden = { $count ->
    [one] { $number } masqué
   *[other] { $number } masqués
    }
undo-operation = Annuler : { $operation }
redo-operation = Rétablir : { $operation }

## Sidebar, filters and navigation errors
sidebar-pinned = Épinglés
sidebar-favorites = Favoris
sidebar-favorite-missing = Dossier introuvable : il a été déplacé ou supprimé, ou son disque n’est pas connecté.
sidebar-network = Réseau
sidebar-linux = Linux
# Platform name of the trash; `-trash` is aliased at load time.
-trash-windows = Corbeille
-trash-linux = Corbeille

sidebar-trash = { -trash }
sidebar-home = Dossier personnel
size-tiny = Minuscule (< 10 Ko)
size-small = Petit (10 Ko - 1 Mo)
size-medium = Moyen (1 Mo - 100 Mo)
size-large = Grand (100 Mo - 1 Go)
size-huge = Très grand (> 1 Go)
date-today = Aujourd’hui
date-yesterday = Hier
date-this-week = Cette semaine
date-last-week = La semaine dernière
date-older = Plus ancien
path-error-not-found = Ce dossier est introuvable ou n’est plus disponible.
path-error-access-denied = Dossier protégé (Droits administrateur requis)
path-error-access-denied-by-server = Le serveur refuse l’accès à ce dossier avec votre compte.
path-error-locked = Ce lecteur est verrouillé par BitLocker.
path-error-failed = Impossible d’ouvrir ce dossier. Vérifiez le chemin et réessayez.
path-error-server-no-answer = Le serveur n’a pas répondu à temps. Réessayez quand il sera joignable.
path-error-archive = Impossible de lire cette archive : elle est endommagée, incomplète ou d’un format non pris en charge.

## File operations
undo-failed = Annulation impossible : { $detail }
undo-copy-identity-changed = Cet élément ne correspond plus à la copie originale : { $detail }. Annuler est interrompu pour préserver vos fichiers.
undo-copy-unverified = L’historique ne permet pas de vérifier l’identité de cette copie : { $detail }. Les fichiers sont conservés.
undo-copy-last = La source n’existe plus ou a changé, cette copie est la dernière : { $detail }. Elle est conservée.
undo-overwrite-unavailable = Impossible d’annuler cette action : elle a remplacé des fichiers existants.
undo-archive-unavailable = Impossible d’annuler cette opération sur une archive.
undo-portable-unavailable = Les transferts vers un téléphone et les suppressions qui s’y font ne peuvent pas être annulés.
undo-closed-unavailable = Impossible d’annuler ce transfert : il comprend un dossier que seul un administrateur peut désormais ouvrir.
redo-failed = Rétablissement impossible : { $detail }
redo-copy-source-changed = La source a changé depuis la copie : { $detail }. Rétablir est interrompu pour préserver vos fichiers.
redo-copy-unverified = L’historique ne permet pas de vérifier cette copie : { $detail }. Relancez la copie depuis le dossier source.
prepare-failed = Préparation impossible : { $detail }
transfer-failed = Échec du transfert : { $detail }
drag-copy = Copier
drag-move = Déplacer
drag-choose-on-drop = Choisir au dépôt
drop-copy-here = Copier ici
drop-move-here = Déplacer ici
drop-extract-here = Extraire ici
new-folder-name = Nouveau dossier
new-folder-numbered = Nouveau dossier ({ $number })
create-link = Créer un lien
create-shortcut = Créer un raccourci
create-desktop-shortcut = Créer un raccourci sur le Bureau
paste-link = Coller comme lien
paste-shortcut = Coller le raccourci
drop-create-link-here = Créer un lien ici
drop-create-shortcut-here = Créer un raccourci ici
link-name = Lien vers { $name }
link-name-numbered = Lien vers { $name } ({ $number })
shortcut-name = { $name } - Raccourci
shortcut-name-numbered = { $name } - Raccourci ({ $number })
operation-new-link = Nouveau lien
operation-new-shortcut = Nouveau raccourci
pasted-image-name = Image collée
operation-paste-image = Collage d’image
paste-no-answer = L’application d’où vient la copie ne répond pas.
clipboard-busy = Une autre application occupe le presse-papiers. Réessayez.
paste-unreadable-for-phone = Ces fichiers ne peuvent pas être collés directement sur un téléphone. Collez-les d’abord dans un dossier de l’ordinateur.
paste-image-too-large = L’image copiée est trop volumineuse pour être collée.
paste-image-unreadable = L’image copiée n’a pas pu être lue. Copiez-la à nouveau.
paste-image-refused = Impossible de coller une image ici.
link-impossible = Impossible de créer ici un lien vers cet élément.
administrator-new-link = Créer un lien ici demande les droits d’administrateur.
administrator-new-shortcut = Créer un raccourci ici demande les droits d’administrateur.
undo-new-link-changed = L’élément ne correspond plus à celui qui a été créé : { $detail }. Annuler est interrompu pour préserver vos fichiers.
undo-new-link-unverified = L’historique ne permet pas de vérifier cet élément : { $detail }. Il a été conservé.
undo-new-link-missing = L’élément créé est introuvable : { $detail }. Annuler est interrompu sans supprimer d’autres éléments.
redo-new-link-conflict = Un élément existe déjà à cet emplacement : { $detail }. Rétablir ne le remplace pas.
redo-new-link-parent-missing = Le dossier parent est introuvable : { $detail }. Rétablir ne recrée pas les dossiers parents.
new-file-name = Nouveau fichier
new-file-numbered = Nouveau fichier ({ $number })
new-template-name = Nouveau { $type }
new-item-numbered = { $name } ({ $number })
native-menu-empty = Aucune commande disponible
native-menu-entry-gone = Windows ne propose plus cette commande ici
native-menu-pin-entry = Afficher dans le menu principal
native-menu-unpin-entry = Laisser dans Plus d’options
native-menu-failed = Chargement du menu natif échoué : { $detail }
shell-name-unaddressable = Le Shell de Windows ne peut pas traiter un élément dont le nom se termine par un point ou une espace : { $path }
native-menu-timeout = Le menu système ne répond pas
drag-items = { $count ->
    [one] { $number } élément
   *[other] { $number } éléments
    }

native-menu-loading = Chargement du menu…
local-drive = Disque local ({ $drive })
disc-drive = Lecteur CD/DVD ({ $drive })
unlabeled-volume = Volume de { $size }
volume-name-local = Ce nom n’est utilisé que dans Oxyde : le disque n’est pas modifié, et les autres systèmes et applications continuent de le nommer comme avant. Videz le champ pour retrouver le nom d’origine.
unknown-item = Inconnu
menu-expand-all = Développer tout
menu-collapse-all = Réduire tout
menu-copy-path = Copier le chemin
menu-copy-image = Copier l’image

sidebar-collapse-all = Réduire tout
sidebar-scroll-top = Retourner en haut
sidebar-collapse = Réduire le panneau
sidebar-expand = Agrandir le panneau

settings-windows-icons = Icônes Windows
settings-windows-icons-description = Utiliser les icônes Windows des fichiers et dossiers.

settings-checkboxes = Cases à cocher de sélection
settings-checkboxes-description = Sélectionner plusieurs éléments sans maintenir Ctrl.
settings-action-bar = Barre d'actions unique
settings-action-bar-description = Afficher une seule barre d'actions sous la barre de titre, pour le volet actif.
settings-action-bar-small = Petite
settings-action-bar-medium = Moyenne
settings-action-bar-large = Grande

settings-permissions-column = Colonne Droits
settings-permissions-column-description = Afficher les droits d’accès en octal dans la vue liste.

settings-path-tracking = Suivi du chemin
settings-path-tracking-description = Déplier les dossiers parents et révéler le dossier actif dans la barre latérale.

settings-date-format = Format des dates
date-format-us = États-Unis (MM/JJ/AAAA)
date-format-european = Européen (JJ/MM/AAAA)
date-format-iso = ISO 8601 (AAAA-MM-JJ)
settings-network = Voisinage réseau
settings-network-description = Afficher le voisinage réseau dans le panneau gauche.
settings-system-integration = Intégration système
settings-default-file-manager = Gestionnaire de fichiers par défaut
settings-default-file-manager-description = Quand une autre application ouvre un dossier, ou propose « Afficher dans le dossier », c’est Oxyde qui l’affiche. L’icône du gestionnaire de fichiers dans le dock ouvre toujours celui du système.
settings-default-file-manager-description-windows = Quand une autre application ouvre un dossier, ou propose « Afficher dans le dossier », c’est Oxyde qui l’affiche, comme pour le raccourci Windows+E. Les applications qui lancent elles-mêmes l’Explorateur de fichiers l’ouvrent toujours.
settings-default-file-manager-error = Impossible de changer le gestionnaire de fichiers par défaut.
shell-open-in-oxyde = Ouvrir dans Oxyde
settings-file-chooser = Fenêtres Ouvrir et Enregistrer
settings-file-chooser-description = Quand une autre application demande un fichier à ouvrir ou un endroit où enregistrer, la fenêtre est celle d’Oxyde. Les applications qui dessinent leur propre fenêtre la gardent.
settings-file-chooser-windows = Fenêtres Ouvrir et Enregistrer (expérimental)
settings-file-chooser-description-windows = Quand une autre application demande un fichier à ouvrir ou un endroit où enregistrer, la fenêtre est celle d’Oxyde. Les applications qui ajoutent leurs propres options à cette fenêtre, celles lancées en administrateur et les applications 32 bits gardent celle de Windows.
settings-file-chooser-error = Impossible de changer les fenêtres Ouvrir et Enregistrer.
file-chooser-title = Ouvrir un fichier
file-chooser-folder-title = Sélectionner un dossier
file-chooser-select = Sélectionner
file-chooser-save-title = Enregistrer un fichier
file-chooser-save-files-title = Enregistrer des fichiers
file-chooser-save = Enregistrer
file-chooser-name = Nom
file-chooser-type = Type
file-chooser-name-placeholder = Nom du fichier
file-chooser-replace-title = { $count ->
    [one] Remplacer le fichier
   *[other] Remplacer les fichiers
}
file-chooser-replace-prompt = { $count ->
    [one] Un fichier nommé « { $name } » existe déjà. Voulez-vous le remplacer ?
   *[other] { $number } fichiers existent déjà. Voulez-vous les remplacer ?
}
file-chooser-replace-location = { $count ->
    [one] Il se trouve dans « { $folder } ».
   *[other] Ils se trouvent dans « { $folder } ».
}
file-chooser-replace-warning = { $count ->
    [one] Le remplacer écrase son contenu.
   *[other] Les remplacer écrase leur contenu.
}

settings-region-language = Région & langue
settings-performance = Performances
settings-turbo = Mode Turbo
settings-data = Données de l’application
settings-clear-cache = Effacer le cache
settings-reset-preferences = Réinitialiser les préférences

title-new-panel = Nouveau panneau à droite
title-tools = Recherche
tool-sizes = Calculer les tailles
tool-sizes-description =
    Recommandé uniquement sur un SSD interne.
    Lit tous les sous-dossiers du dossier ouvert, ce qui peut ralentir les autres tâches.
    Reste actif, sauf en passant sur un disque dur, un lecteur externe ou un serveur.
tool-search = Recherche avancée
quick-search = Recherche rapide
quick-search-title = « { $query } » dans { $folder }
search-title = Rechercher « { $query } » dans { $folder }
search-title-all = Rechercher dans { $folder }
search-criterion-content = Contenu : { $value }
search-criterion-this-folder = Sans les sous-dossiers
search-criterion-archives = Archives comprises
quick-search-running = Recherche en cours…
quick-search-limited = Limite de { $number } résultats atteinte
quick-search-empty = Aucun résultat
quick-search-failed = Impossible d’effectuer la recherche
quick-search-close = Fermer la recherche
open-file-location = Ouvrir l’emplacement du fichier
column-location = Emplacement
column-state = État
tool-duplicates = Rechercher les doublons
batch-rename = Renommer par lots…
batch-heading = Renommer par lots
batch-single = Renommer cet élément
batch-show-rules = Afficher les règles
batch-hide-rules = Masquer les règles
batch-rules = Règles
batch-add-rule = Ajouter une règle
batch-no-rule = Aucune règle. Ajoutez-en une pour changer les noms.
batch-move-up = Monter la règle
batch-move-down = Descendre la règle
batch-delete-rule = Supprimer la règle
batch-rule-error = Expression invalide : { $error }
batch-replace = Remplacer
batch-add-text = Ajouter du texte
batch-remove-text = Retirer du texte
batch-case = Modifier la casse
batch-clean = Nettoyer
batch-compose = Composer le nom
batch-number = Numéroter
batch-pad = Compléter les nombres
batch-numbers = Nombres
batch-numbers-all = Tous les nombres
batch-numbers-first = Le premier nombre
batch-numbers-last = Le dernier nombre
batch-pad-summary = { $numbers }, { $digits } chiffres
batch-find = Rechercher
batch-with = Remplacer par
batch-match-case = Respecter la casse
batch-all = Toutes les occurrences
batch-text = Texte
batch-new-name = Nom composé
batch-place = Emplacement
batch-position = Position
batch-count = Caractères
batch-remove-what = Retirer
batch-case-choice = Casse
batch-at-start = Au début
batch-at-end = À la fin
batch-at-position = À la position
batch-at-position-from-end = À la position depuis la fin
batch-remove-at = Des caractères à une position
batch-remove-at-summary = { $count ->
    [one] { $count } caractère à la position { $position }
   *[other] { $count } caractères à la position { $position }
    }
batch-prefix = Le préfixe
batch-suffix = Le suffixe
batch-first = Les premiers caractères
batch-last = Les derniers caractères
batch-before-text = Tout jusqu’à
batch-after-text = Tout à partir de
batch-lower = minuscules
batch-upper = MAJUSCULES
batch-title-case = Initiale À Chaque Mot
batch-sentence-case = Première lettre seulement
batch-clean-note = Retire les espaces en trop, au début, à la fin et entre les mots.
batch-separators-to-spaces = Remplacer _ et . par des espaces
batch-remove-accents = Retirer les accents
batch-clean-spaces = Espaces en trop
batch-clean-separators = séparateurs
batch-clean-accents = accents
batch-quoted = « { $text } »
batch-nothing-to-find = Rien à rechercher
batch-no-text = Aucun texte
batch-under-condition = sous condition
batch-insert-field = Insérer un champ
batch-previous = Nom reçu
batch-counter = Compteur
batch-today = Date du jour
batch-start = Départ
batch-step = Pas
batch-digits = Chiffres
batch-counter-style = Style
batch-auto = Auto
batch-format = Format
batch-custom-format = Personnalisé
batch-pattern = Motif
batch-pattern-help = AAAA année, AA année courte, MM mois, JJ jour, hh heure, mm minute, ss seconde
batch-if-missing = Si la valeur manque
batch-flag = Signaler le fichier
batch-skip = Ignorer la règle
batch-fixed-text = Texte fixe
batch-coverage = { $count ->
    [one] Présent dans { $number } fichier sur { $total }
   *[other] Présent dans { $number } fichiers sur { $total }
    }
batch-family-file = Fichier
batch-family-photo = Photo et vidéo
batch-family-audio = Musique
batch-family-document = Document
batch-stem = Nom sans extension
batch-extension = Extension
batch-parent = Dossier parent
batch-size = Taille
batch-modified = Date de modification
batch-created = Date de création
batch-taken = Date de prise de vue
batch-width = Largeur
batch-height = Hauteur
batch-dimensions = Dimensions
batch-megapixels = Mégapixels
batch-orientation = Orientation
batch-make = Marque
batch-camera = Appareil
batch-lens = Objectif
batch-iso = Sensibilité ISO
batch-focal = Focale
batch-aperture = Ouverture
batch-exposure = Temps de pose
batch-rating = Note
batch-keywords = Mots-clés
batch-copyright = Droits d’auteur
batch-title = Titre
batch-artist = Artiste
batch-album = Album
batch-album-artist = Artiste de l’album
batch-track = Piste
batch-disc = Disque
batch-year = Année
batch-genre = Genre
batch-duration = Durée
batch-author = Auteur
batch-pages = Pages
batch-kind = Type
batch-landscape = paysage
batch-portrait = portrait
batch-square = carré
batch-add-condition = Ajouter une condition
batch-condition = Seulement si
batch-every = Toutes
batch-any = Au moins une
batch-remove-condition = Retirer la condition
batch-otherwise = Sinon, écrire
batch-add-otherwise = Ajouter un « Sinon »
batch-remove-otherwise = Retirer le « Sinon »
batch-is-present = est présent
batch-is-absent = est absent
batch-equals = est égal à
batch-contains = contient
batch-excludes = ne contient pas
batch-starts-with = commence par
batch-ends-with = finit par
batch-at-least = est au moins
batch-below = est inférieur à
batch-is-file = est un fichier
batch-is-folder = est un dossier
batch-options = Options
batch-applies-to = S’applique à
batch-scope = Nom sans l’extension
batch-last-suffix = Nom sans le dernier suffixe
batch-full = Nom complet
batch-ext = Extension seulement
batch-as-options = Comme les options
batch-numbering-order = Ordre des numéros
batch-order-list = Ordre de la liste
batch-order-name = Nom actuel
batch-per-folder = Recommencer dans chaque dossier
batch-descending = Ordre décroissant
batch-link-files = Garder ensemble les fichiers associés (RAW, JPEG, XMP)
batch-number-duplicates = Ajouter un numéro aux doublons
batch-windows-names = Noms compatibles avec Windows
batch-ruleset = Recettes
batch-recipe = Recette
batch-new-recipe = Nouvelle recette
batch-photo = Photos par date
batch-audio = Pistes d’un album
batch-save = Enregistrer « { $name } »
batch-save-as = Enregistrer sous…
batch-save-recipe = Enregistrer la recette
batch-delete = Supprimer « { $name } »
batch-recipe-name = Nom de la recette
batch-recipe-exists = Une recette nommée « { $name } » existe déjà. Voulez-vous la remplacer ?
batch-import = Importer…
batch-import-title = Importer une recette
batch-import-accept = Importer
batch-export = Exporter…
batch-export-title = Exporter la recette
batch-export-accept = Exporter
batch-unread = Recette illisible : { $error }
batch-unsaved = Recette non exportée : { $error }
batch-add-to-list = Ajouter à la liste
batch-add = Ajouter
batch-add-files = Ajouter des fichiers…
batch-add-folders = Ajouter des dossiers…
batch-add-folder-files = Ajouter les fichiers d’un dossier…
batch-add-folder-content = Ajouter un dossier et tout son contenu…
batch-add-content = { $count ->
    [one] Ajouter son contenu
   *[other] Ajouter leur contenu
    }
batch-clear = Vider la liste
batch-was-reset = Règles, options et corrections réinitialisées. La liste n’a pas changé.
batch-clear-manual = { $count ->
    [one] Vider la liste efface { $number } correction saisie à la main.
   *[other] Vider la liste efface { $number } corrections saisies à la main.
    }
batch-empty = Déposez ici des fichiers ou des dossiers, ou utilisez « Ajouter à la liste ».
batch-pending = { $count ->
    [one] { $number } nouvel élément sélectionné. L’ajouter à la liste ?
   *[other] { $number } nouveaux éléments sélectionnés. Les ajouter à la liste ?
    }
batch-keep-list = Garder la liste
batch-refused = La sélection n’a pas été reprise : elle contient des éléments qui ne peuvent pas être renommés ici.
batch-known = { $count ->
    [one] { $number } élément était déjà dans la liste.
   *[other] { $number } éléments étaient déjà dans la liste.
    }
batch-not-added = { $count ->
    [one] { $number } élément n’a pas pu être lu.
   *[other] { $number } éléments n’ont pas pu être lus.
    }
batch-hidden-skipped = { $count ->
    [one] { $number } élément caché n’a pas été ajouté, comme le volet le masque.
   *[other] { $number } éléments cachés n’ont pas été ajoutés, comme le volet les masque.
    }
batch-before = Nom actuel
batch-after = Nouveau nom
batch-excluded-row = Non renommé
batch-manual = Manuel
batch-manual-help = Nom saisi à la main : les règles ne le changent plus.
batch-adapted = Adapté
batch-adapted-help = Des caractères interdits dans un nom de fichier ont été remplacés.
batch-fallback-help = { $field } : valeur absente, remplacée par { $other }.
batch-correct = Corriger le nom
batch-recompute = Reprendre le nom des règles
batch-steps = Voir les étapes
batch-steps-title = Étapes du nom
batch-step-otherwise = sinon
batch-step-not-met = condition non remplie
batch-step-skipped = valeur absente, règle ignorée
batch-check = Cocher
batch-uncheck = Décocher
batch-remove = Retirer de la liste
batch-copy-names = Copier les noms (actuel, nouveau)
batch-paste-names = Coller des noms
batch-import-names = Importer des noms…
batch-import-names-title = Importer une liste de noms
batch-names-ignored = { $count ->
    [one] { $number } ligne de la liste ne correspond à aucun fichier : elle a été ignorée.
   *[other] { $number } lignes de la liste ne correspondent à aucun fichier : elles ont été ignorées.
    }
batch-names-short = { $count ->
    [one] { $number } fichier n’a pas reçu de nom de la liste.
   *[other] { $number } fichiers n’ont pas reçu de nom de la liste.
    }
batch-filter-all = Tous
batch-filter-changed = Modifiés
batch-filter-unchanged = Inchangés
batch-filter-problems = À corriger
batch-filter-excluded = Décochés
batch-filter-fallback = Valeur de secours
batch-filter-adapted = Adaptés
batch-filter-manual = Saisis à la main
batch-unreadable = Élément illisible.
batch-folder-unreadable = Dossier illisible.
batch-missing-field = { $field } : valeur absente
batch-unsupported = { $field } : non lu dans ce type de fichier
batch-read-failed = { $field } : lecture impossible
batch-invalid-name = Nom interdit
batch-too-long = Nom trop long
batch-overflow = Compteur trop grand
batch-underflow = Compteur sous zéro
batch-keep-extension = Garder l’extension « { $suffix } » : fichier associé
batch-duplicate = Même nom que « { $name } »
batch-occupied = Ce nom existe déjà dans le dossier
batch-case-only = Seule la casse change, et ce volume ne la distingue pas
batch-case-only-detail = Ce volume, comme FAT ou exFAT, ne distingue pas les majuscules des minuscules : l’ancien et le nouveau nom y sont le même nom, et Linux ne changerait rien. Passez d’abord par un autre nom, par exemple avec un second lot.
batch-unprotected = Ce volume ne peut pas renommer sans risque d’écraser un fichier
batch-unprotected-detail = Sur ce volume (NFS, sshfs, NTFS par ntfs-3g…), Linux ne peut pas garantir qu’un fichier apparu entre-temps sous le nouveau nom ne sera pas écrasé. Le renommage en lot ne prend pas ce risque : renommez ces éléments un par un.
batch-cycle = Échange de noms impossible en un seul lot
batch-vanished = Élément introuvable
batch-reading = Lecture des fichiers : { $done } sur { $total }
batch-publishing = Renommage : { $done } sur { $total }
batch-problems = { $count ->
    [one] { $number } nom à corriger
   *[other] { $number } noms à corriger
    }
batch-rule-to-fix = Une règle est à corriger
batch-ready = { $count ->
    [one] { $number } nom change sur { $total }
   *[other] { $number } noms changent sur { $total }
    }
batch-apply = { $count ->
    [one] Renommer { $number } élément
   *[other] Renommer { $number } éléments
    }
batch-stop = Arrêter
batch-extensions = { $count ->
    [one] L’extension de { $number } fichier va changer. Le format du fichier, lui, reste le même.
   *[other] L’extension de { $number } fichiers va changer. Le format des fichiers, lui, reste le même.
    }
batch-confirm = Renommer quand même
batch-failed = Le renommage a été interrompu par une erreur.
batch-stopped = Renommage arrêté.
batch-restored = { $count ->
    [0] Aucun nom n’a changé.
    [one] { $number } nom a été remis comme avant.
   *[other] { $number } noms ont été remis comme avant.
    }
batch-left = { $count ->
    [one] { $number } élément a gardé son nouveau nom :
   *[other] { $number } éléments ont gardé leur nouveau nom :
    }
batch-stale = l’élément a changé depuis l’aperçu
batch-done = { $count ->
    [one] { $number } élément renommé
   *[other] { $number } éléments renommés
    }
batch-undo = Annuler le renommage

tabs-new-tab = Nouvel onglet

date-this-month = Ce mois-ci
date-group-count = { $count ->
    [one] { $number } élément
   *[other] { $number } éléments
}

menu-sort-by = Trier par
menu-filter-by = Filtrer par
menu-sort-ascending = Croissant
menu-sort-descending = Décroissant
menu-sort-extension = Extension
drive-eject = Éjecter
drive-mount = Monter
drive-unmount = Démonter
drive-format = Formater…
map-network-drive = Connecter un lecteur réseau
disconnect-network-drive = Déconnecter un lecteur réseau
disconnect-this-network-drive = Déconnecter le lecteur réseau
network-force-prompt = Des fichiers sont ouverts ou des opérations sont en cours sur { $drive }. Forcer la déconnexion peut interrompre une copie ou entraîner la perte de modifications non enregistrées. Voulez-vous continuer ?
network-force-action = Forcer la déconnexion
network-category = Catégorie
tooltip-network-category = Catégorie : { $value }
tooltip-network-workgroup = Groupe de travail : { $value }
tooltip-network-location = Emplacement réseau : { $value }
network-workgroup = Groupe de travail
network-location = Emplacement réseau
network-computer = Ordinateur
network-other-devices = Autres périphériques
network-service = Partage { $protocol }
network-drive-failed = Impossible de modifier la connexion réseau. { $detail }
open-item-failed = Impossible d’ouvrir cet élément. { $detail }
network-map-description = À quel dossier réseau voulez-vous vous connecter ?
network-map-hint = Spécifiez la lettre du lecteur et le dossier auquel vous souhaitez vous connecter.
network-disconnect-description = Sélectionnez les lecteurs réseau à déconnecter, puis cliquez sur Déconnecter.
network-letter = Lecteur
network-folder = Dossier
network-username = Utilisateur
network-password = Mot de passe
network-reconnect = Se reconnecter à l’ouverture de session
network-finish = Terminer
network-disconnect = Déconnecter
network-no-drives = Aucun lecteur réseau trouvé.
network-no-letter = Aucune lettre de lecteur disponible.
network-invalid-path = Saisissez un chemin réseau valide, par exemple \\serveur\partage.
network-connected = Lecteur réseau connecté avec succès.
network-disconnected = Lecteurs réseau déconnectés avec succès.
network-working = Opération en cours…
network-loading = Chargement des lecteurs…
remote-login-title = Authentification requise
remote-system-login-title = Entrer les informations d’identification réseau
remote-system-login-message = Entrez vos informations d’identification pour vous connecter à : { $detail }
remote-credential-conflict = Windows est déjà connecté à { $detail } avec un autre nom d’utilisateur. Déconnectez ses lecteurs réseau ou fermez la session Windows, puis réessayez.
remote-password-not-saved = La connexion est établie, mais le mot de passe n’a pas pu être enregistré. { $detail }
remote-question-title = Confirmation requise
forget-recent-server = Retirer des serveurs récents
remote-domain = Domaine
remote-anonymous = Se connecter anonymement
remote-remember-never = Oublier le mot de passe immédiatement
remote-remember-session = Retenir le mot de passe jusqu’à la déconnexion
remote-remember-always = Retenir indéfiniment
remote-retry = Identifiants refusés. Réessayez.
remote-connect = Se connecter
remote-connect-failed = Impossible de se connecter à cet emplacement.
remote-connect-failed-toast = Connexion impossible : { $detail }
archive-password-title = Archive protégée
archive-password-prompt = « { $name } » est protégée par un mot de passe.
archive-password-wrong = Mot de passe incorrect. Réessayez.
archive-password-unlock = Déverrouiller
archive-password-required = Cette archive est protégée par un mot de passe.
archive-password-rejected = Le mot de passe de cette archive est incorrect.
archive-protection-none = Aucun mot de passe
archive-protection-password = Protégé par mot de passe
archive-password-confirm = Confirmer
archive-password-empty = Saisissez un mot de passe.
archive-password-mismatch = Les mots de passe ne correspondent pas.
archive-password-too-long = Le mot de passe est trop long.
open-with = Ouvrir avec
open-with-other = Autre application…
open-with-prompt = Choisissez une application pour ouvrir « { $name } ».
open-with-prompt-many = Choisissez une application pour ouvrir { $count } fichiers.
open-with-always = Toujours utiliser pour ce type de fichier
open-with-recommended = Applications recommandées
open-with-related = Applications associées
open-with-other-applications = Autres applications
open-with-none = Aucune application ne peut ouvrir ces fichiers.
open-with-loading = Chargement des applications…
open-with-search = Rechercher une application…
open-with-default = Par défaut
drive-eject-failed = Impossible d’éjecter le lecteur. Il est peut-être utilisé par une autre application. { $detail }
drive-unmount-failed = Impossible de démonter le volume. Il est peut-être utilisé par une autre application. { $detail }
drive-format-failed = Impossible d’ouvrir Disques pour formater le volume. { $detail }
drive-format-disk-management-failed = Impossible d’ouvrir la Gestion des disques. { $detail }
format-title = Formater { $drive }
format-reading = Lecture du lecteur…
format-read-failed = Impossible de lire le lecteur.
format-volume-description = { $scheme ->
        [none] Volume de { $size }
       *[other] Partition { $scheme } de { $size }
    } · { $system }
format-write-protected = Le support est protégé en écriture : il ne peut pas être formaté.
format-layout-free = Non alloué
format-layout-partition = Partition
format-usage = Usage
format-usage-universal = Universel
format-usage-universal-hint = Windows, macOS, Linux et la plupart des appareils récents, fichiers de toute taille.
format-usage-devices = Appareils
format-usage-devices-hint = Autoradios, téléviseurs, consoles, imprimantes 3D, BIOS : lu partout, fichiers de 4 Go au plus.
format-usage-windows = Windows
format-usage-windows-hint = Windows seulement, avec permissions et journal ; macOS le lit sans y écrire.
format-usage-custom = Personnalisé
format-exfat-hint = Fichiers de toute taille, lu par Windows, macOS, Linux et la plupart des appareils récents.
format-fat32-hint = Lu partout, fichiers de 4 Go au plus.
format-ntfs-hint = Permissions et journal pour Windows ; macOS le lit sans y écrire.
format-fat32-large = écrit par Oxyde
format-file-system = Système de fichiers
format-cluster = Unité d’allocation
format-cluster-default = Par défaut ({ $size })
format-label = Nom du volume
format-label-too-long = { $system } limite le nom à { $limit } caractères.
format-label-character = { $system } n’accepte pas « { $character } » dans un nom.
format-quick = Formatage rapide
format-full-hint = Sans formatage rapide, chaque secteur est écrit : cela peut prendre longtemps.
format-verify = Vérifier la capacité réelle
format-verify-hint = Écrit puis relit des blocs sur tout le volume, pour repérer une clé contrefaite qui annonce plus qu’elle ne contient. Compte jusqu’à une minute sur une clé lente.
format-warning = Toutes les données de { $drive } seront effacées.
format-partitions = Partitions
format-partitions-keep = Garder celles du disque
format-partitions-keep-note = ce volume
format-partitions-mbr = Une seule, en MBR
format-partitions-gpt = Une seule, en GPT
format-partitions-mbr-hint = Lu par tous les appareils, jusqu’à 2 To.
format-partitions-gpt-hint = Au-delà de 2 To ; certains appareils anciens ne le lisent pas.
format-partitions-reset-note = tout le disque
format-disk-warning = Toutes les données du disque { $disk } seront effacées.
format-action = Formater
format-force-action = Formater quand même
format-in-use = Le volume est ouvert dans : { $applications }. Fermez ces programmes, ou formatez quand même : ce qu’ils n’ont pas enregistré sur le volume sera perdu.
format-in-use-unknown = Un programme qu’Oxyde ne peut pas identifier utilise le volume. Fermez-le, ou formatez quand même : ce qu’il n’a pas enregistré sur le volume sera perdu.
operation-format = Formatage
toast-format-completed = Volume formaté
format-failed-title = Formatage interrompu
format-failed-heading = Le volume n’a pas pu être formaté.
format-failed-hint = Le volume peut être resté sans système de fichiers : formatez-le de nouveau.
format-failure-busy = Des programmes utilisent le volume. Fermez leurs fichiers, puis recommencez.
format-failure-write-protected = Le support est protégé en écriture.
format-failure-no-media = Le support ne répond plus ou a été retiré.
format-failure-access-denied = Windows a refusé l’accès au volume.
format-failure-replaced = Le lecteur n’est plus celui que la fenêtre montrait. Rouvrez Formater.
format-failure-size = La taille du volume ne convient pas à ce système de fichiers ou à cette unité d’allocation.
format-failure-label = Ce nom ne convient pas au système de fichiers choisi.
format-failure-capacity = Le support ne conserve que { $usable } sur les { $total } qu’il annonce : c’est sans doute une clé contrefaite. Ce qui serait écrit au-delà serait perdu.
drive-holders = Ouvert dans : { $applications }.
drive-mount-failed = Impossible de monter le volume. { $detail }
drive-mount-hibernated = Windows n’a pas été complètement arrêté (veille prolongée ou démarrage rapide) : ce volume reste verrouillé. Arrêtez complètement Windows, puis réessayez.
drive-shares-nothing = Cet appareil ne partage aucun fichier. Déverrouillez-le, puis autorisez le transfert de fichiers sur son écran : dans les réglages USB sur Android, avec « Se fier » ou « Autoriser » sur un iPhone. Si rien ne change, rebranchez-le.
drive-held = Cet appareil est déjà ouvert dans { $detail }, et ne sert qu’un programme à la fois. Quittez ce programme, puis réessayez.
volume-password-title = Volume chiffré
volume-password-prompt = « { $name } » est chiffré. Saisissez son mot de passe pour l’ouvrir.
volume-password-hidden = Ouvrir le volume caché de VeraCrypt
volume-password-label = Mot de passe de « { $name } »
volume-password-not-saved = Le volume est ouvert, mais son mot de passe n’a pas pu être enregistré. { $detail }
volume-password-no-session = Le volume est ouvert, mais votre trousseau de mots de passe ne peut rien retenir pour la seule session. Pour enregistrer ce mot de passe, choisissez « Retenir indéfiniment ».
volume-locked = Verrouillé
drive-no-file-system = Le mot de passe est correct, mais ce volume ne contient aucun système de fichiers à ouvrir directement.
drive-unlock-window-failed = Impossible d’ouvrir la fenêtre de déverrouillage de Windows. { $detail }

compression-fast = Rapide
compression-normal = Équilibrée
compression-best = Maximale
compress = Compresser
compression = Compression
compression-format = Format

disk-image-mount = Monter
disk-image-unmount = Démonter
disk-image-mount-failed = Impossible de monter l’image. { $detail }
disk-image-unmount-failed = Impossible de démonter l’image. { $detail }
disk-image-open-failed = Impossible d’ouvrir l’image. { $detail }
disk-image-busy = Une opération de fichiers utilise encore cette image.
disk-image-no-volume = Aucun volume accessible n’a été attribué à cette image.
volume-change-in-progress = Un lecteur ou une image est déjà en cours de montage ou d’éjection.

advanced-search-for = Nom
advanced-search-for-placeholder = *.pdf ou rapport
advanced-search-in = Dossier
advanced-choose-folder = Choisir un dossier…
advanced-choose-folder-title = Choisir le dossier où chercher
advanced-choose-folder-accept = Choisir
advanced-search-subfolders = Sous-dossiers
advanced-search-in-archives = Archives
advanced-find-text = Contenu
advanced-find-text-placeholder = Texte dans les fichiers non binaires
advanced-case-sensitive = Respecter la casse
advanced-ignore-accents = Ignorer les accents
advanced-reset = Réinitialiser
advanced-search = Rechercher
advanced-section-location = Emplacement
advanced-section-filters = Filtres
pattern-any-sequence = Une suite quelconque
pattern-one-char = Un caractère quelconque
pattern-literal-dot = Un point
pattern-digit = Un chiffre
pattern-one-or-more = Une fois ou plus
pattern-optional = Facultatif
pattern-either-or = L’un ou l’autre
pattern-one-of = Un caractère parmi
pattern-none-of = Tout sauf ceux-ci
pattern-count = Exactement n fois
advanced-size = Taille
advanced-date = Modifié le
advanced-min = Min
advanced-max = Max
advanced-invalid = Vérifiez les expressions, les tailles et les dates (AAAA-MM-JJ).
advanced-date-placeholder = AAAA-MM-JJ
advanced-weekdays = Lun Mar Mer Jeu Ven Sam Dim
advanced-months = janvier février mars avril mai juin juillet août septembre octobre novembre décembre

duplicate-locations = Emplacements de recherche
duplicate-settings = Paramètres de recherche
duplicate-name = Nom
duplicate-size = Taille
duplicate-content = Contenu (lent)
duplicate-folders = Dossiers
duplicate-drives = Lecteurs
duplicate-open-tab = Onglet ouvert
duplicate-add-folder = Ajouter un dossier…
duplicate-add-folder-title = Ajouter un dossier à la recherche
duplicate-add-folder-accept = Ajouter
duplicate-remove-folder = Retirer de la liste
duplicate-warning = Sélectionner plusieurs lecteurs peut ralentir considérablement la recherche.
duplicate-empty = Aucun doublon trouvé.
duplicate-scanning = Parcours des fichiers : { $current }
duplicate-hashing = Comparaison du contenu : { $current } / { $total }
duplicate-groups = { $groups ->
    [one] { $group_count } groupe de doublons
   *[other] { $group_count } groupes de doublons
    }
duplicate-files = { $file_count ->
    [one] { $file_number } fichier
   *[other] { $file_number } fichiers
    }
duplicate-unreadable = { $count ->
    [one] { $number } fichier n’a pas pu être lu et n’a pas été comparé.
   *[other] { $number } fichiers n’ont pas pu être lus et n’ont pas été comparés.
    }
duplicate-online-only = { $count ->
    [one] { $number } fichier disponible en ligne uniquement n’a pas été comparé.
   *[other] { $number } fichiers disponibles en ligne uniquement n’ont pas été comparés.
    }
duplicate-size-range = { $min } – { $max }
duplicate-disk = Disque #{ $disk }
duplicate-tab-title = Doublons
duplicate-searched-in = Doublons dans { $folders }
duplicate-skip-managed = Ignorer les dossiers système et d’applications
duplicate-skip-hard-links = Ignorer les liens physiques
results-edit = Modifier…
results-stop = Arrêter
results-show-all = Tout afficher
results-show-all-description = Cherche à nouveau, sans limite. Chaque million de résultats occupe au moins 500 Mo de mémoire.
results-stopped = Recherche arrêtée.
results-folders = Dossiers
results-filter = Filtrer les résultats…
duplicate-column-copies = Copies
duplicate-common-folder = Emplacement commun
results-searched-folder = (dossier de départ)
duplicate-several-locations = (plusieurs emplacements)
duplicate-single-file = un seul fichier
duplicate-single-file-hint = Plusieurs noms d’un même fichier sur le disque (liens physiques) : en supprimer un ne libère aucune place.
duplicate-copies-of = { $count ->
    [one] { $number } copie de { $size }
   *[other] { $number } copies de { $size }
    }
duplicate-names-of = { $count ->
    [one] { $number } nom pour un seul fichier de { $size }
   *[other] { $number } noms pour un seul fichier de { $size }
    }
results-ignored = Ignoré : { $folder }
results-ignored-hint = Les résultats de ce dossier sont masqués. Cliquez pour les afficher à nouveau.
results-no-folders = Tous les résultats sont directement dans le dossier de départ.
duplicate-ignored-hint = Les copies de ce dossier ne comptent pas : un groupe ne reste que s’il en a une ailleurs. Cliquez pour les compter à nouveau.
duplicate-no-folders = Toutes les copies sont directement dans le dossier de départ.
duplicate-groups-shown = { $groups ->
    [one] { $shown } sur { $group_count } groupe de doublons
   *[other] { $shown } sur { $group_count } groupes de doublons
    }
duplicate-group-files = Fichiers du groupe « { $name } »
duplicate-lost-file = « { $name } » n’est plus dans { $folder }
duplicate-changed-file = « { $name } » a été modifié dans { $folder }
duplicate-lost-files = { $count ->
    [one] { $number } fichier de ce groupe a disparu ou a été modifié
   *[other] { $number } fichiers de ce groupe ont disparu ou ont été modifiés
    }
duplicate-group-over = Ce groupe n’a plus de doublons.
duplicate-identical = Contenu identique
duplicate-different = Contenu différent
duplicate-compare = Comparer le contenu
duplicate-comparing = Comparaison en cours…
duplicate-compare-stop = Arrêter la comparaison
duplicate-compare-failed = Impossible de comparer le contenu. { $detail }
duplicate-last-copy-title = Suppression refusée
duplicate-last-copy = { $count ->
    [one] Il ne resterait aucune copie de « { $name } ».
   *[other] Il ne resterait aucune copie de { $number } fichiers.
    }
duplicate-last-copy-hint = { $count ->
    [one] Désélectionnez au moins une copie pour continuer.
   *[other] Désélectionnez au moins une copie de chacun pour continuer.
    }
duplicate-last-copy-files = Dernières copies sélectionnées
duplicate-last-copy-more = { $count ->
    [one] et { $number } autre
   *[other] et { $number } autres
    }
duplicate-last-copy-unknown = Suppression refusée : impossible de vérifier qu’une copie resterait
duplicate-deletion-stopped = { $count ->
    [one] La suppression s’est arrêtée là : { $number } fichier était déjà supprimé
   *[other] La suppression s’est arrêtée là : { $number } fichiers étaient déjà supprimés
    }
folder-size-empty = Vide
folder-size-provisional-description =
    Taille à actualiser.
    Le recalcul automatique attend une accalmie.
    Actualisez pour forcer la mise à jour.
quick-search-tooltip = Rechercher dans le dossier courant

settings-clear-cache-confirm = Supprimer les caches d’icônes et de miniatures ? Ils seront recréés au besoin.
settings-reset-confirm = Rétablir les préférences par défaut ? Les onglets ouverts et vos thèmes personnalisés seront conservés.
settings-cache-clearing = Nettoyage du cache…
settings-cache-cleared = Cache effacé.
settings-cache-error = Impossible d’effacer entièrement le cache. Réessayez.
settings-preferences-reset = Préférences réinitialisées.

settings-turbo-description = Mode Turbo par défaut des nouvelles copies, déplacements, suppressions, mises à la { -trash }, compressions et extractions. S’applique aussi aux calculs de tailles de dossiers, y compris en cours. Les opérations de fichiers en cours conservent leur réglage individuel.

navigation-up = Haut

about-repository = Dépôt GitHub
update-available-toast = Oxyde { $detail } est disponible.
update-failed-toast = Mise à jour impossible : { $detail }
update-check = Rechercher des mises à jour
update-checking = Recherche en cours…
update-current = Oxyde est à jour
update-check-failed = Échec de la recherche, réessayer
update-install = Installer la version { $version }
update-download-portable = Télécharger la version { $version }
update-downloading = Téléchargement de la mise à jour…
update-toast-install = Télécharger et installer
update-toast-download = Télécharger

settings-turbo-hint = Par défaut pour les nouvelles opérations
settings-sidebar = Barre latérale
settings-system-section = Système

menu-copy-name = Copier le nom

trash-restore = Restaurer
trash-restore-all = Tout restaurer
trash-delete-permanent = Supprimer définitivement
trash-delete-all = Vider la { -trash }
trash-original-location = Emplacement d’origine
trash-deleted-at = Date de suppression

trash-restore-selection = Restaurer la sélection

original-location-filter-placeholder = Filtrer par emplacement d’origine…

trash-properties = Propriétés de : { -trash }
trash-locations = Emplacement de la { -trash }
trash-available-space = Espace disponible
trash-selected-settings = Paramètres pour l’emplacement sélectionné
trash-custom-size = Taille personnalisée
trash-max-capacity = Taille maximale
trash-dont-move = Ne pas déplacer les fichiers vers la { -trash }
trash-delete-immediately = Supprimer immédiatement les fichiers lorsqu’ils sont effacés
trash-forced-by-policy = Une stratégie système supprime immédiatement les fichiers sur tous les lecteurs ; elle prime sur ce réglage.
trash-confirm-delete = Afficher la confirmation de suppression
trash-megabytes = Mo
trash-settings-error = Impossible d’appliquer les paramètres. Vérifiez la capacité saisie.
trash-auto-delete = Suppression automatique
trash-auto-delete-old = Supprimer automatiquement les éléments anciens
trash-retention-days = Durée de conservation (jours)
trash-gnome-retention-note = Réglage de GNOME, appliqué quelle que soit l’application qui a supprimé les fichiers.
trash-kde-time-limit = Supprimer les éléments plus anciens que (jours)
trash-kde-size-limit = Limiter la taille (% du disque)
trash-kde-limit-action = Lorsque la limite est atteinte
trash-kde-warn = Avertir
trash-kde-delete-oldest = Supprimer les plus anciens
trash-kde-delete-largest = Supprimer les plus gros
trash-kde-retention-note = Réglages de KDE, appliqués lors des suppressions faites depuis Dolphin et les applications KDE.
trash-retention-error = Impossible d’appliquer les paramètres. Vérifiez les valeurs saisies.
trash-emptying = Vidage de la { -trash } en cours…
trash-empty-error = Impossible de vider la { -trash } :
trash-usage-error = Impossible de lire le contenu de la { -trash } :
trash-settings-read-error = Impossible de lire les paramètres de la { -trash } :

trash-settings-ok = OK

trash-item-count = { $count ->
    [one] ({ $formatted } élément)
   *[other] ({ $formatted } éléments)
    }


drive-tooltip-usage = { $used } / { $total }

properties-system = Propriétés Système
properties-created = Créé le
properties-accessed = Accédé le
properties-link-target = Cible du lien
properties-used = Espace utilisé
properties-capacity = Capacité
properties-contains = Contenu
properties-counts = { $file_count ->
    [one] { $files } fichier
   *[other] { $files } fichiers
    }, { $folder_count ->
    [one] { $folders } dossier
   *[other] { $folders } dossiers
    }
properties-drive = Lecteur
properties-device = Périphérique
properties-disk = Disque
properties-not-mounted = Non monté
properties-file-system = Système de fichiers

properties-copy-name-double-click = Copier le nom sur double clic

toast-copied = Copié dans le presse-papier
toast-image-copied = Image copiée
copy-too-large = La sélection est trop grande pour être copiée (plus de 64 Mo).
toast-cut = Coupé dans le presse-papier
toast-names-copied = { $count ->
    [one] { $number } nom copié
   *[other] { $number } noms copiés
    }
toast-paths-copied = { $count ->
    [one] { $number } chemin copié
   *[other] { $number } chemins copiés
    }
toast-restored = { $count ->
    [one] { $number } élément restauré
   *[other] { $number } éléments restaurés
    }
toast-purged = { $count ->
    [one] { $number } élément supprimé définitivement
   *[other] { $number } éléments supprimés définitivement
    }
toast-mounted = Image disque montée
toast-unmounted = Image disque démontée

toast-undo = Opération annulée
toast-redo = Opération rétablie

toast-failed = Opération impossible : { $detail }

toast-copy-completed = Copie terminée
toast-move-completed = Déplacement terminé
toast-trash-completed = Mise à la { -trash } terminée
toast-delete-completed = Suppression définitive terminée
toast-compress-completed = Archive créée
toast-extract-completed = Extraction terminée

conflict-source = Nouveau fichier
conflict-target = Fichier existant
conflict-newer = Plus récent
conflict-older = Plus ancien
conflict-larger = Plus volumineux
conflict-items = { $count ->
    [one] ({ $formatted } élément)
   *[other] ({ $formatted } éléments)
    }
conflict-skip = Ignorer
conflict-keep-both = Garder les deux
conflict-replace = Remplacer
conflict-all = Tous
conflict-identical = Identiques
conflict-search = Filtrer les résultats…
conflict-empty = Aucun conflit correspondant
conflict-prompt = Un élément nommé « { $name } » existe déjà. Que voulez-vous faire ?
conflict-advanced-title = Résolution de conflits
conflict-advanced = Avancé
conflict-apply = Appliquer les décisions
conflict-step-title = { $current } / { $total } Conflit de fichier
conflict-inherited = Hérité de { $parent } : { $action }
label-before-value = { $label } :
conflict-back = Retour
conflict-recent-tab = Récents
conflict-older-tab = Anciens
conflict-automatic = Auto
conflict-apply-summary = Appliquer : { $replace_count ->
        [one] { $replace_number } remplacement
       *[other] { $replace_number } remplacements
    }{ $keep_count ->
        [0] { "" }
        [one] , { $keep_number } gardé
       *[other] , { $keep_number } gardés
    }, { $skip_count ->
        [one] { $skip_number } ignoré
       *[other] { $skip_number } ignorés
    }

viewer-application-failed = Impossible d’ouvrir l’application choisie pour la barre d’espace. { $detail }
properties-general = Général
properties-shortcut = Raccourci
shortcut-target = Cible
shortcut-arguments = Arguments
shortcut-working-directory = Démarrer dans
shortcut-comment = Commentaire
shortcut-run = Exécuter
shortcut-normal = Fenêtre normale
shortcut-minimized = Réduite
shortcut-maximized = Agrandie
shortcut-saving = Enregistrement…
shortcut-invalid-target = La cible ne doit pas être vide et les champs doivent être valides.

# Archive cache recovery and resource limits
archive-cache-full = Impossible d’ouvrir { $detail }. Oxyde ne peut pas libérer assez de place : des copies sont encore utilisées, ont été modifiées ou viennent d’être ouvertes. Fermez les documents inutilisés puis réessayez, ou extrayez ce fichier vers un dossier de votre choix.
archive-cache-busy = Impossible d’ouvrir { $detail }. Une autre ouverture d’archive est encore en préparation. Réessayez dans un instant, ou extrayez ce fichier vers un dossier de votre choix.
archive-cache-unavailable = Impossible d’ouvrir { $detail }. Oxyde n’a pas pu préparer la copie temporaire. Vous pouvez extraire ce fichier vers un dossier de votre choix.
archive-cache-extract = Extraire et ouvrir…
archive-cache-exported = Fichier extrait : { $detail }
archive-limit-bytes = Le traitement est arrêté : la taille totale décompressée dépasse la limite de { $limit } pour cette action. La taille compressée de l’archive n’est pas la taille prise en compte.
archive-processing-failed = Le traitement de l’archive a échoué. Le fichier peut être endommagé ou nécessiter trop de ressources.
quit-operations-title = Quitter Oxyde ?
quit-operations-prompt = { $count ->
    [one] Une opération est en cours ou en pause. Quitter l’annule : les éléments qu’elle n’a pas encore traités restent tels quels.
   *[other] { $number } opérations sont en cours ou en pause. Quitter les annule : les éléments qu’elles n’ont pas encore traités restent tels quels.
}
quit-operations-stay = Ne pas quitter
quit-operations-confirm = Annuler et quitter
quit-operations-cancelling = Annulation des opérations…
update-waits-for-operations = Terminez ou annulez les opérations en cours avant d’installer la mise à jour.
update-waits-for-chooser = Fermez les fenêtres Ouvrir et Enregistrer avant d’installer la mise à jour.
open-many-title = Ouvrir ces éléments ?
open-many-prompt = Ouvrir { $number } éléments en une fois ? Chacun lance son application.
open-many-confirm = Ouvrir
interrupted-output-removed = { $count ->
    [one] Fichier partiel d’une opération interrompue supprimé dans { $detail }
   *[other] { $number } fichiers partiels d’opérations interrompues supprimés dans { $detail }
}
interrupted-output-closed = { $count ->
    [one] Un fichier partiel est resté, à supprimer en tant qu’administrateur : { $detail }
   *[other] { $number } fichiers partiels sont restés, à supprimer en tant qu’administrateur : { $detail }
}
archive-recovery-notice = Fichiers conservés
archive-recovery-completed = L’action est terminée, mais des fichiers ou dossiers ont été conservés. Vérifiez ces emplacements avant de les supprimer : { $locations }
archive-recovery-stopped = L’action n’a pas été menée à son terme. Des fichiers ou dossiers ont été conservés, y compris les résultats déjà publiés. Vérifiez ces emplacements avant de réessayer : { $locations }
archive-recovery-more = { $count } autres emplacements sont consignés dans le journal de l’application.
archive-limit-source-bytes = La création de l’archive est arrêtée : la taille totale des fichiers sources dépasse la limite de { $limit } pour cette action.
archive-limit-encoded-bytes = La création de l’archive est arrêtée : la taille de sortie dépasse la limite de { $limit } pour cette action.
archive-limit-entries = Le traitement est arrêté : l’archive contient plus de { $limit } fichiers et dossiers.
archive-limit-depth = Le traitement est arrêté : un chemin de l’archive dépasse { $limit } niveaux, nom du fichier compris.
archive-limit-time = Le traitement est arrêté : la durée maximale de { $limit } minutes a été atteinte. Les pauses ne sont pas comptées.
archive-limit-decoded = Le traitement est arrêté : les données décompressées, en-têtes compris, dépassent { $limit }.
archive-limit-open-files = Le traitement est arrêté : trop de fichiers et de dossiers devraient rester ouverts en même temps pour les archives (limite : { $limit }). Réessayez une fois les autres opérations terminées, ou avec moins d’éléments.
archive-limit-link-targets = Le traitement est arrêté : les liens de l’archive contiennent en tout plus de { $limit } de chemins cibles.
archive-source-changed = L’archive a changé pendant l’opération. Oxyde a arrêté l’opération et conservé la version actuelle de l’archive. Relancez l’opération depuis cette version.
archive-read-only = Cette archive est en lecture seule : elle n’a pas été modifiée. Retirez la lecture seule dans ses propriétés, puis réessayez.

quick-search-archives-skipped =
    { $count ->
        [one] Résultats incomplets : { $number } archive ignorée
       *[other] Résultats incomplets : { $number } archives ignorées
    }
quick-search-archive-skipped-detail = Première archive ignorée : { $path }. { $reason }
quick-search-archive-unreadable = Cette archive est invalide, non prise en charge ou illisible.
quick-search-archive-content-not-searched = Le contenu des archives n’est pas recherché. Les entrées de cette archive sont exclues lorsqu’un filtre de contenu est actif.
quick-search-archive-dates-unavailable = Les dates des entrées ne sont pas disponibles pour ce format d’archive. Ses entrées sont exclues lorsqu’un filtre de date est actif.

undo-new-folder-changed = Le dossier ne correspond plus à celui qui a été créé : { $detail }. Annuler est interrompu pour préserver vos fichiers.
undo-new-folder-unverified = L’historique ne permet pas de vérifier ce dossier : { $detail }. Le dossier et son contenu sont conservés.
undo-new-folder-not-empty = Le dossier contient maintenant des fichiers ou des sous-dossiers : { $detail }. Annuler ne supprime pas son contenu.
undo-new-folder-missing = Le dossier créé est introuvable : { $detail }. Annuler est interrompu sans supprimer d’autres éléments.
redo-new-folder-conflict = Un élément existe déjà à cet emplacement : { $detail }. Rétablir ne le remplace pas.
redo-new-folder-parent-missing = Le dossier parent est introuvable : { $detail }. Rétablir ne recrée pas les dossiers parents.
redo-new-folder-unverified = L’historique ne permet pas de rétablir ce dossier : { $detail }. Aucun élément n’a été créé.

redo-move-changed = Le fichier ou dossier a changé depuis l’opération : { $detail }. Rétablir le déplacement est interrompu pour préserver vos fichiers.
redo-move-conflict = Un élément occupe la destination : { $detail }. Rétablir le déplacement ne le remplace pas.
redo-move-unverified = Cet historique ne permet pas de rétablir le déplacement en toute sécurité : { $detail }. Relancez le déplacement depuis les fichiers actuels.
redo-move-incomplete = Le déplacement a été interrompu et certains éléments n’ont pas pu revenir à leur emplacement initial. Des fichiers ou dossiers ont été conservés pour récupération.

undo-recovery-incomplete = L’annulation a été interrompue et certains éléments n’ont pas pu revenir à leur emplacement initial. Des fichiers ou dossiers ont été conservés pour récupération.
undo-incomplete-title = Annulation incomplète
redo-incomplete-title = Rétablissement incomplet
restore-incomplete-title = Restauration incomplète
items-to-check-list = Éléments concernés
undo-staged-output-retained = Opération annulée, mais certaines copies n’ont pas pu être supprimées. Un autre programme les utilise peut-être.
undo-staged-output-hint = Supprimez-les vous-même.
undo-left-in-trash = Opération annulée, mais certains éléments restent dans la { -trash } : rien ne prouve que ceux qui s’y trouvent sont ceux qui ont été supprimés.
undo-left-in-trash-hint = Restaurez-les vous-même depuis la { -trash }.
undo-links-left = Déplacement annulé : tous les fichiers sont revenus. Seuls des raccourcis cachés que Windows garde pour les anciens programmes n’ont pas pu être recréés : { $detail }
restore-rights-left = Restauré, mais les droits d’accès donnés par le dossier n’ont pas pu être remis partout : d’autres comptes peuvent ne plus y avoir accès, ou des programmes pouvoir y écrire.
restore-rights-left-hint = Vérifiez les droits de ces éléments.
preview-unavailable = Impossible de charger cet aperçu. Essayez d’ouvrir le fichier directement.
preview-image-limit = Cette image dépasse les limites de l’aperçu. Le fichier reste accessible.
preview-animation-static = Aperçu fixe : l’animation dépasse les limites de l’aperçu.

undo-move-changed = Impossible d’annuler ce déplacement : le fichier ou dossier a été remplacé ou recréé. Il a été conservé à son emplacement actuel. { $detail }
undo-move-unverified = Impossible d’annuler ce déplacement en toute sécurité : l’identité du fichier ou dossier n’a pas pu être vérifiée. Il a été conservé. { $detail }

undo-rename-changed = Impossible d’annuler ce renommage : le fichier ou dossier a été remplacé. Il a été conservé à son emplacement actuel. { $detail }
undo-rename-unverified = Impossible d’annuler ce renommage en toute sécurité : l’identité du fichier ou dossier n’a pas pu être vérifiée. Il a été conservé. { $detail }
redo-rename-changed = Impossible de rétablir ce renommage : le fichier ou dossier a été remplacé. Il a été conservé à son emplacement actuel. { $detail }
redo-rename-unverified = Impossible de rétablir ce renommage en toute sécurité : l’identité du fichier ou dossier n’a pas pu être vérifiée. Il a été conservé. { $detail }

transfer-source-changed = La source a été remplacée ou n’est plus un fichier ou dossier ordinaire. Vérifiez-la puis réessayez.
transfer-source-special = { $path } est un élément spécial qu’Oxyde ne peut ni copier ni déplacer, comme un tube, un socket, un périphérique, un lien Linux vu depuis Windows, ou un fichier dont le pilote est absent. Il reste à sa place.
transfer-member-damaged = L’archive est endommagée : les données de cet élément ne peuvent pas être lues en entier.
transfer-links-not-held = Le disque de destination ne peut pas contenir de liens : c’est le cas en FAT32 et en exFAT, et sur certains partages réseau.
transfer-link-right-missing = Windows réserve la création de liens symboliques aux administrateurs, sauf si le mode développeur est activé dans les Paramètres de Windows. Activez-le puis réessayez, ou ignorez ce lien.
transfer-source-unverified = L’identité de la source ne peut pas être vérifiée sur cet emplacement. Essayez depuis un dossier local compatible.
transfer-target-not-replaceable = L’élément existant ne peut pas être remplacé car ce n’est pas un fichier ordinaire (un lien, par exemple). Il a été conservé ; renommez-le ou déplacez-le puis réessayez.
transfer-copy-differs = La copie de { $path } ne correspond pas à l’original, que rien n’a modifié entre-temps. Oxyde l’a supprimée et a gardé l’original. La cause est souvent un disque, une clé, un câble ou une barrette de mémoire défectueux : vérifiez-les avant de réessayer.
transfer-moved-copy-gone = La copie n’est plus à sa destination telle qu’elle a été faite : elle a été renommée, déplacée, supprimée ou modifiée, ne serait-ce que sa date, avant la fin du déplacement. L’original est resté à sa place.
transfer-moved-source-changed = L’original a été modifié après sa copie. Il reste à sa place avec ses modifications, que la copie n’a pas.
transfer-portable-gone = L’appareil ne répond plus. Rebranchez-le, déverrouillez-le, autorisez de nouveau le transfert de fichiers, puis réessayez.
transfer-device-conversion = L’appareil n’a pas fourni { $path }.
device-conversion-advice = Réglé sur Automatique, un iPhone convertit ses photos et ses vidéos pendant le transfert, ce qui échoue souvent. Sur l’iPhone, ouvrez Réglages > Apps > Photos, choisissez Garder les originaux en bas de la page, puis rebranchez-le.
transfer-portable-archive = Une archive et un appareil mobile n’échangent pas de fichiers directement. Passez par un dossier de l’ordinateur.
transfer-portable-link = Un appareil mobile ne peut pas contenir de lien : { $path }. Rien n’a été copié.
delete-item-unreachable = { $path } figure encore dans son dossier mais ne peut pas être ouvert : il n’a pas été supprimé. C’est le cas, vu depuis Windows, d’un lien Linux dont la cible n’existe plus : supprimez-le depuis Linux.
transfer-identity-unavailable = Cet emplacement n’identifie pas ses fichiers (certains lecteurs tiers ou virtuels, par exemple) : Oxyde ne peut pas y vérifier l’opération et ne l’a pas effectuée. Utilisez un dossier local ou un partage réseau classique.
transfer-inside-source = La destination se trouve à l’intérieur d’un des éléments transférés. Choisissez une destination en dehors.
transfer-overlapping-sources = Certains éléments sélectionnés se trouvent dans d’autres éléments sélectionnés. Sélectionnez seulement les dossiers qui les contiennent, ou seulement leur contenu.
system-error-not-found = L’élément est introuvable. Il a peut-être été déplacé, renommé ou supprimé.
system-error-access-denied = Accès refusé. Vérifiez vos droits sur cet élément ou son dossier.
system-error-in-use = Le fichier est utilisé par une autre application. Fermez-le puis réessayez.
system-error-disk-full = L’espace libre est insuffisant sur la destination.
system-error-already-exists = Un élément portant ce nom existe déjà à la destination.
system-error-not-empty = Le dossier n’est pas vide.
system-error-name-too-long = Le nom ou le chemin est trop long pour cet emplacement.
system-error-read-only = La destination est en lecture seule.
system-error-network = L’emplacement réseau est inaccessible. Vérifiez la connexion puis réessayez.
system-error-not-ready = Le lecteur n’est pas prêt. Vérifiez que le disque ou le périphérique est inséré et branché.
system-error-too-large = Le fichier est trop volumineux pour le disque de destination : en FAT32, un fichier ne peut pas dépasser 4 Go.
system-error-unreadable = Le disque ou le périphérique n’arrive pas à lire ou à écrire ces données. Il est peut-être endommagé ou mal branché.
system-error-name-refused = La destination n’accepte pas ce nom.
system-error-item = Élément : { $path }

trash-restore-ambiguous = Plusieurs éléments de la { -trash } proviennent du même emplacement. Ouvrez la { -trash } et sélectionnez précisément l’élément à restaurer. Les éléments déjà restaurés sont conservés.
invalid-encoding-name = { $name } (encodage non valide)
unrepresentable-path = Le nom de « { $path } » n’est pas un texte UTF-8 valide. Renommez-le avant de le copier, déplacer, supprimer ou compresser ; aucun élément n’a été modifié.
member-name = Une archive ne peut pas contenir le nom de « { $path } » tel quel. Renommez-le d’abord.
properties-permissions = Droits d’accès
properties-contents = Contenu
permissions-owner = Propriétaire
permissions-group = Groupe
permissions-others = Autres
permissions-access = Accès
permissions-executable = Autoriser l’exécution du fichier comme un programme
permissions-none = Aucun
permissions-read-only = Lecture seule
permissions-read-write = Lecture et écriture
permissions-list-files = Lister les fichiers uniquement
permissions-access-files = Accéder aux fichiers
permissions-create-delete = Créer et supprimer des fichiers
permissions-not-owner = Vous n’êtes pas le propriétaire, vous ne pouvez donc pas modifier ces droits.
permissions-changed = L’élément a changé depuis l’ouverture de cette fenêtre ; rien n’a été modifié. Ses droits actuels sont maintenant affichés : cliquez sur OK pour appliquer vos choix.
permissions-not-kept = Ce système de fichiers ne conserve pas les droits Unix (NTFS ou FAT, par exemple) : ils sont restés tels quels.
permissions-unchanged = Inchangé
permissions-enclosed = Modifier les droits des éléments contenus
permissions-enclosed-hint = S’applique à tous les fichiers et dossiers contenus, à toute profondeur, au clic sur OK. Les liens symboliques et les éléments d’autres disques ne sont pas modifiés.
permissions-files = Fichiers
permissions-folders = Dossiers
permissions-incomplete = { $count } éléments contenus n’ont pas pu être modifiés ; les autres et le dossier l’ont été. Premier échec : { $detail }
permissions-multiple = Plusieurs
permissions-mixed = Mixte
permissions-selection-incomplete = { $count } éléments n’ont pas pu être modifiés ; les autres l’ont été. Premier échec : { $detail }
properties-section-details = Informations
properties-section-dates = Dates
properties-section-space = Espace
permissions-section-accounts = Propriété
permissions-short-read = Lecture
permissions-short-read-write = Lecture-écriture
permissions-short-list = Lister
permissions-short-access = Accéder
permissions-short-modify = Modifier
trash-restore-changed = L’élément de la { -trash } a changé depuis sa sélection. La restauration a été arrêtée. Actualisez la { -trash } puis sélectionnez à nouveau l’élément. Les éléments déjà restaurés sont conservés.
trash-restore-conflict = Un fichier ou un dossier existe déjà à l’emplacement de restauration. Il a été conservé et l’élément concerné reste dans la { -trash }. Renommez ou déplacez la destination puis réessayez.
trash-restore-unavailable = Cet élément n’a pas pu être restauré. Vérifiez qu’il est toujours dans la { -trash } et que son dossier d’origine existe et est accessible, puis réessayez. Les éléments déjà restaurés sont conservés.

history-delete-changed = L’élément ne correspond plus à celui enregistré lors de la suppression, ou il n’est plus disponible. Annuler ou Rétablir a été arrêté pour préserver les fichiers actuels. Les éléments déjà traités sont conservés.
history-delete-unverified = Oxyde ne dispose pas des informations nécessaires pour annuler ou rétablir cette suppression en toute sécurité. L’action a été arrêtée. Vous pouvez vérifier la { -trash } et restaurer manuellement l’élément voulu.

preview-timed-out = Cet aperçu a dépassé le délai de 15 secondes. Le fichier reste accessible.
copy-name-suffix = Copie
shell-delete-completed-error = Windows a terminé la suppression de cet élément, puis a signalé une erreur. L’historique conserve l’opération terminée. Vérifiez le dossier et la { -trash } avant de réessayer.
shell-delete-unconfirmed = Windows n’a pas confirmé la suppression de cet élément. La suppression a pu être partielle. Vérifiez le dossier et la { -trash } avant de réessayer.
shell-delete-in-use = Un fichier est utilisé par un autre programme. Fermez-le, puis réessayez.
shell-delete-access-denied = Accès refusé. Vous n’avez pas les droits nécessaires pour supprimer cet élément.
shell-delete-not-recyclable = Windows ne peut pas mettre cet élément dans la { -trash } : il a été conservé. Utilisez la suppression définitive pour le supprimer.
shell-delete-destroyed = Windows a supprimé cet élément définitivement au lieu de le mettre dans la { -trash }. Il ne pourra pas être restauré.
shell-delete-not-in-bin = Cet élément a quitté son dossier, mais il n’est pas dans votre { -trash } : il a été supprimé définitivement, ou il est dans celle d’un autre compte. Annuler ne peut pas le ramener.
delete-batch-failed = { $failed } élément(s) sur { $total } n’ont pas pu être supprimés.
delete-items-left = { $count ->
    [one] { $number } élément n’a pas pu être supprimé.
   *[other] { $number } éléments n’ont pas pu être supprimés.
    }
trash-selection-unavailable = { $count ->
    [one] Un élément sélectionné n’est plus dans la { -trash } : un autre programme l’a restauré ou supprimé.
   *[other] { $count } éléments sélectionnés ne sont plus dans la { -trash } : un autre programme les a restaurés ou supprimés.
}
delete-single-failed = L’élément n’a pas pu être supprimé.
delete-batch-processed = Le reste a été supprimé.
delete-left-list = Éléments conservés
delete-failure-cause = Cause
delete-retry-hint = Fermez les programmes qui utilisent ces fichiers, puis cliquez sur Réessayer.
delete-failed-title = Suppression incomplète
files-not-given-title = Transfert incomplet
files-not-given = { $count ->
    [one] { $number } fichier sur { $total } n’a pas été fourni par l’appareil.
   *[other] { $number } fichiers sur { $total } n’ont pas été fournis par l’appareil.
    }
files-not-given-others = Les autres ont été transférés.
files-not-given-list = Fichiers manquants
files-not-given-hint = Cliquez sur Réessayer pour ne redemander que les fichiers manquants.
files-not-given-originals-hint = Cliquez sur Réessayer pour ne redemander que les fichiers manquants. Si vous changez d’abord ce réglage, les photos arriveront en HEIC.
items-skipped = { $count ->
    [one] { $number } élément a été ignoré.
   *[other] { $number } éléments ont été ignorés.
    }
items-skipped-list = Éléments ignorés
items-skipped-hint = Cliquez sur Réessayer pour reprendre uniquement ces éléments.
failed-item-title = Opération en attente
failed-item-copy = « { $name } » n’a pas pu être copié.
failed-item-move = « { $name } » n’a pas pu être déplacé.
failed-item-extraction = « { $name } » n’a pas pu être extrait.
failed-item-compression = « { $name } » n’a pas pu être ajouté à l’archive.
failed-item-removal = « { $name } » a été copié, mais l’original n’a pas pu être supprimé.
space-lacking = L’espace libre est insuffisant sur « { $drive } ».
space-on-volume = Espace sur le volume
space-needed = Nécessaire : { $size }
space-promised = Nécessaire aux autres opérations : { $size }
space-free = Disponible : { $size }
space-missing = Manquant : { $size }
space-hint = Libérez de la place, puis cliquez sur Réessayer.
space-anyway = Continuer quand même
administrator-title = Dossier protégé
administrator-rename = Renommer « { $name } » demande les droits d’administrateur.
administrator-new-folder = Créer un dossier ici demande les droits d’administrateur.
administrator-new-file = Créer un fichier ici demande les droits d’administrateur.
administrator-undo-rename = Rendre son ancien nom à « { $name } » demande les droits d’administrateur.
administrator-undo-new-folder = Annuler la création de « { $name } » demande les droits d’administrateur.
administrator-redo-new-folder = Créer de nouveau « { $name } » demande les droits d’administrateur.
administrator-undo-copy = Annuler cette copie demande les droits d’administrateur.
administrator-undo-move = Annuler ce déplacement demande les droits d’administrateur.
administrator-hint-windows = Si vous continuez, Windows vous demandera votre accord, ou le mot de passe d’un administrateur.
administrator-hint-linux = Si vous continuez, le mot de passe d’un administrateur peut vous être demandé.
administrator-continue = Continuer
administrator-unavailable = Les droits d’administrateur n’ont pas pu être obtenus.
administrator-refused = Cet emplacement refuse la modification, même à un administrateur.
administrator-lost = L’action s’est interrompue. Vérifiez le contenu du dossier avant de recommencer.
administrator-unnamed = Windows n’a pas indiqué le nom que porte maintenant cet élément. Il se trouve peut-être ici : { $path }, ou sous ce nom suivi d’un numéro.
administrator-transfer-lost = L’action en tant qu’administrateur s’est interrompue. Une copie incomplète de cet élément peut rester dans la destination.
administrator-whole = Votre accord vaudra pour toute l’opération.
administrator-undo-delete = Annuler cette suppression demande les droits d’administrateur.
administrator-restore = { $count ->
    [one] Remettre « { $name } » à sa place demande les droits d’administrateur.
   *[other] Remettre ces { $number } éléments à leur place demande les droits d’administrateur.
    }
administrator-recycle = { $count ->
    [one] Mettre cet élément à la { -trash } demande les droits d’administrateur.
   *[other] Mettre ces { $number } éléments à la { -trash } demande les droits d’administrateur.
    }
administrator-delete = { $count ->
    [one] Supprimer définitivement cet élément demande les droits d’administrateur.
   *[other] Supprimer définitivement ces { $number } éléments demande les droits d’administrateur.
    }
administrator-no-trash = Ce qu’un administrateur supprime ne va pas dans votre { -trash }.
transfer-failed-title = Opération interrompue
transfer-failed-heading = L’opération n’a pas pu aboutir.
open-with-failed = L’application choisie n’a pas pu ouvrir les éléments. { $detail }
archive-recovery-completed-heading = L’action est terminée, mais des fichiers ou dossiers ont été conservés.
archive-recovery-stopped-heading = L’action n’a pas été menée à son terme. Des fichiers ou dossiers ont été conservés, y compris les résultats déjà publiés.
archive-recovery-completed-hint = Vérifiez ces emplacements avant de les supprimer.
archive-recovery-stopped-hint = Vérifiez ces emplacements avant de réessayer.
archive-recovery-locations = Emplacements conservés

archive-listing-metadata-limit = Impossible d’afficher le contenu : la liste des fichiers dépasse { $limit }. Cette limite concerne les noms et les informations des fichiers, pas leur taille décompressée. Vous pouvez essayer une extraction avec ses limites habituelles.
archive-listing-worker-failed = Impossible de lire le contenu de cette archive : le processus de lecture a échoué ou sa réponse est invalide. L’archive n’a pas été modifiée. Vous pouvez réessayer ou tenter une extraction avec ses limites habituelles.

toast-transfer-skipped = Tous les éléments ont été ignorés.

properties-calculating-size = Calcul de la taille…
drag-new-tab = Créer un nouvel onglet
drag-unavailable = Dépôt indisponible
drag-tab-join-window = Déplacer vers cette fenêtre
drag-open-with = Ouvrir avec { $name }
properties-loading = Chargement des propriétés…

storage-unavailable = Impossible d’accéder aux données d’Oxyde. En mode portable, le dossier data doit être accessible en écriture.
window-unavailable = Oxyde n’a pas pu ouvrir sa fenêtre. Redémarrez l’ordinateur ou mettez à jour le pilote de la carte graphique, puis réessayez.

properties-selection-items = { $number } éléments
properties-total-size = Taille totale
properties-multiple-locations = Plusieurs emplacements
properties-unreadable = Illisibles
operations-affected-items = { $count ->
    [1] Élément concerné ({ $number })
   *[other] Éléments concernés ({ $number })
    }
operations-items-filter = Rechercher un nom ou un chemin…
operations-no-matching-items = Aucun élément correspondant.
operations-items-loading = Chargement des éléments…
operations-item-done = Traité
operations-item-not-processed = Non traité
operations-item-skipped = Ignoré
operations-item-partial = Partiellement traité
operations-item-failed = Échec
operations-item-unknown = État inconnu
operations-item-interrupted = Interrompu

default-archive-format = Type d’archive par défaut

settings-cloud-roots = Espaces cloud
settings-cloud-roots-description = Afficher les espaces cloud enregistrés dans la barre latérale.

trash-restore-summary =
    { $restored ->
        [one] { $number } élément restauré
       *[other] { $number } éléments restaurés
    }, { $failed ->
        [one] { $failed_number } en échec
       *[other] { $failed_number } en échec
    }.
trash-restore-single-failed = Cet élément n’a pas pu être restauré.
trash-restore-left-list = Éléments non restaurés
trash-restore-stopped =
    Restauration interrompue : { $restored ->
        [one] { $number } élément restauré
       *[other] { $number } éléments restaurés
    }, { $left ->
        [one] { $left_number } restant
       *[other] { $left_number } restants
    }.
transfer-destination-changed = Des éléments de même nom sont arrivés dans la destination depuis vos réponses. Rien n’a été transféré. Relancez le transfert pour choisir ce qu’ils deviennent.
delete-mount-not-entered = Un autre volume ou un dossier monté se trouve à { $path } : Oxyde n’y entre pas pour supprimer. Démontez-le d’abord.
archive-link-refused = Oxyde ne peut pas mettre le lien { $path } dans une archive : elle ne peut pas enregistrer ce vers quoi il mène, par exemple un disque entier ou une application du Microsoft Store. Rien n’a été modifié.
archive-holds-links = Oxyde ne peut pas modifier cette archive : elle y perdrait { $path } (fichier spécial, lien illisible ou nom en double). Rien n’a été modifié.
archive-link-broken = Ce lien ne mène à rien dans l’archive.
archive-link-folder = Ce lien mène à un dossier.
archive-item-special = Cet élément est un tube, un socket ou un périphérique : il ne contient aucun fichier à ouvrir.
archive-left-title = Éléments non créés
archive-left = { $count ->
    [one] { $number } élément n’a pas été créé.
   *[other] { $number } éléments n’ont pas été créés.
    }
archive-left-others = Tout le reste est en place.
archive-left-list = Éléments concernés
archive-left-outside = { $count ->
    [one] { $number } lien mène hors du dossier de destination, ou pourrait y mener : Oxyde ne le crée pas, pour que l’archive n’atteigne rien d’autre.
   *[other] { $number } liens mènent hors du dossier de destination, ou pourraient y mener : Oxyde ne les crée pas, pour que l’archive n’atteigne rien d’autre.
    }
archive-left-unreadable = { $count ->
    [one] { $number } lien n’a pas de cible lisible.
   *[other] { $number } liens n’ont pas de cible lisible.
    }
archive-left-no-original = { $count ->
    [one] { $number } lien physique désigne un fichier absent de l’archive.
   *[other] { $number } liens physiques désignent un fichier absent de l’archive.
    }
archive-left-name-taken = { $count ->
    [one] { $number } lien porte le même nom qu’un autre élément de l’archive.
   *[other] { $number } liens portent le même nom qu’un autre élément de l’archive.
    }
archive-left-right-missing = { $count ->
    [one] Windows ne permet pas à ce compte de créer { $number } lien symbolique. Activez le mode développeur dans les Paramètres de Windows, puis recommencez.
   *[other] Windows ne permet pas à ce compte de créer { $number } liens symboliques. Activez le mode développeur dans les Paramètres de Windows, puis recommencez.
    }
archive-left-not-held = { $count ->
    [one] Le disque de destination ne peut pas contenir { $number } lien symbolique : c’est le cas en FAT32 et en exFAT, et sur certains partages réseau.
   *[other] Le disque de destination ne peut pas contenir { $number } liens symboliques : c’est le cas en FAT32 et en exFAT, et sur certains partages réseau.
    }
archive-left-too-long = { $count ->
    [one] Le disque de destination n’accepte pas { $number } élément : son nom, ou la cible du lien, est trop long.
   *[other] Le disque de destination n’accepte pas { $number } éléments : leur nom, ou la cible du lien, est trop long.
    }
archive-left-special = { $count ->
    [one] { $number } élément est un tube, un socket ou un périphérique, qu’Oxyde ne crée jamais.
   *[other] { $number } éléments sont des tubes, des sockets ou des périphériques, qu’Oxyde ne crée jamais.
    }
archive-left-no-return = { $count ->
    [one] { $number } lien reste à sa place, avec son dossier : sa cible est un chemin complet ou peut mener hors de l’archive, et Oxyde ne pourrait pas le recréer à l’extraction.
   *[other] { $number } liens restent à leur place, avec leur dossier : leur cible est un chemin complet ou peut mener hors de l’archive, et Oxyde ne pourrait pas les recréer à l’extraction.
    }
archive-left-protected = { $count ->
    [one] { $number } lien n’a pas été créé : le dossier de destination demande les droits d’administrateur, avec lesquels Oxyde ne crée pas de liens sous Windows.
   *[other] { $number } liens n’ont pas été créés : le dossier de destination demande les droits d’administrateur, avec lesquels Oxyde ne crée pas de liens sous Windows.
    }
archive-left-damaged = { $count ->
    [one] { $number } élément est endommagé dans l’archive : ses données ne peuvent pas être lues en entier.
   *[other] { $number } éléments sont endommagés dans l’archive : leurs données ne peuvent pas être lues en entier.
    }
archive-unverified-title = Contenu non vérifié
archive-unverified = Les fichiers ont été extraits, mais leur contenu n’a pas pu être vérifié.
archive-unverified-cause = L’archive est endommagée ou incomplète : certains fichiers peuvent être altérés.
archive-unverified-refused = L’archive est endommagée ou incomplète : le contenu de ses fichiers n’a pas pu être vérifié. Rien n’a été supprimé ni remplacé. Vous pouvez encore copier ses fichiers ailleurs.

grouping = Grouper par
group-none = Aucun
group-date = Date de modification
group-type = Type de fichier
group-folders = Dossiers
group-archives = Archives
group-applications = Applications et installateurs
group-documents = Documents
group-images = Images
group-video = Vidéos
group-audio = Audio
group-code = Code et scripts
group-other = Autres
group-disk-images = Images disque
mouse-right-click = Clic droit
mouse-ctrl-wheel = Ctrl+molette
mouse-ctrl-click = Ctrl+clic
key-ctrl = Ctrl
key-shift = Maj
key-alt = Alt
key-enter = Entrée
key-delete = Suppr
key-backspace = Retour arrière
key-tab = Tab
key-escape = Échap
key-space = Espace
key-page-up = Pg préc
key-page-down = Pg suiv
key-home = Début
key-end = Fin
key-menu = Menu
grouping-current = Groupé par : { $mode }
group-size = Taille
group-extension = Extension
group-created = Date de création
group-deleted = Date de suppression
group-size-empty = Vide (0 octet)
group-no-extension = Sans extension
group-origin-unknown = Emplacement d’origine inconnu
group-date-unknown = Date inconnue
group-select-all = Sélectionner tous les éléments du groupe
group-deselect-all = Désélectionner tous les éléments du groupe

viewer-title = Visionneuse
viewer-open = Ouvrir la visionneuse
viewer-close = Fermer la visionneuse
viewer-visual-paused = Affichage vidéo en pause
viewer-file-unavailable = Ce fichier ne peut pas être affiché.
viewer-video-receiving = Réception de la vidéo depuis l’appareil…
viewer-video-queued = L’appareil termine d’abord l’envoi d’une autre vidéo…
viewer-video-whole = L’appareil doit d’abord la fournir en entier, soit environ { $seconds } s, sans rien pouvoir fournir d’autre pendant ce temps.
viewer-video-too-large = Cette vidéo est trop volumineuse pour être lue ici. « Ouvrir » la copie sur l’ordinateur, puis la confie à votre lecteur.
viewer-video-codec-missing = { $codec ->
    [unknown] Codec vidéo manquant
   *[other] Codec vidéo { $codec } manquant
}
viewer-audio-codec-missing = { $codec ->
    [unknown] Codec audio manquant
   *[other] Codec audio { $codec } manquant
}
viewer-codec-missing-hint = Installez le décodeur GStreamer de ce format, puis redémarrez Oxyde.
viewer-tree-loading = Chargement…
viewer-tree-empty = Dossier vide
viewer-tree-failed = Ce contenu ne peut pas être lu.
viewer-tree-locked = Le contenu de cette archive est protégé par un mot de passe.
viewer-tree-password = Un mot de passe est requis pour ouvrir ses fichiers.
viewer-tree-more = { $count ->
    [one] + { $number } autre élément
   *[other] + { $number } autres éléments
    }
viewer-tree-more-at-least = + { $number } autres éléments ou plus
viewer-tree-unsorted = Plus de { $number } éléments : affichés dans l’ordre de lecture, sans tri.
viewer-tree-row-limit = Trop de lignes affichées : repliez un dossier pour en déplier un autre.
viewer-tree-archive-ratio = compressé à { $percent } %
viewer-tree-counting = calcul en cours…
viewer-tree-count-capped = calcul arrêté à { $number } éléments
viewer-slide = Diapositive
viewer-text-truncated = Seuls les 512 premiers Mio du fichier sont affichés.
markdown-note = Remarque
markdown-tip = Astuce
markdown-important = Important
markdown-warning = Avertissement
markdown-caution = Attention
markdown-plain-text = Texte brut
markdown-details = Détails
markdown-metadata = Métadonnées
viewer-empty = Sélectionnez un fichier dans un panneau explorateur.
viewer-detach = Détacher la visionneuse
viewer-detached = La visionneuse est ouverte dans une fenêtre secondaire.
viewer-show-window = Afficher la fenêtre de la visionneuse
viewer-open-in-application = Ouvrir dans l’application associée
viewer-fullscreen = Plein écran
viewer-play = Lire
viewer-pause = Pause
viewer-mute = Couper le son
viewer-unmute = Rétablir le son
viewer-volume-value = { $percentage } %

viewer-rendered = Rendu
viewer-code = Code
viewer-show-rendered = Afficher le rendu
viewer-show-code = Afficher le code
viewer-highlighted = Coloration syntaxique

viewer-enable-highlighting = Activer la coloration syntaxique
viewer-disable-highlighting = Désactiver la coloration syntaxique

group-scripts = Scripts

viewer-loading = Chargement du fichier…
viewer-copying = Copie depuis l’appareil… { $percent } %

viewer-autoplay = Lecture automatique
viewer-enable-autoplay = Activer la lecture automatique des prochains médias
viewer-disable-autoplay = Désactiver la lecture automatique des prochains médias

audio-no-tags = Aucun tag disponible
audio-album = Album
audio-track = Piste
audio-year = Année
audio-mono = Mono
audio-stereo = Stéréo
audio-channels = { $count } canaux
video-frame-rate = { $rate } IPS
image-megapixels = { $value } Mpx
image-frames = { $count } images


quick-search-content-skipped =
    { $count ->
        [one] Contenu non vérifié : { $number } fichier
       *[other] Contenu non vérifié : { $number } fichiers
    }
quick-search-content-skipped-detail = Recherche de contenu incomplète pour { $path } : document illisible ou limite de ressources atteinte.
delete-prompt-count = { $count ->
    [one] Supprimer cet élément ?
   *[other] Supprimer ces { $number } éléments ?
    }
delete-permanent-prompt-count = { $count ->
    [one] Supprimer définitivement cet élément ?
   *[other] Supprimer définitivement ces { $number } éléments ?
    }
delete-more = { $count ->
    [one] et { $number } autre
   *[other] et { $number } autres
    }
delete-restore-hint = { $count ->
    [one] Vous pourrez le restaurer depuis la { -trash }.
   *[other] Vous pourrez les restaurer depuis la { -trash }.
    }
delete-irreversible = Cette action est irréversible.
rename-extension-changed = L’extension passe de .{ $from } à .{ $to }.
rename-extension-removed = Le nom perd son extension .{ $from }.
compression-protection = Protection
menu-run-as-program = Exécuter comme un programme
run-program-title = Exécuter ce programme ?
run-program-blocked-title = Exécution impossible
run-program-binary = « { $name } » est un programme.
run-program-appimage = « { $name } » est une application (AppImage).
run-program-script = « { $name } » est un script.
run-program-launcher = « { $name } » est un lanceur d’application.
run-program-command = Commande exécutée
run-program-name = Nom : { $value }
run-program-folder = Dossier de travail : { $value }
run-program-permission = Il n’est pas encore autorisé à s’exécuter comme un programme. L’exécuter l’y autorise d’abord, pour votre compte seulement.
run-program-noexec = Il ne peut pas être exécuté : le disque qui le contient n’autorise pas l’exécution de programmes.
run-program-read-only = Il ne peut pas être exécuté : il n’y est pas autorisé, et son disque est en lecture seule.
run-program-not-allowed = Vous n’avez pas l’autorisation de l’exécuter.
run-program-run = Exécuter
run-program-allow-run = Autoriser et exécuter
run-program-terminal = Exécuter dans un terminal
run-program-display = Afficher
run-program-press-enter = Appuyez sur Entrée pour fermer.
run-program-failed = Impossible d’exécuter ce programme. { $detail }
run-program-changed = Le fichier a changé depuis la question. Ouvrez-le à nouveau.
run-program-permission-lost = Son disque ne conserve pas l’autorisation de s’exécuter comme un programme.
run-program-interpreter = Il a besoin de « { $value } », qui n’est pas installé.
run-program-line-endings = Ses lignes se terminent comme sous Windows, ce que Linux ne sait pas exécuter. Enregistrez-le avec des fins de ligne Unix.
run-program-format = Ce n’est pas un programme que cet ordinateur sait exécuter.
run-program-fuse = Cette AppImage a besoin de FUSE, qui n’est pas installé (souvent le paquet libfuse2).
run-program-no-terminal = Aucun terminal n’a été trouvé.
run-program-missing = « { $value } » est introuvable.
run-program-no-viewer = Aucune application ne peut l’afficher.
run-program-receives = Il reçoit « { $name } ».
run-program-receives-items = Il reçoit { $number } éléments.
run-program-once-each = Il est lancé une fois pour chacun d’eux.
run-program-unsafe-name = « { $value } » contient un caractère que l’interpréteur de commandes peut prendre pour autre chose qu’un nom. Rien n’a été lancé.
drag-export-failed = Les éléments n’ont pas pu être extraits : l’autre application n’a rien reçu.
drag-export-cancelled = Extraction annulée : l’autre application n’a rien reçu.
drag-export-busy = Les fichiers du glisser précédent sont encore en cours d’écriture. Recommencez quand ce sera fini.
programs-not-run = { $count ->
    [one] Un programme n’a pas été exécuté : les programmes s’exécutent un par un.
   *[other] { $number } programmes n’ont pas été exécutés : les programmes s’exécutent un par un.
}
