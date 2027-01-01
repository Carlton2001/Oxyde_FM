common-cancel = Cancelar

rename-title = Cambiar nombre

rename-name-placeholder = Nombre del archivo

rename-error-empty-name = El nombre no puede estar vacío.

rename-error-already-exists = Ya existe aquí un archivo o una carpeta con este nombre.
rename-error-case-only = Este volumen ignora las mayúsculas: renombre primero con otro nombre.

rename-error-not-found = El elemento que se va a renombrar ya no existe o no está accesible.

rename-error-access-denied = No se permite cambiar el nombre. Compruebe los permisos de este elemento.

rename-error-invalid-name = No se pudo cambiar el nombre. Compruébelo e inténtelo de nuevo.

rename-error-unavailable = Este elemento no se puede renombrar ahora.

rename-error-task-failed = No se pudo cambiar el nombre. Inténtelo de nuevo.

conflict-skip-all = Omitir todos
conflict-keep-all = Conservar todo

conflict-replace-all = Reemplazar todo

common-close = Cerrar

common-retry = Reintentar

settings-title = Preferencias
settings-shortcuts = Atajos de teclado

settings-appearance = Apariencia

settings-theme = Temas
theme-window-title = Temas
theme-color-vision = Visión del color
theme-color-vision-description =
    Adapta los colores de los iconos de archivo y de los estados, en todos los temas.
    Rojo-verde: protanomalía y deuteranomalía, en las que se confunden rojo, naranja y verde.
    Azul-amarillo: tritanomalía, en la que se confunden azul y verde, amarillo y violeta.
color-vision-typical = Estándar
color-vision-red-green = Rojo-verde
color-vision-blue-yellow = Azul-amarillo
theme-follow-system = Seguir el modo del sistema
theme-follow-system-hint = Un tema para el modo claro y otro para el modo oscuro: Oxyde cambia al mismo tiempo que el sistema.
theme-system-light = El sistema está en modo claro: Oxyde muestra el tema elegido para ese modo.
theme-system-dark = El sistema está en modo oscuro: Oxyde muestra el tema elegido para ese modo.
theme-system-unknown = No disponible: el sistema no indica si está en modo claro u oscuro.
theme-light-section = Temas claros
theme-dark-section = Temas oscuros
theme-light-mode = Modo claro
theme-dark-mode = Modo oscuro
theme-current-mode = Modo actual
theme-preview = Vista previa
theme-preview-light = Vista previa del modo claro: Oxyde vuelve al tema del modo oscuro al cerrar esta ventana.
theme-preview-dark = Vista previa del modo oscuro: Oxyde vuelve al tema del modo claro al cerrar esta ventana.
theme-use = Usar este tema
theme-use-light = Usar en modo claro
theme-use-dark = Usar en modo oscuro
theme-create-from = Crear un tema a partir de este…
theme-edit-command = Modificar…
theme-edit = Editar «{ $name }»
theme-intro = Un tema de Oxyde se reduce a seis colores. Todos los demás se derivan de ellos: texto secundario, bordes, estados al pasar el puntero, barras de desplazamiento y los contrastes mínimos que mantienen legible la interfaz.
theme-create = Crear a partir de «{ $name }»
theme-delete = Eliminar
theme-delete-question = ¿Eliminar el tema «{ $name }»? Esta acción no se puede deshacer.
theme-unsaved-title = Cambios sin guardar
theme-leave-question = ¿Descartar los cambios de «{ $name }»?
theme-discard = Descartar
theme-save = Guardar
theme-name = Nombre
theme-new-name = { $name } personalizado
theme-color-background = Fondo
theme-color-background-description = Panel de archivos inactivo, cuando la vista está dividida.
theme-color-active-background = Fondo activo
theme-color-active-background-description = Panel de archivos activo y ventanas secundarias.
theme-color-sidebar = Barra lateral
theme-color-sidebar-description = Barra lateral, barra de título y barra de pestañas.
theme-color-surface = Superficie
theme-color-surface-description = Menús, campos, encabezados de ventana y pestaña activa.
theme-color-text = Texto
theme-color-text-description = Texto principal; el texto secundario y los bordes se derivan de él.
theme-color-accent = Acento
theme-color-accent-description = Selección, botones principales, foco y carpetas.
theme-picker-hint = Elija un color a la izquierda y ajústelo en el cuadrado y la franja de tonos, o escriba su código hexadecimal (#3d5af1 o #fa0).
theme-contrast-low = Contraste del texto: { $ratio }:1. Apunte a 4,5:1 como mínimo para que siga legible.

settings-scale = Escala de la interfaz

settings-scale-value = { $percentage } %

settings-scale-reset = Restablecer la escala al 100 %

settings-language = Idioma

theme-dark = { $name } Oscuro

theme-light = { $name } Claro

settings-files = Archivos

settings-hidden = Archivos ocultos

settings-hidden-description = Mostrar archivos y carpetas ocultos, incluidos los nombres que empiezan por un punto

settings-system = Archivos de sistema

settings-system-description = Mostrar archivos y carpetas marcados como elementos del sistema por el SO

settings-previews = Vistas previas de medios

settings-previews-description = Mostrar vistas previas de archivos en la información emergente de la lista
settings-space-viewer = Visor (Espacio)
settings-space-viewer-own = Visor de Oxyde
settings-space-viewer-path = Ruta de una aplicación que añadir
settings-space-viewer-browse = Examinar…
settings-space-viewer-remove = Quitar de la lista
settings-space-viewer-description = La barra espaciadora abre el elemento seleccionado en una ventana del Visor, o en la aplicación elegida, que recibe su ruta. Las aplicaciones añadidas, y los visores rápidos instalados que Oxyde encuentra, permanecen en la lista para pasar de uno a otro. Lo que la aplicación no puede abrir, como el contenido de un archivo comprimido, sigue en el Visor.
settings-space-viewer-title = Elegir una aplicación para la barra espaciadora
settings-space-viewer-accept = Elegir
settings-space-viewer-filter = Aplicaciones

settings-grid-thumbnails = Miniaturas de imágenes en la cuadrícula

settings-grid-thumbnails-description = Mostrar miniaturas de imágenes directamente en las tarjetas de la cuadrícula

settings-about = Acerca de

settings-version = Versión { $version }


settings-save-error = Las preferencias se han aplicado, pero no se han podido guardar. Inténtelo de nuevo.

settings-load-error = No se pudieron leer las preferencias guardadas. Los cambios no se guardarán para proteger ese archivo.

status-folders = { $count ->
    [one] { $number } carpeta
   *[other] { $number } carpetas
    }

status-files = { $count ->
    [one] { $number } archivo
   *[other] { $number } archivos
    }

view-details = Vista de detalles

view-grid = Vista de cuadrícula
view-tiles = Vista de mosaico
grid-card-size = Tamaño de los elementos
grid-size-small = Elementos pequeños
grid-size-medium = Elementos medianos
grid-size-large = Elementos grandes
grid-gallery = Galería

selected-files = { $count ->
    [one] { $number } archivo seleccionado ({ $size })
   *[other] { $number } archivos seleccionados ({ $size })
    }

selected-folders = { $count ->
    [one] { $number } carpeta seleccionada ({ $size })
   *[other] { $number } carpetas seleccionadas ({ $size })
    }

selected-mixed = { $folder_count ->
    [one] { $folders } carpeta
   *[other] { $folders } carpetas
    } y { $file_count ->
    [one] { $files } archivo
   *[other] { $files } archivos
    } seleccionados ({ $size })

tooltip-type = Tipo: { $value }

tooltip-size = Tamaño: { $value }
tooltip-contains = Contenido: { $value }

tooltip-modified = Modificado: { $value }
tooltip-permissions = Permisos: { $value }

tooltip-location = Ubicación: { $value }
tooltip-original-location = Ubicación original: { $value }
tooltip-deleted = Eliminado: { $value }
cloud-status-online-only = Disponible solo en línea
cloud-status-locally-available = Disponible localmente
cloud-status-always-available = Siempre disponible sin conexión
cloud-status-sync-pending = Sincronización pendiente
cloud-status-syncing = Sincronización en curso
cloud-keep-offline = Mantener disponible sin conexión
cloud-make-online-only = Hacer disponible solo en línea
cloud-availability-failed = No se pudo cambiar la disponibilidad de los elementos en la nube

menu-open = Abrir

menu-open-new-tab = Abrir en nueva pestaña
menu-open-terminal = Abrir en la consola
menu-open-terminal-windows = Abrir en Terminal

menu-pin-quick-access = Anclar al acceso rápido

menu-unpin-quick-access = Desanclar del acceso rápido
menu-add-favorite = Añadir a favoritos
menu-remove-favorite = Quitar de favoritos

menu-cut = Cortar

menu-copy = Copiar

menu-paste = Pegar
menu-paste-into-folder = Pegar en la carpeta

menu-rename = Cambiar nombre

menu-delete = Eliminar

menu-properties = Propiedades

menu-more-options = Más opciones

menu-new-item = Nuevo
menu-new-empty-file = Archivo vacío
menu-open-templates-folder = Abrir la carpeta de plantillas
menu-new-folder = Nueva carpeta
menu-new-file = Nuevo archivo

menu-duplicate-tab = Duplicar pestaña
menu-move-tab-to-new-window = Mover a una ventana nueva
menu-new-window = Nueva ventana

menu-close-other-tabs = Cerrar otras pestañas
menu-close-tabs-to-right = Cerrar pestañas a la derecha
menu-close-tabs-to-left = Cerrar pestañas a la izquierda
menu-close-duplicate-tabs = Cerrar pestañas duplicadas
menu-reopen-closed-tab = Reabrir pestaña cerrada

menu-close-tab = Cerrar pestaña

menu-select-all = Seleccionar todo
menu-deselect-all = Deseleccionar todo
menu-invert-selection = Invertir selección



column-name = Nombre

column-type = Tipo

column-size = Tamaño

column-modified = Modificado
column-permissions = Permisos

file-type-folder = Carpeta

file-type-file = Archivo

file-type-symlink = Enlace simbólico
file-type-broken-link = Enlace roto

file-type-junction = Unión de directorios

empty-filtered = Ningún elemento coincide con los filtros.

folder-loading = Cargando carpeta…

folder-empty = Esta carpeta está vacía.

preview-loading = Cargando vista previa…

operation-failed = La operación ha fallado

path-placeholder = Ruta

navigation-back = Atrás

navigation-forward = Adelante

navigation-refresh = Actualizar

navigation-undo = Deshacer

navigation-redo = Rehacer

operation-copy = Copiar

operation-move = Mover

operation-rename = Cambiar nombre

operation-delete = Eliminar

operation-compress = Compresión

operation-extract = Extracción

operation-extract-here = Extraer archivo comprimido
operation-extract-to = Extraer en…
operation-extract-to-title = Extraer en
operation-extract-to-accept = Extraer

operation-new-folder = Nueva carpeta


operations-title = { $count ->
    [1] Operación ({ $count })
   *[other] Operaciones ({ $count })
    }

operations-show-panel = Mostrar operaciones


operations-queued = En cola

operations-calculating = Calculando...

operations-running = En curso

operations-paused = Pausado
operations-waiting = Esperando respuesta
operations-answer = Responder

operations-cancelled = Cancelada

operations-completed = Completado
operations-incomplete = Incompleta

operations-error = Fallida


operations-to = Hasta: { $path }
operations-from = Desde: { $path }
operations-source-summary = { $count ->
    [1] { $name } y { $number } más
   *[other] { $name } y { $number } más
    }
operations-group-running = En curso
operations-group-finished = Terminadas
operations-dismiss-finished = Quitar terminadas
operations-turbo = Turbo
operations-outcome-count = { $value }: { $number }

operations-items = { $count ->
    [1] { $done } / { $total } elemento
   *[other] { $done } / { $total } elementos
    }
operations-found = { $count ->
    [one] { $number } elemento encontrado
   *[other] { $number } elementos encontrados
    }

operations-remaining = Tiempo restante: { $seconds } s

operations-duration = Duración: { $duration }

operations-average = Promedio: { $speed }

operations-speed-waiting = Esperando...
operations-finalizing = Finalizando…
operations-stage-writing = Escribiendo en el disco…
operations-stage-writing-short = Escribiendo…
operations-stage-verifying = Verificando la copia…
operations-stage-verifying-source = Verificando el origen…
operations-stage-verifying-short = Verificando… { $percent } %
operations-stage-removing-source = Eliminando el origen…
operations-stage-removing-short = Eliminando…
operations-verified = Verificado: { $percent } %
operations-all-verified = Datos verificados
operations-read-back = Releído: { $percent } %
operations-all-read-back = Copia releída

operations-pause = Pausar

operations-resume = Reanudar

operations-stop = Cancelar operación

operations-fast = Modo rápido activo. Haga clic para cambiar al modo normal

operations-normal = Modo normal activo. Haga clic para cambiar al modo rápido

operations-dismiss = Quitar


operations-empty = No hay operaciones

name-filter-placeholder = Filtrar por nombre
filter-clear = Borrar
filter-clear-all = Borrar los filtros
filter-all = Todo
filter-custom = Personalizado…
filter-keep = Mantener al cambiar de carpeta
filter-search-types = Buscar un tipo
filter-from = Desde
filter-to = Hasta
filter-min = Mín.
filter-max = Máx.
regex = Expresión regular
regex-help = Ayuda sobre las expresiones regulares
wildcards-help = Ayuda sobre los comodines
pattern-space = Un espacio
pattern-start = Al principio
pattern-end = Al final
pattern-group = Parte que se reutiliza con $1, $2…
filter-title-name = Filtrar por nombre
filter-title-location = Filtrar por ubicación
filter-title-original-location = Filtrar por ubicación original
filter-title-type = Filtrar por tipo
filter-title-size = Filtrar por tamaño
filter-title-permissions = Filtrar por permisos
filter-title-modified = Filtrar por fecha de modificación
filter-title-deleted = Filtrar por fecha de eliminación
filter-right-click = Clic derecho para filtrar
filter-summary-name = Nombre: { $value }
filter-summary-text = Texto: { $value }
filter-hidden = { $count ->
    [one] { $number } oculto
   *[other] { $number } ocultos
    }

undo-operation = Deshacer: { $operation }

redo-operation = Rehacer: { $operation }



sidebar-pinned = Anclados
sidebar-favorites = Favoritos
sidebar-favorite-missing = Carpeta no encontrada: se movió o eliminó, o su unidad no está conectada.



sidebar-network = Red
sidebar-linux = Linux

# Platform name of the trash; `-trash` is aliased at load time.
-trash-windows = Papelera de reciclaje
-trash-linux = Papelera

sidebar-trash = { -trash }
sidebar-home = Carpeta personal

size-tiny = Minúsculo (< 10 KB)

size-small = Pequeño (10 KB - 1 MB)

size-medium = Mediano (1 MB - 100 MB)

size-large = Grande (100 MB - 1 GB)

size-huge = Gigante (> 1 GB)

date-today = Hoy

date-yesterday = Ayer

date-this-week = Esta semana

date-last-week = La semana pasada

date-older = Más antiguo

path-error-not-found = No se encontró esta carpeta o ya no está disponible.

path-error-access-denied = Carpeta protegida (Se requieren derechos de administrador)
path-error-access-denied-by-server = El servidor deniega a su cuenta el acceso a esta carpeta.
path-error-locked = Esta unidad está bloqueada por BitLocker.

path-error-failed = No se pudo abrir esta carpeta. Compruebe la ruta e inténtelo de nuevo.
path-error-server-no-answer = El servidor no respondió a tiempo. Inténtelo de nuevo cuando esté accesible.
path-error-archive = No se pudo leer este archivo comprimido: está dañado, incompleto o en un formato no compatible.

undo-failed = No se pudo deshacer: { $detail }
undo-copy-identity-changed = Este elemento ya no corresponde al objeto copiado originalmente: { $detail }. Se detuvo Deshacer para conservar sus archivos.
undo-copy-unverified = El historial no permite verificar la identidad de esta copia: { $detail }. Se han conservado sus archivos.
undo-copy-last = El origen ya no existe o ha cambiado, esta copia es la última: { $detail }. Se ha conservado.

undo-overwrite-unavailable = Esta acción no se puede deshacer porque ha reemplazado archivos existentes.
undo-archive-unavailable = Esta operación con un archivo comprimido no se puede deshacer.
undo-portable-unavailable = Las transferencias a un teléfono y las eliminaciones en él no se pueden deshacer.
undo-closed-unavailable = Esta transferencia no se puede deshacer: incluye una carpeta que ahora solo un administrador puede abrir.

redo-failed = No se pudo rehacer: { $detail }
redo-copy-source-changed = El origen ha cambiado desde la copia: { $detail }. Se detuvo Rehacer para conservar sus archivos.
redo-copy-unverified = El historial no permite verificar esta copia: { $detail }. Inicie una nueva copia desde la carpeta de origen.

prepare-failed = No se pudo preparar la operación: { $detail }

transfer-failed = La transferencia ha fallado: { $detail }

drag-copy = Copiar

drag-move = Mover
drag-choose-on-drop = Elegir al soltar
drop-copy-here = Copiar aquí
drop-move-here = Mover aquí
drop-extract-here = Extraer aquí

new-folder-name = Nueva carpeta

new-folder-numbered = Nueva carpeta ({ $number })
create-link = Crear enlace
create-shortcut = Crear acceso directo
create-desktop-shortcut = Crear acceso directo en el escritorio
paste-link = Pegar como enlace
paste-shortcut = Pegar acceso directo
drop-create-link-here = Crear enlace aquí
drop-create-shortcut-here = Crear acceso directo aquí
link-name = Enlace a { $name }
link-name-numbered = Enlace a { $name } ({ $number })
shortcut-name = { $name } - Acceso directo
shortcut-name-numbered = { $name } - Acceso directo ({ $number })
operation-new-link = Nuevo enlace
operation-new-shortcut = Nuevo acceso directo
pasted-image-name = Imagen pegada
operation-paste-image = Pegar imagen
paste-no-answer = La aplicación desde la que se copió no responde.
clipboard-busy = Otra aplicación está usando el portapapeles. Inténtelo de nuevo.
paste-unreadable-for-phone = Estos archivos no se pueden pegar directamente en un teléfono. Péguelos primero en una carpeta del ordenador.
paste-image-too-large = La imagen copiada es demasiado grande para pegarla.
paste-image-unreadable = No se ha podido leer la imagen copiada. Cópiela de nuevo.
paste-image-refused = Aquí no se puede pegar una imagen.
link-impossible = No se puede crear aquí un enlace a este elemento.
administrator-new-link = Crear un enlace aquí requiere permisos de administrador.
administrator-new-shortcut = Crear un acceso directo aquí requiere permisos de administrador.
undo-new-link-changed = El elemento ya no corresponde al que se creó: { $detail }. Se detuvo Deshacer para conservar sus archivos.
undo-new-link-unverified = El historial no permite verificar este elemento: { $detail }. Se ha conservado.
undo-new-link-missing = No se encuentra el elemento creado: { $detail }. Se detuvo Deshacer sin eliminar otros elementos.
redo-new-link-conflict = Ya existe un elemento en esta ubicación: { $detail }. Rehacer no lo reemplaza.
redo-new-link-parent-missing = No se encuentra la carpeta superior: { $detail }. Rehacer no vuelve a crear las carpetas superiores.
new-file-name = Nuevo archivo
new-file-numbered = Nuevo archivo ({ $number })
new-template-name = Nuevo { $type }
new-item-numbered = { $name } ({ $number })

native-menu-empty = No hay comandos disponibles
native-menu-entry-gone = Windows ya no ofrece este comando aquí
native-menu-pin-entry = Mostrar en el menú principal
native-menu-unpin-entry = Dejar en Más opciones

native-menu-failed = No se pudo cargar el menú del sistema: { $detail }
shell-name-unaddressable = El Shell de Windows no puede tratar un elemento cuyo nombre termina en punto o espacio: { $path }
native-menu-timeout = El menú del sistema no responde

drag-items = { $count ->
    [one] { $number } elemento
   *[other] { $number } elementos
    }

native-menu-loading = Cargando menú…

local-drive = Disco local ({ $drive })
disc-drive = Unidad de CD/DVD ({ $drive })
unlabeled-volume = Volumen de { $size }
volume-name-local = Este nombre solo se usa en Oxyde: el disco no se modifica, y los demás sistemas y aplicaciones lo siguen llamando como antes. Vacíe el campo para recuperar el nombre original.

unknown-item = Desconocido

menu-expand-all = Expandir todo

menu-collapse-all = Contraer todo

menu-copy-path = Copiar ruta
menu-copy-image = Copiar imagen

sidebar-collapse-all = Contraer todo

sidebar-scroll-top = Volver arriba

sidebar-collapse = Contraer panel lateral

sidebar-expand = Expandir

settings-windows-icons = Iconos de Windows

settings-windows-icons-description = Usar los iconos de archivos y carpetas de Windows.

settings-checkboxes = Casillas de selección

settings-checkboxes-description = Seleccionar varios elementos sin mantener pulsado Ctrl.
settings-action-bar = Barra de acciones única
settings-action-bar-description = Mostrar una única barra de acciones bajo la barra de título, para el panel activo.
settings-action-bar-small = Pequeña
settings-action-bar-medium = Mediana
settings-action-bar-large = Grande

settings-permissions-column = Columna Permisos
settings-permissions-column-description = Mostrar los permisos de acceso en octal en la vista de lista.

settings-path-tracking = Seguir ruta activa

settings-path-tracking-description = Expandir las carpetas superiores y mostrar la carpeta activa en el panel lateral.

settings-date-format = Formato de fecha

date-format-us = Estados Unidos (MM/DD/AAAA)

date-format-european = Europeo (DD/MM/AAAA)

date-format-iso = ISO 8601 (AAAA-MM-DD)

settings-network = Red

settings-network-description = Mostrar el entorno de red en el panel izquierdo.
settings-system-integration = Integración con el sistema
settings-default-file-manager = Gestor de archivos predeterminado
settings-default-file-manager-description = Cuando otra aplicación abre una carpeta, u ofrece «Mostrar en la carpeta», Oxyde la muestra. El icono del gestor de archivos en el dock sigue abriendo el del sistema.
settings-default-file-manager-description-windows = Cuando otra aplicación abre una carpeta, u ofrece «Mostrar en la carpeta», Oxyde la muestra, igual que con el atajo Windows+E. Las aplicaciones que inician ellas mismas el Explorador de archivos lo siguen abriendo.
settings-default-file-manager-error = No se ha podido cambiar el gestor de archivos predeterminado.
shell-open-in-oxyde = Abrir en Oxyde
settings-file-chooser = Diálogos Abrir y Guardar
settings-file-chooser-description = Cuando otra aplicación pide un archivo para abrir o un lugar donde guardar, la ventana es la de Oxyde. Las aplicaciones que dibujan su propia ventana la conservan.
settings-file-chooser-windows = Diálogos Abrir y Guardar (experimental)
settings-file-chooser-description-windows = Cuando otra aplicación pide un archivo para abrir o un lugar donde guardar, la ventana es la de Oxyde. Las aplicaciones que añaden sus propias opciones al diálogo, las ejecutadas como administrador y las de 32 bits conservan el de Windows.
settings-file-chooser-error = No se han podido cambiar los diálogos Abrir y Guardar.
file-chooser-title = Abrir archivo
file-chooser-folder-title = Seleccionar carpeta
file-chooser-select = Seleccionar
file-chooser-save-title = Guardar archivo
file-chooser-save-files-title = Guardar archivos
file-chooser-save = Guardar
file-chooser-name = Nombre
file-chooser-type = Tipo
file-chooser-name-placeholder = Nombre del archivo
file-chooser-replace-title = { $count ->
    [one] Reemplazar archivo
   *[other] Reemplazar archivos
}
file-chooser-replace-prompt = { $count ->
    [one] Ya existe un archivo llamado «{ $name }». ¿Desea reemplazarlo?
   *[other] Ya existen { $number } archivos. ¿Desea reemplazarlos?
}
file-chooser-replace-location = { $count ->
    [one] Está en «{ $folder }».
   *[other] Están en «{ $folder }».
}
file-chooser-replace-warning = { $count ->
    [one] Reemplazarlo sobrescribe su contenido.
   *[other] Reemplazarlos sobrescribe su contenido.
}

settings-region-language = Región e Idioma

settings-performance = Rendimiento

settings-turbo = Modo Turbo


settings-data = Datos de la aplicación

settings-clear-cache = Borrar caché

settings-reset-preferences = Restablecer preferencias

title-new-panel = Nuevo panel a la derecha

title-tools = Búsqueda

tool-sizes = Calcular tamaños
tool-sizes-description =
    Recomendado solo en un SSD interno.
    Lee todas las subcarpetas de la carpeta abierta, lo que puede ralentizar otras tareas.
    Sigue activo, salvo al pasar a un disco duro, una unidad externa o un servidor.

tool-search = búsqueda avanzada

quick-search = Búsqueda rápida

quick-search-title = «{ $query }» en { $folder }

search-title = Búsqueda de «{ $query }» en { $folder }

search-title-all = Búsqueda en { $folder }

search-criterion-content = Contenido: { $value }

search-criterion-this-folder = Sin subcarpetas

search-criterion-archives = Archivos comprimidos incluidos

quick-search-running = Buscando…

quick-search-limited = Límite de { $number } resultados alcanzado

quick-search-empty = Sin resultados

quick-search-failed = No se pudo buscar

quick-search-close = Cerrar la búsqueda

open-file-location = Abrir ubicación del archivo

column-location = Ubicación
column-state = Estado

tool-duplicates = Encontrar duplicados
batch-rename = Renombrar por lotes…
batch-heading = Renombrar por lotes
batch-single = Renombrar este elemento
batch-show-rules = Mostrar las reglas
batch-hide-rules = Ocultar las reglas
batch-rules = Reglas
batch-add-rule = Añadir una regla
batch-no-rule = Ninguna regla. Añada una para cambiar los nombres.
batch-move-up = Subir la regla
batch-move-down = Bajar la regla
batch-delete-rule = Eliminar la regla
batch-rule-error = Expresión no válida: { $error }
batch-replace = Reemplazar
batch-add-text = Añadir texto
batch-remove-text = Quitar texto
batch-case = Cambiar mayúsculas
batch-clean = Limpiar
batch-compose = Componer el nombre
batch-number = Numerar
batch-pad = Completar números
batch-numbers = Números
batch-numbers-all = Todos los números
batch-numbers-first = El primer número
batch-numbers-last = El último número
batch-pad-summary = { $numbers }, { $digits } cifras
batch-find = Buscar
batch-with = Reemplazar por
batch-match-case = Distinguir mayúsculas
batch-all = Todas las apariciones
batch-text = Texto
batch-new-name = Nombre compuesto
batch-place = Lugar
batch-position = Posición
batch-count = Caracteres
batch-remove-what = Quitar
batch-case-choice = Mayúsculas
batch-at-start = Al principio
batch-at-end = Al final
batch-at-position = En la posición
batch-at-position-from-end = En la posición desde el final
batch-remove-at = Caracteres en una posición
batch-remove-at-summary = { $count ->
    [one] { $count } carácter en la posición { $position }
   *[other] { $count } caracteres en la posición { $position }
    }
batch-prefix = El prefijo
batch-suffix = El sufijo
batch-first = Los primeros caracteres
batch-last = Los últimos caracteres
batch-before-text = Todo hasta
batch-after-text = Todo desde
batch-lower = minúsculas
batch-upper = MAYÚSCULAS
batch-title-case = Inicial En Cada Palabra
batch-sentence-case = Solo la primera letra
batch-clean-note = Quita los espacios sobrantes al principio, al final y entre palabras.
batch-separators-to-spaces = Reemplazar _ y . por espacios
batch-remove-accents = Quitar los acentos
batch-clean-spaces = Espacios sobrantes
batch-clean-separators = separadores
batch-clean-accents = acentos
batch-quoted = «{ $text }»
batch-nothing-to-find = Nada que buscar
batch-no-text = Ningún texto
batch-under-condition = con condición
batch-insert-field = Insertar un campo
batch-previous = Nombre recibido
batch-counter = Contador
batch-today = Fecha de hoy
batch-start = Inicio
batch-step = Paso
batch-digits = Cifras
batch-counter-style = Estilo
batch-auto = Auto
batch-format = Formato
batch-custom-format = Personalizado
batch-pattern = Patrón
batch-pattern-help = AAAA año, AA año corto, MM mes, DD día, hh hora, mm minuto, ss segundo
batch-if-missing = Si falta el valor
batch-flag = Señalar el archivo
batch-skip = Omitir la regla
batch-fixed-text = Texto fijo
batch-coverage = { $count ->
    [one] Presente en { $number } de { $total } archivos
   *[other] Presente en { $number } de { $total } archivos
    }
batch-family-file = Archivo
batch-family-photo = Foto y vídeo
batch-family-audio = Música
batch-family-document = Documento
batch-stem = Nombre sin extensión
batch-extension = Extensión
batch-parent = Carpeta superior
batch-size = Tamaño
batch-modified = Fecha de modificación
batch-created = Fecha de creación
batch-taken = Fecha de captura
batch-width = Anchura
batch-height = Altura
batch-dimensions = Dimensiones
batch-megapixels = Megapíxeles
batch-orientation = Orientación
batch-make = Marca
batch-camera = Cámara
batch-lens = Objetivo
batch-iso = Sensibilidad ISO
batch-focal = Distancia focal
batch-aperture = Apertura
batch-exposure = Tiempo de exposición
batch-rating = Valoración
batch-keywords = Palabras clave
batch-copyright = Derechos de autor
batch-title = Título
batch-artist = Artista
batch-album = Álbum
batch-album-artist = Artista del álbum
batch-track = Pista
batch-disc = Disco
batch-year = Año
batch-genre = Género
batch-duration = Duración
batch-author = Autor
batch-pages = Páginas
batch-kind = Tipo
batch-landscape = horizontal
batch-portrait = vertical
batch-square = cuadrado
batch-add-condition = Añadir una condición
batch-condition = Solo si
batch-every = Todas
batch-any = Al menos una
batch-remove-condition = Quitar la condición
batch-otherwise = Si no, escribir
batch-add-otherwise = Añadir «Si no»
batch-remove-otherwise = Quitar «Si no»
batch-is-present = está presente
batch-is-absent = falta
batch-equals = es igual a
batch-contains = contiene
batch-excludes = no contiene
batch-starts-with = empieza por
batch-ends-with = termina en
batch-at-least = es al menos
batch-below = es menor que
batch-is-file = es un archivo
batch-is-folder = es una carpeta
batch-options = Opciones
batch-applies-to = Se aplica a
batch-scope = Nombre sin la extensión
batch-last-suffix = Nombre sin el último sufijo
batch-full = Nombre completo
batch-ext = Solo la extensión
batch-as-options = Como en las opciones
batch-numbering-order = Orden de los números
batch-order-list = Orden de la lista
batch-order-name = Nombre actual
batch-per-folder = Reiniciar en cada carpeta
batch-descending = Orden descendente
batch-link-files = Mantener juntos los archivos asociados (RAW, JPEG, XMP)
batch-number-duplicates = Añadir un número a los duplicados
batch-windows-names = Nombres compatibles con Windows
batch-ruleset = Recetas
batch-recipe = Receta
batch-new-recipe = Nueva receta
batch-photo = Fotos por fecha
batch-audio = Pistas de un álbum
batch-save = Guardar «{ $name }»
batch-save-as = Guardar como…
batch-save-recipe = Guardar la receta
batch-delete = Eliminar «{ $name }»
batch-recipe-name = Nombre de la receta
batch-recipe-exists = Ya existe una receta llamada «{ $name }». ¿Desea reemplazarla?
batch-import = Importar…
batch-import-title = Importar una receta
batch-import-accept = Importar
batch-export = Exportar…
batch-export-title = Exportar la receta
batch-export-accept = Exportar
batch-unread = No se puede leer la receta: { $error }
batch-unsaved = Receta no exportada: { $error }
batch-add-to-list = Añadir a la lista
batch-add = Añadir
batch-add-files = Añadir archivos…
batch-add-folders = Añadir carpetas…
batch-add-folder-files = Añadir los archivos de una carpeta…
batch-add-folder-content = Añadir una carpeta y todo su contenido…
batch-add-content = { $count ->
    [one] Añadir su contenido
   *[other] Añadir sus contenidos
    }
batch-clear = Vaciar la lista
batch-was-reset = Reglas, opciones y correcciones restablecidas. La lista no ha cambiado.
batch-clear-manual = { $count ->
    [one] Vaciar la lista borra { $number } nombre escrito a mano.
   *[other] Vaciar la lista borra { $number } nombres escritos a mano.
    }
batch-empty = Suelte aquí archivos o carpetas, o use «Añadir a la lista».
batch-pending = { $count ->
    [one] { $number } elemento nuevo seleccionado. ¿Añadirlo a la lista?
   *[other] { $number } elementos nuevos seleccionados. ¿Añadirlos a la lista?
    }
batch-keep-list = Conservar la lista
batch-refused = La selección no se ha añadido: contiene elementos que no se pueden renombrar aquí.
batch-known = { $count ->
    [one] { $number } elemento ya estaba en la lista.
   *[other] { $number } elementos ya estaban en la lista.
    }
batch-not-added = { $count ->
    [one] { $number } elemento no se ha podido leer.
   *[other] { $number } elementos no se han podido leer.
    }
batch-hidden-skipped = { $count ->
    [one] { $number } elemento oculto no se añadió, ya que el panel lo oculta.
   *[other] { $number } elementos ocultos no se añadieron, ya que el panel los oculta.
    }
batch-before = Nombre actual
batch-after = Nombre nuevo
batch-excluded-row = Sin renombrar
batch-manual = Manual
batch-manual-help = Nombre escrito a mano: las reglas ya no lo cambian.
batch-adapted = Adaptado
batch-adapted-help = Se han reemplazado caracteres no permitidos en un nombre de archivo.
batch-fallback-help = { $field }: falta, se usa { $other }.
batch-correct = Corregir el nombre
batch-recompute = Volver al nombre de las reglas
batch-steps = Ver los pasos
batch-steps-title = Pasos del nombre
batch-step-otherwise = si no
batch-step-not-met = condición no cumplida
batch-step-skipped = falta el valor, regla omitida
batch-check = Marcar
batch-uncheck = Desmarcar
batch-remove = Quitar de la lista
batch-copy-names = Copiar los nombres (actual, nuevo)
batch-paste-names = Pegar nombres
batch-import-names = Importar nombres…
batch-import-names-title = Importar una lista de nombres
batch-names-ignored = { $count ->
    [one] { $number } línea de la lista no corresponde a ningún archivo: se ha ignorado.
   *[other] { $number } líneas de la lista no corresponden a ningún archivo: se han ignorado.
    }
batch-names-short = { $count ->
    [one] { $number } archivo no ha recibido ningún nombre de la lista.
   *[other] { $number } archivos no han recibido ningún nombre de la lista.
    }
batch-filter-all = Todos
batch-filter-changed = Modificados
batch-filter-unchanged = Sin cambios
batch-filter-problems = Por corregir
batch-filter-excluded = Desmarcados
batch-filter-fallback = Valor alternativo
batch-filter-adapted = Adaptados
batch-filter-manual = Escritos a mano
batch-unreadable = Elemento ilegible.
batch-folder-unreadable = Carpeta ilegible.
batch-missing-field = { $field }: falta
batch-unsupported = { $field }: no se lee en este tipo de archivo
batch-read-failed = { $field }: no se puede leer
batch-invalid-name = Nombre no permitido
batch-too-long = Nombre demasiado largo
batch-overflow = Contador demasiado grande
batch-underflow = Contador por debajo de cero
batch-keep-extension = Mantener la extensión «{ $suffix }»: archivo asociado
batch-duplicate = Mismo nombre que «{ $name }»
batch-occupied = Este nombre ya existe en la carpeta
batch-case-only = Solo cambian las mayúsculas, y este volumen no las distingue
batch-case-only-detail = Este volumen, como FAT o exFAT, no distingue mayúsculas de minúsculas: el nombre antiguo y el nuevo son allí el mismo nombre, y Linux no cambiaría nada. Pase antes por otro nombre, por ejemplo con un segundo lote.
batch-unprotected = Este volumen no puede renombrar sin riesgo de sobrescribir un archivo
batch-unprotected-detail = En este volumen (NFS, sshfs, NTFS mediante ntfs-3g…), Linux no puede garantizar que un archivo aparecido entretanto con el nuevo nombre no se sobrescriba. El renombrado por lotes no asume ese riesgo: renombre estos elementos uno por uno.
batch-cycle = No se pueden intercambiar nombres en un solo lote
batch-vanished = Elemento no encontrado
batch-reading = Leyendo archivos: { $done } de { $total }
batch-publishing = Renombrando: { $done } de { $total }
batch-problems = { $count ->
    [one] { $number } nombre por corregir
   *[other] { $number } nombres por corregir
    }
batch-rule-to-fix = Hay que corregir una regla
batch-ready = { $count ->
    [one] Cambia { $number } nombre de { $total }
   *[other] Cambian { $number } nombres de { $total }
    }
batch-apply = { $count ->
    [one] Renombrar { $number } elemento
   *[other] Renombrar { $number } elementos
    }
batch-stop = Detener
batch-extensions = { $count ->
    [one] Cambiará la extensión de { $number } archivo. El formato del archivo sigue igual.
   *[other] Cambiará la extensión de { $number } archivos. El formato de los archivos sigue igual.
    }
batch-confirm = Renombrar de todos modos
batch-failed = Un error ha interrumpido el cambio de nombre.
batch-stopped = Cambio de nombre detenido.
batch-restored = { $count ->
    [0] Ningún nombre ha cambiado.
    [one] { $number } nombre ha vuelto a ser el de antes.
   *[other] { $number } nombres han vuelto a ser los de antes.
    }
batch-left = { $count ->
    [one] { $number } elemento conserva su nombre nuevo:
   *[other] { $number } elementos conservan su nombre nuevo:
    }
batch-stale = el elemento ha cambiado desde la vista previa
batch-done = { $count ->
    [one] { $number } elemento renombrado
   *[other] { $number } elementos renombrados
    }
batch-undo = Deshacer el cambio de nombre

tabs-new-tab = Nueva pestaña

date-this-month = Este mes



date-group-count = { $count ->
    [one] { $number } elemento
   *[other] { $number } elementos
    }

menu-sort-by = Ordenar por
menu-filter-by = Filtrar por

menu-sort-ascending = Ascendente

menu-sort-descending = Descendente

menu-sort-extension = Extensión

drive-eject = Expulsar
drive-mount = Montar
drive-unmount = Desmontar
drive-format = Formatear…

map-network-drive = Conectar a unidad de red

disconnect-network-drive = Desconectar unidad de red

disconnect-this-network-drive = Desconectar esta unidad de red

network-force-prompt = Hay archivos abiertos u operaciones en curso en { $drive }. Forzar la desconexión puede interrumpir una copia o perder cambios sin guardar. ¿Quieres continuar?

network-force-action = Forzar desconexión

network-category = Categoría

tooltip-network-category = Categoría: { $value }

tooltip-network-workgroup = Grupo de trabajo: { $value }

tooltip-network-location = Ubicación de red: { $value }

network-workgroup = Grupo de trabajo

network-location = Ubicación de red

network-computer = Equipo

network-other-devices = Otros dispositivos
network-service = Recurso compartido { $protocol }

network-drive-failed = No se pudo cambiar la conexión de red. { $detail }

open-item-failed = No se pudo abrir este elemento. { $detail }

network-map-description = ¿Qué carpeta de red le gustaría conectar?

network-map-hint = Indique la letra de unidad y la carpeta que desea conectar.

network-disconnect-description = Seleccione las unidades de red que desea desconectar y haga clic en Desconectar.

network-letter = Unidad

network-folder = Carpeta

network-username = Usuario

network-password = Contraseña

network-reconnect = Volver a conectar al iniciar sesión

network-finish = Finalizar

network-disconnect = Desconectar

network-no-drives = No se encontraron unidades de red.

network-no-letter = No hay ninguna letra de unidad disponible.

network-invalid-path = Introduce una ruta de red válida, por ejemplo \\servidor\recurso.

network-connected = ¡Unidad de red conectada con éxito!

network-disconnected = Unidades de red desconectadas correctamente.

network-working = Procesando…

network-loading = Cargando unidades…
remote-login-title = Se necesita autenticación
remote-system-login-title = Especificar credenciales de red
remote-system-login-message = Escriba sus credenciales para conectarse a: { $detail }
remote-credential-conflict = Windows ya está conectado a { $detail } con otro nombre de usuario. Desconecte sus unidades de red o cierre la sesión de Windows e inténtelo de nuevo.
remote-password-not-saved = La conexión está establecida, pero no se ha podido guardar la contraseña. { $detail }
remote-question-title = Confirmación necesaria
forget-recent-server = Quitar de los servidores recientes
remote-domain = Dominio
remote-anonymous = Conectar de forma anónima
remote-remember-never = Olvidar la contraseña inmediatamente
remote-remember-session = Recordar la contraseña hasta que cierre la sesión
remote-remember-always = Recordar siempre
remote-retry = Credenciales rechazadas. Inténtelo de nuevo.
remote-connect = Conectar
remote-connect-failed = No se puede conectar con esta ubicación.
remote-connect-failed-toast = No se puede conectar: { $detail }
archive-password-title = Archivo protegido
archive-password-prompt = «{ $name }» está protegido con contraseña.
archive-password-wrong = Contraseña incorrecta. Inténtelo de nuevo.
archive-password-unlock = Desbloquear
archive-password-required = Este archivo está protegido con contraseña.
archive-password-rejected = La contraseña de este archivo es incorrecta.
archive-protection-none = Sin contraseña
archive-protection-password = Protegido con contraseña
archive-password-confirm = Confirmar
archive-password-empty = Introduzca una contraseña.
archive-password-mismatch = Las contraseñas no coinciden.
archive-password-too-long = La contraseña es demasiado larga.
open-with = Abrir con
open-with-other = Otra aplicación…
open-with-prompt = Elija una aplicación para abrir «{ $name }».
open-with-prompt-many = Elija una aplicación para abrir { $count } archivos.
open-with-always = Usar siempre para este tipo de archivo
open-with-recommended = Aplicaciones recomendadas
open-with-related = Aplicaciones relacionadas
open-with-other-applications = Otras aplicaciones
open-with-none = Ninguna aplicación puede abrir estos archivos.
open-with-loading = Cargando aplicaciones…
open-with-search = Buscar aplicaciones…
open-with-default = Predeterminada

drive-eject-failed = No se pudo expulsar la unidad. Puede que otra aplicación la esté usando. { $detail }
drive-unmount-failed = No se pudo desmontar el volumen. Puede que otra aplicación lo esté usando. { $detail }
drive-format-failed = No se pudo abrir Discos para formatear el volumen. { $detail }
drive-format-disk-management-failed = No se pudo abrir Administración de discos. { $detail }
format-title = Formatear { $drive }
format-reading = Leyendo la unidad…
format-read-failed = No se pudo leer la unidad.
format-volume-description = { $scheme ->
        [none] Volumen de { $size }
       *[other] Partición { $scheme } de { $size }
    } · { $system }
format-write-protected = El soporte está protegido contra escritura: no se puede formatear.
format-layout-free = No asignado
format-layout-partition = Partición
format-usage = Uso
format-usage-universal = Universal
format-usage-universal-hint = Windows, macOS, Linux y la mayoría de los dispositivos recientes, archivos de cualquier tamaño.
format-usage-devices = Dispositivos
format-usage-devices-hint = Autorradios, televisores, consolas, impresoras 3D, BIOS: se lee en todas partes, archivos de 4 GB como máximo.
format-usage-windows = Windows
format-usage-windows-hint = Solo Windows, con permisos y registro en diario; macOS lo lee sin escribir.
format-usage-custom = Personalizado
format-exfat-hint = Archivos de cualquier tamaño, lo leen Windows, macOS, Linux y la mayoría de los dispositivos recientes.
format-fat32-hint = Se lee en todas partes, archivos de 4 GB como máximo.
format-ntfs-hint = Permisos y registro en diario para Windows; macOS lo lee sin escribir.
format-fat32-large = escrito por Oxyde
format-file-system = Sistema de archivos
format-cluster = Tamaño de unidad de asignación
format-cluster-default = Predeterminado ({ $size })
format-label = Etiqueta del volumen
format-label-too-long = { $system } limita la etiqueta a { $limit } caracteres.
format-label-character = { $system } no acepta «{ $character }» en una etiqueta.
format-quick = Formato rápido
format-full-hint = Sin formato rápido, se escribe cada sector: puede tardar mucho.
format-verify = Comprobar la capacidad real
format-verify-hint = Escribe y vuelve a leer bloques en todo el volumen para detectar una memoria falsificada que anuncia más de lo que contiene. Tarda hasta un minuto en una memoria lenta.
format-warning = Se borrarán todos los datos de { $drive }.
format-partitions = Particiones
format-partitions-keep = Conservar las del disco
format-partitions-keep-note = este volumen
format-partitions-mbr = Una sola, MBR
format-partitions-gpt = Una sola, GPT
format-partitions-mbr-hint = Lo leen todos los dispositivos, hasta 2 TB.
format-partitions-gpt-hint = Más de 2 TB; algunos dispositivos antiguos no lo leen.
format-partitions-reset-note = todo el disco
format-disk-warning = Se borrarán todos los datos del disco { $disk }.
format-action = Formatear
format-force-action = Formatear de todos modos
format-in-use = El volumen está abierto en: { $applications }. Cierre estos programas o formatee de todos modos: lo que no hayan guardado en el volumen se perderá.
format-in-use-unknown = Un programa que Oxyde no puede identificar está usando el volumen. Ciérrelo o formatee de todos modos: lo que no haya guardado en el volumen se perderá.
operation-format = Formateo
toast-format-completed = Volumen formateado
format-failed-title = Formateo interrumpido
format-failed-heading = No se pudo formatear el volumen.
format-failed-hint = Puede que el volumen haya quedado sin sistema de archivos: vuelva a formatearlo.
format-failure-busy = Hay programas usando el volumen. Cierre sus archivos y vuelva a intentarlo.
format-failure-write-protected = El soporte está protegido contra escritura.
format-failure-no-media = El soporte ya no responde o se ha retirado.
format-failure-access-denied = Windows denegó el acceso al volumen.
format-failure-replaced = La unidad ya no es la que mostraba la ventana. Vuelva a abrir Formatear.
format-failure-size = El tamaño del volumen no conviene a este sistema de archivos o tamaño de unidad de asignación.
format-failure-label = Esta etiqueta no conviene al sistema de archivos elegido.
format-failure-capacity = El soporte solo conserva { $usable } de los { $total } que anuncia: probablemente sea una memoria falsificada. Lo que se escribiera más allá se perdería.
drive-holders = Abierto en: { $applications }.
drive-mount-failed = No se pudo montar el volumen. { $detail }
drive-mount-hibernated = Windows no se apagó por completo (hibernación o inicio rápido), así que este volumen sigue bloqueado. Apague Windows por completo y vuelva a intentarlo.
drive-shares-nothing = Este dispositivo no comparte ningún archivo. Desbloquéelo y permita la transferencia de archivos en su pantalla: en los ajustes USB en Android, con «Confiar» o «Permitir» en un iPhone. Si nada cambia, vuelva a conectarlo.
drive-held = Este dispositivo ya está abierto en { $detail } y solo admite un programa a la vez. Cierre ese programa y vuelva a intentarlo.
volume-password-title = Volumen cifrado
volume-password-prompt = «{ $name }» está cifrado. Introduzca su contraseña para abrirlo.
volume-password-hidden = Abrir el volumen oculto de VeraCrypt
volume-password-label = Contraseña de «{ $name }»
volume-password-not-saved = El volumen está abierto, pero no se pudo guardar su contraseña. { $detail }
volume-password-no-session = El volumen está abierto, pero su depósito de claves no puede recordar una contraseña solo durante la sesión. Para guardarla, elija «Recordar siempre».
volume-locked = Bloqueado
drive-no-file-system = La contraseña es correcta, pero este volumen no contiene ningún sistema de archivos que se pueda abrir directamente.
drive-unlock-window-failed = No se pudo abrir la ventana de desbloqueo de Windows. { $detail }


compression-fast = Rápida

compression-normal = Equilibrada

compression-best = Máxima

compress = Comprimir

compression = Compresión

compression-format = Formato

disk-image-mount = Montar

disk-image-unmount = Desmontar

disk-image-mount-failed = No se pudo montar la imagen. { $detail }

disk-image-unmount-failed = No se pudo desmontar la imagen. { $detail }

disk-image-open-failed = No se pudo abrir la imagen. { $detail }

disk-image-busy = Una operación de archivos sigue usando esta imagen.

disk-image-no-volume = No se ha asignado ningún volumen accesible a esta imagen.
volume-change-in-progress = Ya se está montando o expulsando una unidad o imagen.

advanced-search-for = Nombre

advanced-search-for-placeholder = *.pdf o informe

advanced-search-in = Carpeta

advanced-choose-folder = Elegir una carpeta…

advanced-choose-folder-title = Elegir la carpeta donde buscar

advanced-choose-folder-accept = Elegir

advanced-search-subfolders = Subcarpetas

advanced-search-in-archives = Archivos comprimidos

advanced-find-text = Contenido

advanced-find-text-placeholder = Texto en archivos no binarios

advanced-case-sensitive = Distinguir mayúsculas

advanced-ignore-accents = Ignorar acentos

advanced-reset = Restablecer

advanced-search = Buscar

advanced-section-location = Ubicación

advanced-section-filters = Filtros

pattern-any-sequence = Cualquier secuencia

pattern-one-char = Un carácter cualquiera

pattern-literal-dot = Un punto literal

pattern-digit = Un dígito

pattern-one-or-more = Una o más veces

pattern-optional = Opcional

pattern-either-or = Uno u otro

pattern-one-of = Uno de estos

pattern-none-of = Ninguno de estos

pattern-count = Exactamente n veces

advanced-size = Tamaño

advanced-date = Modificado

advanced-min = Mín

advanced-max = Máx

advanced-invalid = Compruebe los patrones, tamaños y fechas (AAAA-MM-DD).

advanced-date-placeholder = AAAA-MM-DD

advanced-weekdays = Lun Mar Mié Jue Vie Sáb Dom
advanced-months = enero febrero marzo abril mayo junio julio agosto septiembre octubre noviembre diciembre

duplicate-locations = Ubicaciones de búsqueda

duplicate-settings = Opciones de búsqueda

duplicate-name = Nombre

duplicate-size = Tamaño

duplicate-content = Contenido (lento)

duplicate-folders = Carpetas

duplicate-drives = Unidades

duplicate-open-tab = Pestaña abierta

duplicate-add-folder = Añadir una carpeta…

duplicate-add-folder-title = Añadir una carpeta a la búsqueda

duplicate-add-folder-accept = Añadir

duplicate-remove-folder = Quitar de la lista

duplicate-warning = Seleccionar varias unidades puede ralentizar considerablemente la búsqueda.

duplicate-empty = No se encontraron duplicados.

duplicate-scanning = Analizando archivos: { $current }

duplicate-hashing = Comparando contenido: { $current } / { $total }

duplicate-groups = { $groups ->
    [one] { $group_count } grupo de duplicados
   *[other] { $group_count } grupos de duplicados
    }

duplicate-files = { $file_count ->
    [one] { $file_number } archivo
   *[other] { $file_number } archivos
    }

duplicate-unreadable = { $count ->
    [one] No se pudo leer { $number } archivo y no se ha comparado.
   *[other] No se pudieron leer { $number } archivos y no se han comparado.
    }

duplicate-online-only = { $count ->
    [one] No se ha comparado { $number } archivo disponible solo en línea.
   *[other] No se han comparado { $number } archivos disponibles solo en línea.
    }

duplicate-size-range = { $min } – { $max }

duplicate-disk = Disco n.º { $disk }

duplicate-tab-title = Duplicados

duplicate-searched-in = Duplicados en { $folders }

duplicate-skip-managed = Omitir las carpetas del sistema y de las aplicaciones
duplicate-skip-hard-links = Omitir los enlaces físicos

results-edit = Modificar…

results-stop = Detener
results-show-all = Mostrar todo
results-show-all-description = Busca de nuevo, sin límite. Cada millón de resultados ocupa al menos 500 MB de memoria.

results-stopped = Búsqueda detenida.

results-folders = Carpetas

results-filter = Filtrar los resultados…

duplicate-column-copies = Copias

duplicate-common-folder = Ubicación común

results-searched-folder = (carpeta examinada)

duplicate-several-locations = (varias ubicaciones)

duplicate-single-file = un solo archivo

duplicate-single-file-hint = Varios nombres de un mismo archivo en el disco (enlaces físicos): eliminar uno no libera espacio.

duplicate-copies-of = { $count ->
    [one] { $number } copia de { $size }
   *[other] { $number } copias de { $size }
    }

duplicate-names-of = { $count ->
    [one] { $number } nombre para un solo archivo de { $size }
   *[other] { $number } nombres para un solo archivo de { $size }
    }

results-ignored = Ignorada: { $folder }

results-ignored-hint = Los resultados de esta carpeta están ocultos. Haga clic para volver a mostrarlos.

results-no-folders = Todos los resultados están directamente en la carpeta examinada.

duplicate-ignored-hint = Las copias de esta carpeta no cuentan: un grupo solo permanece si tiene una en otra parte. Haga clic para volver a contarlas.

duplicate-no-folders = Todas las copias están directamente en la carpeta examinada.

duplicate-groups-shown = { $groups ->
    [one] { $shown } de { $group_count } grupo de duplicados
   *[other] { $shown } de { $group_count } grupos de duplicados
    }

duplicate-group-files = Archivos del grupo «{ $name }»

duplicate-lost-file = «{ $name }» ya no está en { $folder }

duplicate-changed-file = «{ $name }» se ha modificado en { $folder }

duplicate-lost-files = { $count ->
    [one] { $number } archivo de este grupo ha desaparecido o se ha modificado
   *[other] { $number } archivos de este grupo han desaparecido o se han modificado
    }

duplicate-group-over = Este grupo ya no tiene duplicados.

duplicate-identical = Contenido idéntico

duplicate-different = Contenido diferente

duplicate-compare = Comparar el contenido

duplicate-comparing = Comparando…

duplicate-compare-stop = Detener la comparación

duplicate-compare-failed = No se pudo comparar el contenido. { $detail }

duplicate-last-copy-title = Eliminación rechazada

duplicate-last-copy = { $count ->
    [one] No quedaría ninguna copia de «{ $name }».
   *[other] No quedaría ninguna copia de { $number } archivos.
    }

duplicate-last-copy-hint = { $count ->
    [one] Anule la selección de al menos una copia para continuar.
   *[other] Anule la selección de al menos una copia de cada uno para continuar.
    }

duplicate-last-copy-files = Últimas copias seleccionadas

duplicate-last-copy-more = { $count ->
    [one] y { $number } más
   *[other] y { $number } más
    }

duplicate-last-copy-unknown = Eliminación rechazada: no se pudo comprobar que quedaría una copia
duplicate-deletion-stopped = { $count ->
    [one] La eliminación se detuvo ahí: { $number } archivo ya estaba eliminado
   *[other] La eliminación se detuvo ahí: { $number } archivos ya estaban eliminados
    }

folder-size-empty = Vacío
folder-size-provisional-description =
    Tamaño pendiente de actualizar.
    El recálculo automático espera a que disminuya la actividad.
    Actualice para forzar la actualización.

quick-search-tooltip = Buscar en la carpeta actual

settings-clear-cache-confirm = ¿Eliminar las cachés de iconos y miniaturas? Se volverán a crear cuando sea necesario.

settings-reset-confirm = ¿Restablecer las preferencias predeterminadas? Se conservarán las pestañas abiertas y sus temas personalizados.

settings-cache-clearing = Borrando caché…

settings-cache-cleared = Caché borrada.

settings-cache-error = No se pudo borrar toda la caché. Inténtelo de nuevo.

settings-preferences-reset = Preferencias restablecidas.

settings-turbo-description = Modo Turbo predeterminado para nuevas copias, movimientos, eliminaciones, envíos a la { -trash }, compresiones y extracciones. También se aplica a los cálculos de tamaño de carpetas, incluidos los que están en curso. Las operaciones de archivos en curso mantienen su configuración individual.


navigation-up = Subir

about-repository = Repositorio de GitHub
update-available-toast = Oxyde { $detail } está disponible.
update-failed-toast = No se pudo actualizar: { $detail }
update-check = Buscar actualizaciones
update-checking = Buscando…
update-current = Oxyde está actualizado
update-check-failed = Error en la búsqueda, reintentar
update-install = Instalar la versión { $version }
update-download-portable = Descargar la versión { $version }
update-downloading = Descargando la actualización…
update-toast-install = Descargar e instalar
update-toast-download = Descargar

settings-turbo-hint = Predeterminado para nuevas operaciones
settings-sidebar = Barra lateral
settings-system-section = Sistema

menu-copy-name = Copiar nombre

trash-restore = Restaurar
trash-restore-all = Restaurar todo
trash-delete-permanent = Eliminar permanentemente
trash-delete-all = Vaciar la { -trash }
trash-original-location = Ubicación original
trash-deleted-at = Fecha de eliminación

trash-restore-selection = Restaurar la selección

original-location-filter-placeholder = Filtrar por ubicación original…

trash-properties = Propiedades de la { -trash }
trash-locations = Ubicación de la { -trash }
trash-available-space = Espacio disponible
trash-selected-settings = Configuración de la ubicación seleccionada
trash-custom-size = Tamaño personalizado
trash-max-capacity = Tamaño máximo
trash-dont-move = No mover archivos a la { -trash }
trash-delete-immediately = Eliminar los archivos inmediatamente
trash-forced-by-policy = Una directiva del sistema elimina los archivos inmediatamente en todas las unidades; prevalece sobre este ajuste.
trash-confirm-delete = Mostrar confirmación de eliminación
trash-megabytes = MB
trash-settings-error = No se pudo aplicar la configuración. Compruebe la capacidad.
trash-auto-delete = Eliminación automática
trash-auto-delete-old = Eliminar automáticamente los elementos antiguos
trash-retention-days = Conservar los elementos (días)
trash-gnome-retention-note = Ajuste de GNOME, aplicado sea cual sea la aplicación que eliminó los archivos.
trash-kde-time-limit = Eliminar los elementos con más de (días)
trash-kde-size-limit = Limitar el tamaño (% del disco)
trash-kde-limit-action = Al alcanzar el límite
trash-kde-warn = Avisar
trash-kde-delete-oldest = Eliminar los más antiguos
trash-kde-delete-largest = Eliminar los más grandes
trash-kde-retention-note = Ajustes de KDE, aplicados a los archivos eliminados desde Dolphin y las aplicaciones de KDE.
trash-retention-error = No se pudo aplicar la configuración. Compruebe los valores introducidos.
trash-emptying = Vaciando la { -trash }…
trash-empty-error = No se pudo vaciar la { -trash }:
trash-usage-error = No se pudo leer el contenido de la { -trash }:
trash-settings-read-error = No se pudo leer la configuración de la { -trash }:

trash-settings-ok = OK

trash-item-count = { $count ->
    [one] ({ $formatted } elemento)
   *[other] ({ $formatted } elementos)
    }


drive-tooltip-usage = { $used } / { $total }

properties-system = Propiedades del sistema
properties-created = Creado
properties-accessed = Accedido
properties-link-target = Destino del enlace
properties-used = Espacio utilizado
properties-capacity = Capacidad
properties-contains = Contenido
properties-counts = { $file_count ->
    [one] { $files } archivo
   *[other] { $files } archivos
    }, { $folder_count ->
    [one] { $folders } carpeta
   *[other] { $folders } carpetas
    }
properties-drive = Unidad
properties-device = Dispositivo
properties-disk = Disco
properties-not-mounted = No montado
properties-file-system = Sistema de archivos

properties-copy-name-double-click = Doble clic para copiar el nombre

toast-copied = Copiado al portapapeles
toast-image-copied = Imagen copiada
copy-too-large = La selección es demasiado grande para copiarla (más de 64 MB).
toast-cut = Cortado al portapapeles
toast-names-copied = { $count ->
    [one] { $number } nombre copiado
   *[other] { $number } nombres copiados
    }
toast-paths-copied = { $count ->
    [one] { $number } ruta copiada
   *[other] { $number } rutas copiadas
    }
toast-restored = { $count ->
    [one] { $number } elemento restaurado
   *[other] { $number } elementos restaurados
    }
toast-purged = { $count ->
    [one] { $number } elemento eliminado permanentemente
   *[other] { $number } elementos eliminados permanentemente
    }
toast-mounted = Imagen de disco montada
toast-unmounted = Imagen de disco desmontada

toast-undo = Operación deshecha
toast-redo = Operación rehecha

toast-failed = La operación falló: { $detail }

toast-copy-completed = Copia completada
toast-move-completed = Movimiento completado
toast-trash-completed = Enviado a la { -trash }
toast-delete-completed = Eliminación permanente completada
toast-compress-completed = Archivo comprimido creado
toast-extract-completed = Extracción completada

conflict-source = Archivo nuevo
conflict-target = Archivo existente
conflict-newer = Más reciente
conflict-older = Más antiguo
conflict-larger = Más grande
conflict-items = { $count ->
    [one] ({ $formatted } elemento)
   *[other] ({ $formatted } elementos)
    }
conflict-skip = Omitir
conflict-keep-both = Conservar ambos
conflict-replace = Reemplazar
conflict-all = Todos
conflict-identical = Idénticos
conflict-search = Filtrar resultados…
conflict-empty = No hay conflictos coincidentes
conflict-prompt = Ya existe un elemento llamado «{ $name }». ¿Qué desea hacer?
conflict-advanced-title = Resolución de conflictos
conflict-advanced = Avanzado
conflict-apply = Aplicar decisiones
conflict-step-title = { $current } / { $total } Conflicto de archivo
conflict-inherited = Heredado de { $parent }: { $action }
label-before-value = { $label }:
conflict-back = Volver
conflict-recent-tab = Recientes
conflict-older-tab = Antiguos
conflict-automatic = Auto
conflict-apply-summary = Aplicar: { $replace_count ->
        [one] { $replace_number } reemplazo
       *[other] { $replace_number } reemplazos
    }{ $keep_count ->
        [0] { "" }
        [one] , { $keep_number } conservado
       *[other] , { $keep_number } conservados
    }, { $skip_count ->
        [one] { $skip_number } omitido
       *[other] { $skip_number } omitidos
    }

viewer-application-failed = No se pudo abrir la aplicación elegida para la barra espaciadora. { $detail }
properties-general = General
properties-shortcut = Acceso directo
shortcut-target = Destino
shortcut-arguments = Argumentos
shortcut-working-directory = Iniciar en
shortcut-comment = Comentario
shortcut-run = Ejecutar
shortcut-normal = Ventana normal
shortcut-minimized = Minimizada
shortcut-maximized = Maximizada
shortcut-saving = Guardando…
shortcut-invalid-target = El destino no puede estar vacío y los campos deben ser válidos.

# Archive cache recovery and resource limits
archive-cache-full = No se puede abrir { $detail }. Oxyde no puede liberar suficiente espacio: hay copias en uso, modificadas o recién abiertas. Cierre los documentos que no utilice y vuelva a intentarlo, o extraiga este archivo a una carpeta de su elección.
archive-cache-busy = No se puede abrir { $detail }. Todavía se está preparando la apertura de otro archivo comprimido. Inténtelo de nuevo en un momento, o extraiga este archivo a una carpeta de su elección.
archive-cache-unavailable = No se puede abrir { $detail }. Oxyde no pudo preparar la copia temporal. Puede extraer este archivo a una carpeta de su elección.
archive-cache-extract = Extraer y abrir…
archive-cache-exported = Archivo extraído: { $detail }
archive-limit-bytes = Procesamiento detenido: el tamaño total descomprimido supera el límite de { $limit } para esta acción. No se toma en cuenta el tamaño comprimido del archivo.
archive-processing-failed = No se pudo procesar el archivo. Puede estar dañado o necesitar demasiados recursos.
quit-operations-title = ¿Salir de Oxyde?
quit-operations-prompt = { $count ->
    [one] Hay una operación en curso o en pausa. Salir la cancela: los elementos que aún no ha procesado quedan como están.
   *[other] Hay { $number } operaciones en curso o en pausa. Salir las cancela: los elementos que aún no han procesado quedan como están.
}
quit-operations-stay = No salir
quit-operations-confirm = Cancelar y salir
quit-operations-cancelling = Cancelando las operaciones…
update-waits-for-operations = Termine o cancele las operaciones en curso antes de instalar la actualización.
update-waits-for-chooser = Cierre los diálogos Abrir y Guardar antes de instalar la actualización.
open-many-title = ¿Abrir estos elementos?
open-many-prompt = ¿Abrir { $number } elementos a la vez? Cada uno inicia su aplicación.
open-many-confirm = Abrir
interrupted-output-removed = { $count ->
    [one] Se eliminó el archivo parcial de una operación interrumpida en { $detail }
   *[other] Se eliminaron { $number } archivos parciales de operaciones interrumpidas en { $detail }
}
interrupted-output-closed = { $count ->
    [one] Ha quedado un archivo parcial, que debe eliminarse como administrador: { $detail }
   *[other] Han quedado { $number } archivos parciales, que deben eliminarse como administrador: { $detail }
}
archive-recovery-notice = Archivos conservados
archive-recovery-completed = La acción ha terminado, pero se han conservado algunos archivos o carpetas. Compruebe estas ubicaciones antes de eliminarlos: { $locations }
archive-recovery-stopped = La acción no se ha completado. Se han conservado algunos archivos o carpetas, incluidos resultados ya publicados. Compruebe estas ubicaciones antes de volver a intentarlo: { $locations }
archive-recovery-more = Hay otras { $count } ubicaciones en el registro de la aplicación.
archive-limit-source-bytes = Creación del archivo comprimido detenida: el tamaño total de los archivos de origen supera el límite de { $limit } para esta acción.
archive-limit-encoded-bytes = Creación del archivo comprimido detenida: el tamaño de salida supera el límite de { $limit } para esta acción.
archive-limit-entries = Procesamiento detenido: el archivo comprimido contiene más de { $limit } archivos y carpetas.
archive-limit-depth = Procesamiento detenido: una ruta del archivo comprimido supera { $limit } niveles, incluido el nombre del archivo.
archive-limit-time = Procesamiento detenido: se alcanzó el tiempo máximo de procesamiento activo de { $limit } minutos. Las pausas no cuentan.
archive-limit-decoded = Procesamiento detenido: los datos descomprimidos, incluidas las cabeceras, superan { $limit }.
archive-limit-open-files = Procesamiento detenido: habría que mantener abiertos demasiados archivos y carpetas a la vez para los archivos comprimidos (límite: { $limit }). Inténtelo de nuevo cuando terminen las demás operaciones o con menos elementos.
archive-limit-link-targets = Procesamiento detenido: los enlaces del archivo comprimido contienen en total más de { $limit } de rutas de destino.
archive-source-changed = El archivo comprimido cambió durante la operación. Oxyde detuvo la operación y conservó la versión actual del archivo. Repita la operación con esta versión.
archive-read-only = Este archivo comprimido es de solo lectura: no se ha modificado. Quite la opción de solo lectura en sus propiedades e inténtelo de nuevo.

quick-search-archives-skipped =
    { $count ->
        [one] Resultados incompletos: { $number } archivo comprimido omitido
       *[other] Resultados incompletos: { $number } archivos comprimidos omitidos
    }
quick-search-archive-skipped-detail = Primer archivo comprimido omitido: { $path }. { $reason }
quick-search-archive-unreadable = Este archivo comprimido no es válido, no es compatible o no se puede leer.
quick-search-archive-content-not-searched = No se busca en el contenido de los archivos comprimidos. Las entradas de este archivo se excluyen mientras haya un filtro de contenido activo.
quick-search-archive-dates-unavailable = Las fechas de las entradas no están disponibles para este formato de archivo comprimido. Sus entradas se excluyen mientras haya un filtro de fecha activo.

undo-new-folder-changed = La carpeta ya no corresponde a la que se creó: { $detail }. Se detuvo Deshacer para conservar sus archivos.
undo-new-folder-unverified = El historial no permite verificar esta carpeta: { $detail }. Se conservan la carpeta y su contenido.
undo-new-folder-not-empty = La carpeta ahora contiene archivos o subcarpetas: { $detail }. Deshacer no elimina su contenido.
undo-new-folder-missing = No se encuentra la carpeta creada: { $detail }. Se detuvo Deshacer sin eliminar otros elementos.
redo-new-folder-conflict = Ya existe un elemento en esta ubicación: { $detail }. Rehacer no lo reemplaza.
redo-new-folder-parent-missing = No se encuentra la carpeta superior: { $detail }. Rehacer no vuelve a crear las carpetas superiores.
redo-new-folder-unverified = El historial no permite rehacer la creación de esta carpeta: { $detail }. No se ha creado ningún elemento.

redo-move-changed = El archivo o la carpeta ha cambiado desde la operación: { $detail }. Se ha detenido Rehacer el movimiento para conservar sus archivos.
redo-move-conflict = Un elemento ocupa el destino: { $detail }. Rehacer el movimiento no lo reemplaza.
redo-move-unverified = Este historial no permite rehacer el movimiento de forma segura: { $detail }. Inicie el movimiento de nuevo desde los archivos actuales.
redo-move-incomplete = El movimiento se detuvo y algunos elementos no pudieron volver a su ubicación original. Se han conservado archivos o carpetas para su recuperación.

undo-recovery-incomplete = Se ha detenido la acción de deshacer y algunos elementos no pudieron volver a su ubicación original. Se han conservado archivos o carpetas para su recuperación.
undo-incomplete-title = Deshacer incompleto
redo-incomplete-title = Rehacer incompleto
restore-incomplete-title = Restauración incompleta
items-to-check-list = Elementos afectados
undo-staged-output-retained = Operación deshecha, pero algunas copias no se pudieron eliminar. Puede que otro programa las esté usando.
undo-staged-output-hint = Elimínelas usted mismo.
undo-left-in-trash = Operación deshecha, pero algunos elementos permanecen en la { -trash }: nada prueba que los que se encuentran allí sean los eliminados.
undo-left-in-trash-hint = Restáurelos usted mismo desde la { -trash }.
undo-links-left = Movimiento deshecho: todos los archivos han vuelto. Solo no se pudieron recrear accesos ocultos que Windows conserva para programas antiguos: { $detail }
restore-rights-left = Restaurado, pero los derechos de acceso que da la carpeta no se pudieron reponer en todas partes: otras cuentas pueden haber perdido el acceso, o algunos programas poder escribir ahí.
restore-rights-left-hint = Compruebe los derechos de estos elementos.
preview-unavailable = No se pudo cargar esta vista previa. Intente abrir el archivo directamente.
preview-image-limit = Esta imagen supera los límites de la vista previa. El archivo sigue siendo accesible.
preview-animation-static = Vista previa estática: la animación supera los límites de la vista previa.

undo-move-changed = No se puede deshacer este movimiento: el archivo o la carpeta fue reemplazado o creado de nuevo. Se ha conservado en su ubicación actual. { $detail }
undo-move-unverified = No se puede deshacer este movimiento de forma segura: no se pudo verificar la identidad del archivo o la carpeta. Se ha conservado. { $detail }

undo-rename-changed = No se puede deshacer este cambio de nombre: el archivo o la carpeta fue reemplazado. Se ha conservado en su ubicación actual. { $detail }
undo-rename-unverified = No se puede deshacer este cambio de nombre de forma segura: no se pudo verificar la identidad del archivo o la carpeta. Se ha conservado. { $detail }
redo-rename-changed = No se puede rehacer este cambio de nombre: el archivo o la carpeta fue reemplazado. Se ha conservado en su ubicación actual. { $detail }
redo-rename-unverified = No se puede rehacer este cambio de nombre de forma segura: no se pudo verificar la identidad del archivo o la carpeta. Se ha conservado. { $detail }

transfer-source-changed = El origen se ha sustituido o ya no es un archivo o carpeta normal. Compruébelo e inténtelo de nuevo.
transfer-source-special = { $path } es un elemento especial que Oxyde no puede copiar ni mover, como una tubería, un socket, un dispositivo, un enlace de Linux visto desde Windows o un archivo cuyo controlador falta. Se queda en su sitio.
transfer-member-damaged = El archivo comprimido está dañado: los datos de este elemento no se pueden leer completos.
transfer-links-not-held = El disco de destino no puede contener enlaces: es el caso de FAT32 y exFAT, y de algunos recursos compartidos de red.
transfer-link-right-missing = Windows reserva la creación de enlaces simbólicos a los administradores, salvo si el modo de desarrollador está activado en la Configuración de Windows. Actívelo e inténtelo de nuevo, u omita este enlace.
transfer-source-unverified = No se puede verificar la identidad del origen en esta ubicación. Pruebe desde una carpeta local compatible.
transfer-target-not-replaceable = El elemento existente no se puede reemplazar porque no es un archivo normal (por ejemplo, un enlace). Se ha conservado; cámbiele el nombre o muévalo e inténtelo de nuevo.
transfer-copy-differs = La copia de { $path } no coincide con el original, que nada ha modificado mientras tanto. Oxyde ha eliminado la copia y ha conservado el original. La causa suele ser un disco, una memoria USB, un cable o un módulo de memoria defectuoso: compruébelos antes de volver a intentarlo.
transfer-moved-copy-gone = La copia ya no está en su destino tal como se hizo: se ha renombrado, movido, eliminado o modificado, aunque solo sea su fecha, antes de que terminara el movimiento. El original se ha quedado en su sitio.
transfer-moved-source-changed = El original se ha modificado después de copiarse. Se queda en su sitio con sus cambios, que la copia no tiene.
transfer-portable-gone = El dispositivo ya no responde. Vuelva a conectarlo, desbloquéelo, permita de nuevo la transferencia de archivos e inténtelo otra vez.
transfer-device-conversion = El dispositivo no ha proporcionado { $path }.
device-conversion-advice = Con la opción Automático, un iPhone convierte sus fotos y vídeos mientras los transfiere, lo que falla a menudo. En el iPhone, abra Ajustes > Apps > Fotos, elija Conservar originales al final de la página y vuelva a conectarlo.
transfer-portable-archive = Un archivo comprimido y un dispositivo móvil no intercambian archivos directamente. Use una carpeta del ordenador como paso intermedio.
transfer-portable-link = Un dispositivo móvil no puede contener enlaces: { $path }. No se ha copiado nada.
delete-item-unreachable = { $path } sigue apareciendo en su carpeta pero no se puede abrir, así que no se ha eliminado. Visto desde Windows, así se comporta un enlace de Linux cuyo destino ya no existe: elimínelo desde Linux.
transfer-identity-unavailable = Esta ubicación no identifica sus archivos (algunas unidades de terceros o virtuales, por ejemplo), así que Oxyde no puede comprobar la operación allí y no la ha realizado. Use una carpeta local o un recurso compartido de red normal.
transfer-inside-source = El destino está dentro de uno de los elementos que se transfieren. Elija un destino fuera de ellos.
transfer-overlapping-sources = Algunos elementos seleccionados están dentro de otros elementos seleccionados. Seleccione solo las carpetas que los contienen o solo su contenido.
system-error-not-found = No se encuentra el elemento. Puede que se haya movido, cambiado de nombre o eliminado.
system-error-access-denied = Acceso denegado. Compruebe sus permisos sobre este elemento o su carpeta.
system-error-in-use = Otra aplicación está usando el archivo. Ciérrelo e inténtelo de nuevo.
system-error-disk-full = No hay suficiente espacio libre en el destino.
system-error-already-exists = Ya existe un elemento con este nombre en el destino.
system-error-not-empty = La carpeta no está vacía.
system-error-name-too-long = El nombre o la ruta son demasiado largos para esta ubicación.
system-error-read-only = El destino es de solo lectura.
system-error-network = No se puede acceder a la ubicación de red. Compruebe la conexión e inténtelo de nuevo.
system-error-not-ready = La unidad no está preparada. Compruebe que el disco o el dispositivo esté insertado y conectado.
system-error-too-large = El archivo es demasiado grande para el disco de destino: en FAT32, un archivo no puede superar los 4 GB.
system-error-unreadable = El disco o el dispositivo no puede leer o escribir estos datos. Puede que esté dañado o mal conectado.
system-error-name-refused = El destino no acepta este nombre.
system-error-item = Elemento: { $path }

trash-restore-ambiguous = Varios elementos de la { -trash } proceden de la misma ubicación. Abra la { -trash } y seleccione el elemento concreto que desea restaurar. Los elementos ya restaurados se conservan.
invalid-encoding-name = { $name } (codificación no válida)
unrepresentable-path = El nombre de «{ $path }» no es un texto UTF-8 válido. Cámbiele el nombre antes de copiarlo, moverlo, eliminarlo o comprimirlo; no se ha modificado nada.
member-name = Un archivo comprimido no puede guardar el nombre de «{ $path }» tal cual. Cámbiele el nombre primero.
properties-permissions = Permisos
properties-contents = Contenido
permissions-owner = Propietario
permissions-group = Grupo
permissions-others = Otros
permissions-access = Acceso
permissions-executable = Permitir ejecutar el archivo como un programa
permissions-none = Ninguno
permissions-read-only = Solo lectura
permissions-read-write = Lectura y escritura
permissions-list-files = Solo listar archivos
permissions-access-files = Acceder a los archivos
permissions-create-delete = Crear y eliminar archivos
permissions-not-owner = No es el propietario, por lo que no puede cambiar estos permisos.
permissions-changed = El elemento ha cambiado desde que se abrió esta ventana; no se ha modificado nada. Ahora se muestran sus permisos actuales: haga clic en OK para aplicar sus opciones.
permissions-not-kept = Este sistema de archivos no conserva los permisos Unix (NTFS o FAT, por ejemplo): se han quedado como estaban.
permissions-unchanged = Sin cambios
permissions-enclosed = Cambiar los permisos de los elementos contenidos
permissions-enclosed-hint = Se aplica a todos los archivos y carpetas contenidos, a cualquier profundidad, al pulsar Aceptar. Los enlaces simbólicos y los elementos de otros discos no se modifican.
permissions-files = Archivos
permissions-folders = Carpetas
permissions-incomplete = No se han podido modificar { $count } elementos contenidos; los demás y la carpeta sí. Primer fallo: { $detail }
permissions-multiple = Varios
permissions-mixed = Mixto
permissions-selection-incomplete = No se han podido modificar { $count } elementos; los demás sí. Primer fallo: { $detail }
properties-section-details = Detalles
properties-section-dates = Fechas
properties-section-space = Espacio
permissions-section-accounts = Propiedad
permissions-short-read = Lectura
permissions-short-read-write = Lectura-escritura
permissions-short-list = Listar
permissions-short-access = Acceder
permissions-short-modify = Modificar
trash-restore-changed = El elemento de la { -trash } cambió después de seleccionarlo. Se detuvo la restauración. Actualice la { -trash } y vuelva a seleccionar el elemento. Los elementos ya restaurados se conservan.
trash-restore-conflict = Ya existe un archivo o carpeta en la ubicación de restauración. Se conserva y el elemento afectado sigue en la { -trash }. Cambie el nombre o mueva el destino e inténtelo de nuevo.
trash-restore-unavailable = No se pudo restaurar este elemento. Compruebe que sigue en la { -trash } y que su carpeta original existe y es accesible. Inténtelo de nuevo. Los elementos ya restaurados se conservan.

history-delete-changed = El elemento ya no coincide con el registrado al eliminarlo o no está disponible. Se detuvo Deshacer o Rehacer para conservar los archivos actuales. Los elementos ya procesados se conservan.
history-delete-unverified = Oxyde no tiene la información necesaria para deshacer o rehacer esta eliminación de forma segura. Se detuvo la acción. Puede comprobar la { -trash } y restaurar manualmente el elemento deseado.

preview-timed-out = Esta vista previa ha superado el límite de 15 segundos. El archivo sigue siendo accesible.
copy-name-suffix = Copia
shell-delete-completed-error = Windows terminó de eliminar este elemento y después notificó un error. La operación completada se conserva en el historial. Compruebe la carpeta y la { -trash } antes de intentarlo de nuevo.
shell-delete-unconfirmed = Windows no confirmó la eliminación de este elemento. La eliminación puede haber sido parcial. Compruebe la carpeta y la { -trash } antes de intentarlo de nuevo.
shell-delete-in-use = Otro programa está usando un archivo. Ciérrelo e inténtelo de nuevo.
shell-delete-access-denied = Acceso denegado. No tiene permiso para eliminar este elemento.
shell-delete-not-recyclable = Windows no puede mover este elemento a la { -trash }, así que se ha conservado. Use la eliminación definitiva para eliminarlo.
shell-delete-destroyed = Windows ha eliminado este elemento definitivamente en lugar de moverlo a la { -trash }. No se puede restaurar.
shell-delete-not-in-bin = Este elemento ha salido de su carpeta, pero no está en su { -trash }: se eliminó definitivamente o está en la de otra cuenta. Deshacer no puede recuperarlo.
delete-batch-failed = No se pudieron eliminar { $failed } de { $total } elementos.
delete-items-left = { $count ->
    [one] No se ha podido eliminar { $number } elemento.
   *[other] No se han podido eliminar { $number } elementos.
    }
trash-selection-unavailable = { $count ->
    [one] Un elemento seleccionado ya no está en la { -trash }: otro programa lo restauró o lo eliminó.
   *[other] { $count } elementos seleccionados ya no están en la { -trash }: otro programa los restauró o los eliminó.
}
delete-single-failed = No se pudo eliminar el elemento.
delete-batch-processed = El resto se ha eliminado.
delete-left-list = Elementos conservados
delete-failure-cause = Causa
delete-retry-hint = Cierre los programas que usan estos archivos y haga clic en Reintentar.
delete-failed-title = Eliminación incompleta
files-not-given-title = Transferencia incompleta
files-not-given = { $count ->
    [one] El dispositivo no ha proporcionado { $number } de { $total } archivos.
   *[other] El dispositivo no ha proporcionado { $number } de { $total } archivos.
    }
files-not-given-others = Los demás se han transferido.
files-not-given-list = Archivos que faltan
files-not-given-hint = Haga clic en Reintentar para pedir solo los archivos que faltan.
files-not-given-originals-hint = Haga clic en Reintentar para pedir solo los archivos que faltan. Si cambia antes este ajuste, las fotos llegarán en HEIC.
items-skipped = { $count ->
    [one] Se ha omitido { $number } elemento.
   *[other] Se han omitido { $number } elementos.
    }
items-skipped-list = Elementos omitidos
items-skipped-hint = Haga clic en Reintentar para volver a intentarlo solo con estos elementos.
failed-item-title = Operación en espera
failed-item-copy = No se ha podido copiar «{ $name }».
failed-item-move = No se ha podido mover «{ $name }».
failed-item-extraction = No se ha podido extraer «{ $name }».
failed-item-compression = No se ha podido añadir «{ $name }» al archivo comprimido.
failed-item-removal = «{ $name }» se ha copiado, pero no se ha podido eliminar el original.
space-lacking = No hay suficiente espacio libre en «{ $drive }».
space-on-volume = Espacio en el volumen
space-needed = Necesario: { $size }
space-promised = Necesario para otras operaciones: { $size }
space-free = Disponible: { $size }
space-missing = Falta: { $size }
space-hint = Libere espacio y haga clic en Reintentar.
space-anyway = Continuar de todos modos
administrator-title = Carpeta protegida
administrator-rename = Cambiar el nombre de «{ $name }» requiere permisos de administrador.
administrator-new-folder = Crear una carpeta aquí requiere permisos de administrador.
administrator-new-file = Crear un archivo aquí requiere permisos de administrador.
administrator-undo-rename = Devolver a «{ $name }» su nombre anterior requiere permisos de administrador.
administrator-undo-new-folder = Deshacer la creación de «{ $name }» requiere permisos de administrador.
administrator-redo-new-folder = Volver a crear «{ $name }» requiere permisos de administrador.
administrator-undo-copy = Deshacer esta copia requiere permisos de administrador.
administrator-undo-move = Deshacer este movimiento requiere permisos de administrador.
administrator-hint-windows = Si continúa, Windows le pedirá su consentimiento o la contraseña de un administrador.
administrator-hint-linux = Si continúa, es posible que se le pida la contraseña de un administrador.
administrator-continue = Continuar
administrator-unavailable = No se han podido obtener los permisos de administrador.
administrator-refused = Esta ubicación rechaza el cambio, incluso a un administrador.
administrator-lost = La acción se ha interrumpido. Compruebe el contenido de la carpeta antes de volver a intentarlo.
administrator-unnamed = Windows no ha indicado qué nombre tiene ahora este elemento. Puede que esté aquí: { $path }, o con ese nombre seguido de un número.
administrator-transfer-lost = El proceso de administrador ya no responde. Puede quedar una copia incompleta de este elemento en el destino.
administrator-whole = Su consentimiento se aplicará a toda la operación.
administrator-undo-delete = Deshacer esta eliminación requiere permisos de administrador.
administrator-restore = { $count ->
    [one] Restaurar «{ $name }» en su lugar requiere permisos de administrador.
   *[other] Restaurar estos { $number } elementos en su lugar requiere permisos de administrador.
    }
administrator-recycle = { $count ->
    [one] Mover este elemento a la { -trash } requiere permisos de administrador.
   *[other] Mover estos { $number } elementos a la { -trash } requiere permisos de administrador.
    }
administrator-delete = { $count ->
    [one] Eliminar definitivamente este elemento requiere permisos de administrador.
   *[other] Eliminar definitivamente estos { $number } elementos requiere permisos de administrador.
    }
administrator-no-trash = Lo que elimina un administrador no va a su { -trash }.
transfer-failed-title = Operación interrumpida
transfer-failed-heading = La operación no se ha podido completar.
open-with-failed = La aplicación elegida no ha podido abrir los elementos. { $detail }
archive-recovery-completed-heading = La acción ha terminado, pero se han conservado algunos archivos o carpetas.
archive-recovery-stopped-heading = La acción no se ha completado. Se han conservado algunos archivos o carpetas, incluidos resultados ya publicados.
archive-recovery-completed-hint = Compruebe estas ubicaciones antes de eliminarlos.
archive-recovery-stopped-hint = Compruebe estas ubicaciones antes de volver a intentarlo.
archive-recovery-locations = Ubicaciones conservadas

archive-listing-metadata-limit = No se puede mostrar el contenido: la lista de archivos supera { $limit }. Este límite se aplica a los nombres y a la información de los archivos, no a su tamaño descomprimido. Puede intentar extraerlos con los límites habituales.
archive-listing-worker-failed = No se puede leer el contenido de este archivo: el proceso de lectura ha fallado o su respuesta no es válida. El archivo no se ha modificado. Puede volver a intentarlo o extraerlo con los límites habituales.

toast-transfer-skipped = Se omitieron todos los elementos.

properties-calculating-size = Calculando el tamaño…
drag-new-tab = Crear una nueva pestaña
drag-unavailable = No se puede soltar aquí
drag-tab-join-window = Mover a esta ventana
drag-open-with = Abrir con { $name }
properties-loading = Cargando las propiedades…

storage-unavailable = No se pudo acceder a los datos de Oxyde. En modo portátil, la carpeta data debe permitir la escritura.
window-unavailable = Oxyde no pudo abrir su ventana. Reinicie el equipo o actualice el controlador de la tarjeta gráfica y vuelva a intentarlo.

properties-selection-items = { $number } elementos
properties-total-size = Tamaño total
properties-multiple-locations = Varias ubicaciones
properties-unreadable = Ilegibles
operations-affected-items = { $count ->
    [1] Elemento de la operación ({ $number })
   *[other] Elementos de la operación ({ $number })
    }
operations-items-filter = Buscar nombres o rutas…
operations-no-matching-items = No hay elementos coincidentes.
operations-items-loading = Cargando elementos…
operations-item-done = Procesado
operations-item-not-processed = Sin procesar
operations-item-skipped = Omitido
operations-item-partial = Procesado parcialmente
operations-item-failed = Error
operations-item-unknown = Estado desconocido
operations-item-interrupted = Interrumpido

default-archive-format = Formato de archivo predeterminado

settings-cloud-roots = Unidades en la nube
settings-cloud-roots-description = Mostrar las unidades en la nube registradas en la barra lateral.

trash-restore-summary =
    { $restored ->
        [one] { $number } elemento restaurado
       *[other] { $number } elementos restaurados
    }, { $failed ->
        [one] { $failed_number } fallido
       *[other] { $failed_number } fallidos
    }.
trash-restore-single-failed = No se pudo restaurar este elemento.
trash-restore-left-list = Elementos no restaurados
trash-restore-stopped =
    Restauración interrumpida: { $restored ->
        [one] { $number } elemento restaurado
       *[other] { $number } elementos restaurados
    }, { $left ->
        [one] { $left_number } pendiente
       *[other] { $left_number } pendientes
    }.
transfer-destination-changed = Desde sus respuestas han aparecido en el destino elementos con el mismo nombre. No se ha transferido nada. Inicie de nuevo la transferencia para elegir qué hacer con ellos.
delete-mount-not-entered = En { $path } hay otro volumen o una carpeta montada: Oxyde no entra en ella para eliminar. Desmóntela primero.
archive-link-refused = Oxyde no puede incluir el enlace { $path } en un archivo comprimido: este no puede guardar aquello a lo que lleva, por ejemplo una unidad entera o una aplicación de Microsoft Store. No se ha modificado nada.
archive-holds-links = Oxyde no puede modificar este archivo comprimido: perdería { $path } (archivo especial, enlace ilegible o nombre duplicado). No se ha modificado nada.
archive-link-broken = Este enlace no lleva a nada dentro del archivo comprimido.
archive-link-folder = Este enlace lleva a una carpeta.
archive-item-special = Este elemento es una tubería, un socket o un dispositivo: no contiene ningún archivo que abrir.
archive-left-title = Elementos no creados
archive-left = { $count ->
    [one] No se ha creado { $number } elemento.
   *[other] No se han creado { $number } elementos.
    }
archive-left-others = Todo lo demás está en su sitio.
archive-left-list = Elementos afectados
archive-left-outside = { $count ->
    [one] { $number } enlace lleva fuera de la carpeta de destino, o podría hacerlo: Oxyde no lo crea, para que el archivo comprimido no alcance nada más.
   *[other] { $number } enlaces llevan fuera de la carpeta de destino, o podrían hacerlo: Oxyde no los crea, para que el archivo comprimido no alcance nada más.
    }
archive-left-unreadable = { $count ->
    [one] { $number } enlace no tiene un destino legible.
   *[other] { $number } enlaces no tienen un destino legible.
    }
archive-left-no-original = { $count ->
    [one] { $number } enlace físico designa un archivo que el archivo comprimido no contiene.
   *[other] { $number } enlaces físicos designan un archivo que el archivo comprimido no contiene.
    }
archive-left-name-taken = { $count ->
    [one] { $number } enlace tiene el mismo nombre que otro elemento del archivo comprimido.
   *[other] { $number } enlaces tienen el mismo nombre que otro elemento del archivo comprimido.
    }
archive-left-right-missing = { $count ->
    [one] Windows no permite a esta cuenta crear { $number } enlace simbólico. Active el modo de desarrollador en la Configuración de Windows y vuelva a intentarlo.
   *[other] Windows no permite a esta cuenta crear { $number } enlaces simbólicos. Active el modo de desarrollador en la Configuración de Windows y vuelva a intentarlo.
    }
archive-left-not-held = { $count ->
    [one] El disco de destino no puede contener { $number } enlace simbólico: es el caso de FAT32 y exFAT, y de algunos recursos compartidos de red.
   *[other] El disco de destino no puede contener { $number } enlaces simbólicos: es el caso de FAT32 y exFAT, y de algunos recursos compartidos de red.
    }
archive-left-too-long = { $count ->
    [one] El disco de destino no admite { $number } elemento: su nombre, o el destino del enlace, es demasiado largo.
   *[other] El disco de destino no admite { $number } elementos: su nombre, o el destino del enlace, es demasiado largo.
    }
archive-left-special = { $count ->
    [one] { $number } elemento es una tubería, un socket o un dispositivo, que Oxyde nunca crea.
   *[other] { $number } elementos son tuberías, sockets o dispositivos, que Oxyde nunca crea.
    }
archive-left-no-return = { $count ->
    [one] { $number } enlace se queda en su sitio, con su carpeta: su destino es una ruta completa o puede llevar fuera del archivo comprimido, y Oxyde no podría volver a crearlo al extraer.
   *[other] { $number } enlaces se quedan en su sitio, con su carpeta: su destino es una ruta completa o puede llevar fuera del archivo comprimido, y Oxyde no podría volver a crearlos al extraer.
    }
archive-left-protected = { $count ->
    [one] No se ha creado { $number } enlace: la carpeta de destino requiere permisos de administrador, con los que Oxyde no crea enlaces en Windows.
   *[other] No se han creado { $number } enlaces: la carpeta de destino requiere permisos de administrador, con los que Oxyde no crea enlaces en Windows.
    }
archive-left-damaged = { $count ->
    [one] { $number } elemento está dañado en el archivo comprimido: sus datos no se pueden leer completos.
   *[other] { $number } elementos están dañados en el archivo comprimido: sus datos no se pueden leer completos.
    }
archive-unverified-title = Contenido no verificado
archive-unverified = Los archivos se han extraído, pero no se ha podido verificar su contenido.
archive-unverified-cause = El archivo comprimido está dañado o incompleto: algunos archivos pueden estar alterados.
archive-unverified-refused = El archivo comprimido está dañado o incompleto: no se ha podido verificar el contenido de sus archivos. No se ha eliminado ni reemplazado nada. Todavía puede copiar sus archivos en otro lugar.

grouping = Agrupar por
group-none = Ninguno
group-date = Fecha de modificación
group-type = Tipo de archivo
group-folders = Carpetas
group-archives = Archivos comprimidos
group-applications = Aplicaciones e instaladores
group-documents = Documentos
group-images = Imágenes
group-video = Vídeos
group-audio = Audio
group-code = Código y scripts
group-other = Otros
group-disk-images = Imágenes de disco
mouse-right-click = Clic derecho
mouse-ctrl-wheel = Ctrl+rueda
mouse-ctrl-click = Ctrl+clic
key-ctrl = Ctrl
key-shift = Mayús
key-alt = Alt
key-enter = Intro
key-delete = Supr
key-backspace = Retroceso
key-tab = Tab
key-escape = Esc
key-space = Espacio
key-page-up = RePág
key-page-down = AvPág
key-home = Inicio
key-end = Fin
key-menu = Menú
grouping-current = Agrupado por: { $mode }
group-size = Tamaño
group-extension = Extensión
group-created = Fecha de creación
group-deleted = Fecha de eliminación
group-size-empty = Vacío (0 bytes)
group-no-extension = Sin extensión
group-origin-unknown = Ubicación original desconocida
group-date-unknown = Fecha desconocida
group-select-all = Seleccionar todos los elementos del grupo
group-deselect-all = Deseleccionar todos los elementos del grupo

viewer-title = Visor
viewer-visual-paused = Visualización del vídeo en pausa
viewer-file-unavailable = No se puede mostrar este archivo.
viewer-video-receiving = Recibiendo el vídeo del dispositivo…
viewer-video-queued = El dispositivo termina primero de enviar otro vídeo…
viewer-video-whole = El dispositivo debe proporcionarlo entero primero, unos { $seconds } s, y mientras tanto no puede proporcionar nada más.
viewer-video-too-large = Este vídeo es demasiado grande para reproducirse aquí. «Abrir» lo copia en el ordenador y luego lo pasa a su reproductor.
viewer-video-codec-missing = { $codec ->
    [unknown] Falta el códec de vídeo
   *[other] Falta el códec de vídeo { $codec }
}
viewer-audio-codec-missing = { $codec ->
    [unknown] Falta el códec de audio
   *[other] Falta el códec de audio { $codec }
}
viewer-codec-missing-hint = Instale el decodificador de GStreamer para este formato y reinicie Oxyde.
viewer-tree-loading = Cargando…
viewer-tree-empty = Carpeta vacía
viewer-tree-failed = Este contenido no se puede leer.
viewer-tree-locked = El contenido de este archivo comprimido está protegido con contraseña.
viewer-tree-password = Se necesita una contraseña para abrir sus archivos.
viewer-tree-more = { $count ->
    [one] + { $number } elemento más
   *[other] + { $number } elementos más
    }
viewer-tree-more-at-least = + { $number } elementos o más
viewer-tree-unsorted = Más de { $number } elementos: se muestran en orden de lectura, sin ordenar.
viewer-tree-row-limit = Demasiadas filas mostradas: contraiga una carpeta para expandir otra.
viewer-tree-archive-ratio = comprimido al { $percent } %
viewer-tree-counting = contando…
viewer-tree-count-capped = recuento detenido en { $number } elementos
viewer-open = Abrir el Visor
viewer-close = Cerrar el Visor
viewer-slide = Diapositiva
viewer-text-truncated = Solo se muestran los primeros 512 MiB del archivo.
markdown-note = Nota
markdown-tip = Consejo
markdown-important = Importante
markdown-warning = Advertencia
markdown-caution = Precaución
markdown-plain-text = Texto sin formato
markdown-details = Detalles
markdown-metadata = Metadatos
viewer-empty = Seleccione un archivo en un panel del explorador.
viewer-detach = Separar el Visor
viewer-detached = El Visor está abierto en una ventana secundaria.
viewer-show-window = Mostrar la ventana del Visor
viewer-open-in-application = Abrir en la aplicación asociada
viewer-fullscreen = Pantalla completa
viewer-play = Reproducir
viewer-pause = Pausa
viewer-mute = Silenciar
viewer-unmute = Activar el sonido
viewer-volume-value = { $percentage } %

viewer-rendered = Renderizado
viewer-code = Código
viewer-show-rendered = Mostrar renderizado
viewer-show-code = Mostrar código
viewer-highlighted = Resaltado de sintaxis

viewer-enable-highlighting = Activar el resaltado de sintaxis
viewer-disable-highlighting = Desactivar el resaltado de sintaxis

group-scripts = Scripts

viewer-loading = Cargando archivo…
viewer-copying = Copiando desde el dispositivo… { $percent } %
viewer-autoplay = Reproducción automática
viewer-enable-autoplay = Activar la reproducción automática de los próximos archivos multimedia
viewer-disable-autoplay = Desactivar la reproducción automática de los próximos archivos multimedia

audio-no-tags = No hay etiquetas disponibles
audio-album = Álbum
audio-track = Pista
audio-year = Año
audio-mono = Mono
audio-stereo = Estéreo
audio-channels = { $count } canales
video-frame-rate = { $rate } fps
image-megapixels = { $value } MP
image-frames = { $count } fotogramas


quick-search-content-skipped =
    { $count ->
        [one] Contenido sin verificar: { $number } archivo
       *[other] Contenido sin verificar: { $number } archivos
    }
quick-search-content-skipped-detail = Búsqueda de contenido incompleta en { $path }: documento ilegible o límite de recursos alcanzado.
delete-prompt-count = { $count ->
    [one] ¿Eliminar este elemento?
   *[other] ¿Eliminar estos { $number } elementos?
    }
delete-permanent-prompt-count = { $count ->
    [one] ¿Eliminar definitivamente este elemento?
   *[other] ¿Eliminar definitivamente estos { $number } elementos?
    }
delete-more = { $count ->
    [one] y { $number } más
   *[other] y { $number } más
    }
delete-restore-hint = { $count ->
    [one] Podrá restaurarlo desde la { -trash }.
   *[other] Podrá restaurarlos desde la { -trash }.
    }
delete-irreversible = Esta acción no se puede deshacer.
rename-extension-changed = La extensión cambia de .{ $from } a .{ $to }.
rename-extension-removed = El nombre pierde su extensión .{ $from }.
compression-protection = Protección
menu-run-as-program = Ejecutar como un programa
run-program-title = ¿Ejecutar este programa?
run-program-blocked-title = No se puede ejecutar
run-program-binary = «{ $name }» es un programa.
run-program-appimage = «{ $name }» es una aplicación (AppImage).
run-program-script = «{ $name }» es un script.
run-program-launcher = «{ $name }» es un lanzador de aplicación.
run-program-command = Orden que ejecuta
run-program-name = Nombre: { $value }
run-program-folder = Carpeta de trabajo: { $value }
run-program-permission = Todavía no tiene permiso para ejecutarse como programa. Al ejecutarlo se le concede primero, solo para su cuenta.
run-program-noexec = No se puede ejecutar: el disco en el que está no permite ejecutar programas.
run-program-read-only = No se puede ejecutar: no tiene permiso para ejecutarse como programa y su disco es de solo lectura.
run-program-not-allowed = No tiene permiso para ejecutarlo.
run-program-run = Ejecutar
run-program-allow-run = Permitir y ejecutar
run-program-terminal = Ejecutar en un terminal
run-program-display = Mostrar
run-program-press-enter = Pulse Intro para cerrar.
run-program-failed = No se pudo ejecutar este programa. { $detail }
run-program-changed = El archivo ha cambiado desde la pregunta. Ábralo de nuevo.
run-program-permission-lost = Su disco no conserva el permiso de ejecución.
run-program-interpreter = Necesita «{ $value }», que no está instalado.
run-program-line-endings = Sus líneas terminan como en Windows, y Linux no puede ejecutarlo. Guárdelo con finales de línea de Unix.
run-program-format = Este equipo no puede ejecutar este programa.
run-program-fuse = Esta AppImage necesita FUSE, que no está instalado (suele ser el paquete libfuse2).
run-program-no-terminal = No se ha encontrado ningún terminal.
run-program-missing = No se ha encontrado «{ $value }».
run-program-no-viewer = Ninguna aplicación puede mostrarlo.
run-program-receives = Recibe «{ $name }».
run-program-receives-items = Recibe { $number } elementos.
run-program-once-each = Se inicia una vez para cada uno.
run-program-unsafe-name = «{ $value }» contiene un carácter que el intérprete de comandos puede tomar por algo más que un nombre. No se ha iniciado nada.
drag-export-failed = No se pudieron extraer los elementos, así que la otra aplicación no recibió nada.
drag-export-cancelled = Extracción cancelada: la otra aplicación no recibió nada.
drag-export-busy = Aún se están escribiendo los archivos del arrastre anterior. Vuelva a arrastrar cuando terminen.
programs-not-run = { $count ->
    [one] No se ha ejecutado un programa: los programas se ejecutan de uno en uno.
   *[other] No se han ejecutado { $number } programas: los programas se ejecutan de uno en uno.
}
