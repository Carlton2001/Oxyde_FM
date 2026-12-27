# Folder sizes

An indicative size of accessible items, turned on by the status bar button, which stays on as the tab moves from folder to folder. A new tab starts without it. The button's tooltip recommends it on an internal SSD only, says what it reads and where it turns off. Unreadable items may be omitted without any notice: exhaustiveness is deliberately not a goal, and there is no snapshot guarantee.

Search and duplicate results, the Trash, the network and archives measure nothing: the status bar leaves the button out there (`measures_folders`). A tab only crosses them: the sizes come back in the next folder.

Entering a server, a removable drive or a hard disk turns the button off (`follow_sizes` in `app/sizes.rs`), as measuring one costs too much to be done unasked. Back on an internal SSD, it turns on again. Pressed on one of them, it stays on inside it. On Linux, an internal disk whose kind stays unknown counts as an SSD.

Symbolic links and junctions are excluded, as are `System Volume Information` and `Microsoft\Windows\Containers`.

## Refresh and watching

- Watching is recursive in this mode; a deep change recalculates only its immediate subfolder.
- Events group over 500 ms; overflow or lost events invalidate everything.
- A refresh keeps valid sizes if a native recursive watcher runs without error; otherwise, and with polling, it recalculates all.
- At most one pending request per folder. A change during a traversal keeps the shown value and adds one pass.
- Folders never measured go first, the small ones before the large ones ([scheduling](#scheduling)). An automatic recalculation waits 5 s after the last traversal and 5 s without events, so an active tree is not rescanned in a loop.
- Refresh forces the needed requests at once. Pressing the button again turns the sizes off.
- Polled media list every 2 s, but walk recursive snapshots every 30 s.

## Display

A value to refresh takes the `accent` color (also the type label in the grid). The tooltip says a refresh is pending, which may be precautionary, without claiming a change.

The tooltip of a measured folder also tells how many files and folders it holds, at any depth, as Properties does.

Properties take the size and the counts shown in the active tab instead of walking the folder again (`known_folder_sizes`), for one folder or among a selection. They still walk a folder whose size is to refresh, or that no recursive native watcher follows without error: a size shown there may be outdated.

## Scheduling

- Two physical traversals at most, even after a cancel.
- A first traversal gives up after 25 ms (`SHORT_LIMIT`) and is put off without a limit, so that the smaller folders have their size at once. One folder put off runs beside the short traversals, never two while some remain: a list of large folders fills too.
- A folder just entered starts at once; the 500 ms wait is for bursts of changes.
- On SSD, up to 2 workers per traversal without Turbo and 8 with it, capped by logical processors; HDD, network or unknown: 1. The budget applies to the next traversal.
- Priority stays normal without Turbo ([Turbo](../files/operations.md#turbo)). The preference also applies to Properties.
- Results publish in batches of at most 128, grouped over 50 ms, after checking tab, path, mode generation and folder revision. Stale ones are retried on the valid subset.
- Navigation cancels the traversal and empties the queue.
