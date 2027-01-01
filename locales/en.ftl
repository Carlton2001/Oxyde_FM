common-cancel = Cancel
rename-title = Rename
rename-name-placeholder = File name
rename-error-empty-name = The name cannot be empty.
rename-error-already-exists = A file or folder with this name already exists here.
rename-error-case-only = This volume ignores case: rename to another name first.
rename-error-not-found = The item to rename no longer exists or is no longer accessible.
rename-error-access-denied = Renaming was denied. Check this item’s permissions.
rename-error-invalid-name = Renaming failed. Check the name and try again.
rename-error-unavailable = This item cannot be renamed right now.
rename-error-task-failed = Renaming failed. Try again.
conflict-skip-all = Skip all
conflict-keep-all = Keep all
conflict-replace-all = Replace all

common-close = Close
common-retry = Retry
settings-title = Preferences
settings-shortcuts = Keyboard shortcuts
settings-appearance = Appearance
settings-theme = Themes
theme-window-title = Themes
theme-color-vision = Color vision
theme-color-vision-description =
    Adapts file icon and status colors, in every theme.
    Red-green: protanomaly and deuteranomaly, where red, orange and green merge.
    Blue-yellow: tritanomaly, where blue and green, yellow and violet merge.
color-vision-typical = Standard
color-vision-red-green = Red-green
color-vision-blue-yellow = Blue-yellow
theme-follow-system = Follow the system mode
theme-follow-system-hint = One theme for light mode and one for dark mode: Oxyde changes along with the system.
theme-system-light = The system is in light mode: Oxyde shows the theme chosen for it.
theme-system-dark = The system is in dark mode: Oxyde shows the theme chosen for it.
theme-system-unknown = Unavailable: the system does not tell whether it is in light or dark mode.
theme-light-section = Light themes
theme-dark-section = Dark themes
theme-light-mode = Light mode
theme-dark-mode = Dark mode
theme-current-mode = Current mode
theme-preview = Preview
theme-preview-light = Preview of light mode: Oxyde returns to the dark mode theme when this window closes.
theme-preview-dark = Preview of dark mode: Oxyde returns to the light mode theme when this window closes.
theme-use = Use this theme
theme-use-light = Use in light mode
theme-use-dark = Use in dark mode
theme-create-from = Create a theme from this one…
theme-edit-command = Edit…
theme-edit = Edit “{ $name }”
theme-intro = An Oxyde theme comes down to six colors. Every other color derives from them: secondary text, borders, hovers, scrollbars, and the minimum contrasts that keep the interface legible.
theme-create = Create from “{ $name }”
theme-delete = Delete
theme-delete-question = Delete the theme “{ $name }”? This cannot be undone.
theme-unsaved-title = Unsaved changes
theme-leave-question = Discard the changes to “{ $name }”?
theme-discard = Discard
theme-save = Save
theme-name = Name
theme-new-name = Custom { $name }
theme-color-background = Background
theme-color-background-description = Inactive file pane, when the view is split.
theme-color-active-background = Active background
theme-color-active-background-description = Active file pane and secondary windows.
theme-color-sidebar = Sidebar
theme-color-sidebar-description = Sidebar, title bar and tab bar.
theme-color-surface = Surface
theme-color-surface-description = Menus, fields, window headers and the active tab.
theme-color-text = Text
theme-color-text-description = Main text; secondary text and borders derive from it.
theme-color-accent = Accent
theme-color-accent-description = Selection, main buttons, focus and folders.
theme-picker-hint = Pick a color on the left, then adjust it in the square and the hue strip, or type its hex code (#3d5af1 or #fa0).
theme-contrast-low = Text contrast: { $ratio }:1. Aim for at least 4.5:1 to keep it legible.
settings-scale = Interface scale
settings-scale-value = { $percentage }%
settings-scale-reset = Reset the scale to 100%
settings-language = Language
theme-dark = { $name } Dark
theme-light = { $name } Light
settings-files = Files
settings-hidden = Hidden files
settings-hidden-description = Show hidden files and folders, including names starting with a dot
settings-system = System files
settings-system-description = Show files and folders marked as system items by the OS
settings-previews = Media previews
settings-previews-description = Show file previews in the list’s tooltips
settings-space-viewer = Viewer (Space)
settings-space-viewer-own = Oxyde’s Viewer
settings-space-viewer-path = Path of an application to add
settings-space-viewer-browse = Browse…
settings-space-viewer-remove = Remove from the list
settings-space-viewer-description = Space opens the selected item in a Viewer window, or in the chosen application, which receives its path. Added applications, and the quick previewers Oxyde finds installed, stay in the list to switch between them. What the application cannot open, such as an archive’s content, stays with the Viewer.
settings-space-viewer-title = Choose an application for Space
settings-space-viewer-accept = Choose
settings-space-viewer-filter = Applications
settings-grid-thumbnails = Grid image thumbnails
settings-grid-thumbnails-description = Show image thumbnails directly on grid cards
settings-about = About
settings-version = Version { $version }
settings-save-error = Preferences applied, but could not be saved. Try again.
settings-load-error = Saved preferences could not be read. Changes will not be saved to protect that file.
status-folders = { $count ->
    [one] { $number } folder
   *[other] { $number } folders
    }
status-files = { $count ->
    [one] { $number } file
   *[other] { $number } files
    }
view-details = Details view
view-grid = Grid view
view-tiles = Tiles view
grid-card-size = Item size
grid-size-small = Small items
grid-size-medium = Medium items
grid-size-large = Large items
grid-gallery = Gallery
selected-files = { $count ->
    [one] { $number } file selected ({ $size })
   *[other] { $number } files selected ({ $size })
    }
selected-folders = { $count ->
    [one] { $number } folder selected ({ $size })
   *[other] { $number } folders selected ({ $size })
    }
selected-mixed = { $folder_count ->
    [one] { $folders } folder
   *[other] { $folders } folders
    } and { $file_count ->
    [one] { $files } file
   *[other] { $files } files
    } selected ({ $size })
tooltip-type = Type: { $value }
tooltip-size = Size: { $value }
tooltip-contains = Contains: { $value }
tooltip-modified = Modified: { $value }
tooltip-permissions = Mode: { $value }
tooltip-location = Location: { $value }
tooltip-original-location = Original location: { $value }
tooltip-deleted = Deleted: { $value }
cloud-status-online-only = Available online only
cloud-status-locally-available = Available locally
cloud-status-always-available = Always available offline
cloud-status-sync-pending = Sync pending
cloud-status-syncing = Syncing
cloud-keep-offline = Keep available offline
cloud-make-online-only = Make available online only
cloud-availability-failed = Could not change the availability of the cloud items

## Main interface and commands
menu-open = Open
menu-open-new-tab = Open in new tab
menu-open-terminal = Open in Console
menu-open-terminal-windows = Open in Terminal
menu-pin-quick-access = Pin to Quick Access
menu-unpin-quick-access = Unpin from Quick Access
menu-add-favorite = Add to Favorites
menu-remove-favorite = Remove from Favorites
menu-cut = Cut
menu-copy = Copy
menu-paste = Paste
menu-paste-into-folder = Paste Into Folder
menu-rename = Rename
menu-delete = Delete
menu-properties = Properties
menu-more-options = More options
menu-new-item = New
menu-new-empty-file = Empty file
menu-open-templates-folder = Open templates folder
menu-new-folder = New folder
menu-new-file = New file
menu-duplicate-tab = Duplicate tab
menu-move-tab-to-new-window = Move to new window
menu-new-window = New window
menu-close-other-tabs = Close other tabs
menu-close-tabs-to-right = Close tabs to the right
menu-close-tabs-to-left = Close tabs to the left
menu-close-duplicate-tabs = Close duplicate tabs
menu-reopen-closed-tab = Reopen closed tab
menu-close-tab = Close tab
menu-select-all = Select all
menu-deselect-all = Deselect all
menu-invert-selection = Invert selection
column-name = Name
column-type = Type
column-size = Size
column-modified = Date modified
column-permissions = Mode
file-type-folder = Folder
file-type-file = File
file-type-symlink = Symbolic link
file-type-broken-link = Broken link
file-type-junction = Junction
empty-filtered = No items match the filters.
folder-loading = Loading folder…
folder-empty = This folder is empty.
preview-loading = Loading preview…
operation-failed = Operation failed
path-placeholder = Path
navigation-back = Back
navigation-forward = Forward
navigation-refresh = Refresh
navigation-undo = Undo
navigation-redo = Redo
operation-copy = Copy
operation-move = Move
operation-rename = Rename
operation-delete = Delete
operation-compress = Compression
operation-extract = Extraction
operation-extract-here = Extract archive
operation-extract-to = Extract to…
operation-extract-to-title = Extract To
operation-extract-to-accept = Extract
operation-new-folder = New folder
operations-title = { $count ->
    [1] Operation ({ $count })
   *[other] Operations ({ $count })
    }
operations-show-panel = Show operations
operations-queued = Queued
operations-calculating = Calculating…
operations-running = Running
operations-paused = Paused
operations-waiting = Waiting for an answer
operations-answer = Answer
operations-cancelled = Cancelled
operations-completed = Completed
operations-incomplete = Incomplete
operations-error = Failed
operations-to = To: { $path }
operations-from = From: { $path }
operations-source-summary = { $count ->
    [1] { $name } and { $number } other
   *[other] { $name } and { $number } others
    }
operations-group-running = Running
operations-group-finished = Finished
operations-dismiss-finished = Remove finished
operations-turbo = Turbo
operations-outcome-count = { $value }: { $number }
operations-items = { $count ->
    [1] { $done } / { $total } item
   *[other] { $done } / { $total } items
    }
operations-found = { $count ->
    [one] { $number } item found
   *[other] { $number } items found
    }
operations-remaining = Time remaining: { $seconds } s
operations-duration = Duration: { $duration }
operations-average = Average: { $speed }
operations-speed-waiting = Waiting
operations-finalizing = Finalizing…
operations-stage-writing = Writing to disk…
operations-stage-writing-short = Writing…
operations-stage-verifying = Verifying the copy…
operations-stage-verifying-source = Verifying the source…
operations-stage-verifying-short = Verifying… { $percent }%
operations-stage-removing-source = Removing the source…
operations-stage-removing-short = Removing…
operations-verified = Verified: { $percent }%
operations-all-verified = Data verified
operations-read-back = Read back: { $percent }%
operations-all-read-back = Copy read back
operations-pause = Pause
operations-resume = Resume
operations-stop = Cancel operation
operations-fast = Fast mode active. Click to switch to normal mode
operations-normal = Normal mode active. Click to switch to fast mode
operations-dismiss = Dismiss
operations-empty = No operations
name-filter-placeholder = Filter by name…
filter-clear = Clear
filter-clear-all = Clear filters
filter-all = All
filter-custom = Custom…
filter-keep = Keep when changing folders
filter-search-types = Search types
filter-from = From
filter-to = To
filter-min = Min
filter-max = Max
regex = Regular expression
regex-help = Help on regular expressions
wildcards-help = Help on wildcards
pattern-space = A space
pattern-start = At the start
pattern-end = At the end
pattern-group = Part to reuse as $1, $2…
filter-title-name = Filter by name
filter-title-location = Filter by location
filter-title-original-location = Filter by original location
filter-title-type = Filter by type
filter-title-size = Filter by size
filter-title-permissions = Filter by mode
filter-title-modified = Filter by date modified
filter-title-deleted = Filter by date deleted
filter-right-click = Right-click to filter
filter-summary-name = Name: { $value }
filter-summary-text = Text: { $value }
filter-hidden = { $count ->
    [one] { $number } hidden
   *[other] { $number } hidden
    }
undo-operation = Undo: { $operation }
redo-operation = Redo: { $operation }

## Sidebar, filters and navigation errors
sidebar-pinned = Pinned
sidebar-favorites = Favorites
sidebar-favorite-missing = Folder not found: it was moved or deleted, or its drive is not connected.
sidebar-network = Network
sidebar-linux = Linux
# Platform name of the trash; `-trash` is aliased at load time.
-trash-windows = Recycle Bin
-trash-linux = Trash

sidebar-trash = { -trash }
sidebar-home = Home
size-tiny = Tiny (< 10 KB)
size-small = Small (10 KB - 1 MB)
size-medium = Medium (1 MB - 100 MB)
size-large = Large (100 MB - 1 GB)
size-huge = Very large (> 1 GB)
date-today = Today
date-yesterday = Yesterday
date-this-week = This week
date-last-week = Last week
date-older = Older
path-error-not-found = This folder was not found or is no longer available.
path-error-access-denied = Protected folder (Administrator rights required)
path-error-access-denied-by-server = The server denies your account access to this folder.
path-error-locked = This drive is locked by BitLocker.
path-error-failed = Could not open this folder. Check the path and try again.
path-error-server-no-answer = The server did not answer in time. Try again once it is reachable.
path-error-archive = Could not read this archive: it is damaged, incomplete, or in an unsupported format.

## File operations
undo-failed = Could not undo: { $detail }
undo-copy-identity-changed = This item no longer matches the original copied object: { $detail }. Undo stopped to preserve your files.
undo-copy-unverified = The history cannot verify the identity of this copy: { $detail }. Your files have been preserved.
undo-copy-last = The source no longer exists or has changed, this copy is the last one: { $detail }. It has been kept.
undo-overwrite-unavailable = This action cannot be undone because it replaced existing files.
undo-archive-unavailable = This archive operation cannot be undone.
undo-portable-unavailable = Transfers to a phone, and deletions on it, cannot be undone.
undo-closed-unavailable = This transfer cannot be undone: it includes a folder that now only an administrator can open.
redo-failed = Could not redo: { $detail }
redo-copy-source-changed = The source has changed since the copy: { $detail }. Redo stopped to preserve your files.
redo-copy-unverified = The history cannot verify this copy: { $detail }. Start a new copy from the source folder.
prepare-failed = Could not prepare operation: { $detail }
transfer-failed = Transfer failed: { $detail }
drag-copy = Copy
drag-move = Move
drag-choose-on-drop = Choose on drop
drop-copy-here = Copy here
drop-move-here = Move here
drop-extract-here = Extract here
new-folder-name = New folder
new-folder-numbered = New folder ({ $number })
create-link = Create link
create-shortcut = Create shortcut
create-desktop-shortcut = Create shortcut on Desktop
paste-link = Paste as link
paste-shortcut = Paste shortcut
drop-create-link-here = Create link here
drop-create-shortcut-here = Create shortcut here
link-name = Link to { $name }
link-name-numbered = Link to { $name } ({ $number })
shortcut-name = { $name } - Shortcut
shortcut-name-numbered = { $name } - Shortcut ({ $number })
operation-new-link = New link
operation-new-shortcut = New shortcut
pasted-image-name = Pasted image
operation-paste-image = Paste image
paste-no-answer = The application the copy came from does not answer.
clipboard-busy = Another application is holding the clipboard. Try again.
paste-unreadable-for-phone = These files cannot be pasted directly to a phone. Paste them in a folder on the computer first.
paste-image-too-large = The copied image is too large to be pasted.
paste-image-unreadable = The copied image could not be read. Copy it again.
paste-image-refused = An image cannot be pasted here.
link-impossible = A link to this item cannot be created here.
administrator-new-link = Creating a link here requires administrator rights.
administrator-new-shortcut = Creating a shortcut here requires administrator rights.
undo-new-link-changed = The item no longer matches the one that was created: { $detail }. Undo stopped to preserve your files.
undo-new-link-unverified = The history cannot verify this item: { $detail }. It has been preserved.
undo-new-link-missing = The created item could not be found: { $detail }. Undo stopped without deleting other items.
redo-new-link-conflict = An item already exists at this location: { $detail }. Redo does not replace it.
redo-new-link-parent-missing = The parent folder could not be found: { $detail }. Redo does not recreate parent folders.
new-file-name = New file
new-file-numbered = New file ({ $number })
new-template-name = New { $type }
new-item-numbered = { $name } ({ $number })
native-menu-empty = No commands available
native-menu-entry-gone = Windows no longer offers this command here
native-menu-pin-entry = Show in the main menu
native-menu-unpin-entry = Leave in More options
native-menu-failed = Could not load native menu: { $detail }
shell-name-unaddressable = The Windows Shell cannot handle an item whose name ends with a dot or a space: { $path }
native-menu-timeout = The system menu is not responding
drag-items = { $count ->
    [one] { $number } item
   *[other] { $number } items
    }

native-menu-loading = Loading menu…
local-drive = Local Disk ({ $drive })
disc-drive = CD/DVD Drive ({ $drive })
unlabeled-volume = { $size } Volume
volume-name-local = This name is used only in Oxyde: the disk is not changed, and other systems and applications go on naming it as before. Empty the field to restore the original name.
unknown-item = Unknown
menu-expand-all = Expand all
menu-collapse-all = Collapse all
menu-copy-path = Copy path
menu-copy-image = Copy image

sidebar-collapse-all = Collapse all
sidebar-scroll-top = Scroll to top
sidebar-collapse = Collapse sidebar
sidebar-expand = Expand sidebar

settings-windows-icons = Windows icons
settings-windows-icons-description = Use Windows file and folder icons.

settings-checkboxes = Selection checkboxes
settings-checkboxes-description = Select multiple items without holding Ctrl.
settings-action-bar = Single actions bar
settings-action-bar-description = Show a single actions bar below the title bar, for the active pane.
settings-action-bar-small = Small
settings-action-bar-medium = Medium
settings-action-bar-large = Large

settings-permissions-column = Mode column
settings-permissions-column-description = Show access permissions as octal mode in the list view.

settings-path-tracking = Follow active path
settings-path-tracking-description = Expand parent folders and reveal the active folder in the sidebar.

settings-date-format = Date format
date-format-us = United States (MM/DD/YYYY)
date-format-european = European (DD/MM/YYYY)
date-format-iso = ISO 8601 (YYYY-MM-DD)
settings-network = Network neighborhood
settings-network-description = Show the network neighborhood in the left panel.
settings-system-integration = System integration
settings-default-file-manager = Default file manager
settings-default-file-manager-description = When another application opens a folder, or offers “Show in folder”, Oxyde shows it. The file manager icon in the dock still opens the system’s.
settings-default-file-manager-description-windows = When another application opens a folder, or offers “Show in folder”, Oxyde shows it, as it does for the Windows+E shortcut. Applications that start File Explorer themselves still open it.
settings-default-file-manager-error = Could not change the default file manager.
shell-open-in-oxyde = Open in Oxyde
settings-file-chooser = Open and Save dialogs
settings-file-chooser-description = When another application asks for a file to open or a place to save, the window is Oxyde’s. Applications that draw their own window keep it.
settings-file-chooser-windows = Open and Save dialogs (experimental)
settings-file-chooser-description-windows = When another application asks for a file to open or a place to save, the window is Oxyde’s. Applications that add their own options to the dialog, run as administrator or are 32-bit keep the one of Windows.
settings-file-chooser-error = Could not change the Open and Save dialogs.
file-chooser-title = Open File
file-chooser-folder-title = Select Folder
file-chooser-select = Select
file-chooser-save-title = Save File
file-chooser-save-files-title = Save Files
file-chooser-save = Save
file-chooser-name = Name
file-chooser-type = Type
file-chooser-name-placeholder = File name
file-chooser-replace-title = { $count ->
    [one] Replace File
   *[other] Replace Files
}
file-chooser-replace-prompt = { $count ->
    [one] A file named “{ $name }” already exists. Do you want to replace it?
   *[other] { $number } files already exist. Do you want to replace them?
}
file-chooser-replace-location = { $count ->
    [one] It is in “{ $folder }”.
   *[other] They are in “{ $folder }”.
}
file-chooser-replace-warning = { $count ->
    [one] Replacing it overwrites its contents.
   *[other] Replacing them overwrites their contents.
}

settings-region-language = Region & language
settings-performance = Performance
settings-turbo = Turbo mode
settings-data = Application data
settings-clear-cache = Clear cache
settings-reset-preferences = Reset preferences

title-new-panel = New pane on the right
title-tools = Search
tool-sizes = Calculate sizes
tool-sizes-description =
    Recommended on an internal SSD only.
    Reads every subfolder of the open folder, which may slow down other tasks.
    Stays on, except when moving to a hard disk, an external drive or a server.
tool-search = Advanced search
quick-search = Quick search
quick-search-title = “{ $query }” in { $folder }
search-title = Search for “{ $query }” in { $folder }
search-title-all = Search in { $folder }
search-criterion-content = Content: { $value }
search-criterion-this-folder = Without subfolders
search-criterion-archives = Archives included
quick-search-running = Searching…
quick-search-limited = Limit of { $number } results reached
quick-search-empty = No results
quick-search-failed = Unable to search
quick-search-close = Close search
open-file-location = Open file location
column-location = Location
column-state = State
tool-duplicates = Find duplicates
batch-rename = Batch rename…
batch-heading = Batch rename
batch-single = Rename this item
batch-show-rules = Show rules
batch-hide-rules = Hide rules
batch-rules = Rules
batch-add-rule = Add a rule
batch-no-rule = No rules. Add one to change the names.
batch-move-up = Move rule up
batch-move-down = Move rule down
batch-delete-rule = Delete rule
batch-rule-error = Invalid expression: { $error }
batch-replace = Replace
batch-add-text = Add text
batch-remove-text = Remove text
batch-case = Change case
batch-clean = Clean up
batch-compose = Compose the name
batch-number = Number
batch-pad = Pad numbers
batch-numbers = Numbers
batch-numbers-all = All numbers
batch-numbers-first = First number
batch-numbers-last = Last number
batch-pad-summary = { $numbers }, { $digits } digits
batch-find = Find
batch-with = Replace with
batch-match-case = Match case
batch-all = All occurrences
batch-text = Text
batch-new-name = Composed name
batch-place = Place
batch-position = Position
batch-count = Characters
batch-remove-what = Remove
batch-case-choice = Case
batch-at-start = At the start
batch-at-end = At the end
batch-at-position = At position
batch-at-position-from-end = At position from the end
batch-remove-at = Characters at a position
batch-remove-at-summary = { $count ->
    [one] { $count } character at position { $position }
   *[other] { $count } characters at position { $position }
    }
batch-prefix = Prefix
batch-suffix = Suffix
batch-first = First characters
batch-last = Last characters
batch-before-text = Everything up to
batch-after-text = Everything from
batch-lower = lowercase
batch-upper = UPPERCASE
batch-title-case = Capitalize Each Word
batch-sentence-case = First letter only
batch-clean-note = Removes extra spaces at the start, at the end and between words.
batch-separators-to-spaces = Replace _ and . with spaces
batch-remove-accents = Remove accents
batch-clean-spaces = Extra spaces
batch-clean-separators = separators
batch-clean-accents = accents
batch-quoted = “{ $text }”
batch-nothing-to-find = Nothing to find
batch-no-text = No text
batch-under-condition = with a condition
batch-insert-field = Insert a field
batch-previous = Incoming name
batch-counter = Counter
batch-today = Today's date
batch-start = Start
batch-step = Step
batch-digits = Digits
batch-counter-style = Style
batch-auto = Auto
batch-format = Format
batch-custom-format = Custom
batch-pattern = Pattern
batch-pattern-help = YYYY year, YY short year, MM month, DD day, hh hour, mm minute, ss second
batch-if-missing = If the value is missing
batch-flag = Flag the file
batch-skip = Skip the rule
batch-fixed-text = Fixed text
batch-coverage = { $count ->
    [one] Found in { $number } of { $total } files
   *[other] Found in { $number } of { $total } files
    }
batch-family-file = File
batch-family-photo = Photo and video
batch-family-audio = Music
batch-family-document = Document
batch-stem = Name without extension
batch-extension = Extension
batch-parent = Parent folder
batch-size = Size
batch-modified = Modified date
batch-created = Created date
batch-taken = Date taken
batch-width = Width
batch-height = Height
batch-dimensions = Dimensions
batch-megapixels = Megapixels
batch-orientation = Orientation
batch-make = Camera make
batch-camera = Camera model
batch-lens = Lens
batch-iso = ISO speed
batch-focal = Focal length
batch-aperture = Aperture
batch-exposure = Exposure time
batch-rating = Rating
batch-keywords = Keywords
batch-copyright = Copyright
batch-title = Title
batch-artist = Artist
batch-album = Album
batch-album-artist = Album artist
batch-track = Track
batch-disc = Disc
batch-year = Year
batch-genre = Genre
batch-duration = Duration
batch-author = Author
batch-pages = Pages
batch-kind = Type
batch-landscape = landscape
batch-portrait = portrait
batch-square = square
batch-add-condition = Add a condition
batch-condition = Only if
batch-every = All
batch-any = Any
batch-remove-condition = Remove condition
batch-otherwise = Otherwise, write
batch-add-otherwise = Add an “Otherwise”
batch-remove-otherwise = Remove “Otherwise”
batch-is-present = is present
batch-is-absent = is missing
batch-equals = equals
batch-contains = contains
batch-excludes = does not contain
batch-starts-with = starts with
batch-ends-with = ends with
batch-at-least = is at least
batch-below = is below
batch-is-file = is a file
batch-is-folder = is a folder
batch-options = Options
batch-applies-to = Applies to
batch-scope = Name without the extension
batch-last-suffix = Name without the last suffix
batch-full = Full name
batch-ext = Extension only
batch-as-options = As in the options
batch-numbering-order = Numbering order
batch-order-list = List order
batch-order-name = Current name
batch-per-folder = Restart in each folder
batch-descending = Descending order
batch-link-files = Keep related files together (RAW, JPEG, XMP)
batch-number-duplicates = Add a number to duplicates
batch-windows-names = Windows-compatible names
batch-ruleset = Recipes
batch-recipe = Recipe
batch-new-recipe = New recipe
batch-photo = Photos by date
batch-audio = Album tracks
batch-save = Save “{ $name }”
batch-save-as = Save as…
batch-save-recipe = Save recipe
batch-delete = Delete “{ $name }”
batch-recipe-name = Recipe name
batch-recipe-exists = A recipe named “{ $name }” already exists. Do you want to replace it?
batch-import = Import…
batch-import-title = Import a recipe
batch-import-accept = Import
batch-export = Export…
batch-export-title = Export the recipe
batch-export-accept = Export
batch-unread = Cannot read the recipe: { $error }
batch-unsaved = Recipe not exported: { $error }
batch-add-to-list = Add to the list
batch-add = Add
batch-add-files = Add files…
batch-add-folders = Add folders…
batch-add-folder-files = Add the files of a folder…
batch-add-folder-content = Add a folder and all its content…
batch-add-content = { $count ->
    [one] Add its content
   *[other] Add their content
    }
batch-clear = Clear the list
batch-was-reset = Rules, options and corrections reset. The list has not changed.
batch-clear-manual = { $count ->
    [one] Clearing the list erases { $number } name typed by hand.
   *[other] Clearing the list erases { $number } names typed by hand.
    }
batch-empty = Drop files or folders here, or use “Add to the list”.
batch-pending = { $count ->
    [one] { $number } new item selected. Add it to the list?
   *[other] { $number } new items selected. Add them to the list?
    }
batch-keep-list = Keep the list
batch-refused = The selection was not added: it contains items that cannot be renamed here.
batch-known = { $count ->
    [one] { $number } item was already in the list.
   *[other] { $number } items were already in the list.
    }
batch-not-added = { $count ->
    [one] { $number } item could not be read.
   *[other] { $number } items could not be read.
    }
batch-hidden-skipped = { $count ->
    [one] { $number } hidden item was not added, as the pane hides it.
   *[other] { $number } hidden items were not added, as the pane hides them.
    }
batch-before = Current name
batch-after = New name
batch-excluded-row = Not renamed
batch-manual = Manual
batch-manual-help = Name typed by hand: the rules no longer change it.
batch-adapted = Adapted
batch-adapted-help = Characters not allowed in a file name were replaced.
batch-fallback-help = { $field }: missing, replaced by { $other }.
batch-correct = Correct the name
batch-recompute = Use the rules’ name again
batch-steps = Show the steps
batch-steps-title = Steps of the name
batch-step-otherwise = otherwise
batch-step-not-met = condition not met
batch-step-skipped = value missing, rule skipped
batch-check = Check
batch-uncheck = Uncheck
batch-remove = Remove from the list
batch-copy-names = Copy the names (current, new)
batch-paste-names = Paste names
batch-import-names = Import names…
batch-import-names-title = Import a list of names
batch-names-ignored = { $count ->
    [one] { $number } line of the list matches no file: it was ignored.
   *[other] { $number } lines of the list match no file: they were ignored.
    }
batch-names-short = { $count ->
    [one] { $number } file got no name from the list.
   *[other] { $number } files got no name from the list.
    }
batch-filter-all = All
batch-filter-changed = Changed
batch-filter-unchanged = Unchanged
batch-filter-problems = To correct
batch-filter-excluded = Unchecked
batch-filter-fallback = Fallback value
batch-filter-adapted = Adapted
batch-filter-manual = Typed by hand
batch-unreadable = Item cannot be read.
batch-folder-unreadable = Folder cannot be read.
batch-missing-field = { $field }: missing
batch-unsupported = { $field }: not read in this kind of file
batch-read-failed = { $field }: cannot be read
batch-invalid-name = Name not allowed
batch-too-long = Name too long
batch-overflow = Counter too large
batch-underflow = Counter below zero
batch-keep-extension = Keep the “{ $suffix }” extension: related file
batch-duplicate = Same name as “{ $name }”
batch-occupied = This name already exists in the folder
batch-case-only = Only the case changes, which this volume ignores
batch-case-only-detail = This volume, like FAT or exFAT, does not tell upper case from lower case: the old and new names are the same name there, and Linux would change nothing. Go through another name first, for example with a second batch.
batch-unprotected = This volume cannot rename without risking to overwrite a file
batch-unprotected-detail = On this volume (NFS, sshfs, NTFS through ntfs-3g…), Linux cannot guarantee that a file appearing meanwhile under the new name will not be overwritten. Batch rename does not take that risk: rename these items one by one.
batch-cycle = Names cannot be swapped in one batch
batch-vanished = Item not found
batch-reading = Reading files: { $done } of { $total }
batch-publishing = Renaming: { $done } of { $total }
batch-problems = { $count ->
    [one] { $number } name to correct
   *[other] { $number } names to correct
    }
batch-rule-to-fix = A rule needs correcting
batch-ready = { $count ->
    [one] { $number } of { $total } names changes
   *[other] { $number } of { $total } names change
    }
batch-apply = { $count ->
    [one] Rename { $number } item
   *[other] Rename { $number } items
    }
batch-stop = Stop
batch-extensions = { $count ->
    [one] The extension of { $number } file will change. The file’s format stays the same.
   *[other] The extension of { $number } files will change. The files’ format stays the same.
    }
batch-confirm = Rename anyway
batch-failed = Renaming was interrupted by an error.
batch-stopped = Renaming stopped.
batch-restored = { $count ->
    [0] No name has changed.
    [one] { $number } name was put back.
   *[other] { $number } names were put back.
    }
batch-left = { $count ->
    [one] { $number } item kept its new name:
   *[other] { $number } items kept their new name:
    }
batch-stale = the item changed since the preview
batch-done = { $count ->
    [one] { $number } item renamed
   *[other] { $number } items renamed
    }
batch-undo = Undo the renaming

tabs-new-tab = New tab

date-this-month = This month
date-group-count = { $count ->
    [one] { $number } item
   *[other] { $number } items
}

menu-sort-by = Sort by
menu-filter-by = Filter by
menu-sort-ascending = Ascending
menu-sort-descending = Descending
menu-sort-extension = Extension
drive-eject = Eject
drive-mount = Mount
drive-unmount = Unmount
drive-format = Format…
map-network-drive = Map network drive
disconnect-network-drive = Disconnect network drive
disconnect-this-network-drive = Disconnect this network drive
network-force-prompt = Files are open or operations are in progress on { $drive }. Forcing disconnection may interrupt a copy or lose unsaved changes. Do you want to continue?
network-force-action = Force disconnection
network-category = Category
tooltip-network-category = Category: { $value }
tooltip-network-workgroup = Workgroup: { $value }
tooltip-network-location = Network location: { $value }
network-workgroup = Workgroup
network-location = Network location
network-computer = Computer
network-other-devices = Other devices
network-service = { $protocol } share
network-drive-failed = Unable to change the network connection. { $detail }
open-item-failed = Unable to open this item. { $detail }
network-map-description = What network folder would you like to map?
network-map-hint = Specify the drive letter and the folder that you want to connect to.
network-disconnect-description = Select the network drives to disconnect, then click Disconnect.
network-letter = Drive
network-folder = Folder
network-username = Username
network-password = Password
network-reconnect = Reconnect at sign-in
network-finish = Finish
network-disconnect = Disconnect
network-no-drives = No network drives found.
network-no-letter = No drive letter is available.
network-invalid-path = Enter a valid network path, for example \\server\share.
network-connected = Network drive mapped successfully.
network-disconnected = Network drives disconnected successfully.
network-working = Working…
network-loading = Loading drives…
remote-login-title = Authentication required
remote-system-login-title = Enter network credentials
remote-system-login-message = Enter your credentials to connect to: { $detail }
remote-credential-conflict = Windows is already connected to { $detail } with another user name. Disconnect its network drives or sign out of Windows, then try again.
remote-password-not-saved = Connected, but the password could not be saved. { $detail }
remote-question-title = Confirmation required
forget-recent-server = Remove from recent servers
remote-domain = Domain
remote-anonymous = Connect anonymously
remote-remember-never = Forget password immediately
remote-remember-session = Remember password until you log out
remote-remember-always = Remember forever
remote-retry = Credentials refused. Try again.
remote-connect = Connect
remote-connect-failed = Unable to connect to this location.
remote-connect-failed-toast = Unable to connect: { $detail }
archive-password-title = Protected archive
archive-password-prompt = “{ $name }” is protected by a password.
archive-password-wrong = Wrong password. Try again.
archive-password-unlock = Unlock
archive-password-required = This archive is protected by a password.
archive-password-rejected = The password for this archive is wrong.
archive-protection-none = No password
archive-protection-password = Password protected
archive-password-confirm = Confirm
archive-password-empty = Enter a password.
archive-password-mismatch = The passwords do not match.
archive-password-too-long = The password is too long.
open-with = Open With
open-with-other = Other Application…
open-with-prompt = Choose an application to open “{ $name }”.
open-with-prompt-many = Choose an application to open { $count } files.
open-with-always = Always use for this file type
open-with-recommended = Recommended Applications
open-with-related = Related Applications
open-with-other-applications = Other Applications
open-with-none = No application can open these files.
open-with-loading = Loading applications…
open-with-search = Search applications…
open-with-default = Default
drive-eject-failed = Unable to eject the drive. Another application may be using it. { $detail }
drive-unmount-failed = Unable to unmount the volume. Another application may be using it. { $detail }
drive-format-failed = Unable to open Disks to format the volume. { $detail }
drive-format-disk-management-failed = Unable to open Disk Management. { $detail }
format-title = Format { $drive }
format-reading = Reading the drive…
format-read-failed = Unable to read the drive.
format-volume-description = { $scheme ->
        [none] { $size } volume
       *[other] { $size } { $scheme } partition
    } · { $system }
format-write-protected = The medium is write-protected: it cannot be formatted.
format-layout-free = Unallocated
format-layout-partition = Partition
format-usage = Use
format-usage-universal = Universal
format-usage-universal-hint = Windows, macOS, Linux and most recent devices, files of any size.
format-usage-devices = Devices
format-usage-devices-hint = Car radios, TVs, consoles, 3D printers, BIOS: read everywhere, files up to 4 GB.
format-usage-windows = Windows
format-usage-windows-hint = Windows only, with permissions and journaling; macOS reads it without writing.
format-usage-custom = Custom
format-exfat-hint = Files of any size, read by Windows, macOS, Linux and most recent devices.
format-fat32-hint = Read everywhere, files up to 4 GB.
format-ntfs-hint = Permissions and journaling for Windows; macOS reads it without writing.
format-fat32-large = written by Oxyde
format-file-system = File system
format-cluster = Allocation unit size
format-cluster-default = Default ({ $size })
format-label = Volume label
format-label-too-long = { $system } limits the label to { $limit } characters.
format-label-character = { $system } does not accept “{ $character }” in a label.
format-quick = Quick format
format-full-hint = Without quick format, every sector is written: this can take a long time.
format-verify = Check the real capacity
format-verify-hint = Writes then reads back blocks across the whole volume, to spot a counterfeit stick claiming more than it holds. Takes up to a minute on a slow stick.
format-warning = All data on { $drive } will be erased.
format-partitions = Partitions
format-partitions-keep = Keep the disk’s
format-partitions-keep-note = this volume
format-partitions-mbr = A single one, MBR
format-partitions-gpt = A single one, GPT
format-partitions-mbr-hint = Read by every device, up to 2 TB.
format-partitions-gpt-hint = Beyond 2 TB; some older devices cannot read it.
format-partitions-reset-note = whole disk
format-disk-warning = All data on disk { $disk } will be erased.
format-action = Format
format-force-action = Format anyway
format-in-use = The volume is open in: { $applications }. Close these programs, or format anyway: what they have not saved on the volume will be lost.
format-in-use-unknown = A program Oxyde cannot identify is using the volume. Close it, or format anyway: what it has not saved on the volume will be lost.
operation-format = Format
toast-format-completed = Volume formatted
format-failed-title = Format interrupted
format-failed-heading = The volume could not be formatted.
format-failed-hint = The volume may have been left without a file system: format it again.
format-failure-busy = Programs are using the volume. Close their files, then try again.
format-failure-write-protected = The medium is write-protected.
format-failure-no-media = The medium no longer answers or was removed.
format-failure-access-denied = Windows denied access to the volume.
format-failure-replaced = The drive is no longer the one the window showed. Open Format again.
format-failure-size = The volume’s size does not suit this file system or allocation unit size.
format-failure-label = This label does not suit the chosen file system.
format-failure-capacity = The medium keeps only { $usable } of the { $total } it claims: it is most likely a counterfeit stick. Anything written beyond would be lost.
drive-holders = Open in: { $applications }.
drive-mount-failed = Unable to mount the volume. { $detail }
drive-mount-hibernated = Windows was not fully shut down (hibernation or Fast Startup), so this volume stays locked. Shut Windows down completely, then try again.
drive-shares-nothing = This device shares no files. Unlock it, then allow file transfer on its screen: in the USB settings on Android, with “Trust” or “Allow” on an iPhone. If nothing changes, plug it in again.
drive-held = This device is already open in { $detail }, and serves one program at a time. Quit that program, then try again.
volume-password-title = Encrypted volume
volume-password-prompt = “{ $name }” is encrypted. Enter its password to open it.
volume-password-hidden = Open the hidden VeraCrypt volume
volume-password-label = Password of “{ $name }”
volume-password-not-saved = The volume is open, but its password could not be saved. { $detail }
volume-password-no-session = The volume is open, but your keyring cannot remember a password for the session only. To save this one, choose “Remember forever”.
volume-locked = Locked
drive-no-file-system = The password is right, but this volume holds no file system that opens directly.
drive-unlock-window-failed = Unable to open the unlock window of Windows. { $detail }

compression-fast = Fast
compression-normal = Balanced
compression-best = Maximum
compress = Compress
compression = Compression
compression-format = Format

disk-image-mount = Mount
disk-image-unmount = Unmount
disk-image-mount-failed = Could not mount the image. { $detail }
disk-image-unmount-failed = Could not unmount the image. { $detail }
disk-image-open-failed = Could not open the image. { $detail }
disk-image-busy = A file operation is still using this image.
disk-image-no-volume = No accessible volume was assigned to this image.
volume-change-in-progress = A drive or image is already being mounted or ejected.

advanced-search-for = Name
advanced-search-for-placeholder = *.pdf or report
advanced-search-in = Folder
advanced-choose-folder = Choose a folder…
advanced-choose-folder-title = Choose the folder to search
advanced-choose-folder-accept = Choose
advanced-search-subfolders = Subfolders
advanced-search-in-archives = Archives
advanced-find-text = Content
advanced-find-text-placeholder = Text in non-binary files
advanced-case-sensitive = Case sensitive
advanced-ignore-accents = Ignore accents
advanced-reset = Reset
advanced-search = Search
advanced-section-location = Location
advanced-section-filters = Filters
pattern-any-sequence = Any sequence
pattern-one-char = Any single character
pattern-literal-dot = A literal dot
pattern-digit = A digit
pattern-one-or-more = Once or more
pattern-optional = Optional
pattern-either-or = Either one
pattern-one-of = One of these
pattern-none-of = None of these
pattern-count = Exactly n times
advanced-size = Size
advanced-date = Modified
advanced-min = Min
advanced-max = Max
advanced-invalid = Check patterns, sizes and dates (YYYY-MM-DD).
advanced-date-placeholder = YYYY-MM-DD
advanced-weekdays = Mon Tue Wed Thu Fri Sat Sun
advanced-months = January February March April May June July August September October November December

duplicate-locations = Search locations
duplicate-settings = Search settings
duplicate-name = Name
duplicate-size = Size
duplicate-content = Content (slow)
duplicate-folders = Folders
duplicate-drives = Drives
duplicate-open-tab = Open tab
duplicate-add-folder = Add a folder…
duplicate-add-folder-title = Add a folder to the search
duplicate-add-folder-accept = Add
duplicate-remove-folder = Remove from the list
duplicate-warning = Selecting several drives can considerably slow down the search.
duplicate-empty = No duplicates found.
duplicate-scanning = Scanning files: { $current }
duplicate-hashing = Comparing content: { $current } / { $total }
duplicate-groups = { $groups ->
    [one] { $group_count } duplicate group
   *[other] { $group_count } duplicate groups
    }
duplicate-files = { $file_count ->
    [one] { $file_number } file
   *[other] { $file_number } files
    }
duplicate-unreadable = { $count ->
    [one] { $number } file could not be read and was not compared.
   *[other] { $number } files could not be read and were not compared.
    }
duplicate-online-only = { $count ->
    [one] { $number } file available online only was not compared.
   *[other] { $number } files available online only were not compared.
    }
duplicate-size-range = { $min } – { $max }
duplicate-disk = Disk #{ $disk }
duplicate-tab-title = Duplicates
duplicate-searched-in = Duplicates in { $folders }
duplicate-skip-managed = Skip system and application folders
duplicate-skip-hard-links = Skip hard links
results-edit = Edit…
results-stop = Stop
results-show-all = Show all
results-show-all-description = Searches again without a limit. Each million results takes at least 500 MB of memory.
results-stopped = Search stopped.
results-folders = Folders
results-filter = Filter results…
duplicate-column-copies = Copies
duplicate-common-folder = Common location
results-searched-folder = (searched folder)
duplicate-several-locations = (several locations)
duplicate-single-file = single file
duplicate-single-file-hint = Several names of the same file on the disk (hard links): deleting one frees no space.
duplicate-copies-of = { $count ->
    [one] { $number } copy of { $size }
   *[other] { $number } copies of { $size }
    }
duplicate-names-of = { $count ->
    [one] { $number } name for a single file of { $size }
   *[other] { $number } names for a single file of { $size }
    }
results-ignored = Ignored: { $folder }
results-ignored-hint = Results in this folder are hidden. Click to show them again.
results-no-folders = All the results are directly in the searched folder.
duplicate-ignored-hint = Copies in this folder do not count: a group only stays if it has one elsewhere. Click to count them again.
duplicate-no-folders = All the copies are directly in the searched folder.
duplicate-groups-shown = { $groups ->
    [one] { $shown } of { $group_count } duplicate group
   *[other] { $shown } of { $group_count } duplicate groups
    }
duplicate-group-files = Files in group “{ $name }”
duplicate-lost-file = “{ $name }” is no longer in { $folder }
duplicate-changed-file = “{ $name }” was modified in { $folder }
duplicate-lost-files = { $count ->
    [one] { $number } file of this group is gone or was modified
   *[other] { $number } files of this group are gone or were modified
    }
duplicate-group-over = This group has no duplicates left.
duplicate-identical = Identical content
duplicate-different = Different content
duplicate-compare = Compare content
duplicate-comparing = Comparing…
duplicate-compare-stop = Stop comparing
duplicate-compare-failed = Unable to compare the content. { $detail }
duplicate-last-copy-title = Deletion refused
duplicate-last-copy = { $count ->
    [one] No copy of “{ $name }” would remain.
   *[other] No copy of { $number } files would remain.
    }
duplicate-last-copy-hint = { $count ->
    [one] Deselect at least one copy to continue.
   *[other] Deselect at least one copy of each to continue.
    }
duplicate-last-copy-files = Last copies selected
duplicate-last-copy-more = { $count ->
    [one] and { $number } more
   *[other] and { $number } more
    }
duplicate-last-copy-unknown = Deletion refused: unable to check that a copy would remain
duplicate-deletion-stopped = { $count ->
    [one] The deletion stopped there: { $number } file was already deleted
   *[other] The deletion stopped there: { $number } files were already deleted
    }
folder-size-empty = Empty
folder-size-provisional-description =
    Size awaiting an update.
    Automatic recalculation waits for activity to settle.
    Refresh to force the update.
quick-search-tooltip = Search the current folder

settings-clear-cache-confirm = Delete icon and thumbnail caches? They will be recreated when needed.
settings-reset-confirm = Restore default preferences? Open tabs and your custom themes will be preserved.
settings-cache-clearing = Clearing cache…
settings-cache-cleared = Cache cleared.
settings-cache-error = Could not clear the entire cache. Try again.
settings-preferences-reset = Preferences reset.

settings-turbo-description = Default Turbo mode for new copies, moves, deletions, moves to the { -trash }, compressions and extractions. Also applies to folder size calculations, including those already running. Running file operations keep their individual setting.

navigation-up = Up

about-repository = GitHub repository
update-available-toast = Oxyde { $detail } is available.
update-failed-toast = Update failed: { $detail }
update-check = Check for updates
update-checking = Checking…
update-current = Oxyde is up to date
update-check-failed = Check failed, try again
update-install = Install version { $version }
update-download-portable = Download version { $version }
update-downloading = Downloading the update…
update-toast-install = Download and install
update-toast-download = Download

settings-turbo-hint = Default for new operations
settings-sidebar = Sidebar
settings-system-section = System

menu-copy-name = Copy name

trash-restore = Restore
trash-restore-all = Restore all
trash-delete-permanent = Delete permanently
trash-delete-all = Empty { -trash }
trash-original-location = Original location
trash-deleted-at = Date deleted

trash-restore-selection = Restore selection

original-location-filter-placeholder = Filter by original location…

trash-properties = { -trash } properties
trash-locations = { -trash } location
trash-available-space = Available space
trash-selected-settings = Settings for selected location
trash-custom-size = Custom size
trash-max-capacity = Maximum size
trash-dont-move = Do not move files to the { -trash }
trash-delete-immediately = Delete files immediately when removed
trash-forced-by-policy = A system policy deletes files immediately on every drive; it overrides this setting.
trash-confirm-delete = Display delete confirmation
trash-megabytes = MB
trash-settings-error = Could not apply settings. Check the entered capacity.
trash-auto-delete = Automatic deletion
trash-auto-delete-old = Automatically delete old items
trash-retention-days = Keep items for (days)
trash-gnome-retention-note = GNOME setting, applied whichever application deleted the files.
trash-kde-time-limit = Delete items older than (days)
trash-kde-size-limit = Limit size (% of disk)
trash-kde-limit-action = When the limit is reached
trash-kde-warn = Warn
trash-kde-delete-oldest = Delete oldest
trash-kde-delete-largest = Delete largest
trash-kde-retention-note = KDE settings, applied to files deleted from Dolphin and KDE applications.
trash-retention-error = Could not apply settings. Check the entered values.
trash-emptying = Emptying the { -trash }…
trash-empty-error = Could not empty the { -trash }:
trash-usage-error = Could not read the contents of the { -trash }:
trash-settings-read-error = Could not read the { -trash } settings:

trash-settings-ok = OK

trash-item-count = { $count ->
    [one] ({ $formatted } item)
   *[other] ({ $formatted } items)
    }


drive-tooltip-usage = { $used } / { $total }

properties-system = System properties
properties-created = Created
properties-accessed = Accessed
properties-link-target = Link target
properties-used = Used space
properties-capacity = Capacity
properties-contains = Contains
properties-counts = { $file_count ->
    [one] { $files } file
   *[other] { $files } files
    }, { $folder_count ->
    [one] { $folders } folder
   *[other] { $folders } folders
    }
properties-drive = Drive
properties-device = Device
properties-disk = Disk
properties-not-mounted = Not mounted
properties-file-system = File system

properties-copy-name-double-click = Double-click to copy the name

toast-copied = Copied to clipboard
toast-image-copied = Image copied
copy-too-large = The selection is too large to copy (over 64 MB).
toast-cut = Cut to clipboard
toast-names-copied = { $count ->
    [one] { $number } name copied
   *[other] { $number } names copied
    }
toast-paths-copied = { $count ->
    [one] { $number } path copied
   *[other] { $number } paths copied
    }
toast-restored = { $count ->
    [one] { $number } item restored
   *[other] { $number } items restored
    }
toast-purged = { $count ->
    [one] { $number } item permanently deleted
   *[other] { $number } items permanently deleted
    }
toast-mounted = Disk image mounted
toast-unmounted = Disk image unmounted

toast-undo = Operation undone
toast-redo = Operation redone

toast-failed = Operation failed: { $detail }

toast-copy-completed = Copy completed
toast-move-completed = Move completed
toast-trash-completed = Moved to the { -trash }
toast-delete-completed = Permanent deletion completed
toast-compress-completed = Archive created
toast-extract-completed = Extraction completed

conflict-source = New file
conflict-target = Existing file
conflict-newer = Newer
conflict-older = Older
conflict-larger = Larger
conflict-items = { $count ->
    [one] ({ $formatted } item)
   *[other] ({ $formatted } items)
    }
conflict-skip = Skip
conflict-keep-both = Keep both
conflict-replace = Replace
conflict-all = All
conflict-identical = Identical
conflict-search = Filter results…
conflict-empty = No matching conflicts
conflict-prompt = An item named “{ $name }” already exists. What would you like to do?
conflict-advanced-title = Conflict resolution
conflict-advanced = Advanced
conflict-apply = Apply decisions
conflict-step-title = { $current } / { $total } File conflict
conflict-inherited = Inherited from { $parent }: { $action }
label-before-value = { $label }:
conflict-back = Back
conflict-recent-tab = Newer
conflict-older-tab = Older
conflict-automatic = Auto
conflict-apply-summary = Apply: { $replace_count ->
        [one] { $replace_number } replacement
       *[other] { $replace_number } replacements
    }{ $keep_count ->
        [0] { "" }
        [one] , { $keep_number } kept
       *[other] , { $keep_number } kept
    }, { $skip_count ->
        [one] { $skip_number } skipped
       *[other] { $skip_number } skipped
    }

viewer-application-failed = Could not open the application chosen for Space. { $detail }
properties-general = General
properties-shortcut = Shortcut
shortcut-target = Target
shortcut-arguments = Arguments
shortcut-working-directory = Start in
shortcut-comment = Comment
shortcut-run = Run
shortcut-normal = Normal window
shortcut-minimized = Minimized
shortcut-maximized = Maximized
shortcut-saving = Saving…
shortcut-invalid-target = The target must not be empty and the fields must be valid.

# Archive cache recovery and resource limits
archive-cache-full = Cannot open { $detail }. Oxyde cannot free enough space: copies are still in use, have been modified, or were just opened. Close unused documents and try again, or extract this file to a folder of your choice.
archive-cache-busy = Cannot open { $detail }. Another archive opening is still being prepared. Try again shortly, or extract this file to a folder of your choice.
archive-cache-unavailable = Cannot open { $detail }. Oxyde could not prepare the temporary copy. You can extract this file to a folder of your choice.
archive-cache-extract = Extract and open…
archive-cache-exported = File extracted: { $detail }
archive-limit-bytes = Processing stopped: the total decompressed size exceeds the { $limit } limit for this action. The compressed archive size is not the size being measured.
archive-processing-failed = Archive processing failed. The file may be damaged or require too many resources.
quit-operations-title = Quit Oxyde?
quit-operations-prompt = { $count ->
    [one] An operation is running or paused. Quitting cancels it: the items it has not processed yet stay as they are.
   *[other] { $number } operations are running or paused. Quitting cancels them: the items they have not processed yet stay as they are.
}
quit-operations-stay = Don’t quit
quit-operations-confirm = Cancel and quit
quit-operations-cancelling = Cancelling operations…
update-waits-for-operations = Finish or cancel the running operations before installing the update.
update-waits-for-chooser = Close any Open or Save dialog before installing the update.
open-many-title = Open these items?
open-many-prompt = Open { $number } items at once? Each one starts its application.
open-many-confirm = Open
interrupted-output-removed = { $count ->
    [one] Removed the partial file of an interrupted operation in { $detail }
   *[other] Removed { $number } partial files of interrupted operations in { $detail }
}
interrupted-output-closed = { $count ->
    [one] A partial file was left, to be removed as administrator: { $detail }
   *[other] { $number } partial files were left, to be removed as administrator: { $detail }
}
archive-recovery-notice = Retained files
archive-recovery-completed = The action completed, but some files or folders were kept. Check these locations before deleting them: { $locations }
archive-recovery-stopped = The action did not complete. Some files or folders were kept, including results already published. Check these locations before trying again: { $locations }
archive-recovery-more = { $count } other locations are recorded in the application log.
archive-limit-source-bytes = Archive creation stopped: the total source file size exceeds the { $limit } limit for this action.
archive-limit-encoded-bytes = Archive creation stopped: the output size exceeds the { $limit } limit for this action.
archive-limit-entries = Processing stopped: the archive contains more than { $limit } files and folders.
archive-limit-depth = Processing stopped: an archive path exceeds { $limit } levels, including the file name.
archive-limit-time = Processing stopped: the maximum active processing time of { $limit } minutes was reached. Pauses do not count.
archive-limit-decoded = Processing stopped: decompressed data, including headers, exceeds { $limit }.
archive-limit-open-files = Processing stopped: too many files and folders would have to stay open at once for archives (limit: { $limit }). Try again once the other operations have finished, or with fewer items.
archive-limit-link-targets = Processing stopped: the links of the archive hold more than { $limit } of target paths in total.
archive-source-changed = The archive changed during the operation. Oxyde stopped the operation and preserved the current archive. Retry the operation using this version.
archive-read-only = This archive is read-only: it was not changed. Turn off Read-only in its properties, then try again.

quick-search-archives-skipped =
    { $count ->
        [one] Incomplete results: { $number } archive skipped
       *[other] Incomplete results: { $number } archives skipped
    }
quick-search-archive-skipped-detail = First skipped archive: { $path }. { $reason }
quick-search-archive-unreadable = This archive is invalid, unsupported, or unreadable.
quick-search-archive-content-not-searched = Content inside archives is not searched. Entries from this archive are excluded while a content filter is active.
quick-search-archive-dates-unavailable = Entry dates are unavailable for this archive format. Its entries are excluded while a date filter is active.

undo-new-folder-changed = The folder no longer matches the one that was created: { $detail }. Undo stopped to preserve your files.
undo-new-folder-unverified = The history cannot verify this folder: { $detail }. The folder and its contents have been preserved.
undo-new-folder-not-empty = The folder now contains files or subfolders: { $detail }. Undo does not delete its contents.
undo-new-folder-missing = The created folder could not be found: { $detail }. Undo stopped without deleting other items.
redo-new-folder-conflict = An item already exists at this location: { $detail }. Redo does not replace it.
redo-new-folder-parent-missing = The parent folder could not be found: { $detail }. Redo does not recreate parent folders.
redo-new-folder-unverified = The history cannot redo this folder creation: { $detail }. No item was created.

redo-move-changed = The file or folder changed since the operation: { $detail }. Redo Move has stopped to preserve your files.
redo-move-conflict = An item occupies the destination: { $detail }. Redo Move will not replace it.
redo-move-unverified = This history cannot safely redo the move: { $detail }. Start the move again from the current files.
redo-move-incomplete = The move stopped and some items could not return to their original locations. Files or folders have been kept for recovery.

undo-recovery-incomplete = Undo stopped and some items could not return to their original locations. Files or folders have been kept for recovery.
undo-incomplete-title = Undo incomplete
redo-incomplete-title = Redo incomplete
restore-incomplete-title = Restoration incomplete
items-to-check-list = Items concerned
undo-staged-output-retained = Operation undone, but some copies could not be removed. Another program may be using them.
undo-staged-output-hint = Delete them yourself.
undo-left-in-trash = Operation undone, but some items stay in the { -trash }: nothing proves the items found there are the ones deleted.
undo-left-in-trash-hint = Restore them yourself from the { -trash }.
undo-links-left = Move undone: all the files are back. Only hidden shortcuts that Windows keeps for old programs could not be made again: { $detail }
restore-rights-left = Restored, but the access rights given by the folder could not be put back everywhere: other accounts may lack access, or programs may be able to write there.
restore-rights-left-hint = Check the rights of these items.
preview-unavailable = This preview could not be loaded. Try opening the file directly.
preview-image-limit = This image exceeds the preview limits. The file remains accessible.
preview-animation-static = Still preview: the animation exceeds the preview limits.

undo-move-changed = Cannot undo this move: the file or folder was replaced or recreated. It was preserved at its current location. { $detail }
undo-move-unverified = Cannot safely undo this move: the file or folder’s identity could not be verified. It was preserved. { $detail }

undo-rename-changed = Cannot undo this rename: the file or folder was replaced. It was preserved at its current location. { $detail }
undo-rename-unverified = Cannot safely undo this rename: the file or folder’s identity could not be verified. It was preserved. { $detail }
redo-rename-changed = Cannot redo this rename: the file or folder was replaced. It was preserved at its current location. { $detail }
redo-rename-unverified = Cannot safely redo this rename: the file or folder’s identity could not be verified. It was preserved. { $detail }

transfer-source-changed = The source was replaced or is no longer a regular file or folder. Check it and try again.
transfer-source-special = { $path } is a special item that Oxyde can neither copy nor move, such as a pipe, a socket, a device, a Linux link seen from Windows, or a file whose driver is missing. It stays where it is.
transfer-member-damaged = The archive is damaged: the data of this item cannot be read whole.
transfer-links-not-held = The destination disk cannot hold links: this is the case with FAT32 and exFAT, and on some network shares.
transfer-link-right-missing = Windows only lets administrators create symbolic links, unless Developer Mode is turned on in Windows Settings. Turn it on and try again, or skip this link.
transfer-source-unverified = The source identity cannot be verified at this location. Try from a compatible local folder.
transfer-target-not-replaceable = The existing item cannot be replaced because it is not a regular file (for example a link). It was kept; rename or move it and try again.
transfer-copy-differs = The copy of { $path } does not match the original, which nothing changed meanwhile. Oxyde removed the copy and kept the original. The cause is often a faulty disk, USB drive, cable or memory module: check them before trying again.
transfer-moved-copy-gone = The copy is no longer at its destination as it was made: it was renamed, moved, deleted or changed, if only its date, before the move ended. The original stayed where it was.
transfer-moved-source-changed = The original was changed after it was copied. It stays where it is with its changes, which the copy does not have.
transfer-portable-gone = The device no longer answers. Plug it in again, unlock it, allow file transfer again, then retry.
transfer-device-conversion = The device did not provide { $path }.
device-conversion-advice = Set to Automatic, an iPhone converts its photos and videos as it transfers them, which often fails. On the iPhone, open Settings > Apps > Photos, choose Keep Originals at the bottom of the page, then plug it in again.
transfer-portable-archive = An archive and a mobile device do not exchange files directly. Go through a folder on the computer.
transfer-portable-link = A mobile device cannot hold a link: { $path }. Nothing was copied.
delete-item-unreachable = { $path } is still listed in its folder but cannot be opened, so it was not deleted. Seen from Windows, a Linux link whose target is missing does this: delete it from Linux.
transfer-identity-unavailable = This location does not identify its files (some third-party or virtual drives, for example), so Oxyde cannot check the operation there and did not perform it. Use a local folder or a regular network share.
transfer-inside-source = The destination is inside one of the items being transferred. Choose a destination outside them.
transfer-overlapping-sources = Some selected items are inside other selected items. Select only the containing folders, or only the items inside them.
system-error-not-found = The item cannot be found. It may have been moved, renamed or deleted.
system-error-access-denied = Access denied. Check your permissions on this item or its folder.
system-error-in-use = The file is in use by another application. Close it and try again.
system-error-disk-full = There is not enough free space on the destination.
system-error-already-exists = An item with this name already exists at the destination.
system-error-not-empty = The folder is not empty.
system-error-name-too-long = The name or path is too long for this location.
system-error-read-only = The destination is read-only.
system-error-network = The network location cannot be reached. Check the connection and try again.
system-error-not-ready = The drive is not ready. Check that the disk or device is inserted and connected.
system-error-too-large = The file is too large for the destination disk: on FAT32, a file cannot exceed 4 GB.
system-error-unreadable = The disk or device cannot read or write this data. It may be damaged or poorly connected.
system-error-name-refused = The destination does not accept this name.
system-error-item = Item: { $path }

trash-restore-ambiguous = Several { -trash } items came from the same location. Open the { -trash } and select the specific item to restore. Items already restored were kept.
invalid-encoding-name = { $name } (invalid encoding)
unrepresentable-path = The name of “{ $path }” is not valid UTF-8 text. Rename it before copying, moving, deleting or compressing it; nothing was changed.
member-name = An archive cannot hold the name of “{ $path }” as it is. Rename it first.
properties-permissions = Permissions
properties-contents = Contents
permissions-owner = Owner
permissions-group = Group
permissions-others = Others
permissions-access = Access
permissions-executable = Allow executing file as program
permissions-none = None
permissions-read-only = Read-only
permissions-read-write = Read and write
permissions-list-files = List files only
permissions-access-files = Access files
permissions-create-delete = Create and delete files
permissions-not-owner = You are not the owner, so you cannot change these permissions.
permissions-changed = The item changed after this window opened; nothing was changed. Its current permissions are now shown: click OK to apply your choices.
permissions-not-kept = This file system does not keep Unix permissions (NTFS or FAT, for example): they stayed as they were.
permissions-unchanged = Unchanged
permissions-enclosed = Change permissions for enclosed items
permissions-enclosed-hint = Applies to every enclosed file and folder, at any depth, when you click OK. Symbolic links and items on other disks are not changed.
permissions-files = Files
permissions-folders = Folders
permissions-incomplete = { $count } enclosed items could not be changed; the others and the folder were. First failure: { $detail }
permissions-multiple = Multiple
permissions-mixed = Mixed
permissions-selection-incomplete = { $count } items could not be changed; the others were. First failure: { $detail }
properties-section-details = Details
properties-section-dates = Dates
properties-section-space = Space
permissions-section-accounts = Ownership
permissions-short-read = Read
permissions-short-read-write = Read-write
permissions-short-list = List
permissions-short-access = Access
permissions-short-modify = Modify
trash-restore-changed = The { -trash } item changed after selection. Restoration stopped. Refresh the { -trash } and select the item again. Items already restored were kept.
trash-restore-conflict = A file or folder already exists at the restore location. It was kept, and the affected item remains in the { -trash }. Rename or move the destination and try again.
trash-restore-unavailable = This item could not be restored. Check that it is still in the { -trash } and that its original folder exists and is accessible, then try again. Items already restored were kept.

history-delete-changed = The item no longer matches the object recorded when it was deleted, or it is unavailable. Undo or Redo stopped to preserve current files. Items already processed were kept.
history-delete-unverified = Oxyde does not have the information needed to undo or redo this deletion safely. The action stopped. You can check the { -trash } and manually restore the item you want.

preview-timed-out = This preview exceeded the 15-second time limit. The file remains accessible.
copy-name-suffix = Copy
shell-delete-completed-error = Windows finished deleting this item, then reported an error. The completed operation remains in history. Check the folder and { -trash } before trying again.
shell-delete-unconfirmed = Windows did not confirm deletion of this item. The deletion may have been partial. Check the folder and { -trash } before trying again.
shell-delete-in-use = A file is in use by another program. Close it, then try again.
shell-delete-access-denied = Access denied. You do not have permission to delete this item.
shell-delete-not-recyclable = Windows cannot move this item to the { -trash }, so it was kept. Use permanent deletion to delete it.
shell-delete-destroyed = Windows deleted this item permanently instead of moving it to the { -trash }. It cannot be restored.
shell-delete-not-in-bin = This item left its folder, but it is not in your { -trash }: it was deleted for good, or it is in the { -trash } of another account. Undo cannot bring it back.
delete-batch-failed = { $failed } of { $total } items could not be deleted.
delete-items-left = { $count ->
    [one] { $number } item could not be deleted.
   *[other] { $number } items could not be deleted.
    }
trash-selection-unavailable = { $count ->
    [one] One selected item is no longer in the { -trash }: another program restored or deleted it.
   *[other] { $count } selected items are no longer in the { -trash }: another program restored or deleted them.
}
delete-single-failed = The item could not be deleted.
delete-batch-processed = The rest was deleted.
delete-left-list = Items kept
delete-failure-cause = Cause
delete-retry-hint = Close the programs using these files, then click Retry.
delete-failed-title = Deletion incomplete
files-not-given-title = Transfer incomplete
files-not-given = { $count ->
    [one] The device did not provide { $number } of { $total } files.
   *[other] The device did not provide { $number } of { $total } files.
    }
files-not-given-others = The others were transferred.
files-not-given-list = Missing files
files-not-given-hint = Click Retry to ask for the missing files only.
files-not-given-originals-hint = Click Retry to ask for the missing files only. If you change this setting first, the photos will arrive in HEIC.
items-skipped = { $count ->
    [one] { $number } item was skipped.
   *[other] { $number } items were skipped.
    }
items-skipped-list = Skipped items
items-skipped-hint = Click Retry to try only these items again.
failed-item-title = Operation on hold
failed-item-copy = “{ $name }” could not be copied.
failed-item-move = “{ $name }” could not be moved.
failed-item-extraction = “{ $name }” could not be extracted.
failed-item-compression = “{ $name }” could not be added to the archive.
failed-item-removal = “{ $name }” was copied, but the original could not be removed.
space-lacking = There is not enough free space on “{ $drive }”.
space-on-volume = Space on the volume
space-needed = Needed: { $size }
space-promised = Needed by other operations: { $size }
space-free = Available: { $size }
space-missing = Missing: { $size }
space-hint = Free up some space, then click Retry.
space-anyway = Continue anyway
administrator-title = Protected folder
administrator-rename = Renaming “{ $name }” requires administrator rights.
administrator-new-folder = Creating a folder here requires administrator rights.
administrator-new-file = Creating a file here requires administrator rights.
administrator-undo-rename = Giving “{ $name }” its previous name back requires administrator rights.
administrator-undo-new-folder = Undoing the creation of “{ $name }” requires administrator rights.
administrator-redo-new-folder = Creating “{ $name }” again requires administrator rights.
administrator-undo-copy = Undoing this copy requires administrator rights.
administrator-undo-move = Undoing this move requires administrator rights.
administrator-hint-windows = If you continue, Windows will ask for your consent, or for an administrator’s password.
administrator-hint-linux = If you continue, you may be asked for an administrator’s password.
administrator-continue = Continue
administrator-unavailable = Administrator rights could not be obtained.
administrator-refused = This location refuses the change, even to an administrator.
administrator-lost = The action was interrupted. Check what the folder contains before trying again.
administrator-unnamed = Windows did not say which name this item now has. It may be here: { $path }, or under that name followed by a number.
administrator-transfer-lost = The administrator side no longer answers. An incomplete copy of this item may remain in the destination.
administrator-whole = Your agreement will apply to the whole operation.
administrator-undo-delete = Undoing this deletion requires administrator rights.
administrator-restore = { $count ->
    [one] Putting “{ $name }” back in its place requires administrator rights.
   *[other] Putting these { $number } items back in their place requires administrator rights.
    }
administrator-recycle = { $count ->
    [one] Moving this item to the { -trash } requires administrator rights.
   *[other] Moving these { $number } items to the { -trash } requires administrator rights.
    }
administrator-delete = { $count ->
    [one] Permanently deleting this item requires administrator rights.
   *[other] Permanently deleting these { $number } items requires administrator rights.
    }
administrator-no-trash = What an administrator deletes does not go to your { -trash }.
transfer-failed-title = Operation interrupted
transfer-failed-heading = The operation could not be completed.
open-with-failed = The chosen application could not open the items. { $detail }
archive-recovery-completed-heading = The action completed, but some files or folders were kept.
archive-recovery-stopped-heading = The action did not complete. Some files or folders were kept, including results already published.
archive-recovery-completed-hint = Check these locations before deleting them.
archive-recovery-stopped-hint = Check these locations before trying again.
archive-recovery-locations = Kept locations

archive-listing-metadata-limit = Cannot display the contents: the file list exceeds { $limit }. This limit applies to names and file information, not decompressed file sizes. You can try extracting with the usual limits.
archive-listing-worker-failed = Cannot read this archive’s contents: the reading process failed or returned an invalid response. The archive has not been modified. You can retry or try extracting with the usual limits.

toast-transfer-skipped = All items were skipped.

properties-calculating-size = Calculating size…
drag-new-tab = Create a new tab
drag-unavailable = Drop unavailable
drag-tab-join-window = Move to this window
drag-open-with = Open with { $name }
properties-loading = Loading properties…

storage-unavailable = Could not access Oxyde data. In portable mode, the data folder must be writable.
window-unavailable = Oxyde could not open its window. Restart the computer or update the graphics card driver, then try again.

properties-selection-items = { $number } items
properties-total-size = Total size
properties-multiple-locations = Multiple locations
properties-unreadable = Unreadable
operations-affected-items = { $count ->
    [1] Item involved ({ $number })
   *[other] Items involved ({ $number })
    }
operations-items-filter = Search names or paths…
operations-no-matching-items = No matching items.
operations-items-loading = Loading items…
operations-item-done = Processed
operations-item-not-processed = Not processed
operations-item-skipped = Skipped
operations-item-partial = Partially processed
operations-item-failed = Failed
operations-item-unknown = Unknown status
operations-item-interrupted = Interrupted

default-archive-format = Default archive format

settings-cloud-roots = Cloud drives
settings-cloud-roots-description = Show registered cloud drives in the sidebar.

trash-restore-summary =
    { $restored ->
        [one] { $number } item restored
       *[other] { $number } items restored
    }, { $failed ->
        [one] { $failed_number } failed
       *[other] { $failed_number } failed
    }.
trash-restore-single-failed = This item could not be restored.
trash-restore-left-list = Items not restored
trash-restore-stopped =
    Restoration interrupted: { $restored ->
        [one] { $number } item restored
       *[other] { $number } items restored
    }, { $left ->
        [one] { $left_number } remains
       *[other] { $left_number } remain
    }.
transfer-destination-changed = Items with the same names have appeared in the destination since you answered. Nothing has been transferred. Start the transfer again to choose what becomes of them.
delete-mount-not-entered = Another volume or a mounted folder is at { $path }: Oxyde does not enter it to delete. Unmount it first.
archive-link-refused = Oxyde cannot put the link { $path } into an archive: an archive cannot store what it leads to, such as a whole drive or a Microsoft Store app. Nothing has been changed.
archive-holds-links = Oxyde cannot change this archive: it would lose { $path } (a special file, an unreadable link or a duplicate name). Nothing has been changed.
archive-link-broken = This link leads to nothing in the archive.
archive-link-folder = This link leads to a folder.
archive-item-special = This item is a pipe, a socket or a device: it holds no file to open.
archive-left-title = Items not created
archive-left = { $count ->
    [one] { $number } item was not created.
   *[other] { $number } items were not created.
    }
archive-left-others = Everything else is in place.
archive-left-list = Items concerned
archive-left-outside = { $count ->
    [one] { $number } link leads outside the destination folder, or could: Oxyde does not create it, so that an archive reaches nothing else.
   *[other] { $number } links lead outside the destination folder, or could: Oxyde does not create them, so that an archive reaches nothing else.
    }
archive-left-unreadable = { $count ->
    [one] { $number } link has no readable target.
   *[other] { $number } links have no readable target.
    }
archive-left-no-original = { $count ->
    [one] { $number } hard link names a file that the archive does not contain.
   *[other] { $number } hard links name a file that the archive does not contain.
    }
archive-left-name-taken = { $count ->
    [one] { $number } link has the same name as another item of the archive.
   *[other] { $number } links have the same name as another item of the archive.
    }
archive-left-right-missing = { $count ->
    [one] Windows does not let this account create { $number } symbolic link. Turn on Developer Mode in Windows Settings, then try again.
   *[other] Windows does not let this account create { $number } symbolic links. Turn on Developer Mode in Windows Settings, then try again.
    }
archive-left-not-held = { $count ->
    [one] The destination disk cannot hold { $number } symbolic link: this is the case with FAT32 and exFAT, and on some network shares.
   *[other] The destination disk cannot hold { $number } symbolic links: this is the case with FAT32 and exFAT, and on some network shares.
    }
archive-left-too-long = { $count ->
    [one] The destination disk does not take { $number } item: its name, or the target of the link, is too long.
   *[other] The destination disk does not take { $number } items: their names, or the targets of the links, are too long.
    }
archive-left-special = { $count ->
    [one] { $number } item is a pipe, a socket or a device, which Oxyde never creates.
   *[other] { $number } items are pipes, sockets or devices, which Oxyde never creates.
    }
archive-left-no-return = { $count ->
    [one] { $number } link stays where it is, with its folder: its target is a full path or may lead out of the archive, and Oxyde could not create it again when extracting.
   *[other] { $number } links stay where they are, with their folder: their target is a full path or may lead out of the archive, and Oxyde could not create them again when extracting.
    }
archive-left-protected = { $count ->
    [one] { $number } link was not created: the destination folder needs administrator rights, with which Oxyde creates no link on Windows.
   *[other] { $number } links were not created: the destination folder needs administrator rights, with which Oxyde creates no link on Windows.
    }
archive-left-damaged = { $count ->
    [one] { $number } item is damaged in the archive: its data cannot be read whole.
   *[other] { $number } items are damaged in the archive: their data cannot be read whole.
    }
archive-unverified-title = Content not verified
archive-unverified = The files were extracted, but their content could not be verified.
archive-unverified-cause = The archive is damaged or incomplete: some files may be altered.
archive-unverified-refused = The archive is damaged or incomplete: the content of its files could not be verified. Nothing was deleted or replaced. You can still copy its files elsewhere.

grouping = Group by
group-none = None
group-date = Date modified
group-type = File type
group-folders = Folders
group-archives = Archives
group-applications = Applications and installers
group-documents = Documents
group-images = Images
group-video = Videos
group-audio = Audio
group-code = Code and scripts
group-other = Other
group-disk-images = Disk images
mouse-right-click = Right click
mouse-ctrl-wheel = Ctrl+wheel
mouse-ctrl-click = Ctrl+click
key-ctrl = Ctrl
key-shift = Shift
key-alt = Alt
key-enter = Enter
key-delete = Del
key-backspace = Backspace
key-tab = Tab
key-escape = Esc
key-space = Space
key-page-up = PgUp
key-page-down = PgDn
key-home = Home
key-end = End
key-menu = Menu
grouping-current = Grouped by: { $mode }
group-size = Size
group-extension = Extension
group-created = Date created
group-deleted = Date deleted
group-size-empty = Empty (0 bytes)
group-no-extension = No extension
group-origin-unknown = Unknown original location
group-date-unknown = Unknown date
group-select-all = Select all items in the group
group-deselect-all = Deselect all items in the group

viewer-title = Viewer
viewer-visual-paused = Video display paused
viewer-file-unavailable = This file cannot be displayed.
viewer-video-receiving = Receiving the video from the device…
viewer-video-queued = The device is finishing another video first…
viewer-video-whole = The device must first provide all of it, about { $seconds } s, and can provide nothing else meanwhile.
viewer-video-too-large = This video is too large to be played here. “Open” copies it to the computer, then hands it to your player.
viewer-video-codec-missing = { $codec ->
    [unknown] Missing video codec
   *[other] Missing { $codec } video codec
}
viewer-audio-codec-missing = { $codec ->
    [unknown] Missing audio codec
   *[other] Missing { $codec } audio codec
}
viewer-codec-missing-hint = Install the GStreamer decoder for this format, then restart Oxyde.
viewer-tree-loading = Loading…
viewer-tree-empty = Empty folder
viewer-tree-failed = This content cannot be read.
viewer-tree-locked = The content of this archive is protected by a password.
viewer-tree-password = A password is required to open its files.
viewer-tree-more = { $count ->
    [one] + { $number } more item
   *[other] + { $number } more items
    }
viewer-tree-more-at-least = + { $number } or more items
viewer-tree-unsorted = More than { $number } items: shown in reading order, unsorted.
viewer-tree-row-limit = Too many rows shown: collapse a folder to expand another.
viewer-tree-archive-ratio = compressed to { $percent } %
viewer-tree-counting = counting…
viewer-tree-count-capped = count stopped at { $number } items
viewer-open = Open the Viewer
viewer-close = Close the Viewer
viewer-slide = Slide
viewer-text-truncated = Only the first 512 MiB of the file are shown.
markdown-note = Note
markdown-tip = Tip
markdown-important = Important
markdown-warning = Warning
markdown-caution = Caution
markdown-plain-text = Plain text
markdown-details = Details
markdown-metadata = Metadata
viewer-empty = Select a file in an explorer pane.
viewer-detach = Detach Viewer
viewer-detached = The Viewer is open in a secondary window.
viewer-show-window = Show Viewer window
viewer-open-in-application = Open in the associated application
viewer-fullscreen = Full screen
viewer-play = Play
viewer-pause = Pause
viewer-mute = Mute
viewer-unmute = Unmute
viewer-volume-value = { $percentage }%

viewer-rendered = Rendered
viewer-code = Code
viewer-show-rendered = Show rendered
viewer-show-code = Show code
viewer-highlighted = Syntax highlighting

viewer-enable-highlighting = Enable syntax highlighting
viewer-disable-highlighting = Disable syntax highlighting

group-scripts = Scripts

viewer-loading = Loading file…
viewer-copying = Copying from the device… { $percent }%
viewer-autoplay = Autoplay
viewer-enable-autoplay = Enable autoplay for the next media files
viewer-disable-autoplay = Disable autoplay for the next media files

audio-no-tags = No tags available
audio-album = Album
audio-track = Track
audio-year = Year
audio-mono = Mono
audio-stereo = Stereo
audio-channels = { $count } channels
video-frame-rate = { $rate } fps
image-megapixels = { $value } MP
image-frames = { $count } frames


quick-search-content-skipped =
    { $count ->
        [one] Content not checked: { $number } file
       *[other] Content not checked: { $number } files
    }
quick-search-content-skipped-detail = Content search incomplete for { $path }: unreadable document or resource limit reached.
delete-prompt-count = { $count ->
    [one] Delete this item?
   *[other] Delete these { $number } items?
    }
delete-permanent-prompt-count = { $count ->
    [one] Permanently delete this item?
   *[other] Permanently delete these { $number } items?
    }
delete-more = { $count ->
    [one] and { $number } other
   *[other] and { $number } others
    }
delete-restore-hint = { $count ->
    [one] You can restore it from the { -trash }.
   *[other] You can restore them from the { -trash }.
    }
delete-irreversible = This cannot be undone.
rename-extension-changed = The extension changes from .{ $from } to .{ $to }.
rename-extension-removed = The name loses its .{ $from } extension.
compression-protection = Protection
menu-run-as-program = Run as a program
run-program-title = Run this program?
run-program-blocked-title = This program cannot run
run-program-binary = “{ $name }” is a program.
run-program-appimage = “{ $name }” is an application (AppImage).
run-program-script = “{ $name }” is a script.
run-program-launcher = “{ $name }” is an application launcher.
run-program-command = Command it runs
run-program-name = Name: { $value }
run-program-folder = Working folder: { $value }
run-program-permission = It is not allowed to run as a program yet. Running it allows that first, for your account only.
run-program-noexec = It cannot run: the disk it is on does not allow programs to run.
run-program-read-only = It cannot run: it is not allowed to run as a program, and its disk is read-only.
run-program-not-allowed = You do not have permission to run it.
run-program-run = Run
run-program-allow-run = Allow and run
run-program-terminal = Run in a terminal
run-program-display = Display
run-program-press-enter = Press Enter to close.
run-program-failed = Unable to run this program. { $detail }
run-program-changed = The file has changed since the question. Open it again.
run-program-permission-lost = Its disk does not keep the permission to run as a program.
run-program-interpreter = It needs “{ $value }”, which is not installed.
run-program-line-endings = Its lines end as on Windows, which Linux cannot run. Save it with Unix line endings.
run-program-format = It is not a program this computer can run.
run-program-fuse = This AppImage needs FUSE, which is not installed (often the libfuse2 package).
run-program-no-terminal = No terminal was found.
run-program-missing = “{ $value }” was not found.
run-program-no-viewer = No application can display it.
run-program-receives = It receives “{ $name }”.
run-program-receives-items = It receives { $number } items.
run-program-once-each = It starts once for each of them.
run-program-unsafe-name = “{ $value }” holds a character that the command interpreter may read as more than a name. Nothing was started.
drag-export-failed = The items could not be extracted, so the other application received nothing.
drag-export-cancelled = Extraction cancelled: the other application received nothing.
drag-export-busy = The files of the previous drag are still being written. Drag again once they are done.
programs-not-run = { $count ->
    [one] One program was not run: programs run one at a time.
   *[other] { $number } programs were not run: programs run one at a time.
}
