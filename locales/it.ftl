common-cancel = Annulla

rename-title = Rinomina

rename-name-placeholder = Nome del file

rename-error-empty-name = Il nome non può essere vuoto.

rename-error-already-exists = Qui esiste già un file o una cartella con questo nome.
rename-error-case-only = Questo volume ignora le maiuscole: rinomini prima con un altro nome.

rename-error-not-found = L’elemento da rinominare non esiste più o non è accessibile.

rename-error-access-denied = Impossibile rinominare. Controlla i permessi di questo elemento.

rename-error-invalid-name = Rinomina non riuscita. Controlla il nome e riprova.

rename-error-unavailable = Questo elemento non può essere rinominato al momento.

rename-error-task-failed = Rinomina non riuscita. Riprova.

conflict-skip-all = Ignora tutti
conflict-keep-all = Mantieni tutti

conflict-replace-all = Sostituisci tutti

common-close = Chiudi

common-retry = Riprova

settings-title = Preferenze
settings-shortcuts = Scorciatoie da tastiera

settings-appearance = Aspetto

settings-theme = Temi
theme-window-title = Temi
theme-color-vision = Visione dei colori
theme-color-vision-description =
    Adatta i colori delle icone dei file e degli stati, in tutti i temi.
    Rosso-verde: protanomalia e deuteranomalia, in cui rosso, arancione e verde si confondono.
    Blu-giallo: tritanomalia, in cui blu e verde, giallo e viola si confondono.
color-vision-typical = Standard
color-vision-red-green = Rosso-verde
color-vision-blue-yellow = Blu-giallo
theme-follow-system = Segui la modalità del sistema
theme-follow-system-hint = Un tema per la modalità chiara e uno per quella scura: Oxyde cambia insieme al sistema.
theme-system-light = Il sistema è in modalità chiara: Oxyde mostra il tema scelto per questa modalità.
theme-system-dark = Il sistema è in modalità scura: Oxyde mostra il tema scelto per questa modalità.
theme-system-unknown = Non disponibile: il sistema non indica se è in modalità chiara o scura.
theme-light-section = Temi chiari
theme-dark-section = Temi scuri
theme-light-mode = Modalità chiara
theme-dark-mode = Modalità scura
theme-current-mode = Modalità attuale
theme-preview = Anteprima
theme-preview-light = Anteprima della modalità chiara: Oxyde torna al tema della modalità scura alla chiusura di questa finestra.
theme-preview-dark = Anteprima della modalità scura: Oxyde torna al tema della modalità chiara alla chiusura di questa finestra.
theme-use = Usa questo tema
theme-use-light = Usa in modalità chiara
theme-use-dark = Usa in modalità scura
theme-create-from = Crea un tema a partire da questo…
theme-edit-command = Modifica…
theme-edit = Modifica «{ $name }»
theme-intro = Un tema di Oxyde si riduce a sei colori. Tutti gli altri ne derivano: testo secondario, bordi, stati al passaggio del puntatore, barre di scorrimento e i contrasti minimi che mantengono leggibile l’interfaccia.
theme-create = Crea da «{ $name }»
theme-delete = Elimina
theme-delete-question = Eliminare il tema «{ $name }»? L’operazione non può essere annullata.
theme-unsaved-title = Modifiche non salvate
theme-leave-question = Scartare le modifiche a «{ $name }»?
theme-discard = Scarta
theme-save = Salva
theme-name = Nome
theme-new-name = { $name } personalizzato
theme-color-background = Sfondo
theme-color-background-description = Pannello file inattivo, quando la vista è divisa.
theme-color-active-background = Sfondo attivo
theme-color-active-background-description = Pannello file attivo e finestre secondarie.
theme-color-sidebar = Barra laterale
theme-color-sidebar-description = Barra laterale, barra del titolo e barra delle schede.
theme-color-surface = Superficie
theme-color-surface-description = Menu, campi, intestazioni delle finestre e scheda attiva.
theme-color-text = Testo
theme-color-text-description = Testo principale; testo secondario e bordi ne derivano.
theme-color-accent = Accento
theme-color-accent-description = Selezione, pulsanti principali, focus e cartelle.
theme-picker-hint = Scegli un colore a sinistra, poi regolalo nel quadrato e nella striscia delle tinte, oppure digita il suo codice esadecimale (#3d5af1 o #fa0).
theme-contrast-low = Contrasto del testo: { $ratio }:1. Punta ad almeno 4,5:1 perché resti leggibile.

settings-scale = Scala dell’interfaccia

settings-scale-value = { $percentage }%

settings-scale-reset = Ripristina la scala al 100%

settings-language = Lingua

theme-dark = { $name } Scuro

theme-light = { $name } Chiaro

settings-files = File

settings-hidden = File nascosti

settings-hidden-description = Mostra file e cartelle nascosti, inclusi i nomi che iniziano con un punto

settings-system = File di sistema

settings-system-description = Mostra file e cartelle contrassegnati come elementi di sistema dal SO

settings-previews = Anteprime multimediali

settings-previews-description = Mostra le anteprime dei file nei suggerimenti dell’elenco
settings-space-viewer = Visualizzatore (Spazio)
settings-space-viewer-own = Visualizzatore di Oxyde
settings-space-viewer-path = Percorso di un’applicazione da aggiungere
settings-space-viewer-browse = Sfoglia…
settings-space-viewer-remove = Rimuovi dall’elenco
settings-space-viewer-description = La barra spaziatrice apre l’elemento selezionato in una finestra del Visualizzatore, o nell’applicazione scelta, che ne riceve il percorso. Le applicazioni aggiunte, e le anteprime rapide installate che Oxyde trova, restano nell’elenco per passare dall’una all’altra. Ciò che l’applicazione non può aprire, come il contenuto di un archivio, resta al Visualizzatore.
settings-space-viewer-title = Scegli un’applicazione per la barra spaziatrice
settings-space-viewer-accept = Scegli
settings-space-viewer-filter = Applicazioni

settings-grid-thumbnails = Miniature delle immagini nella griglia

settings-grid-thumbnails-description = Mostra le miniature delle immagini direttamente nelle schede della griglia

settings-about = Informazioni

settings-version = Versione { $version }


settings-save-error = Preferenze applicate, ma impossibile salvarle. Riprova.

settings-load-error = Impossibile leggere le preferenze salvate. Le modifiche non verranno salvate per proteggere il file.

status-folders = { $count ->
    [one] { $number } cartella
   *[other] { $number } cartelle
    }

status-files = { $count ->
    [one] { $number } file
   *[other] { $number } file
    }

view-details = Vista dettagli

view-grid = Vista griglia
view-tiles = Vista a riquadri
grid-card-size = Dimensione degli elementi
grid-size-small = Elementi piccoli
grid-size-medium = Elementi medi
grid-size-large = Elementi grandi
grid-gallery = Galleria

selected-files = { $count ->
    [one] { $number } file selezionato ({ $size })
   *[other] { $number } file selezionati ({ $size })
    }

selected-folders = { $count ->
    [one] { $number } cartella selezionata ({ $size })
   *[other] { $number } cartelle selezionate ({ $size })
    }

selected-mixed = { $folder_count ->
    [one] { $folders } cartella
   *[other] { $folders } cartelle
    } e { $file_count ->
    [one] { $files } file
   *[other] { $files } file
    } selezionati ({ $size })

tooltip-type = Tipo: { $value }

tooltip-size = Dimensione: { $value }
tooltip-contains = Contenuto: { $value }

tooltip-modified = Modificato: { $value }
tooltip-permissions = Permessi: { $value }

tooltip-location = Posizione: { $value }
tooltip-original-location = Posizione originale: { $value }
tooltip-deleted = Eliminato: { $value }
cloud-status-online-only = Disponibile solo online
cloud-status-locally-available = Disponibile in locale
cloud-status-always-available = Sempre disponibile offline
cloud-status-sync-pending = Sincronizzazione in attesa
cloud-status-syncing = Sincronizzazione in corso
cloud-keep-offline = Mantieni disponibile offline
cloud-make-online-only = Rendi disponibile solo online
cloud-availability-failed = Impossibile modificare la disponibilità degli elementi nel cloud

menu-open = Apri

menu-open-new-tab = Apri in nuova scheda
menu-open-terminal = Apri nella console
menu-open-terminal-windows = Apri nel Terminale

menu-pin-quick-access = Aggiungi ad Accesso rapido

menu-unpin-quick-access = Rimuovi da Accesso rapido
menu-add-favorite = Aggiungi ai preferiti
menu-remove-favorite = Rimuovi dai preferiti

menu-cut = Taglia

menu-copy = Copia

menu-paste = Incolla
menu-paste-into-folder = Incolla nella cartella

menu-rename = Rinomina

menu-delete = Elimina

menu-properties = Proprietà

menu-more-options = Altre opzioni

menu-new-item = Nuovo
menu-new-empty-file = File vuoto
menu-open-templates-folder = Apri la cartella dei modelli
menu-new-folder = Nuova cartella
menu-new-file = Nuovo file

menu-duplicate-tab = Duplica scheda
menu-move-tab-to-new-window = Sposta in una nuova finestra
menu-new-window = Nuova finestra

menu-close-other-tabs = Chiudi altre schede
menu-close-tabs-to-right = Chiudi schede a destra
menu-close-tabs-to-left = Chiudi schede a sinistra
menu-close-duplicate-tabs = Chiudi schede duplicate
menu-reopen-closed-tab = Riapri scheda chiusa

menu-close-tab = Chiudi scheda

menu-select-all = Seleziona tutto
menu-deselect-all = Deseleziona tutto
menu-invert-selection = Inverti selezione



column-name = Nome

column-type = Tipo

column-size = Dimensione

column-modified = Modificato
column-permissions = Permessi

file-type-folder = Cartella

file-type-file = File

file-type-symlink = Link simbolico
file-type-broken-link = Link interrotto

file-type-junction = Giunzione di directory

empty-filtered = Nessun elemento corrisponde ai filtri.

folder-loading = Caricamento della cartella…

folder-empty = Questa cartella è vuota.

preview-loading = Caricamento dell’anteprima…

operation-failed = Operazione non riuscita

path-placeholder = Percorso

navigation-back = Indietro

navigation-forward = Avanti

navigation-refresh = Aggiorna

navigation-undo = Annulla

navigation-redo = Ripristina

operation-copy = Copia

operation-move = Sposta

operation-rename = Rinomina

operation-delete = Elimina

operation-compress = Compressione

operation-extract = Estrazione

operation-extract-here = Estrai archivio
operation-extract-to = Estrai in…
operation-extract-to-title = Estrai in
operation-extract-to-accept = Estrai

operation-new-folder = Nuova cartella


operations-title = { $count ->
    [1] Operazione ({ $count })
   *[other] Operazioni ({ $count })
    }

operations-show-panel = Mostra operazioni


operations-queued = In coda

operations-calculating = Calcolo in corso...

operations-running = In corso

operations-paused = In pausa
operations-waiting = In attesa di risposta
operations-answer = Rispondi

operations-cancelled = Annullata

operations-completed = Completato
operations-incomplete = Incompleta

operations-error = Non riuscita


operations-to = A: { $path }
operations-from = Da: { $path }
operations-source-summary = { $count ->
    [1] { $name } e { $number } altro
   *[other] { $name } e altri { $number }
    }
operations-group-running = In corso
operations-group-finished = Terminate
operations-dismiss-finished = Rimuovi terminate
operations-turbo = Turbo
operations-outcome-count = { $value }: { $number }

operations-items = { $count ->
    [1] { $done } / { $total } elemento
   *[other] { $done } / { $total } elementi
    }
operations-found = { $count ->
    [one] { $number } elemento trovato
   *[other] { $number } elementi trovati
    }

operations-remaining = Tempo rimanente: { $seconds } s

operations-duration = Durata: { $duration }

operations-average = Media: { $speed }

operations-speed-waiting = In attesa...
operations-finalizing = Finalizzazione…
operations-stage-writing = Scrittura sul disco…
operations-stage-writing-short = Scrittura…
operations-stage-verifying = Verifica della copia…
operations-stage-verifying-source = Verifica dell’origine…
operations-stage-verifying-short = Verifica… { $percent }%
operations-stage-removing-source = Rimozione dell’origine…
operations-stage-removing-short = Rimozione…
operations-verified = Verificato: { $percent }%
operations-all-verified = Dati verificati
operations-read-back = Riletto: { $percent }%
operations-all-read-back = Copia riletta

operations-pause = Pausa

operations-resume = Riprendi

operations-stop = Annulla operazione

operations-fast = Modalità rapida attiva. Fai clic per passare alla modalità normale

operations-normal = Modalità normale attiva. Fai clic per passare alla modalità rapida

operations-dismiss = Rimuovi


operations-empty = Nessuna operazione

name-filter-placeholder = Filtra per nome
filter-clear = Cancella
filter-clear-all = Cancella i filtri
filter-all = Tutto
filter-custom = Personalizzato…
filter-keep = Mantieni cambiando cartella
filter-search-types = Cerca un tipo
filter-from = Dal
filter-to = Al
filter-min = Min
filter-max = Max
regex = Espressione regolare
regex-help = Guida alle espressioni regolari
wildcards-help = Guida ai caratteri jolly
pattern-space = Uno spazio
pattern-start = All’inizio
pattern-end = Alla fine
pattern-group = Parte da riprendere con $1, $2…
filter-title-name = Filtra per nome
filter-title-location = Filtra per posizione
filter-title-original-location = Filtra per posizione originale
filter-title-type = Filtra per tipo
filter-title-size = Filtra per dimensione
filter-title-permissions = Filtra per permessi
filter-title-modified = Filtra per data di modifica
filter-title-deleted = Filtra per data di eliminazione
filter-right-click = Clic destro per filtrare
filter-summary-name = Nome: { $value }
filter-summary-text = Testo: { $value }
filter-hidden = { $count ->
    [one] { $number } nascosto
   *[other] { $number } nascosti
    }

undo-operation = Annulla: { $operation }

redo-operation = Ripeti: { $operation }



sidebar-pinned = Fissati
sidebar-favorites = Preferiti
sidebar-favorite-missing = Cartella non trovata: è stata spostata o eliminata, oppure la sua unità non è collegata.



sidebar-network = Rete
sidebar-linux = Linux

# Platform name of the trash; `-trash` is aliased at load time.
-trash-windows = Cestino
-trash-linux = Cestino

sidebar-trash = { -trash }
sidebar-home = Cartella home

size-tiny = Minuscolo (< 10 KB)

size-small = Piccolo (10 KB - 1 MB)

size-medium = Medio (1 MB - 100 MB)

size-large = Grande (100 MB - 1 GB)

size-huge = Enorme (> 1 GB)

date-today = Oggi

date-yesterday = Ieri

date-this-week = Questa settimana

date-last-week = Settimana scorsa

date-older = Più vecchio

path-error-not-found = Questa cartella non è stata trovata o non è più disponibile.

path-error-access-denied = Cartella protetta (Sono richiesti diritti di amministratore)
path-error-access-denied-by-server = Il server nega al tuo account l’accesso a questa cartella.
path-error-locked = Questa unità è bloccata da BitLocker.

path-error-failed = Impossibile aprire la cartella. Controlla il percorso e riprova.
path-error-server-no-answer = Il server non ha risposto in tempo. Riprova quando sarà raggiungibile.
path-error-archive = Impossibile leggere questo archivio: è danneggiato, incompleto o in un formato non supportato.

undo-failed = Impossibile annullare: { $detail }
undo-copy-identity-changed = Questo elemento non corrisponde più all’oggetto copiato originale: { $detail }. L’annullamento è stato interrotto per preservare i file.
undo-copy-unverified = La cronologia non consente di verificare l’identità di questa copia: { $detail }. I file sono stati conservati.
undo-copy-last = L’origine non esiste più o è cambiata, questa copia è l’ultima: { $detail }. È stata conservata.

undo-overwrite-unavailable = Questa azione non può essere annullata perché ha sostituito file esistenti.
undo-archive-unavailable = Questa operazione su un archivio non può essere annullata.
undo-portable-unavailable = I trasferimenti verso un telefono e le eliminazioni al suo interno non possono essere annullati.
undo-closed-unavailable = Questo trasferimento non può essere annullato: include una cartella che ora solo un amministratore può aprire.

redo-failed = Impossibile ripetere: { $detail }
redo-copy-source-changed = L’origine è cambiata dopo la copia: { $detail }. La ripetizione è stata interrotta per preservare i file.
redo-copy-unverified = La cronologia non consente di verificare questa copia: { $detail }. Avvia una nuova copia dalla cartella di origine.

prepare-failed = Impossibile preparare l’operazione: { $detail }

transfer-failed = Trasferimento non riuscito: { $detail }

drag-copy = Copia

drag-move = Sposta
drag-choose-on-drop = Scegli al rilascio
drop-copy-here = Copia qui
drop-move-here = Sposta qui
drop-extract-here = Estrai qui

new-folder-name = Nuova cartella

new-folder-numbered = Nuova cartella ({ $number })
create-link = Crea collegamento
create-shortcut = Crea collegamento
create-desktop-shortcut = Crea collegamento sul desktop
paste-link = Incolla come collegamento
paste-shortcut = Incolla collegamento
drop-create-link-here = Crea collegamento qui
drop-create-shortcut-here = Crea collegamento qui
link-name = Collegamento a { $name }
link-name-numbered = Collegamento a { $name } ({ $number })
shortcut-name = { $name } - Collegamento
shortcut-name-numbered = { $name } - Collegamento ({ $number })
operation-new-link = Nuovo collegamento
operation-new-shortcut = Nuovo collegamento
pasted-image-name = Immagine incollata
operation-paste-image = Incolla immagine
paste-no-answer = L’applicazione da cui è stata fatta la copia non risponde.
clipboard-busy = Un’altra applicazione sta usando gli appunti. Riprovare.
paste-unreadable-for-phone = Questi file non si possono incollare direttamente su un telefono. Incollarli prima in una cartella del computer.
paste-image-too-large = L’immagine copiata è troppo grande per essere incollata.
paste-image-unreadable = Impossibile leggere l’immagine copiata. Copiala di nuovo.
paste-image-refused = Qui non è possibile incollare un’immagine.
link-impossible = Non è possibile creare qui un collegamento a questo elemento.
administrator-new-link = Creare un collegamento qui richiede i diritti di amministratore.
administrator-new-shortcut = Creare un collegamento qui richiede i diritti di amministratore.
undo-new-link-changed = L’elemento non corrisponde più a quello creato: { $detail }. L’annullamento è stato interrotto per preservare i file.
undo-new-link-unverified = La cronologia non consente di verificare questo elemento: { $detail }. È stato conservato.
undo-new-link-missing = L’elemento creato non è stato trovato: { $detail }. L’annullamento è stato interrotto senza eliminare altri elementi.
redo-new-link-conflict = In questa posizione esiste già un elemento: { $detail }. Il ripristino non lo sostituisce.
redo-new-link-parent-missing = La cartella superiore non è stata trovata: { $detail }. Il ripristino non ricrea le cartelle superiori.
new-file-name = Nuovo file
new-file-numbered = Nuovo file ({ $number })
new-template-name = Nuovo { $type }
new-item-numbered = { $name } ({ $number })

native-menu-empty = Nessun comando disponibile
native-menu-entry-gone = Windows non offre più questo comando qui
native-menu-pin-entry = Mostra nel menu principale
native-menu-unpin-entry = Lascia in Altre opzioni

native-menu-failed = Impossibile caricare il menu di sistema: { $detail }
shell-name-unaddressable = La shell di Windows non può gestire un elemento il cui nome termina con un punto o uno spazio: { $path }
native-menu-timeout = Il menu di sistema non risponde

drag-items = { $count ->
    [one] { $number } elemento
   *[other] { $number } elementi
    }

native-menu-loading = Caricamento del menu…

local-drive = Disco locale ({ $drive })
disc-drive = Unità CD/DVD ({ $drive })
unlabeled-volume = Volume da { $size }
volume-name-local = Questo nome vale solo in Oxyde: il disco non viene modificato, e gli altri sistemi e applicazioni continuano a chiamarlo come prima. Svuota il campo per ripristinare il nome originale.

unknown-item = Sconosciuto

menu-expand-all = Espandi tutto

menu-collapse-all = Riduci tutto

menu-copy-path = Copia percorso
menu-copy-image = Copia immagine

sidebar-collapse-all = Riduci tutto

sidebar-scroll-top = Torna su

sidebar-collapse = Comprimi barra laterale

sidebar-expand = Espandi

settings-windows-icons = Icone di Windows

settings-windows-icons-description = Usa le icone di Windows per file e cartelle.

settings-checkboxes = Caselle di selezione

settings-checkboxes-description = Seleziona più elementi senza tenere premuto Ctrl.
settings-action-bar = Barra delle azioni unica
settings-action-bar-description = Mostra un'unica barra delle azioni sotto la barra del titolo, per il riquadro attivo.
settings-action-bar-small = Piccola
settings-action-bar-medium = Media
settings-action-bar-large = Grande

settings-permissions-column = Colonna Permessi
settings-permissions-column-description = Mostra i permessi di accesso in ottale nella vista elenco.

settings-path-tracking = Segui percorso attivo

settings-path-tracking-description = Espandi le cartelle superiori e mostra la cartella attiva nella barra laterale.

settings-date-format = Formato data

date-format-us = Stati Uniti (MM/GG/AAAA)

date-format-european = Europeo (GG/MM/AAAA)

date-format-iso = ISO 8601 (AAAA-MM-GG)

settings-network = Rete

settings-network-description = Mostra le risorse di rete nel pannello sinistro.
settings-system-integration = Integrazione di sistema
settings-default-file-manager = File manager predefinito
settings-default-file-manager-description = Quando un’altra applicazione apre una cartella, o propone «Mostra nella cartella», è Oxyde a mostrarla. L’icona del file manager nel dock apre sempre quello del sistema.
settings-default-file-manager-description-windows = Quando un’altra applicazione apre una cartella, o propone «Mostra nella cartella», è Oxyde a mostrarla, come con la scorciatoia Windows+E. Le applicazioni che avviano da sole Esplora file lo aprono sempre.
settings-default-file-manager-error = Impossibile cambiare il file manager predefinito.
shell-open-in-oxyde = Apri in Oxyde
settings-file-chooser = Finestre Apri e Salva
settings-file-chooser-description = Quando un’altra applicazione chiede un file da aprire o un posto dove salvare, la finestra è quella di Oxyde. Le applicazioni che disegnano la propria finestra la mantengono.
settings-file-chooser-windows = Finestre Apri e Salva (sperimentale)
settings-file-chooser-description-windows = Quando un’altra applicazione chiede un file da aprire o un posto dove salvare, la finestra è quella di Oxyde. Le applicazioni che aggiungono proprie opzioni alla finestra, quelle avviate come amministratore e quelle a 32 bit mantengono quella di Windows.
settings-file-chooser-error = Impossibile cambiare le finestre Apri e Salva.
file-chooser-title = Apri file
file-chooser-folder-title = Seleziona cartella
file-chooser-select = Seleziona
file-chooser-save-title = Salva file
file-chooser-save-files-title = Salva i file
file-chooser-save = Salva
file-chooser-name = Nome
file-chooser-type = Tipo
file-chooser-name-placeholder = Nome del file
file-chooser-replace-title = { $count ->
    [one] Sostituisci file
   *[other] Sostituisci i file
}
file-chooser-replace-prompt = { $count ->
    [one] Un file chiamato «{ $name }» esiste già. Vuoi sostituirlo?
   *[other] { $number } file esistono già. Vuoi sostituirli?
}
file-chooser-replace-location = { $count ->
    [one] Si trova in «{ $folder }».
   *[other] Si trovano in «{ $folder }».
}
file-chooser-replace-warning = { $count ->
    [one] Sostituirlo ne sovrascrive il contenuto.
   *[other] Sostituirli ne sovrascrive il contenuto.
}

settings-region-language = Regione e Lingua

settings-performance = Prestazioni

settings-turbo = Modalità Turbo


settings-data = Dati dell’applicazione

settings-clear-cache = Svuota cache app

settings-reset-preferences = Ripristina preferenze

title-new-panel = Nuovo pannello a destra

title-tools = Ricerca

tool-sizes = Calcola dimensioni
tool-sizes-description =
    Consigliato solo su un SSD interno.
    Legge tutte le sottocartelle della cartella aperta, il che può rallentare altre attività.
    Resta attivo, tranne passando a un disco rigido, un’unità esterna o un server.

tool-search = Ricerca avanzata

quick-search = Ricerca rapida

quick-search-title = «{ $query }» in { $folder }

search-title = Ricerca di «{ $query }» in { $folder }

search-title-all = Ricerca in { $folder }

search-criterion-content = Contenuto: { $value }

search-criterion-this-folder = Senza sottocartelle

search-criterion-archives = Archivi inclusi

quick-search-running = Ricerca in corso…

quick-search-limited = Limite di { $number } risultati raggiunto

quick-search-empty = Nessun risultato

quick-search-failed = Impossibile cercare

quick-search-close = Chiudi la ricerca

open-file-location = Apri percorso file

column-location = Posizione
column-state = Stato

tool-duplicates = Trova duplicati
batch-rename = Rinomina in blocco…
batch-heading = Rinomina in blocco
batch-single = Rinomina questo elemento
batch-show-rules = Mostra le regole
batch-hide-rules = Nascondi le regole
batch-rules = Regole
batch-add-rule = Aggiungi una regola
batch-no-rule = Nessuna regola. Aggiungine una per cambiare i nomi.
batch-move-up = Sposta la regola su
batch-move-down = Sposta la regola giù
batch-delete-rule = Elimina la regola
batch-rule-error = Espressione non valida: { $error }
batch-replace = Sostituisci
batch-add-text = Aggiungi testo
batch-remove-text = Rimuovi testo
batch-case = Cambia maiuscole
batch-clean = Pulisci
batch-compose = Componi il nome
batch-number = Numera
batch-pad = Completa i numeri
batch-numbers = Numeri
batch-numbers-all = Tutti i numeri
batch-numbers-first = Il primo numero
batch-numbers-last = L’ultimo numero
batch-pad-summary = { $numbers }, { $digits } cifre
batch-find = Cerca
batch-with = Sostituisci con
batch-match-case = Maiuscole/minuscole
batch-all = Tutte le occorrenze
batch-text = Testo
batch-new-name = Nome composto
batch-place = Posto
batch-position = Posizione
batch-count = Caratteri
batch-remove-what = Rimuovi
batch-case-choice = Maiuscole
batch-at-start = All’inizio
batch-at-end = Alla fine
batch-at-position = Alla posizione
batch-at-position-from-end = Alla posizione dalla fine
batch-remove-at = Caratteri in una posizione
batch-remove-at-summary = { $count ->
    [one] { $count } carattere alla posizione { $position }
   *[other] { $count } caratteri alla posizione { $position }
    }
batch-prefix = Il prefisso
batch-suffix = Il suffisso
batch-first = I primi caratteri
batch-last = Gli ultimi caratteri
batch-before-text = Tutto fino a
batch-after-text = Tutto da
batch-lower = minuscole
batch-upper = MAIUSCOLE
batch-title-case = Iniziale A Ogni Parola
batch-sentence-case = Solo la prima lettera
batch-clean-note = Rimuove gli spazi superflui all’inizio, alla fine e tra le parole.
batch-separators-to-spaces = Sostituisci _ e . con spazi
batch-remove-accents = Rimuovi gli accenti
batch-clean-spaces = Spazi superflui
batch-clean-separators = separatori
batch-clean-accents = accenti
batch-quoted = «{ $text }»
batch-nothing-to-find = Niente da cercare
batch-no-text = Nessun testo
batch-under-condition = con condizione
batch-insert-field = Inserisci un campo
batch-previous = Nome ricevuto
batch-counter = Contatore
batch-today = Data di oggi
batch-start = Inizio
batch-step = Passo
batch-digits = Cifre
batch-counter-style = Stile
batch-auto = Auto
batch-format = Formato
batch-custom-format = Personalizzato
batch-pattern = Schema
batch-pattern-help = AAAA anno, AA anno breve, MM mese, GG giorno, hh ora, mm minuto, ss secondo
batch-if-missing = Se il valore manca
batch-flag = Segnala il file
batch-skip = Ignora la regola
batch-fixed-text = Testo fisso
batch-coverage = { $count ->
    [one] Presente in { $number } file su { $total }
   *[other] Presente in { $number } file su { $total }
    }
batch-family-file = File
batch-family-photo = Foto e video
batch-family-audio = Musica
batch-family-document = Documento
batch-stem = Nome senza estensione
batch-extension = Estensione
batch-parent = Cartella superiore
batch-size = Dimensione
batch-modified = Data di modifica
batch-created = Data di creazione
batch-taken = Data di scatto
batch-width = Larghezza
batch-height = Altezza
batch-dimensions = Dimensioni in pixel
batch-megapixels = Megapixel
batch-orientation = Orientamento
batch-make = Marca
batch-camera = Fotocamera
batch-lens = Obiettivo
batch-iso = Sensibilità ISO
batch-focal = Lunghezza focale
batch-aperture = Apertura
batch-exposure = Tempo di esposizione
batch-rating = Valutazione
batch-keywords = Parole chiave
batch-copyright = Diritti d’autore
batch-title = Titolo
batch-artist = Artista
batch-album = Album
batch-album-artist = Artista dell’album
batch-track = Traccia
batch-disc = Disco
batch-year = Anno
batch-genre = Genere
batch-duration = Durata
batch-author = Autore
batch-pages = Pagine
batch-kind = Tipo
batch-landscape = orizzontale
batch-portrait = verticale
batch-square = quadrato
batch-add-condition = Aggiungi una condizione
batch-condition = Solo se
batch-every = Tutte
batch-any = Almeno una
batch-remove-condition = Rimuovi la condizione
batch-otherwise = Altrimenti, scrivi
batch-add-otherwise = Aggiungi «Altrimenti»
batch-remove-otherwise = Rimuovi «Altrimenti»
batch-is-present = è presente
batch-is-absent = è assente
batch-equals = è uguale a
batch-contains = contiene
batch-excludes = non contiene
batch-starts-with = inizia con
batch-ends-with = finisce con
batch-at-least = è almeno
batch-below = è inferiore a
batch-is-file = è un file
batch-is-folder = è una cartella
batch-options = Opzioni
batch-applies-to = Si applica a
batch-scope = Nome senza l’estensione
batch-last-suffix = Nome senza l’ultimo suffisso
batch-full = Nome completo
batch-ext = Solo l’estensione
batch-as-options = Come nelle opzioni
batch-numbering-order = Ordine dei numeri
batch-order-list = Ordine dell’elenco
batch-order-name = Nome attuale
batch-per-folder = Ricomincia in ogni cartella
batch-descending = Ordine decrescente
batch-link-files = Tieni insieme i file associati (RAW, JPEG, XMP)
batch-number-duplicates = Aggiungi un numero ai duplicati
batch-windows-names = Nomi compatibili con Windows
batch-ruleset = Ricette
batch-recipe = Ricetta
batch-new-recipe = Nuova ricetta
batch-photo = Foto per data
batch-audio = Tracce di un album
batch-save = Salva «{ $name }»
batch-save-as = Salva con nome…
batch-save-recipe = Salva la ricetta
batch-delete = Elimina «{ $name }»
batch-recipe-name = Nome della ricetta
batch-recipe-exists = Una ricetta chiamata «{ $name }» esiste già. Vuoi sostituirla?
batch-import = Importa…
batch-import-title = Importa una ricetta
batch-import-accept = Importa
batch-export = Esporta…
batch-export-title = Esporta la ricetta
batch-export-accept = Esporta
batch-unread = Ricetta illeggibile: { $error }
batch-unsaved = Ricetta non esportata: { $error }
batch-add-to-list = Aggiungi all’elenco
batch-add = Aggiungi
batch-add-files = Aggiungi file…
batch-add-folders = Aggiungi cartelle…
batch-add-folder-files = Aggiungi i file di una cartella…
batch-add-folder-content = Aggiungi una cartella e tutto il contenuto…
batch-add-content = { $count ->
    [one] Aggiungi il suo contenuto
   *[other] Aggiungi il loro contenuto
    }
batch-clear = Svuota l’elenco
batch-was-reset = Regole, opzioni e correzioni ripristinate. L’elenco non è cambiato.
batch-clear-manual = { $count ->
    [one] Svuotare l’elenco cancella { $number } nome scritto a mano.
   *[other] Svuotare l’elenco cancella { $number } nomi scritti a mano.
    }
batch-empty = Trascina qui file o cartelle, oppure usa «Aggiungi all’elenco».
batch-pending = { $count ->
    [one] { $number } nuovo elemento selezionato. Aggiungerlo all’elenco?
   *[other] { $number } nuovi elementi selezionati. Aggiungerli all’elenco?
    }
batch-keep-list = Mantieni l’elenco
batch-refused = La selezione non è stata aggiunta: contiene elementi che non si possono rinominare qui.
batch-known = { $count ->
    [one] { $number } elemento era già nell’elenco.
   *[other] { $number } elementi erano già nell’elenco.
    }
batch-not-added = { $count ->
    [one] { $number } elemento non è stato letto.
   *[other] { $number } elementi non sono stati letti.
    }
batch-hidden-skipped = { $count ->
    [one] { $number } elemento nascosto non è stato aggiunto, perché il riquadro lo nasconde.
   *[other] { $number } elementi nascosti non sono stati aggiunti, perché il riquadro li nasconde.
    }
batch-before = Nome attuale
batch-after = Nuovo nome
batch-excluded-row = Non rinominato
batch-manual = Manuale
batch-manual-help = Nome scritto a mano: le regole non lo cambiano più.
batch-adapted = Adattato
batch-adapted-help = Sono stati sostituiti caratteri non ammessi in un nome di file.
batch-fallback-help = { $field }: assente, sostituito da { $other }.
batch-correct = Correggi il nome
batch-recompute = Riprendi il nome delle regole
batch-steps = Mostra i passaggi
batch-steps-title = Passaggi del nome
batch-step-otherwise = altrimenti
batch-step-not-met = condizione non soddisfatta
batch-step-skipped = valore assente, regola ignorata
batch-check = Seleziona
batch-uncheck = Deseleziona
batch-remove = Rimuovi dall’elenco
batch-copy-names = Copia i nomi (attuale, nuovo)
batch-paste-names = Incolla nomi
batch-import-names = Importa nomi…
batch-import-names-title = Importa un elenco di nomi
batch-names-ignored = { $count ->
    [one] { $number } riga dell’elenco non corrisponde a nessun file: è stata ignorata.
   *[other] { $number } righe dell’elenco non corrispondono a nessun file: sono state ignorate.
    }
batch-names-short = { $count ->
    [one] { $number } file non ha ricevuto un nome dall’elenco.
   *[other] { $number } file non hanno ricevuto un nome dall’elenco.
    }
batch-filter-all = Tutti
batch-filter-changed = Modificati
batch-filter-unchanged = Invariati
batch-filter-problems = Da correggere
batch-filter-excluded = Deselezionati
batch-filter-fallback = Valore di riserva
batch-filter-adapted = Adattati
batch-filter-manual = Scritti a mano
batch-unreadable = Elemento illeggibile.
batch-folder-unreadable = Cartella illeggibile.
batch-missing-field = { $field }: assente
batch-unsupported = { $field }: non letto in questo tipo di file
batch-read-failed = { $field }: lettura impossibile
batch-invalid-name = Nome non ammesso
batch-too-long = Nome troppo lungo
batch-overflow = Contatore troppo grande
batch-underflow = Contatore sotto zero
batch-keep-extension = Mantieni l’estensione «{ $suffix }»: file associato
batch-duplicate = Stesso nome di «{ $name }»
batch-occupied = Questo nome esiste già nella cartella
batch-case-only = Cambiano solo le maiuscole, e questo volume non le distingue
batch-case-only-detail = Questo volume, come FAT o exFAT, non distingue le maiuscole dalle minuscole: il vecchio e il nuovo nome vi sono lo stesso nome, e Linux non cambierebbe nulla. Passi prima da un altro nome, per esempio con un secondo lotto.
batch-unprotected = Questo volume non può rinominare senza rischiare di sovrascrivere un file
batch-unprotected-detail = Su questo volume (NFS, sshfs, NTFS tramite ntfs-3g…), Linux non può garantire che un file comparso nel frattempo con il nuovo nome non venga sovrascritto. La rinomina in blocco non corre questo rischio: rinomini questi elementi uno per uno.
batch-cycle = I nomi non si possono scambiare in un solo blocco
batch-vanished = Elemento non trovato
batch-reading = Lettura dei file: { $done } di { $total }
batch-publishing = Rinomina: { $done } di { $total }
batch-problems = { $count ->
    [one] { $number } nome da correggere
   *[other] { $number } nomi da correggere
    }
batch-rule-to-fix = Una regola è da correggere
batch-ready = { $count ->
    [one] Cambia { $number } nome su { $total }
   *[other] Cambiano { $number } nomi su { $total }
    }
batch-apply = { $count ->
    [one] Rinomina { $number } elemento
   *[other] Rinomina { $number } elementi
    }
batch-stop = Interrompi
batch-extensions = { $count ->
    [one] L’estensione di { $number } file cambierà. Il formato del file resta lo stesso.
   *[other] L’estensione di { $number } file cambierà. Il formato dei file resta lo stesso.
    }
batch-confirm = Rinomina comunque
batch-failed = La rinomina è stata interrotta da un errore.
batch-stopped = Rinomina interrotta.
batch-restored = { $count ->
    [0] Nessun nome è cambiato.
    [one] { $number } nome è stato ripristinato.
   *[other] { $number } nomi sono stati ripristinati.
    }
batch-left = { $count ->
    [one] { $number } elemento ha mantenuto il nuovo nome:
   *[other] { $number } elementi hanno mantenuto il nuovo nome:
    }
batch-stale = l’elemento è cambiato dall’anteprima
batch-done = { $count ->
    [one] { $number } elemento rinominato
   *[other] { $number } elementi rinominati
    }
batch-undo = Annulla la rinomina

tabs-new-tab = Nuova scheda

date-this-month = Questo mese



date-group-count = { $count ->
    [one] { $number } elemento
   *[other] { $number } elementi
    }

menu-sort-by = Ordina per
menu-filter-by = Filtra per

menu-sort-ascending = Crescente

menu-sort-descending = Decrescente

menu-sort-extension = Estensione

drive-eject = Espelli
drive-mount = Monta
drive-unmount = Smonta
drive-format = Formatta…

map-network-drive = Connetti unità di rete

disconnect-network-drive = Scollega unità di rete

disconnect-this-network-drive = Disconnetti questa unità di rete

network-force-prompt = Ci sono file aperti o operazioni in corso su { $drive }. Forzare la disconnessione può interrompere una copia o causare la perdita delle modifiche non salvate. Vuoi continuare?

network-force-action = Forza disconnessione

network-category = Categoria

tooltip-network-category = Categoria: { $value }

tooltip-network-workgroup = Gruppo di lavoro: { $value }

tooltip-network-location = Percorso di rete: { $value }

network-workgroup = Gruppo di lavoro

network-location = Percorso di rete

network-computer = Computer

network-other-devices = Altri dispositivi
network-service = Condivisione { $protocol }

network-drive-failed = Impossibile modificare la connessione di rete. { $detail }

open-item-failed = Impossibile aprire questo elemento. { $detail }

network-map-description = Quale cartella di rete vorresti connettere?

network-map-hint = Specifica la lettera dell’unità e la cartella da connettere.

network-disconnect-description = Seleziona le unità di rete da disconnettere, poi fai clic su Disconnetti.

network-letter = Unità

network-folder = Cartella

network-username = Nome utente

network-password = Password

network-reconnect = Riconnetti all’accesso

network-finish = Fine

network-disconnect = Scollega

network-no-drives = Nessuna unità di rete trovata.

network-no-letter = Nessuna lettera di unità disponibile.

network-invalid-path = Inserisci un percorso di rete valido, ad esempio \\server\condivisione.

network-connected = Unità di rete connessa con successo!

network-disconnected = Unità di rete disconnesse correttamente.

network-working = Operazione in corso…

network-loading = Caricamento delle unità…
remote-login-title = Autenticazione richiesta
remote-system-login-title = Immetti credenziali di rete
remote-system-login-message = Immetti le credenziali per connetterti a: { $detail }
remote-credential-conflict = Windows è già connesso a { $detail } con un altro nome utente. Disconnetti le unità di rete del server o esci da Windows, quindi riprova.
remote-password-not-saved = La connessione è stabilita, ma non è stato possibile salvare la password. { $detail }
remote-question-title = Conferma richiesta
forget-recent-server = Rimuovi dai server recenti
remote-domain = Dominio
remote-anonymous = Connetti in modo anonimo
remote-remember-never = Dimenticare la password immediatamente
remote-remember-session = Ricordare la password fino al termine della sessione
remote-remember-always = Ricordare per sempre
remote-retry = Credenziali rifiutate. Riprova.
remote-connect = Connetti
remote-connect-failed = Impossibile connettersi a questa posizione.
remote-connect-failed-toast = Connessione impossibile: { $detail }
archive-password-title = Archivio protetto
archive-password-prompt = «{ $name }» è protetto da password.
archive-password-wrong = Password errata. Riprova.
archive-password-unlock = Sblocca
archive-password-required = Questo archivio è protetto da password.
archive-password-rejected = La password di questo archivio è errata.
archive-protection-none = Nessuna password
archive-protection-password = Protetto da password
archive-password-confirm = Conferma
archive-password-empty = Inserisci una password.
archive-password-mismatch = Le password non corrispondono.
archive-password-too-long = La password è troppo lunga.
open-with = Apri con
open-with-other = Altra applicazione…
open-with-prompt = Scegli un’applicazione per aprire «{ $name }».
open-with-prompt-many = Scegli un’applicazione per aprire { $count } file.
open-with-always = Usa sempre per questo tipo di file
open-with-recommended = Applicazioni consigliate
open-with-related = Applicazioni correlate
open-with-other-applications = Altre applicazioni
open-with-none = Nessuna applicazione può aprire questi file.
open-with-loading = Caricamento delle applicazioni…
open-with-search = Cerca applicazioni…
open-with-default = Predefinita

drive-eject-failed = Impossibile espellere l’unità. Un’altra applicazione potrebbe usarla. { $detail }
drive-unmount-failed = Impossibile smontare il volume. Un’altra applicazione potrebbe usarlo. { $detail }
drive-format-failed = Impossibile aprire Dischi per formattare il volume. { $detail }
drive-format-disk-management-failed = Impossibile aprire Gestione disco. { $detail }
format-title = Formatta { $drive }
format-reading = Lettura dell’unità…
format-read-failed = Impossibile leggere l’unità.
format-volume-description = { $scheme ->
        [none] Volume da { $size }
       *[other] Partizione { $scheme } da { $size }
    } · { $system }
format-write-protected = Il supporto è protetto da scrittura: non può essere formattato.
format-layout-free = Non allocato
format-layout-partition = Partizione
format-usage = Uso
format-usage-universal = Universale
format-usage-universal-hint = Windows, macOS, Linux e la maggior parte dei dispositivi recenti, file di qualsiasi dimensione.
format-usage-devices = Dispositivi
format-usage-devices-hint = Autoradio, TV, console, stampanti 3D, BIOS: letto ovunque, file fino a 4 GB.
format-usage-windows = Windows
format-usage-windows-hint = Solo Windows, con autorizzazioni e journaling; macOS lo legge senza scriverci.
format-usage-custom = Personalizzato
format-exfat-hint = File di qualsiasi dimensione, letto da Windows, macOS, Linux e dalla maggior parte dei dispositivi recenti.
format-fat32-hint = Letto ovunque, file fino a 4 GB.
format-ntfs-hint = Autorizzazioni e journaling per Windows; macOS lo legge senza scriverci.
format-fat32-large = scritto da Oxyde
format-file-system = File system
format-cluster = Dimensione unità di allocazione
format-cluster-default = Predefinita ({ $size })
format-label = Etichetta di volume
format-label-too-long = { $system } limita l’etichetta a { $limit } caratteri.
format-label-character = { $system } non accetta «{ $character }» in un’etichetta.
format-quick = Formattazione rapida
format-full-hint = Senza formattazione rapida, ogni settore viene scritto: può richiedere molto tempo.
format-verify = Verifica la capacità reale
format-verify-hint = Scrive e rilegge blocchi su tutto il volume, per riconoscere una chiavetta contraffatta che dichiara più di quanto contiene. Richiede fino a un minuto su una chiavetta lenta.
format-warning = Tutti i dati su { $drive } verranno cancellati.
format-partitions = Partizioni
format-partitions-keep = Mantieni quelle del disco
format-partitions-keep-note = questo volume
format-partitions-mbr = Una sola, MBR
format-partitions-gpt = Una sola, GPT
format-partitions-mbr-hint = Letto da tutti i dispositivi, fino a 2 TB.
format-partitions-gpt-hint = Oltre 2 TB; alcuni dispositivi datati non lo leggono.
format-partitions-reset-note = tutto il disco
format-disk-warning = Tutti i dati del disco { $disk } saranno cancellati.
format-action = Formatta
format-force-action = Formatta comunque
format-in-use = Il volume è aperto in: { $applications }. Chiudi questi programmi o formatta comunque: ciò che non hanno salvato sul volume andrà perso.
format-in-use-unknown = Un programma che Oxyde non riesce a identificare sta usando il volume. Chiudilo o formatta comunque: ciò che non ha salvato sul volume andrà perso.
operation-format = Formattazione
toast-format-completed = Volume formattato
format-failed-title = Formattazione interrotta
format-failed-heading = Impossibile formattare il volume.
format-failed-hint = Il volume potrebbe essere rimasto senza file system: formattalo di nuovo.
format-failure-busy = Alcuni programmi stanno usando il volume. Chiudi i loro file, poi riprova.
format-failure-write-protected = Il supporto è protetto da scrittura.
format-failure-no-media = Il supporto non risponde più o è stato rimosso.
format-failure-access-denied = Windows ha negato l’accesso al volume.
format-failure-replaced = L’unità non è più quella mostrata dalla finestra. Riapri Formatta.
format-failure-size = La dimensione del volume non è adatta a questo file system o a questa dimensione dell’unità di allocazione.
format-failure-label = Questa etichetta non è adatta al file system scelto.
format-failure-capacity = Il supporto conserva solo { $usable } dei { $total } dichiarati: è probabilmente una chiavetta contraffatta. Ciò che venisse scritto oltre andrebbe perso.
drive-holders = Aperto in: { $applications }.
drive-mount-failed = Impossibile montare il volume. { $detail }
drive-mount-hibernated = Windows non è stato arrestato completamente (ibernazione o avvio rapido), quindi questo volume resta bloccato. Arresta completamente Windows, quindi riprova.
drive-shares-nothing = Questo dispositivo non condivide alcun file. Sbloccalo, poi consenti il trasferimento di file sul suo schermo: nelle impostazioni USB su Android, con «Autorizza» o «Consenti» su un iPhone. Se non cambia nulla, ricollegalo.
drive-held = Questo dispositivo è già aperto in { $detail } e accetta un solo programma alla volta. Chiudi quel programma, quindi riprova.
volume-password-title = Volume cifrato
volume-password-prompt = «{ $name }» è cifrato. Inserisci la password per aprirlo.
volume-password-hidden = Apri il volume nascosto di VeraCrypt
volume-password-label = Password di «{ $name }»
volume-password-not-saved = Il volume è aperto, ma non è stato possibile salvare la password. { $detail }
volume-password-no-session = Il volume è aperto, ma il portachiavi non può ricordare una password solo per la sessione. Per salvarla, scegliere «Ricordare per sempre».
volume-locked = Bloccato
drive-no-file-system = La password è corretta, ma questo volume non contiene alcun file system che si possa aprire direttamente.
drive-unlock-window-failed = Impossibile aprire la finestra di sblocco di Windows. { $detail }


compression-fast = Rapida

compression-normal = Bilanciata

compression-best = Massima

compress = Comprimi

compression = Compressione

compression-format = Formato

disk-image-mount = Monta

disk-image-unmount = Smonta

disk-image-mount-failed = Impossibile montare l’immagine. { $detail }

disk-image-unmount-failed = Impossibile smontare l’immagine. { $detail }

disk-image-open-failed = Impossibile aprire l’immagine. { $detail }

disk-image-busy = Un’operazione sui file sta ancora usando questa immagine.

disk-image-no-volume = Nessun volume accessibile è stato assegnato a questa immagine.
volume-change-in-progress = Un’unità o un’immagine è già in fase di montaggio o di espulsione.

advanced-search-for = Nome

advanced-search-for-placeholder = *.pdf o rapporto

advanced-search-in = Cartella

advanced-choose-folder = Scegli una cartella…

advanced-choose-folder-title = Scegli la cartella in cui cercare

advanced-choose-folder-accept = Scegli

advanced-search-subfolders = Sottocartelle

advanced-search-in-archives = Archivi

advanced-find-text = Contenuto

advanced-find-text-placeholder = Testo nei file non binari

advanced-case-sensitive = Distingui maiuscole

advanced-ignore-accents = Ignora accenti

advanced-reset = Ripristina

advanced-search = Cerca

advanced-section-location = Posizione

advanced-section-filters = Filtri

pattern-any-sequence = Qualsiasi sequenza

pattern-one-char = Un carattere qualsiasi

pattern-literal-dot = Un punto letterale

pattern-digit = Una cifra

pattern-one-or-more = Una o più volte

pattern-optional = Facoltativo

pattern-either-or = L’uno o l’altro

pattern-one-of = Uno di questi

pattern-none-of = Nessuno di questi

pattern-count = Esattamente n volte

advanced-size = Dimensione

advanced-date = Modificato

advanced-min = Min

advanced-max = Max

advanced-invalid = Controlla i modelli, le dimensioni e le date (AAAA-MM-GG).

advanced-date-placeholder = AAAA-MM-GG

advanced-weekdays = Lun Mar Mer Gio Ven Sab Dom
advanced-months = gennaio febbraio marzo aprile maggio giugno luglio agosto settembre ottobre novembre dicembre

duplicate-locations = Posizioni di ricerca

duplicate-settings = Impostazioni di ricerca

duplicate-name = Nome

duplicate-size = Dimensione

duplicate-content = Contenuto (lento)

duplicate-folders = Cartelle

duplicate-drives = Unità

duplicate-open-tab = Scheda aperta

duplicate-add-folder = Aggiungi una cartella…

duplicate-add-folder-title = Aggiungi una cartella alla ricerca

duplicate-add-folder-accept = Aggiungi

duplicate-remove-folder = Rimuovi dall’elenco

duplicate-warning = La selezione di più unità può rallentare notevolmente la ricerca.

duplicate-empty = Nessun duplicato trovato.

duplicate-scanning = Analisi dei file: { $current }

duplicate-hashing = Confronto del contenuto: { $current } / { $total }

duplicate-groups = { $groups ->
    [one] { $group_count } gruppo di duplicati
   *[other] { $group_count } gruppi di duplicati
    }

duplicate-files = { $file_count ->
    [one] { $file_number } file
   *[other] { $file_number } file
    }

duplicate-unreadable = { $count ->
    [one] { $number } file non è stato letto e non è stato confrontato.
   *[other] { $number } file non sono stati letti e non sono stati confrontati.
    }

duplicate-online-only = { $count ->
    [one] { $number } file disponibile solo online non è stato confrontato.
   *[other] { $number } file disponibili solo online non sono stati confrontati.
    }

duplicate-size-range = { $min } – { $max }

duplicate-disk = Disco n. { $disk }

duplicate-tab-title = Duplicati

duplicate-searched-in = Duplicati in { $folders }

duplicate-skip-managed = Ignora le cartelle di sistema e delle applicazioni
duplicate-skip-hard-links = Ignora i collegamenti fisici

results-edit = Modifica…

results-stop = Interrompi
results-show-all = Mostra tutto
results-show-all-description = Cerca di nuovo, senza limite. Ogni milione di risultati occupa almeno 500 MB di memoria.

results-stopped = Ricerca interrotta.

results-folders = Cartelle

results-filter = Filtra i risultati…

duplicate-column-copies = Copie

duplicate-common-folder = Posizione comune

results-searched-folder = (cartella esaminata)

duplicate-several-locations = (più posizioni)

duplicate-single-file = un solo file

duplicate-single-file-hint = Più nomi dello stesso file sul disco (collegamenti fisici): eliminarne uno non libera spazio.

duplicate-copies-of = { $count ->
    [one] { $number } copia di { $size }
   *[other] { $number } copie di { $size }
    }

duplicate-names-of = { $count ->
    [one] { $number } nome per un solo file di { $size }
   *[other] { $number } nomi per un solo file di { $size }
    }

results-ignored = Ignorata: { $folder }

results-ignored-hint = I risultati di questa cartella sono nascosti. Fai clic per mostrarli di nuovo.

results-no-folders = Tutti i risultati sono direttamente nella cartella esaminata.

duplicate-ignored-hint = Le copie di questa cartella non contano: un gruppo resta solo se ne ha una altrove. Fai clic per contarle di nuovo.

duplicate-no-folders = Tutte le copie sono direttamente nella cartella esaminata.

duplicate-groups-shown = { $groups ->
    [one] { $shown } di { $group_count } gruppo di duplicati
   *[other] { $shown } di { $group_count } gruppi di duplicati
    }

duplicate-group-files = File del gruppo «{ $name }»

duplicate-lost-file = «{ $name }» non è più in { $folder }

duplicate-changed-file = «{ $name }» è stato modificato in { $folder }

duplicate-lost-files = { $count ->
    [one] { $number } file di questo gruppo è scomparso o è stato modificato
   *[other] { $number } file di questo gruppo sono scomparsi o sono stati modificati
    }

duplicate-group-over = Questo gruppo non ha più duplicati.

duplicate-identical = Contenuto identico

duplicate-different = Contenuto diverso

duplicate-compare = Confronta il contenuto

duplicate-comparing = Confronto in corso…

duplicate-compare-stop = Interrompi il confronto

duplicate-compare-failed = Impossibile confrontare il contenuto. { $detail }

duplicate-last-copy-title = Eliminazione rifiutata

duplicate-last-copy = { $count ->
    [one] Non resterebbe alcuna copia di «{ $name }».
   *[other] Non resterebbe alcuna copia di { $number } file.
    }

duplicate-last-copy-hint = { $count ->
    [one] Deseleziona almeno una copia per continuare.
   *[other] Deseleziona almeno una copia di ciascuno per continuare.
    }

duplicate-last-copy-files = Ultime copie selezionate

duplicate-last-copy-more = { $count ->
    [one] e { $number } altro
   *[other] e altri { $number }
    }

duplicate-last-copy-unknown = Eliminazione rifiutata: impossibile verificare che resterebbe una copia
duplicate-deletion-stopped = { $count ->
    [one] L’eliminazione si è fermata lì: { $number } file era già eliminato
   *[other] L’eliminazione si è fermata lì: { $number } file erano già eliminati
    }

folder-size-empty = Vuoto
folder-size-provisional-description =
    Dimensione da aggiornare.
    Il ricalcolo automatico attende una pausa nell’attività.
    Aggiornare per forzare l’aggiornamento.

quick-search-tooltip = Cerca nella cartella corrente

settings-clear-cache-confirm = Eliminare le cache di icone e miniature? Verranno ricreate quando necessario.

settings-reset-confirm = Ripristinare le preferenze predefinite? Le schede aperte e i tuoi temi personalizzati verranno mantenuti.

settings-cache-clearing = Svuotamento della cache…

settings-cache-cleared = Cache svuotata.

settings-cache-error = Impossibile svuotare l’intera cache. Riprova.

settings-preferences-reset = Preferenze ripristinate.

settings-turbo-description = Modalità Turbo predefinita per nuove copie, spostamenti, eliminazioni, spostamenti nel { -trash }, compressioni ed estrazioni. Si applica anche ai calcoli delle dimensioni delle cartelle, inclusi quelli in corso. Le operazioni sui file in corso mantengono la propria impostazione individuale.


navigation-up = Su

about-repository = Repository GitHub
update-available-toast = Oxyde { $detail } è disponibile.
update-failed-toast = Aggiornamento non riuscito: { $detail }
update-check = Cerca aggiornamenti
update-checking = Ricerca in corso…
update-current = Oxyde è aggiornato
update-check-failed = Ricerca non riuscita, riprova
update-install = Installa la versione { $version }
update-download-portable = Scarica la versione { $version }
update-downloading = Download dell’aggiornamento…
update-toast-install = Scarica e installa
update-toast-download = Scarica

settings-turbo-hint = Predefinito per le nuove operazioni
settings-sidebar = Barra laterale
settings-system-section = Sistema

menu-copy-name = Copia nome

trash-restore = Ripristina
trash-restore-all = Ripristina tutto
trash-delete-permanent = Elimina definitivamente
trash-delete-all = Svuota il { -trash }
trash-original-location = Posizione originale
trash-deleted-at = Data di eliminazione

trash-restore-selection = Ripristina la selezione

original-location-filter-placeholder = Filtra per posizione originale…

trash-properties = Proprietà del { -trash }
trash-locations = Posizione del { -trash }
trash-available-space = Spazio disponibile
trash-selected-settings = Impostazioni per la posizione selezionata
trash-custom-size = Dimensione personalizzata
trash-max-capacity = Dimensione massima
trash-dont-move = Non spostare i file nel { -trash }
trash-delete-immediately = Elimina i file immediatamente
trash-forced-by-policy = Un criterio di sistema elimina i file immediatamente su tutte le unità; prevale su questa impostazione.
trash-confirm-delete = Mostra conferma di eliminazione
trash-megabytes = MB
trash-settings-error = Impossibile applicare le impostazioni. Controlla la capacità.
trash-auto-delete = Eliminazione automatica
trash-auto-delete-old = Elimina automaticamente gli elementi vecchi
trash-retention-days = Conserva gli elementi (giorni)
trash-gnome-retention-note = Impostazione di GNOME, applicata qualunque sia l’applicazione che ha eliminato i file.
trash-kde-time-limit = Elimina gli elementi più vecchi di (giorni)
trash-kde-size-limit = Limita la dimensione (% del disco)
trash-kde-limit-action = Al raggiungimento del limite
trash-kde-warn = Avvisa
trash-kde-delete-oldest = Elimina i più vecchi
trash-kde-delete-largest = Elimina i più grandi
trash-kde-retention-note = Impostazioni di KDE, applicate ai file eliminati da Dolphin e dalle applicazioni KDE.
trash-retention-error = Impossibile applicare le impostazioni. Controlla i valori inseriti.
trash-emptying = Svuotamento del { -trash } in corso…
trash-empty-error = Impossibile svuotare il { -trash }:
trash-usage-error = Impossibile leggere il contenuto del { -trash }:
trash-settings-read-error = Impossibile leggere le impostazioni del { -trash }:

trash-settings-ok = OK

trash-item-count = { $count ->
    [one] ({ $formatted } elemento)
   *[other] ({ $formatted } elementi)
    }


drive-tooltip-usage = { $used } / { $total }

properties-system = Proprietà di sistema
properties-created = Creato
properties-accessed = Ultimo accesso
properties-link-target = Destinazione del link
properties-used = Spazio utilizzato
properties-capacity = Capacità
properties-contains = Contenuto
properties-counts = { $file_count ->
    [one] { $files } file
   *[other] { $files } file
    }, { $folder_count ->
    [one] { $folders } cartella
   *[other] { $folders } cartelle
    }
properties-drive = Unità
properties-device = Dispositivo
properties-disk = Disco
properties-not-mounted = Non montato
properties-file-system = File system

properties-copy-name-double-click = Doppio clic per copiare il nome

toast-copied = Copiato negli appunti
toast-image-copied = Immagine copiata
copy-too-large = La selezione è troppo grande per essere copiata (oltre 64 MB).
toast-cut = Tagliato negli appunti
toast-names-copied = { $count ->
    [one] { $number } nome copiato
   *[other] { $number } nomi copiati
    }
toast-paths-copied = { $count ->
    [one] { $number } percorso copiato
   *[other] { $number } percorsi copiati
    }
toast-restored = { $count ->
    [one] { $number } elemento ripristinato
   *[other] { $number } elementi ripristinati
    }
toast-purged = { $count ->
    [one] { $number } elemento eliminato definitivamente
   *[other] { $number } elementi eliminati definitivamente
    }
toast-mounted = Immagine disco montata
toast-unmounted = Immagine disco smontata

toast-undo = Operazione annullata
toast-redo = Operazione ripetuta

toast-failed = Operazione non riuscita: { $detail }

toast-copy-completed = Copia completata
toast-move-completed = Spostamento completato
toast-trash-completed = Spostato nel { -trash }
toast-delete-completed = Eliminazione definitiva completata
toast-compress-completed = Archivio creato
toast-extract-completed = Estrazione completata

conflict-source = Nuovo file
conflict-target = File esistente
conflict-newer = Più recente
conflict-older = Più vecchio
conflict-larger = Più grande
conflict-items = { $count ->
    [one] ({ $formatted } elemento)
   *[other] ({ $formatted } elementi)
    }
conflict-skip = Ignora
conflict-keep-both = Mantieni entrambi
conflict-replace = Sostituisci
conflict-all = Tutti
conflict-identical = Identici
conflict-search = Filtra risultati…
conflict-empty = Nessun conflitto corrispondente
conflict-prompt = Un elemento chiamato «{ $name }» esiste già. Cosa vuoi fare?
conflict-advanced-title = Risoluzione dei conflitti
conflict-advanced = Avanzato
conflict-apply = Applica decisioni
conflict-step-title = { $current } / { $total } Conflitto di file
conflict-inherited = Ereditato da { $parent }: { $action }
label-before-value = { $label }:
conflict-back = Indietro
conflict-recent-tab = Recenti
conflict-older-tab = Vecchi
conflict-automatic = Auto
conflict-apply-summary = Applica: { $replace_count ->
        [one] { $replace_number } sostituzione
       *[other] { $replace_number } sostituzioni
    }{ $keep_count ->
        [0] { "" }
        [one] , { $keep_number } mantenuto
       *[other] , { $keep_number } mantenuti
    }, { $skip_count ->
        [one] { $skip_number } ignorato
       *[other] { $skip_number } ignorati
    }

viewer-application-failed = Impossibile aprire l’applicazione scelta per la barra spaziatrice. { $detail }
properties-general = Generale
properties-shortcut = Collegamento
shortcut-target = Destinazione
shortcut-arguments = Argomenti
shortcut-working-directory = Avvia in
shortcut-comment = Commento
shortcut-run = Esegui
shortcut-normal = Finestra normale
shortcut-minimized = Ridotta a icona
shortcut-maximized = Ingrandita
shortcut-saving = Salvataggio…
shortcut-invalid-target = La destinazione non può essere vuota e i campi devono essere validi.

# Archive cache recovery and resource limits
archive-cache-full = Impossibile aprire { $detail }. Oxyde non può liberare abbastanza spazio: alcune copie sono ancora in uso, sono state modificate o sono appena state aperte. Chiudi i documenti inutilizzati e riprova, oppure estrai questo file in una cartella a tua scelta.
archive-cache-busy = Impossibile aprire { $detail }. È ancora in corso la preparazione dell’apertura di un altro archivio. Riprova tra poco, oppure estrai questo file in una cartella a tua scelta.
archive-cache-unavailable = Impossibile aprire { $detail }. Oxyde non ha potuto preparare la copia temporanea. Puoi estrarre questo file in una cartella a tua scelta.
archive-cache-extract = Estrai e apri…
archive-cache-exported = File estratto: { $detail }
archive-limit-bytes = Elaborazione interrotta: la dimensione totale decompressa supera il limite di { $limit } per questa azione. Non viene considerata la dimensione compressa dell’archivio.
archive-processing-failed = L’elaborazione dell’archivio non è riuscita. Il file potrebbe essere danneggiato o richiedere troppe risorse.
quit-operations-title = Uscire da Oxyde?
quit-operations-prompt = { $count ->
    [one] Un’operazione è in corso o in pausa. Uscire la annulla: gli elementi non ancora elaborati restano come sono.
   *[other] { $number } operazioni sono in corso o in pausa. Uscire le annulla: gli elementi non ancora elaborati restano come sono.
}
quit-operations-stay = Non uscire
quit-operations-confirm = Annulla ed esci
quit-operations-cancelling = Annullamento delle operazioni…
update-waits-for-operations = Completa o annulla le operazioni in corso prima di installare l’aggiornamento.
update-waits-for-chooser = Chiudi le finestre Apri e Salva prima di installare l’aggiornamento.
open-many-title = Aprire questi elementi?
open-many-prompt = Aprire { $number } elementi insieme? Ognuno avvia la propria applicazione.
open-many-confirm = Apri
interrupted-output-removed = { $count ->
    [one] Rimosso il file parziale di un’operazione interrotta in { $detail }
   *[other] Rimossi { $number } file parziali di operazioni interrotte in { $detail }
}
interrupted-output-closed = { $count ->
    [one] È rimasto un file parziale, da eliminare come amministratore: { $detail }
   *[other] Sono rimasti { $number } file parziali, da eliminare come amministratore: { $detail }
}
archive-recovery-notice = File conservati
archive-recovery-completed = L’azione è terminata, ma alcuni file o cartelle sono stati conservati. Controlla questi percorsi prima di eliminarli: { $locations }
archive-recovery-stopped = L’azione non è stata completata. Alcuni file o cartelle sono stati conservati, inclusi risultati già pubblicati. Controlla questi percorsi prima di riprovare: { $locations }
archive-recovery-more = Altri { $count } percorsi sono riportati nel registro dell’applicazione.
archive-limit-source-bytes = Creazione dell’archivio interrotta: la dimensione totale dei file di origine supera il limite di { $limit } per questa azione.
archive-limit-encoded-bytes = Creazione dell’archivio interrotta: la dimensione di uscita supera il limite di { $limit } per questa azione.
archive-limit-entries = Elaborazione interrotta: l’archivio contiene più di { $limit } file e cartelle.
archive-limit-depth = Elaborazione interrotta: un percorso dell’archivio supera { $limit } livelli, incluso il nome del file.
archive-limit-time = Elaborazione interrotta: è stato raggiunto il tempo massimo di elaborazione attiva di { $limit } minuti. Le pause non vengono conteggiate.
archive-limit-decoded = Elaborazione interrotta: i dati decompressi, comprese le intestazioni, superano { $limit }.
archive-limit-open-files = Elaborazione interrotta: per gli archivi dovrebbero restare aperti contemporaneamente troppi file e cartelle (limite: { $limit }). Riprova al termine delle altre operazioni o con meno elementi.
archive-limit-link-targets = Elaborazione interrotta: i link dell’archivio contengono in totale più di { $limit } di percorsi di destinazione.
archive-source-changed = L’archivio è cambiato durante l’operazione. Oxyde ha interrotto l’operazione e conservato la versione attuale dell’archivio. Ripeti l’operazione usando questa versione.
archive-read-only = Questo archivio è di sola lettura: non è stato modificato. Rimuovi la sola lettura nelle sue proprietà e riprova.

quick-search-archives-skipped =
    { $count ->
        [one] Risultati incompleti: { $number } archivio ignorato
       *[other] Risultati incompleti: { $number } archivi ignorati
    }
quick-search-archive-skipped-detail = Primo archivio ignorato: { $path }. { $reason }
quick-search-archive-unreadable = Questo archivio non è valido, non è supportato o non è leggibile.
quick-search-archive-content-not-searched = Il contenuto degli archivi non viene cercato. Le voci di questo archivio vengono escluse quando è attivo un filtro sul contenuto.
quick-search-archive-dates-unavailable = Le date delle voci non sono disponibili per questo formato di archivio. Le sue voci vengono escluse quando è attivo un filtro sulla data.

undo-new-folder-changed = La cartella non corrisponde più a quella creata: { $detail }. L’annullamento è stato interrotto per preservare i file.
undo-new-folder-unverified = La cronologia non consente di verificare questa cartella: { $detail }. La cartella e il suo contenuto sono conservati.
undo-new-folder-not-empty = La cartella ora contiene file o sottocartelle: { $detail }. L’annullamento non elimina il suo contenuto.
undo-new-folder-missing = La cartella creata non è stata trovata: { $detail }. L’annullamento è stato interrotto senza eliminare altri elementi.
redo-new-folder-conflict = Esiste già un elemento in questa posizione: { $detail }. Il ripristino non lo sostituisce.
redo-new-folder-parent-missing = La cartella superiore non è stata trovata: { $detail }. Il ripristino non ricrea le cartelle superiori.
redo-new-folder-unverified = La cronologia non consente di ripristinare la creazione di questa cartella: { $detail }. Non è stato creato alcun elemento.

redo-move-changed = Il file o la cartella è cambiato dopo l’operazione: { $detail }. Ripeti spostamento è stato interrotto per preservare i tuoi file.
redo-move-conflict = Un elemento occupa la destinazione: { $detail }. Ripeti spostamento non lo sostituisce.
redo-move-unverified = Questa cronologia non consente di ripetere lo spostamento in sicurezza: { $detail }. Avvia nuovamente lo spostamento dai file attuali.
redo-move-incomplete = Lo spostamento è stato interrotto e alcuni elementi non sono tornati nella posizione originale. File o cartelle sono stati conservati per il recupero.

undo-recovery-incomplete = L’annullamento è stato interrotto e alcuni elementi non sono tornati nella posizione originale. File o cartelle sono stati conservati per il recupero.
undo-incomplete-title = Annullamento incompleto
redo-incomplete-title = Ripetizione incompleta
restore-incomplete-title = Ripristino incompleto
items-to-check-list = Elementi interessati
undo-staged-output-retained = Operazione annullata, ma alcune copie non sono state rimosse. Potrebbero essere in uso da un altro programma.
undo-staged-output-hint = Eliminale manualmente.
undo-left-in-trash = Operazione annullata, ma alcuni elementi restano nel { -trash }: nulla prova che quelli presenti siano gli elementi eliminati.
undo-left-in-trash-hint = Ripristinali manualmente dal { -trash }.
undo-links-left = Spostamento annullato: tutti i file sono tornati. Mancano solo alcuni collegamenti nascosti che Windows conserva per i vecchi programmi e che non è stato possibile ricreare: { $detail }
restore-rights-left = Ripristinato, ma i diritti di accesso dati dalla cartella non sono stati rimessi ovunque: altri account potrebbero non avere più accesso, o dei programmi potervi scrivere.
restore-rights-left-hint = Controlla i diritti di questi elementi.
preview-unavailable = Impossibile caricare questa anteprima. Prova ad aprire il file direttamente.
preview-image-limit = Questa immagine supera i limiti dell’anteprima. Il file rimane accessibile.
preview-animation-static = Anteprima statica: l’animazione supera i limiti dell’anteprima.

undo-move-changed = Impossibile annullare questo spostamento: il file o la cartella è stato sostituito o ricreato. È stato conservato nella posizione attuale. { $detail }
undo-move-unverified = Impossibile annullare questo spostamento in sicurezza: non è stato possibile verificare l’identità del file o della cartella. L’elemento è stato conservato. { $detail }

undo-rename-changed = Impossibile annullare questa rinomina: il file o la cartella è stato sostituito. È stato conservato nella posizione attuale. { $detail }
undo-rename-unverified = Impossibile annullare questa rinomina in sicurezza: non è stato possibile verificare l’identità del file o della cartella. L’elemento è stato conservato. { $detail }
redo-rename-changed = Impossibile ripetere questa rinomina: il file o la cartella è stato sostituito. È stato conservato nella posizione attuale. { $detail }
redo-rename-unverified = Impossibile ripetere questa rinomina in sicurezza: non è stato possibile verificare l’identità del file o della cartella. L’elemento è stato conservato. { $detail }

transfer-source-changed = L’origine è stata sostituita o non è più un file o una cartella normale. Controllala e riprova.
transfer-source-special = { $path } è un elemento speciale che Oxyde non può copiare né spostare, come una pipe, un socket, un dispositivo, un link di Linux visto da Windows o un file di cui manca il driver. Resta al suo posto.
transfer-member-damaged = L’archivio è danneggiato: i dati di questo elemento non possono essere letti per intero.
transfer-links-not-held = Il disco di destinazione non può contenere link: è il caso di FAT32 ed exFAT, e di alcune condivisioni di rete.
transfer-link-right-missing = Windows riserva la creazione dei link simbolici agli amministratori, a meno che la modalità sviluppatore non sia attiva nelle Impostazioni di Windows. Attivala e riprova, oppure ignora questo link.
transfer-source-unverified = Non è possibile verificare l’identità dell’origine in questa posizione. Prova da una cartella locale compatibile.
transfer-target-not-replaceable = L’elemento esistente non può essere sostituito perché non è un file normale (ad esempio un collegamento). È stato conservato; rinominalo o spostalo e riprova.
transfer-copy-differs = La copia di { $path } non corrisponde all’originale, che nel frattempo nulla ha modificato. Oxyde ha rimosso la copia e conservato l’originale. La causa è spesso un disco, una chiavetta USB, un cavo o un modulo di memoria difettoso: controllali prima di riprovare.
transfer-moved-copy-gone = La copia non è più nella destinazione così come è stata creata: è stata rinominata, spostata, eliminata o modificata, anche solo nella data, prima della fine dello spostamento. L’originale è rimasto al suo posto.
transfer-moved-source-changed = L’originale è stato modificato dopo la copia. Rimane al suo posto con le sue modifiche, che la copia non ha.
transfer-portable-gone = Il dispositivo non risponde più. Ricollegalo, sbloccalo, consenti di nuovo il trasferimento di file e riprova.
transfer-device-conversion = Il dispositivo non ha fornito { $path }.
device-conversion-advice = Con l’opzione Automatico, un iPhone converte foto e video mentre li trasferisce, cosa che spesso non riesce. Sull’iPhone apri Impostazioni > App > Foto, scegli Conserva gli originali in fondo alla pagina, poi ricollegalo.
transfer-portable-archive = Un archivio e un dispositivo mobile non si scambiano file direttamente. Passa da una cartella del computer.
transfer-portable-link = Un dispositivo mobile non può contenere collegamenti: { $path }. Non è stato copiato nulla.
delete-item-unreachable = { $path } è ancora elencato nella sua cartella ma non può essere aperto, quindi non è stato eliminato. Visto da Windows, così si comporta un collegamento Linux la cui destinazione non esiste più: eliminalo da Linux.
transfer-identity-unavailable = Questa posizione non identifica i propri file (ad esempio alcune unità di terze parti o virtuali), quindi Oxyde non può verificare l’operazione e non l’ha eseguita. Usa una cartella locale o una normale condivisione di rete.
transfer-inside-source = La destinazione si trova all’interno di uno degli elementi trasferiti. Scegli una destinazione al di fuori di essi.
transfer-overlapping-sources = Alcuni elementi selezionati si trovano all’interno di altri elementi selezionati. Seleziona solo le cartelle che li contengono oppure solo il loro contenuto.
system-error-not-found = Impossibile trovare l’elemento. Potrebbe essere stato spostato, rinominato o eliminato.
system-error-access-denied = Accesso negato. Verifica i tuoi permessi su questo elemento o sulla sua cartella.
system-error-in-use = Il file è in uso da un’altra applicazione. Chiudilo e riprova.
system-error-disk-full = Spazio libero insufficiente nella destinazione.
system-error-already-exists = Nella destinazione esiste già un elemento con questo nome.
system-error-not-empty = La cartella non è vuota.
system-error-name-too-long = Il nome o il percorso è troppo lungo per questa posizione.
system-error-read-only = La destinazione è di sola lettura.
system-error-network = Impossibile raggiungere il percorso di rete. Verifica la connessione e riprova.
system-error-not-ready = L’unità non è pronta. Verifica che il disco o il dispositivo sia inserito e collegato.
system-error-too-large = Il file è troppo grande per il disco di destinazione: su FAT32 un file non può superare i 4 GB.
system-error-unreadable = Il disco o il dispositivo non riesce a leggere o a scrivere questi dati. Potrebbe essere danneggiato o collegato male.
system-error-name-refused = La destinazione non accetta questo nome.
system-error-item = Elemento: { $path }

trash-restore-ambiguous = Più elementi del { -trash } provengono dalla stessa posizione. Apri il { -trash } e seleziona l’elemento preciso da ripristinare. Gli elementi già ripristinati vengono conservati.
invalid-encoding-name = { $name } (codifica non valida)
unrepresentable-path = Il nome di «{ $path }» non è un testo UTF-8 valido. Rinominalo prima di copiarlo, spostarlo, eliminarlo o comprimerlo; non è stato modificato nulla.
member-name = Un archivio non può contenere il nome di «{ $path }» così com’è. Rinominalo prima.
properties-permissions = Permessi
properties-contents = Contenuto
permissions-owner = Proprietario
permissions-group = Gruppo
permissions-others = Altri
permissions-access = Accesso
permissions-executable = Consentire l’esecuzione del file come programma
permissions-none = Nessuno
permissions-read-only = Sola lettura
permissions-read-write = Lettura e scrittura
permissions-list-files = Solo elencare i file
permissions-access-files = Accedere ai file
permissions-create-delete = Creare ed eliminare file
permissions-not-owner = Non sei il proprietario, quindi non puoi modificare questi permessi.
permissions-changed = L’elemento è cambiato dopo l’apertura di questa finestra; non è stato modificato nulla. Ora sono mostrati i permessi attuali: fai clic su OK per applicare le tue scelte.
permissions-not-kept = Questo file system non conserva i permessi Unix (NTFS o FAT, per esempio): sono rimasti invariati.
permissions-unchanged = Invariato
permissions-enclosed = Modifica i permessi degli elementi contenuti
permissions-enclosed-hint = Si applica a tutti i file e le cartelle contenuti, a qualsiasi profondità, facendo clic su OK. I collegamenti simbolici e gli elementi su altri dischi non vengono modificati.
permissions-files = File
permissions-folders = Cartelle
permissions-incomplete = Non è stato possibile modificare { $count } elementi contenuti; gli altri e la cartella sì. Primo errore: { $detail }
permissions-multiple = Multipli
permissions-mixed = Misto
permissions-selection-incomplete = Non è stato possibile modificare { $count } elementi; gli altri sì. Primo errore: { $detail }
properties-section-details = Dettagli
properties-section-dates = Date
properties-section-space = Spazio
permissions-section-accounts = Proprietà
permissions-short-read = Lettura
permissions-short-read-write = Lettura-scrittura
permissions-short-list = Elencare
permissions-short-access = Accedere
permissions-short-modify = Modificare
trash-restore-changed = L’elemento del { -trash } è cambiato dopo la selezione. Il ripristino è stato interrotto. Aggiorna il { -trash } e seleziona nuovamente l’elemento. Gli elementi già ripristinati vengono conservati.
trash-restore-conflict = Un file o una cartella esiste già nella posizione di ripristino. Viene conservato e l’elemento interessato resta nel { -trash }. Rinomina o sposta la destinazione e riprova.
trash-restore-unavailable = Impossibile ripristinare questo elemento. Verifica che sia ancora nel { -trash } e che la cartella originale esista e sia accessibile, poi riprova. Gli elementi già ripristinati vengono conservati.

history-delete-changed = L’elemento non corrisponde più a quello registrato durante l’eliminazione o non è disponibile. Annulla o Ripeti è stato interrotto per preservare i file attuali. Gli elementi già elaborati vengono conservati.
history-delete-unverified = Oxyde non dispone delle informazioni necessarie per annullare o ripetere questa eliminazione in modo sicuro. L’azione è stata interrotta. Puoi controllare il { -trash } e ripristinare manualmente l’elemento desiderato.

preview-timed-out = Questa anteprima ha superato il limite di 15 secondi. Il file rimane accessibile.
copy-name-suffix = Copia
shell-delete-completed-error = Windows ha eliminato questo elemento, poi ha segnalato un errore. L’operazione completata rimane nella cronologia. Controlla la cartella e il { -trash } prima di riprovare.
shell-delete-unconfirmed = Windows non ha confermato l’eliminazione di questo elemento. L’eliminazione potrebbe essere stata parziale. Controlla la cartella e il { -trash } prima di riprovare.
shell-delete-in-use = Un file è in uso da un altro programma. Chiudilo, poi riprova.
shell-delete-access-denied = Accesso negato. Non hai i permessi per eliminare questo elemento.
shell-delete-not-recyclable = Windows non può spostare questo elemento nel { -trash }, quindi è stato mantenuto. Usa l’eliminazione definitiva per eliminarlo.
shell-delete-destroyed = Windows ha eliminato questo elemento definitivamente invece di spostarlo nel { -trash }. Non può essere ripristinato.
shell-delete-not-in-bin = Questo elemento ha lasciato la sua cartella, ma non è nel tuo { -trash }: è stato eliminato definitivamente oppure è in quello di un altro account. Annulla non può riportarlo indietro.
delete-batch-failed = Non è stato possibile eliminare { $failed } elementi su { $total }.
delete-items-left = { $count ->
    [one] Non è stato possibile eliminare { $number } elemento.
   *[other] Non è stato possibile eliminare { $number } elementi.
    }
trash-selection-unavailable = { $count ->
    [one] Un elemento selezionato non è più nel { -trash }: un altro programma lo ha ripristinato o eliminato.
   *[other] { $count } elementi selezionati non sono più nel { -trash }: un altro programma li ha ripristinati o eliminati.
}
delete-single-failed = Non è stato possibile eliminare l’elemento.
delete-batch-processed = Il resto è stato eliminato.
delete-left-list = Elementi conservati
delete-failure-cause = Causa
delete-retry-hint = Chiudi i programmi che usano questi file, poi fai clic su Riprova.
delete-failed-title = Eliminazione incompleta
files-not-given-title = Trasferimento incompleto
files-not-given = { $count ->
    [one] Il dispositivo non ha fornito { $number } file su { $total }.
   *[other] Il dispositivo non ha fornito { $number } file su { $total }.
    }
files-not-given-others = Gli altri sono stati trasferiti.
files-not-given-list = File mancanti
files-not-given-hint = Fai clic su Riprova per richiedere solo i file mancanti.
files-not-given-originals-hint = Fai clic su Riprova per richiedere solo i file mancanti. Se prima cambi questa impostazione, le foto arriveranno in HEIC.
items-skipped = { $count ->
    [one] { $number } elemento è stato ignorato.
   *[other] { $number } elementi sono stati ignorati.
    }
items-skipped-list = Elementi ignorati
items-skipped-hint = Fai clic su Riprova per ritentare solo con questi elementi.
failed-item-title = Operazione in attesa
failed-item-copy = Impossibile copiare «{ $name }».
failed-item-move = Impossibile spostare «{ $name }».
failed-item-extraction = Impossibile estrarre «{ $name }».
failed-item-compression = Impossibile aggiungere «{ $name }» all’archivio.
failed-item-removal = «{ $name }» è stato copiato, ma non è stato possibile eliminare l’originale.
space-lacking = Spazio libero insufficiente su «{ $drive }».
space-on-volume = Spazio sul volume
space-needed = Necessario: { $size }
space-promised = Necessario per altre operazioni: { $size }
space-free = Disponibile: { $size }
space-missing = Mancante: { $size }
space-hint = Libera spazio, poi fai clic su Riprova.
space-anyway = Continua comunque
administrator-title = Cartella protetta
administrator-rename = Rinominare «{ $name }» richiede i diritti di amministratore.
administrator-new-folder = Creare una cartella qui richiede i diritti di amministratore.
administrator-new-file = Creare un file qui richiede i diritti di amministratore.
administrator-undo-rename = Ridare a «{ $name }» il nome precedente richiede i diritti di amministratore.
administrator-undo-new-folder = Annullare la creazione di «{ $name }» richiede i diritti di amministratore.
administrator-redo-new-folder = Creare di nuovo «{ $name }» richiede i diritti di amministratore.
administrator-undo-copy = Annullare questa copia richiede i diritti di amministratore.
administrator-undo-move = Annullare questo spostamento richiede i diritti di amministratore.
administrator-hint-windows = Se continui, Windows chiederà il tuo consenso o la password di un amministratore.
administrator-hint-linux = Se continui, potrebbe esserti chiesta la password di un amministratore.
administrator-continue = Continua
administrator-unavailable = Non è stato possibile ottenere i diritti di amministratore.
administrator-refused = Questa posizione rifiuta la modifica, anche a un amministratore.
administrator-lost = L’azione si è interrotta. Controlla il contenuto della cartella prima di riprovare.
administrator-unnamed = Windows non ha indicato quale nome ha ora questo elemento. Potrebbe trovarsi qui: { $path }, o con quel nome seguito da un numero.
administrator-transfer-lost = Il processo di amministratore non risponde più. Una copia incompleta di questo elemento può restare nella destinazione.
administrator-whole = Il tuo consenso varrà per tutta l’operazione.
administrator-undo-delete = Annullare questa eliminazione richiede i diritti di amministratore.
administrator-restore = { $count ->
    [one] Ripristinare «{ $name }» al suo posto richiede i diritti di amministratore.
   *[other] Ripristinare questi { $number } elementi al loro posto richiede i diritti di amministratore.
    }
administrator-recycle = { $count ->
    [one] Spostare questo elemento nel { -trash } richiede i diritti di amministratore.
   *[other] Spostare questi { $number } elementi nel { -trash } richiede i diritti di amministratore.
    }
administrator-delete = { $count ->
    [one] Eliminare definitivamente questo elemento richiede i diritti di amministratore.
   *[other] Eliminare definitivamente questi { $number } elementi richiede i diritti di amministratore.
    }
administrator-no-trash = Ciò che un amministratore elimina non va nel tuo { -trash }.
transfer-failed-title = Operazione interrotta
transfer-failed-heading = L’operazione non è stata completata.
open-with-failed = L’applicazione scelta non è riuscita ad aprire gli elementi. { $detail }
archive-recovery-completed-heading = L’azione è terminata, ma alcuni file o cartelle sono stati conservati.
archive-recovery-stopped-heading = L’azione non è stata completata. Alcuni file o cartelle sono stati conservati, inclusi risultati già pubblicati.
archive-recovery-completed-hint = Controlla questi percorsi prima di eliminarli.
archive-recovery-stopped-hint = Controlla questi percorsi prima di riprovare.
archive-recovery-locations = Percorsi conservati

archive-listing-metadata-limit = Impossibile mostrare il contenuto: l’elenco dei file supera { $limit }. Questo limite riguarda nomi e informazioni dei file, non le dimensioni decompresse. È possibile tentare l’estrazione con i limiti abituali.
archive-listing-worker-failed = Impossibile leggere il contenuto di questo archivio: il processo di lettura non è riuscito o la sua risposta non è valida. L’archivio non è stato modificato. È possibile riprovare o tentare l’estrazione con i limiti abituali.

toast-transfer-skipped = Tutti gli elementi sono stati ignorati.

properties-calculating-size = Calcolo della dimensione…
drag-new-tab = Crea una nuova scheda
drag-unavailable = Rilascio non disponibile
drag-tab-join-window = Sposta in questa finestra
drag-open-with = Apri con { $name }
properties-loading = Caricamento delle proprietà…

storage-unavailable = Impossibile accedere ai dati di Oxyde. In modalità portatile, la cartella data deve essere scrivibile.
window-unavailable = Oxyde non è riuscito ad aprire la finestra. Riavviare il computer o aggiornare il driver della scheda grafica, quindi riprovare.

properties-selection-items = { $number } elementi
properties-total-size = Dimensione totale
properties-multiple-locations = Più posizioni
properties-unreadable = Illeggibili
operations-affected-items = { $count ->
    [1] Elemento interessato ({ $number })
   *[other] Elementi interessati ({ $number })
    }
operations-items-filter = Cerca nomi o percorsi…
operations-no-matching-items = Nessun elemento corrispondente.
operations-items-loading = Caricamento degli elementi…
operations-item-done = Elaborato
operations-item-not-processed = Non elaborato
operations-item-skipped = Ignorato
operations-item-partial = Elaborato parzialmente
operations-item-failed = Non riuscito
operations-item-unknown = Stato sconosciuto
operations-item-interrupted = Interrotto

default-archive-format = Formato archivio predefinito

settings-cloud-roots = Unità cloud
settings-cloud-roots-description = Mostra le unità cloud registrate nella barra laterale.

trash-restore-summary =
    { $restored ->
        [one] { $number } elemento ripristinato
       *[other] { $number } elementi ripristinati
    }, { $failed ->
        [one] { $failed_number } non riuscito
       *[other] { $failed_number } non riusciti
    }.
trash-restore-single-failed = Impossibile ripristinare questo elemento.
trash-restore-left-list = Elementi non ripristinati
trash-restore-stopped =
    Ripristino interrotto: { $restored ->
        [one] { $number } elemento ripristinato
       *[other] { $number } elementi ripristinati
    }, { $left ->
        [one] { $left_number } rimanente
       *[other] { $left_number } rimanenti
    }.
transfer-destination-changed = Dalle tue risposte sono comparsi nella destinazione elementi con lo stesso nome. Nulla è stato trasferito. Avvia di nuovo il trasferimento per scegliere cosa farne.
delete-mount-not-entered = In { $path } si trova un altro volume o una cartella montata: Oxyde non vi entra per eliminare. Smontala prima.
archive-link-refused = Oxyde non può inserire il link { $path } in un archivio: un archivio non può registrare ciò a cui porta, per esempio un’intera unità o un’app del Microsoft Store. Non è stato modificato nulla.
archive-holds-links = Oxyde non può modificare questo archivio: perderebbe { $path } (file speciale, link illeggibile o nome doppio). Non è stato modificato nulla.
archive-link-broken = Questo link non porta a nulla nell’archivio.
archive-link-folder = Questo link porta a una cartella.
archive-item-special = Questo elemento è una pipe, un socket o un dispositivo: non contiene alcun file da aprire.
archive-left-title = Elementi non creati
archive-left = { $count ->
    [one] { $number } elemento non è stato creato.
   *[other] { $number } elementi non sono stati creati.
    }
archive-left-others = Tutto il resto è al suo posto.
archive-left-list = Elementi interessati
archive-left-outside = { $count ->
    [one] { $number } link porta fuori dalla cartella di destinazione, o potrebbe farlo: Oxyde non lo crea, perché l’archivio non raggiunga nient’altro.
   *[other] { $number } link portano fuori dalla cartella di destinazione, o potrebbero farlo: Oxyde non li crea, perché l’archivio non raggiunga nient’altro.
    }
archive-left-unreadable = { $count ->
    [one] { $number } link non ha una destinazione leggibile.
   *[other] { $number } link non hanno una destinazione leggibile.
    }
archive-left-no-original = { $count ->
    [one] { $number } collegamento fisico indica un file che l’archivio non contiene.
   *[other] { $number } collegamenti fisici indicano un file che l’archivio non contiene.
    }
archive-left-name-taken = { $count ->
    [one] { $number } link ha lo stesso nome di un altro elemento dell’archivio.
   *[other] { $number } link hanno lo stesso nome di un altro elemento dell’archivio.
    }
archive-left-right-missing = { $count ->
    [one] Windows non permette a questo account di creare { $number } link simbolico. Attiva la modalità sviluppatore nelle Impostazioni di Windows, poi riprova.
   *[other] Windows non permette a questo account di creare { $number } link simbolici. Attiva la modalità sviluppatore nelle Impostazioni di Windows, poi riprova.
    }
archive-left-not-held = { $count ->
    [one] Il disco di destinazione non può contenere { $number } link simbolico: è il caso di FAT32 ed exFAT, e di alcune condivisioni di rete.
   *[other] Il disco di destinazione non può contenere { $number } link simbolici: è il caso di FAT32 ed exFAT, e di alcune condivisioni di rete.
    }
archive-left-too-long = { $count ->
    [one] Il disco di destinazione non accetta { $number } elemento: il suo nome, o la destinazione del link, è troppo lungo.
   *[other] Il disco di destinazione non accetta { $number } elementi: il loro nome, o la destinazione del link, è troppo lungo.
    }
archive-left-special = { $count ->
    [one] { $number } elemento è una pipe, un socket o un dispositivo, che Oxyde non crea mai.
   *[other] { $number } elementi sono pipe, socket o dispositivi, che Oxyde non crea mai.
    }
archive-left-no-return = { $count ->
    [one] { $number } link resta al suo posto, con la sua cartella: la destinazione è un percorso completo o può portare fuori dall’archivio, e Oxyde non potrebbe ricrearlo durante l’estrazione.
   *[other] { $number } link restano al loro posto, con la loro cartella: la destinazione è un percorso completo o può portare fuori dall’archivio, e Oxyde non potrebbe ricrearli durante l’estrazione.
    }
archive-left-protected = { $count ->
    [one] { $number } link non è stato creato: la cartella di destinazione richiede i diritti di amministratore, con i quali Oxyde non crea link su Windows.
   *[other] { $number } link non sono stati creati: la cartella di destinazione richiede i diritti di amministratore, con i quali Oxyde non crea link su Windows.
    }
archive-left-damaged = { $count ->
    [one] { $number } elemento è danneggiato nell’archivio: i suoi dati non possono essere letti per intero.
   *[other] { $number } elementi sono danneggiati nell’archivio: i loro dati non possono essere letti per intero.
    }
archive-unverified-title = Contenuto non verificato
archive-unverified = I file sono stati estratti, ma non è stato possibile verificarne il contenuto.
archive-unverified-cause = L’archivio è danneggiato o incompleto: alcuni file possono essere alterati.
archive-unverified-refused = L’archivio è danneggiato o incompleto: non è stato possibile verificare il contenuto dei suoi file. Non è stato eliminato né sostituito nulla. È ancora possibile copiarne i file altrove.

grouping = Raggruppa per
group-none = Nessuno
group-date = Data di modifica
group-type = Tipo di file
group-folders = Cartelle
group-archives = Archivi
group-applications = Applicazioni e programmi di installazione
group-documents = Documenti
group-images = Immagini
group-video = Video
group-audio = Audio
group-code = Codice e script
group-other = Altri
group-disk-images = Immagini disco
mouse-right-click = Clic destro
mouse-ctrl-wheel = Ctrl+rotellina
mouse-ctrl-click = Ctrl+clic
key-ctrl = Ctrl
key-shift = Maiusc
key-alt = Alt
key-enter = Invio
key-delete = Canc
key-backspace = Backspace
key-tab = Tab
key-escape = Esc
key-space = Spazio
key-page-up = PagSu
key-page-down = PagGiù
key-home = Home
key-end = Fine
key-menu = Menu
grouping-current = Raggruppato per: { $mode }
group-size = Dimensione
group-extension = Estensione
group-created = Data di creazione
group-deleted = Data di eliminazione
group-size-empty = Vuoto (0 byte)
group-no-extension = Senza estensione
group-origin-unknown = Posizione originale sconosciuta
group-date-unknown = Data sconosciuta
group-select-all = Seleziona tutti gli elementi del gruppo
group-deselect-all = Deseleziona tutti gli elementi del gruppo

viewer-title = Visualizzatore
viewer-visual-paused = Visualizzazione video in pausa
viewer-file-unavailable = Impossibile visualizzare questo file.
viewer-video-receiving = Ricezione del video dal dispositivo…
viewer-video-queued = Il dispositivo termina prima l’invio di un altro video…
viewer-video-whole = Il dispositivo deve prima fornirlo per intero, circa { $seconds } s, e nel frattempo non può fornire altro.
viewer-video-too-large = Questo video è troppo grande per essere riprodotto qui. «Apri» lo copia sul computer, poi lo passa al lettore predefinito.
viewer-video-codec-missing = { $codec ->
    [unknown] Codec video mancante
   *[other] Codec video { $codec } mancante
}
viewer-audio-codec-missing = { $codec ->
    [unknown] Codec audio mancante
   *[other] Codec audio { $codec } mancante
}
viewer-codec-missing-hint = Installa il decoder GStreamer per questo formato, poi riavvia Oxyde.
viewer-tree-loading = Caricamento…
viewer-tree-empty = Cartella vuota
viewer-tree-failed = Impossibile leggere questo contenuto.
viewer-tree-locked = Il contenuto di questo archivio è protetto da password.
viewer-tree-password = Per aprire i suoi file è necessaria una password.
viewer-tree-more = { $count ->
    [one] + { $number } altro elemento
   *[other] + { $number } altri elementi
    }
viewer-tree-more-at-least = + { $number } o più elementi
viewer-tree-unsorted = Più di { $number } elementi: mostrati in ordine di lettura, senza ordinamento.
viewer-tree-row-limit = Troppe righe visualizzate: comprimi una cartella per espanderne un’altra.
viewer-tree-archive-ratio = compresso al { $percent } %
viewer-tree-counting = conteggio in corso…
viewer-tree-count-capped = conteggio interrotto a { $number } elementi
viewer-open = Apri il Visualizzatore
viewer-close = Chiudi il Visualizzatore
viewer-slide = Diapositiva
viewer-text-truncated = Vengono mostrati solo i primi 512 MiB del file.
markdown-note = Nota
markdown-tip = Suggerimento
markdown-important = Importante
markdown-warning = Avviso
markdown-caution = Attenzione
markdown-plain-text = Testo semplice
markdown-details = Dettagli
markdown-metadata = Metadati
viewer-empty = Seleziona un file in un pannello esplora risorse.
viewer-detach = Scollega il Visualizzatore
viewer-detached = Il Visualizzatore è aperto in una finestra secondaria.
viewer-show-window = Mostra la finestra del Visualizzatore
viewer-open-in-application = Apri nell’applicazione associata
viewer-fullscreen = Schermo intero
viewer-play = Riproduci
viewer-pause = Pausa
viewer-mute = Disattiva audio
viewer-unmute = Riattiva audio
viewer-volume-value = { $percentage }%

viewer-rendered = Resa
viewer-code = Codice
viewer-show-rendered = Mostra resa
viewer-show-code = Mostra codice
viewer-highlighted = Evidenziazione sintattica

viewer-enable-highlighting = Attiva evidenziazione sintattica
viewer-disable-highlighting = Disattiva evidenziazione sintattica

group-scripts = Script

viewer-loading = Caricamento del file…
viewer-copying = Copia dal dispositivo… { $percent }%
viewer-autoplay = Riproduzione automatica
viewer-enable-autoplay = Attiva la riproduzione automatica dei prossimi file multimediali
viewer-disable-autoplay = Disattiva la riproduzione automatica dei prossimi file multimediali

audio-no-tags = Nessun tag disponibile
audio-album = Album
audio-track = Traccia
audio-year = Anno
audio-mono = Mono
audio-stereo = Stereo
audio-channels = { $count } canali
video-frame-rate = { $rate } fps
image-megapixels = { $value } MP
image-frames = { $count } fotogrammi


quick-search-content-skipped =
    { $count ->
        [one] Contenuto non verificato: { $number } file
       *[other] Contenuto non verificato: { $number } file
    }
quick-search-content-skipped-detail = Ricerca del contenuto incompleta per { $path }: documento illeggibile o limite di risorse raggiunto.
delete-prompt-count = { $count ->
    [one] Eliminare questo elemento?
   *[other] Eliminare questi { $number } elementi?
    }
delete-permanent-prompt-count = { $count ->
    [one] Eliminare definitivamente questo elemento?
   *[other] Eliminare definitivamente questi { $number } elementi?
    }
delete-more = { $count ->
    [one] e { $number } altro
   *[other] e altri { $number }
    }
delete-restore-hint = { $count ->
    [one] Potrai ripristinarlo dal { -trash }.
   *[other] Potrai ripristinarli dal { -trash }.
    }
delete-irreversible = Questa azione non può essere annullata.
rename-extension-changed = L’estensione passa da .{ $from } a .{ $to }.
rename-extension-removed = Il nome perde l’estensione .{ $from }.
compression-protection = Protezione
menu-run-as-program = Esegui come programma
run-program-title = Eseguire questo programma?
run-program-blocked-title = Impossibile eseguire
run-program-binary = «{ $name }» è un programma.
run-program-appimage = «{ $name }» è un’applicazione (AppImage).
run-program-script = «{ $name }» è uno script.
run-program-launcher = «{ $name }» è un lanciatore di applicazione.
run-program-command = Comando eseguito
run-program-name = Nome: { $value }
run-program-folder = Cartella di lavoro: { $value }
run-program-permission = Non è ancora autorizzato a essere eseguito come programma. Eseguendolo viene prima autorizzato, solo per il tuo account.
run-program-noexec = Non può essere eseguito: il disco su cui si trova non consente di eseguire programmi.
run-program-read-only = Non può essere eseguito: non è autorizzato come programma e il disco è di sola lettura.
run-program-not-allowed = Non hai l’autorizzazione per eseguirlo.
run-program-run = Esegui
run-program-allow-run = Autorizza ed esegui
run-program-terminal = Esegui in un terminale
run-program-display = Mostra
run-program-press-enter = Premi Invio per chiudere.
run-program-failed = Impossibile eseguire questo programma. { $detail }
run-program-changed = Il file è cambiato dopo la domanda. Aprilo di nuovo.
run-program-permission-lost = Il disco non conserva l’autorizzazione di esecuzione.
run-program-interpreter = Richiede «{ $value }», che non è installato.
run-program-line-endings = Le righe terminano come in Windows e Linux non può eseguirlo. Salvalo con terminazioni di riga Unix.
run-program-format = Questo computer non può eseguire il programma.
run-program-fuse = Questa AppImage richiede FUSE, che non è installato (spesso il pacchetto libfuse2).
run-program-no-terminal = Nessun terminale trovato.
run-program-missing = «{ $value }» non è stato trovato.
run-program-no-viewer = Nessuna applicazione può mostrarlo.
run-program-receives = Riceve «{ $name }».
run-program-receives-items = Riceve { $number } elementi.
run-program-once-each = Viene avviato una volta per ciascuno.
run-program-unsafe-name = «{ $value }» contiene un carattere che l’interprete dei comandi può leggere come qualcosa di più di un nome. Non è stato avviato nulla.
drag-export-failed = Impossibile estrarre gli elementi, quindi l’altra applicazione non ha ricevuto nulla.
drag-export-cancelled = Estrazione annullata: l’altra applicazione non ha ricevuto nulla.
drag-export-busy = I file del trascinamento precedente sono ancora in scrittura. Trascina di nuovo quando hanno finito.
programs-not-run = { $count ->
    [one] Un programma non è stato eseguito: i programmi si eseguono uno alla volta.
   *[other] { $number } programmi non sono stati eseguiti: i programmi si eseguono uno alla volta.
}
