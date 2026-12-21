# Quick access and opening

Pinned folders under their Pinned entry, pinning and unpinning, their refresh, the home folder heading the places, Oxyde's own favorites below it; on Linux, opening an item through the desktop's application, and the Properties system button. Cloud drives, network and trash are separate.

## Interface

`Platform` exposes `fn quick_access(&self) -> &dyn QuickAccess`, defined in `crates/oxyde-platform-api/src/platform/quick_access.rs`:

```rust
pub trait QuickAccess: Send + Sync {
    fn items(&self) -> Vec<QuickAccessItem>;
    fn pin(&self, path: &str) -> Result<(), CommandError>;
    fn unpin(&self, path: &str) -> Result<(), CommandError>;
    fn watch(&self, revision: Arc<AtomicU64>) -> Result<Option<Box<dyn Send>>, String>;
}
```

- **Windows** (`windows_quick_access.rs`) delegates to `windows_shell` (verbs `pintohome`, `unpinfromhome`) and watches `Recent`.
- **Linux** (`linux_quick_access/`) reads and rewrites `$XDG_CONFIG_HOME/gtk-3.0/bookmarks`, the file Nautilus shares: local folders only, order and names kept, undisplayed lines (network locations) preserved, atomic rewrite like GTK. It watches the `gtk-3.0` folder, since GTK replaces the file at each change.

## Order

Dragging a pinned folder in the sidebar reorders it (`components/sidebar/reorder.rs`, `app/pinned_order.rs`). As a dragged tab, the folder is lifted at its row's width and the other folders slide aside (`reorder::shifts`, a `motion::glide` spring per row) to open the slot it targets and close the place it left, with no insertion marker. The order is Oxyde's own, kept in `AppConfig::pinned_order`; the system file manager keeps its order, and folders missing from Oxyde's list follow at the end in the system's order. The Windows taskbar menu lists the pinned folders.

## Favorites

Favorites are Oxyde's own list of folders, apart from the pinned folders: no system file manager shares them (Nautilus's starred files belong to its indexer). `AppConfig::favorites` keeps them in their order, `favorites_collapsed` whether their entry is folded; a reset of the preferences keeps both. A folder can be pinned and a favorite at once.

The sidebar's places read, from the top: the home folder, the Favorites entry, the Pinned entry (Lucide `pin`, `sidebar-pinned`), then the cloud drives. Both entries show only while their list has folders, fold and unfold it on a click, and once folded open its menu once the pointer rests on them (`favorite_row::render_header`, `toggle_place_list_expanded`); their folders follow one chevron's width in. `favorites_collapsed` and `pinned_collapsed` keep their state, and survive a reset of the preferences. The rail shows the same order, each entry as a button opening its menu.

- **Adding and removing** (`app/favorites.rs`): « Add to Favorites » or « Remove from Favorites » follows the pinning entry in a folder's menu, in the file list (every folder selected) and in the sidebar's tree. A folder qualifies when reached by its path: not one inside an archive, nor the trash or the network. A favorite's menu is a pinned folder's, its removal taking it out of the favorites.
- **Sidebar**: the Favorites entry (Lucide `star`) follows the home folder. Unfolded, the favorites reorder by dragging as the pinned folders do (`PinnedReorder::list`), each list on its own. In the rail, its button opens a menu of them as the pinned folders' button does; neither button has a tooltip, their menu being headed with the list's name in the settings' section style; folded in the expanded sidebar, either entry opens the same menu beside the sidebar once the pointer rests on it, while a click still unfolds it. One of these menus is open at a time (`pinned_rail_open`, shown through `shown_place_menu`).
- **Missing folders**: `check_favorites` looks for them off the UI thread with the quick access refresh, one check at a time since a dead share can hold it. A folder deleted, or on an unplugged drive, stays listed but unavailable: dimmed, its tooltip says why, it opens nothing and takes no drop; its menu offers only the removal, and it still reorders. A folder that refuses access counts as present.
- **File chooser**: a main window in chooser mode, its sidebar shows the favorites as the main one does (`WorkspaceState::chooser_places`). An application that hides the pinned folders hides the favorites too.

## Home folder

The home folder heads the places on every system, above the favorites and the pinned folders, as in Nautilus, with the Lucide `house` icon, in the expanded sidebar and in the rail; it cannot be unpinned. An item with no name designates it, and the interface names it in the chosen language (`sidebar-home`).

## Cloud drives on Windows

`Platform::cloud_sync_roots` reads the Windows Explorer sync root registrations in the background. It uses the current user's SID to find the registered folder, resolves the display name from the registration, and shows each existing folder once after the pinned folders, above Drives. The sidebar refresh picks up newly registered roots. The Cloud drives setting also recognizes the former `show_onedrive` preference.

Within these folders, Cloud Files reports local availability and whether placeholders are in sync. Oxyde offers offline and online-only actions when the Windows Shell publishes the corresponding commands. Providers that expose a mounted volume appear under Drives. A client that exposes only an ordinary folder without a sync root registration can be pinned manually.

## Behavior outside Windows

- Opening waits for `xdg-open`'s verdict (3 s at most): a failure shows as on Windows; past that, the process is reaped in the background.
- `show_properties_dialog` does nothing: Oxyde's Properties window serves Linux.

## Pitfalls

- Respect `XDG_CONFIG_HOME` as soon as a feature writes a desktop file: the isolated test profile then protects real data with no other precaution.
- GNOME identifies a file by content: testing an open failure takes a binary file, not just an unknown extension.
