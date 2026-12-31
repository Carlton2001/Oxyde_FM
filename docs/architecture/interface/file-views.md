# File views

Behavior of the file list, grid and tiles, and of the bars around them.

## Read-only locations

Where nothing can be written, write actions disappear rather than fail: menus hide Cut, Paste, New, Compress, Extract here, Rename and Delete, keys do nothing, drops are refused and a move out becomes a copy. Extract to… stays.

| Cause | Test |
| --- | --- |
| Read-only volume (innermost mount) | `Volumes::write_protection` |
| Folder refusing the user | `Platform::folder_denies_writes`, off the UI thread (`TabState::denied_folder`) |
| Archive Oxyde cannot rewrite | `is_read_only_location`, `refuses_writes` (`app/drive_watchers.rs`) |
| Phone or camera that takes no file | `WriteProtection`; Delete stays where the device allows it |
| Network listing or network place | `paths::is_network_listing`, `is_network_place` |

- Where only the user's rights are missing, New, Rename, Cut, Delete, Paste, Extract here and drops stay: they [ask for an administrator](../files/administrator.md) (`refuses_changes`, `TabState::administrator_reach`). Not for items of a phone (`only_for_the_user`), nor in a file chooser. Items of an archive are copied there, never moved.
- There, Delete says from the start that it is permanent when it will be (`administrator_deletes_for_good`). It disappears, with Cut and Rename, for the [folders the system needs](../files/administrator.md#deletions).
- A drag out of such a folder copies, and moves with Shift.
- A folder that cannot be listed says why: protected, or refused by its server (`TabLoadStatus::at`).
- Listed subfolders refusing writes are probed after the list shows, for drops, and [less often while the folder keeps changing](../files/watchers.md#subfolders-of-a-changing-folder); never inside shares or on Linux pseudo and FUSE mounts.
- A server's share takes paste and drops only once known writable; until then it is refused.
- Copy disappears for network places, except Windows shares from their server's list.
- The navigation bar offers what the menus offer. Undo and Redo are absent only from the trash.

## Selection

- Selected entries take the `selected` fill. One is outlined (muted in the inactive pane): the target of single-item actions (`TabState::action_target`).
- It is the cursor while selected, else the first selected shown. A right click on a selected entry moves it there.
- Arrows, Home, End, pages select; Shift extends; Ctrl moves the cursor alone, Ctrl+Space toggles it, Ctrl+Shift adds the range.
- Ctrl+Enter opens selected folders in tabs, Shift+Enter in windows. Escape on search results empties the text filtering them, then returns to the folder.
- F2 renames one item inline, or opens [batch rename](../files/batch-rename.md) for several.

### Pointer

A press on the icon or name drags the entry (`app/item_pointer.rs`); elsewhere, or with Ctrl or Shift, moving draws a selection rectangle. A grid card's name line drags across its width, and so does a whole picture of the gallery.

### Created items

Pasted, dropped, compressed or extracted items become the selection in the panes showing the destination (`app/created_selection.rs`), unless the tab moved on or its selection changed. Column filters may keep them hidden; creating an archive clears the filters.

## Column filters

- Each filterable header reserves its funnel, shown on hover, lit while filtering. Left click sorts; right click on the header opens the filter panel (`column_filter.rs`).
- The panel offers a search or name field (regex switch), values with counts, Custom… bounds for size and date, and "Keep when changing folders".
- Counts are faceted over the other columns' filters (`visit_faceted`, cached per `filter_revision`). Filtering runs in background preparation (`FileFilters`).
- The status bar (`status_bar.rs`) shows "N hidden" as one of its full-height buttons; a press clears the filters.
- In a pane under 560 px (`words_bars`), that button keeps only its number and a count of zero goes. The selection is cut short first, then the counts, never the buttons.
- The panel is excluded from the context menu scroll clamp.

## Grid and tiles

Every card measure comes from `style/cards.rs`, read by layout, scrolling, selection, keyboard and groups.

- Grid sizes (`GridSize`, saved as `grid_size`): Ctrl+wheel over a grid or Alt+`+`/`-`. Ctrl+`+`/`-` zooms the interface. Ctrl+1, 2, 3 choose details, tiles, grid.
- The largest size shows thumbnails at their native 128 px.
- A grid card shows icon, name (cut in the middle) and type. The hovered or sole selected card shows up to four lines in an overlay (`card_body.rs`).
- A tile shows checkbox, icon, name, size and date, type.
- Context menus offer Sort by and Filter by (`components/context_menu/grid.rs`); these menus close only on an outside click.

### Gallery

An option of the grid, turned on and off beside its sizes, by right click on its button: columns of one width where each photo, video or album cover keeps its proportions and fills its card (`gallery.rs`). French calls it « Mosaïque ». A tab keeps its own choice, saved with the session; new tabs and panes copy it.

- `Gallery` lays the cards out, each in the shortest column, and gives every measure: rendering, scrolling, keyboard, rectangle selection. Each date group starts new columns.
- Folders, documents, SVG, icons, songs without a cover and pictures under 128 px keep the grid's card. Proportions go from 0.4 to 3; beyond, the middle shows.
- Thumbnails show even when the setting turns them off for the grid. A picture shows alone, covers included: its name comes on hover or on the sole selected card, on up to four lines, as far as the picture's height allows.
- Shapes are read in the headers in the background, from the cards in view on (`gallery/measuring.rs`), then corrected by the thumbnails. The first card in view keeps its place meanwhile. Until then a photo counts as 4:3, a video as 16:9, a cover as square.
- On a slow disk or server, only the 50 cards before the view and the 200 after it are read. Files of a phone wait for their thumbnail.
- A file renamed, moved or copied keeps its shape, found by size and date.

## Sidebar

The selected entry is outlined and labels end with an ellipsis. Tree guides are accented along the open folder's branch (`branch.rs`). Following the open folder moves the tree only if the folder is not wholly visible (`glide.rs`, 250 ms).

## Tabs

A tab keeps 50 places in each direction (`workspace/history.rs`), in memory, session and closed tabs. Right click on Back or Forward lists the 15 nearest distinct places.

## Actions bar

Optional single bar per window (`AppConfig::show_action_bar`, not in a file chooser) holding folder and selection actions (`SLOTS` in `app/action_bar.rs`).

- Navigation bars keep Back, Forward, Up, the trash buttons and Open file location.
- Groups: Undo, Redo; New; Cut, Copy, Paste; Rename, Delete; Compress, Extract here, Extract to; Select all, Invert, Sort by, Filter by; Open in terminal (on Windows, with Windows Terminal installed), Properties, More options (Windows).
- Entries come from the selection's and folder's menus; unavailable ones are greyed. Delete becomes permanent with Shift or without a Recycle Bin.
- Copy and Paste have a chevron for Copy name/path, Copy image (one image file) and Paste into folder.
- Sizes (`ActionBarSize`) Small, Medium, Large scale measures by 1, 1.25, 1.5; the sidebar toolbar and rail follow. A narrow window scrolls the bar with the wheel.
- Large selections are recomputed only when selection, folder or history change.
