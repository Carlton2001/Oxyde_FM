# Audit — Remédiations et validations restantes

État au 1er décembre 2026 (tests Linux natifs et VM NixOS, non poussé). Les validations citées proviennent des comptes rendus du dépôt.

**Remédiation terminée.** Restent seulement : deux tests manuels Windows que l’utilisateur peut faire, M76 (modifier un raccourci Office « publié ») et M81 (coller depuis VMware ou Outlook pendant leur fenêtre de progression) ; et ce qui demande un autre environnement : IME chinois et coréen (E10), ancienne build de Windows (WF2), Outlook (F25), Linux : montage noyau CIFS pour Haut. Le reste des tests Linux a été fait le 1er décembre sur Fedora 45 natif, dans une VM NixOS (LF1, F55) et dans des conteneurs Ubuntu et Arch (LF2).

## Corrections et mesures

| ID | État de la remédiation | Travail restant | Référence |
|---|---|---|---|
| **M17** | Corrigé (de83ab1d, 3c3193ea), validé à la main le 28 novembre | Copier depuis un ZIP aux fichiers chiffrés (mot de passe pas encore saisi) vers un dossier : le mot de passe doit être demandé (la recherche de conflits l’exigeait sans le demander), puis la copie se fait ; en cas de conflit, la boîte habituelle s’affiche et ses choix s’appliquent sans doublon « (2) ». Le cas partiel (suppression dans deux archives) a un test automatique. | [Constat](101-restes.md#L46) · [Code](../../src/systems/file_ops/retry.rs) |
| **M43** | Corrigé (265eb474, 0b8fea62), validé le 1er décembre | Créer un dossier dans une archive est une opération : carte de progression, fenêtre des opérations, Annuler. Linux (Xvfb) : la carte s’affiche, le dossier passe en renommage ; annulé, l’archive garde le même sha256 et rien ne reste. Windows (moteur, chemin natif, ZIP de 1,2 Go) : annulé pendant l’extraction ou la reconstruction, archive identique ; terminé en 33 s. Vu à l’écran sous Windows par l’utilisateur le 1er décembre. Changement de comportement : la création occupe un des deux créneaux du planificateur et peut attendre derrière deux grosses copies, visible et annulable. | [Suivi](100-plan-remediation.md#L144) · [Code](../../src/systems/file_ops/new_folder.rs) |
| **M67** | Corrigé (e36fb857, ae156245, 5b1d17ad, 67aac9fa), testé à l’écran sous Windows le 28 novembre et sous Linux le 1er décembre ; nouvel essai de l’utilisateur facultatif | Copier 50 000 fichiers de 4 Kio (`C:\Users\Biluf\OxydeM67`), fenêtre des opérations ouverte : elle reste fluide, états, compteurs, tri par État et filtre suivent. Le premier essai de l’utilisateur a révélé que la copie elle-même ne pouvait pas se faire : chaque source tenait toute la chaîne de ses dossiers (12 handles par fichier, 600 000 pour 50 000 fichiers), et la recherche de conflits tenait les dossiers de chaque nom libre. Avant : 25 s avant l’apparition de l’opération, 272 s de sélection, 159 s de parcours, 1 061 s au total ; après : 2 s, 1,8 s, 2,2 s, 56 s au total (build de développement), 1 200 handles. Suppression définitive des 50 000 : 14 s. Double-clic sur une copie renommée dans son propre dossier (« rapport - Copie (2).txt ») : c’est elle qui est sélectionnée. Mesure du rendu (50 000 éléments, release) : 24 ms par rendu sur le thread UI avant, 1 µs après. Linux : sélection 0,37 s, parcours 0,18 s, 67 s au total, 200 descripteurs au plus. | [Suivi](100-plan-remediation.md#L172) · [Code](../../src/systems/source_selection.rs) |
| **M31 / O85** | Corrigé (2ca699e9), mesuré le 28 novembre | 100 000 fichiers, Ctrl+A, défilement : 11,3 ms par image avant, 3,2 ms après, comme sans sélection. Chaque image comparait encore deux fois la sélection entière ; elle compare maintenant un tampon que prend toute modification. Seule l’image du Ctrl+A coûte 25 ms. | [O85](103-optimisations.md#L92) · [Code](../../src/ui/workspace/tab.rs#L192) |
| **M32 / O101** | Corrigé (e9373e4d), mesuré le 28 novembre | 300 000 fichiers. Clic sur une case : deux images de 50 ms avant (les comptes étaient refaits à chaque révision du filtre), 7 ms au plus après (comptes gardés tant que les fichiers et les filtres des autres colonnes ne changent pas). Restent sur le thread UI, une image chacun : ouverture du menu Type (70 ms), case « Tout » (50 ms, l’indicateur de l’en-tête relit tous les types). | [O101](103-optimisations.md#L106) · [Code](../../src/ui/components/file_list/filters.rs#L38) |
| **M57 / E6** | Corrigé (dc2262a1), mesuré sous Linux le 1er décembre | Déplacer 5 000 fichiers dans un ZIP tenait 105 116 descripteurs : chaque fichier dupliquait les poignées de tous ses dossiers parents, côté source et côté sortie. Les poignées sont maintenant partagées : 15 123 vers le ZIP, 10 020 depuis le ZIP. Restent la source et la sortie de chaque fichier, tenues jusqu’à la publication par conception. | [Suivi](100-plan-remediation.md#L195) · [Test](tests-linux.md#L104) |
| **M58 / E6** | Corrigé (4b732850), mesuré sous Linux le 1er décembre | Annuler par Ctrl+Z la copie de 50 000 fichiers tenait 100 094 descripteurs : un dossier `.oxyde-undo-` et deux descripteurs par fichier. Les sorties d’un même dossier attendent maintenant dans un seul dossier caché : 104 descripteurs au plus, 7 s au lieu de 31, résultat complet. | [Constat](99-synthese.md#L131) · [Suivi](100-plan-remediation.md#L195) |

## Corrections trouvées pendant les validations du 30 novembre et du 1er décembre

| Défaut | Correction | Vérification |
|---|---|---|
| La colonne Taille affichait « Vide » pour les partages réseau (`so39i Agde` sous `\\PCS`) et les distributions WSL. | ec914e5e : taille inconnue, comme un dossier non calculé. | Tests et affichage. |
| Taper dans la barre d’adresse le chemin d’une archive, ou d’un dossier dans une archive, était refusé comme introuvable. | f5d3b6cb : une archive ou un dossier qu’elle contient est un emplacement valide. | Test `a_typed_archive_or_folder_in_an_archive_is_a_location`. |
| Sous Linux, après un démontage et remontage en moins de deux secondes (délai de M11), la surveillance restait sur l’ancien montage : l’onglet ne se mettait plus à jour. | 12b2a394 : un lecteur revenu pendant le délai voit ses surveillances refaites et ses dossiers relus. | Xvfb, image FAT : fichier créé après le remontage affiché. |
| Sous Linux sans `gvfs-fuse`, un partage n’est listé que par URI ; Coller y était proposé et échouait (« Path must be absolute »). | 74346aa9 : aucune action d’écriture n’y est proposée. | Xvfb, Samba local. |
| Sous Linux, un fichier sélectionné, déplacé ou supprimé par un autre programme (Dolphin qui colle une coupe d’Oxyde), restait sélectionné : barre d’état et actions de la sélection actives. | cdf1ef3c : il quitte la sélection, comme dans Nautilus ; une sélection posée avant son listage l’attend. | Tests `vanished_selection` ; nid mutter, Dolphin réel. |
| F202 : le message « modifié depuis l’ouverture » disait de rouvrir les propriétés, alors que les droits sont relus et que le second OK s’applique. | 18db4185 : le message le dit, dans les cinq langues. | Xvfb : second OK, 705 appliqué. |
| « Tout développer » sur `/` parcourait un second montage de `/` (`/mnt/wslg/distro` sous WSL) ; ses milliers de dossiers épuisaient les instances inotify (« Too many open files »). | 81091548 : un montage qui montre de nouveau un système de fichiers rencontré plus haut reste fermé ; il s’ouvre seul. | Xvfb : aucune erreur, 3 instances inotify. |

## Windows — Validations

Lignes ouvertes dans le [compte rendu du 27 novembre](100-plan-remediation.md#L286), traitées par l’utilisateur le 1er décembre (écran et script administrateur).

| ID | État de la remédiation | Scénario restant | Référence |
|---|---|---|---|
| **M13** | Corrigé, validé par l’utilisateur le 1er décembre | Favori désépinglé par script pendant son glisser dans Oxyde : le glisser s’arrête, infobulles et réorganisation fonctionnent, le clic suivant ne déplace rien. | [Suivi](100-plan-remediation.md#L149) |
| **M26** | Corrigé, validé par la garde en amont le 3 décembre | Mise à jour 2.2.4 → 2.2.5 lancée pendant une copie : refusée avec le message « opération en cours » (garde au clic sur Installer, reprise à la fin du téléchargement, l’installeur n’étant alors pas lancé). Le refus de fermeture après le lancement de l’installeur ne reste possible que si une opération démarre entre ce lancement et la fermeture ; trop bref pour un test à la main, le chemin de reprise (`close_for_update`) est gardé. | [Suivi](100-plan-remediation.md#L154) |
| **M77** | Corrigé, validé par l’utilisateur le 1er décembre | Boutons inversés : le glisser d’Oxyde vers l’Explorateur part du bouton principal (droit). | [Constat](99-synthese.md#L154) |
| **F25 / dépôt en flux** | ZIP de l’Explorateur validé, variante Outlook hors d’atteinte ici | Déposer une pièce jointe Outlook dans Oxyde et vérifier le contenu de la copie. Outlook n’est pas installé ici. | [Suivi](100-plan-remediation.md#L282) |
| **F53** | Corrigé, validé par sonde le 30 novembre | ISO montée et jonction de dossier vers son volume (sans administrateur) : le dossier rend l’identité du volume monté (0x200000001, celle de `I:\`), pas celle de C: (0x700000001). Cette identité sert en interne (parallélisme des doublons, de la recherche et des tailles) ; elle n’apparaît pas dans Propriétés, qui donne 0 o pour le dossier de montage (VHD du 1er décembre). | [Suivi](102-faibles.md#L21) |
| **F163** | Corrigé, validé par l’utilisateur le 1er décembre | VHD monté dans un dossier de C: : glisser depuis C: vers ce dossier propose Copier par défaut. | [Suivi](102-faibles.md#L113) |
| **E2 / WM7** | Validé le 1er décembre (partage réseau ; stratégie après la correction 445dc964 : interrupteur verrouillé, suppression définitive, Corbeille de nouveau utilisée dès la stratégie levée sans relancer Oxyde) | Partage `\\172.26.199.81\OxydeRW` : la suppression est proposée d’emblée comme définitive. NoRecycleFiles : la stratégie s’applique bien à tous les lecteurs (comme dans Windows), mais Oxyde la lisait par `SHRestricted`, qui garde la première réponse jusqu’à la fin du processus : levée pendant qu’Oxyde tournait, Oxyde continuait de supprimer définitivement partout. De plus, ses propriétés de la Corbeille laissaient changer un réglage que la stratégie ignore. Maintenant : stratégie relue à chaque suppression, interrupteur verrouillé avec un message tant qu’elle s’applique, réglage propre au volume conservé. | [Suivi](100-plan-remediation.md#L107) |
| **F109** | Corrigé, clos sur son test automatique (accord de l’utilisateur le 1er décembre) | Un élément sans identité ne se provoque pas à la main sur un disque ordinaire ; le test simule une sélection mixte : Annuler restaure les éléments prouvés et nomme les autres, laissés en Corbeille. | [Suivi](102-faibles.md#L69) |
| **E10** | IME japonais validé, variantes hors d’atteinte ici | Tester la composition avec les IME chinois et coréen sous Windows. | [Suivi](100-plan-remediation.md#L147) |
| **WI1** | Corrigé, validé à l’écran le 1er décembre | Copie d’un dossier vers `\\?\UNC\172.26.199.81\OxydeRW`, puis vers le même partage monté en W: ; Ctrl+Z retire les deux. Défaut d’affichage trouvé : le fil d’Ariane d’un chemin `\\?\` commençait par « ? » et « UNC » ; corrigé (31705c76), il part du serveur ou du lecteur. | [Suivi](100-plan-remediation.md#L116) |
| **WM8** | Corrigé, validé à l’écran le 1er décembre | Dossier OneDrive avec un fichier local et deux fichiers en ligne seule contenant le même mot : la recherche de contenu ne trouve que le local, les deux autres restent en ligne seule (attributs inchangés). Défaut d’affichage trouvé : le bandeau d’une recherche sur le contenu seul affichait '' ; corrigé (77f68838), il montre le texte cherché. | [Suivi](100-plan-remediation.md#L175) |
| **WF2** | Corrigé, repli spécifique non testable ici | Vérifier le parcours par composants sur une ancienne build sans OBJ_DONT_REPARSE. Aucune build de ce genre ici. | [Suivi](100-plan-remediation.md#L117) |

## Linux — Neuf tests de copie directe

Tous faits le 1er décembre dans Xvfb sous WSL (images FAT32, exFAT et NTFS par udisks, Samba local par GVfs). Détails dans la checklist.

| Scénario | Résultat | Référence |
|---|---|---|
| Copie vers ext4 et FAT/exFAT | Seul le nom final apparaît, sha256 identique, date gardée, mode gardé là où le système de fichiers en a. | [Checklist](tests-linux.md#L225) |
| Annulation d’une nouvelle copie | Partiel supprimé, même pendant « Finalizing… ». | [Checklist](tests-linux.md#L226) |
| Annulation d’un remplacement | Ancien contenu et date intacts, `.big.bin.oxyde-…` passager supprimé. | [Checklist](tests-linux.md#L227) |
| Copie sur NTFS via ntfs-3g | Copie, remplacement annulé et terminé ; aucun `.fuse_hidden`. | [Checklist](tests-linux.md#L228) |
| Copie sur SMB via GVfs | Annulée : partiel supprimé ; terminée : sha256 identique. | [Checklist](tests-linux.md#L229) |
| Dossiers 0333 et 1733 | Copie possible dans les deux ; annulée, le partiel est supprimé (le cas « impossible à supprimer » n’arrive pas ainsi). | [Checklist](tests-linux.md#L230) |
| Arrêt forcé et relance | ext4 et exFAT : avis et partiel supprimé ; ntfs-3g : partiel gardé, journalisé. | [Checklist](tests-linux.md#L231) |
| Compression ZIP et TAR.ZST | Nom final dès le début, `(1)` si pris, supprimée à l’annulation. | [Checklist](tests-linux.md#L232) |
| Déplacement USB puis Annuler | Annulé en cours ou défait par Ctrl+Z : fichier revenu, aucun `.oxyde-history-`. | [Checklist](tests-linux.md#L233) |

## Linux — Intégrations et variantes de test

Ces lignes demandaient un vrai bureau Linux, un matériel ou un paquet que WSL n’offre pas. Faites le 1er décembre sur Fedora 45 natif (nid mutter, toolbox, Firefox Flatpak) sauf ce qui reste indiqué.

| ID | État de la remédiation | Scénario restant | Référence |
|---|---|---|---|
| **LM2 / LF1** | Toolbox et NixOS validés le 1er décembre ; trois défauts NixOS du bac à sable corrigés (sonde, lien du store, chemins GStreamer) | Aucun. | [Checklist](tests-linux.md#L112) |
| **LF2** | Validé le 1er décembre : .deb (Ubuntu 24.04) et paquet pacman (Arch, PKGBUILD local faute de paquet AUR) ; le .deb recommande `curl \| wget` | Aucun ; le vrai paquet AUR quand il existera. | [Checklist](tests-linux.md#L114) |
| **LF4** | Corrigé, validé le 1er décembre (cache sur ramfs sans bail) | Aucun ; un vrai dossier personnel NFS reste possible. | [Checklist](tests-linux.md#L117) |
| **F45** | Validé le 1er décembre avec Nautilus et Dolphin réels (nid mutter) | Aucun ; une session Plasma complète reste possible. | [Résultat](tests-linux.md#L170) |
| **F55** | Validé le 1er décembre (VM NixOS GNOME, vrai partage) : portail intact pendant le partage, redémarré 2 s après. Réglage masqué quand le portail ne lit pas le `.portal` de l’utilisateur (NixOS) | Aucun. | [Résultat](tests-linux.md#L174) |
| **M22** | Validé depuis Firefox le 1er décembre | Aucun. | [Résultat](tests-linux.md#L119) |
| **F56** | Validé depuis Firefox le 1er décembre | Aucun. | [Résultat](tests-linux.md#L175) |
| **E10** | IBus et Fcitx 5 (X11, Pinyin) validés le 1er décembre | Aucun sous Linux. | [Checklist](tests-linux.md#L263) |
| **M40** | Validé le 1er décembre avec une vraie ISO de Windows 11 | Aucun. | [Résultat](tests-linux.md#L71) |
| **Haut sur le réseau** | Validé le 1er décembre (GVfs, port non standard, fenêtre Ouvrir) ; le partage quitté est sélectionné (8c46e643) | Montage noyau CIFS : Haut remonte au dossier parent. | [Checklist](tests-linux.md#L256) |

Validés le 1er décembre (Xvfb sous WSL) : **M100** (déplacement d’un dossier contenant un tube : arrêt immédiat, rien de laissé), **M64** (GVfs laissé fermé par « Tout développer », ouvert seul ensuite), **M99 / M54 / M61** (entrée visible dans `gio trash --list`, la corbeille de Nautilus ; Annuler et Rétablir), **M11** et **M85** sous Linux. [Checklist](tests-linux.md)

## Interface et opérations — Validées le 1er décembre

| ID | Résultat | Référence |
|---|---|---|
| **M9** | Linux : dossier surveillé supprimé, puis Démonter : le démontage passe, l’échec de désinscription est seulement journalisé. | [Checklist](tests-linux.md) |
| **M23** | Linux : nouvelle adresse pendant l’invite SMB : l’invite se ferme. | [Checklist](tests-linux.md) |
| **M24** | Linux : fermeture demandée deux fois pendant l’application récursive des droits : refusée, puis l’échec partiel est affiché. | [Checklist](tests-linux.md) |
| **F202** | Linux : droits relus après un changement externe, second OK appliqué ; message corrigé. | [Checklist](tests-linux.md) |

## Validations déjà consignées et limites actées

- **Windows, à l’écran**. F67, F93, M70 et O89, notification de récupération NTFS/exFAT, et Annuler/Rétablir sur USB. [Compte rendu](100-plan-remediation.md#L286)
- **Windows, côté moteur**. M66 et M79, notamment. [Compte rendu](100-plan-remediation.md#L285)
- **Windows, à l’écran, 28 novembre**. Oxyde piloté par clavier, souris et captures :
  - M2 (F2 renomme l’élément du curseur), M3 (F2 et Ctrl+Maj+N sans effet dans la corbeille), M5 (croix, Maj+clic puis saisie : « xy », sans panique), M6 (Ctrl+C et Ctrl+X refusés dans le champ masqué, Couper et Copier grisés dans son menu), M7 (menu « Exécuter » de repli, sans panique).
  - M12 : un glisser depuis la corbeille déposé dans l’Explorateur sortait l’élément de la corbeille. Corrigé (4b9b722c) : rien n’est offert hors d’Oxyde, vérifié.
  - M16 (deux invites de mot de passe à la suite, deux archives extraites), M18 (nouvelle fenêtre, racine de l’autre volet, résultats dans ce volet), M19 (Ctrl+X A, Ctrl+C B, Ctrl+V : B copié ; en local, pas sur un partage lent), M25 (Tab saute la capacité masquée, Échap ferme).
  - F171 (l’erreur reste après un tri) et F172 (Entrée sans sélection ne fait rien, avec sélection répond le chemin), par le lanceur `--choose`.
  - M10 : 20 fichiers créés pendant le démontage d’une ISO depuis Oxyde, tous affichés ensuite.
  - M11 : la disparition passagère d’un lecteur (SUBST retiré environ une seconde, pendant les relevés déclenchés par le montage d’une ISO) redirigeait l’onglet : une notification amène deux relevés en 150 ms. Corrigé (38156904) : un lecteur doit manquer deux secondes. Vérifié : onglet et historique gardés ; un vrai retrait est pris en compte vers 3 s.
  - M85 : un .ico 32 bits à alpha nul s’affichait vide dans la grille et les aperçus (décodeur `image`, pas le chemin HICON corrigé en 8190cc52). Corrigé (354625e0) : le masque AND décide de la transparence. Vérifié avec une icône sans masque et une icône à quart transparent.
  - F68 : serveur muet simulé (port 445 qui accepte sans répondre, dans WSL) : l’onglet abandonne à 30 s et dit que le serveur n’a pas répondu ; l’énumération de `\\PCS` liste ses partages.
- **Windows, tests automatiques, 28 novembre**. M92 : un écouteur qui refuse l’écrasement dans OnOverwrite fait redemander Oxyde, et le fichier existant est conservé (2c958470).
- **Limites actées**. Les décisions sur M14, F77 et WM1 figurent dans la liste des choix volontaires. [Décisions](101-restes.md#L87)
