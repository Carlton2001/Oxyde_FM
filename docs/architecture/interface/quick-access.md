# Quick access and favorites

The sidebar's places: home folder, favorites, pinned folders and cloud drives. Network and trash are separate.

Pinned folders, favorites, cloud drives and WSL distributions are read again every 5 s, or every minute while no window can be seen, then as soon as one can (`main_windows/presence.rs`).

## Sidebar order

Home, Favorites, Pinned, cloud drives. The home folder (`sidebar-home`, `house` icon) cannot be unpinned.

- Favorites and Pinned show only while they hold folders; a click folds them (`favorites_collapsed`, `pinned_collapsed`, kept by a reset).
- Folded, resting the pointer on an entry opens its menu; the rail shows each as a button. One such menu is open at a time (`pinned_rail_open`).

## Pinned folders

`Platform::quick_access` returns a `QuickAccess` (`crates/oxyde-platform-api/src/platform/quick_access.rs`): items, pin, unpin and watch.

| Platform | Implementation |
| --- | --- |
| Windows | `windows_quick_access.rs`: shell verbs `pintohome`, `unpinfromhome`; watches `Recent` |
| Linux | `linux_quick_access/`: GTK bookmarks (`$XDG_CONFIG_HOME/gtk-3.0/bookmarks`), shared with Nautilus |

On Linux only local folders show; other lines are preserved, the file is rewritten atomically, and its folder watched since GTK replaces it.

Dragging reorders them (`components/sidebar/reorder.rs`, `app/pinned_order.rs`). The order is Oxyde's own (`AppConfig::pinned_order`); unknown folders follow in system order. The Windows taskbar menu lists them.

## Favorites

Oxyde's own list (`AppConfig::favorites`, `app/favorites.rs`), shared with no file manager. A folder can be both pinned and favorite.

- Add or remove from a folder's menu, for folders reached by path: not in archives, trash or network.
- They reorder by dragging, apart from pinned folders.
- `check_favorites` looks for missing folders off the UI thread, one check at a time. A missing one stays listed, dimmed, and can only be removed or reordered. A folder refusing access counts as present.
- The file chooser shows them; hiding pinned folders hides them too.

## Cloud drives on Windows

`Platform::cloud_sync_roots` reads Explorer's sync root registrations for the current user. Each existing folder shows once; the setting also honours the old `show_onedrive`.

- Offline and online-only actions appear when the Shell publishes them.
- Providers mounting a volume appear under Drives; a plain folder can be pinned manually.

## Outside Windows

- Opening waits up to 3 s for `xdg-open`'s verdict, then reaps in the background.
- `show_properties_dialog` does nothing: Oxyde's Properties window serves Linux.

Pitfalls: respect `XDG_CONFIG_HOME` whenever writing a desktop file, so test profiles protect real data. GNOME identifies files by content: testing an open failure needs a binary file.
