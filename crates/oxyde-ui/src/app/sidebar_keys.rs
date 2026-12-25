//! The sidebar from the keyboard, as Nautilus's: the arrows move an outlined cursor
//! over its entries, Enter or Space opens one, Right unfolds and Left folds or goes up
//! to the entry holding it, Menu or Shift+F10 opens its menu.
use super::{OxydeApp, PlaceList};
use crate::components::sidebar::{sidebar_item_height, visible_sidebar_items, LIST_PADDING};
use crate::shortcuts::Command;
use crate::workspace::SidebarItem;
use gpui::*;

/// What Page Up and Page Down move by.
const PAGE: usize = 10;

/// An entry's identity across renders, which a folded or unfolded tree keeps.
pub(crate) fn item_key(item: &SidebarItem) -> Option<String> {
    Some(match item {
        SidebarItem::Header => return None,
        SidebarItem::Pinned { item } | SidebarItem::CloudRoot { item } => {
            format!("place:{}", item.path)
        }
        SidebarItem::Linux { .. } => "linux".into(),
        SidebarItem::Favorites { .. } => "favorites".into(),
        SidebarItem::PinnedGroup { .. } => "pinned".into(),
        SidebarItem::Favorite { item, .. } => format!("favorite:{}", item.path),
        SidebarItem::Drive { drive, .. } => format!("drive:{}", drive.path),
        SidebarItem::Volume { volume } => format!("volume:{}", volume.id),
        SidebarItem::Directory { node, .. } => format!("directory:{}", node.path),
    })
}

/// An entry of the rail's pinned or favorites list, apart from the tree's entries.
fn place_list_key(list: PlaceList, path: &str) -> String {
    match list {
        PlaceList::Pinned => format!("pinned-list:{path}"),
        PlaceList::Favorites => format!("favorites-list:{path}"),
    }
}

/// The location an entry opens, if it opens one.
fn location(item: &SidebarItem) -> Option<String> {
    match item {
        SidebarItem::Pinned { item }
        | SidebarItem::CloudRoot { item }
        | SidebarItem::Favorite { item, .. } => Some(item.path.clone()),
        SidebarItem::Drive { drive, .. } => Some(drive.path.clone()),
        SidebarItem::Directory { node, .. } => Some(node.path.clone()),
        SidebarItem::Linux { .. } => Some(crate::platform::WSL_ROOT.to_string()),
        _ => None,
    }
}

/// Where an entry sits in the tree: the folders by depth under their drive, the
/// places of a group under its head.
fn level(item: &SidebarItem) -> usize {
    match item {
        SidebarItem::Directory { depth, .. } => depth + 1,
        SidebarItem::Favorite { .. } => 1,
        _ => 0,
    }
}

impl OxydeApp {
    fn shown_sidebar_items(&self) -> Vec<SidebarItem> {
        visible_sidebar_items(
            &self.state.sidebar_items,
            self.show_hidden,
            self.show_system,
            self.show_network(),
        )
        .cloned()
        .collect()
    }

    /// The row the keyboard is on among `items`, while the sidebar holds the keyboard.
    pub(crate) fn sidebar_keyboard_row(
        &self,
        items: &[SidebarItem],
        window: &Window,
    ) -> Option<usize> {
        if !crate::elements::focus_ring::keyboard_focused(&self.regions.sidebar, window) {
            return None;
        }
        let cursor = self.regions.sidebar_cursor.as_deref()?;
        items
            .iter()
            .position(|item| item_key(item).as_deref() == Some(cursor))
    }

    /// The row among `items` whose menu is open, marked as the keyboard's entry since a
    /// right click does not select it: selecting a sidebar entry opens it.
    pub(crate) fn sidebar_menu_row(&self, items: &[SidebarItem]) -> Option<usize> {
        let key = self.sidebar_menu_key()?;
        items
            .iter()
            .position(|item| item_key(item).as_deref() == Some(key))
    }

    /// Whether the open menu is `item`'s, for the rail's entries.
    pub(crate) fn sidebar_menu_on(&self, item: &SidebarItem) -> bool {
        self.sidebar_menu_key()
            .is_some_and(|key| item_key(item).as_deref() == Some(key))
    }

    /// Whether the open menu is that of `path` in the rail's list of `list`.
    pub(crate) fn place_list_menu_on(&self, list: PlaceList, path: &str) -> bool {
        self.sidebar_menu_key() == Some(place_list_key(list, path).as_str())
    }

    /// The key of the entry whose menu is the one open, by its scroll handle.
    fn sidebar_menu_key(&self) -> Option<&str> {
        let (key, handle) = self.regions.sidebar_menu.as_ref()?;
        let menu = self.context_menus.first()?;
        std::rc::Rc::ptr_eq(&menu.scroll_handle.0, &handle.0).then_some(key.as_str())
    }

    /// Remembers `item` as the entry of the menu scrolled by `handle`.
    pub(crate) fn mark_sidebar_menu(
        &mut self,
        item: &SidebarItem,
        handle: &UniformListScrollHandle,
    ) {
        self.regions.sidebar_menu = item_key(item).map(|key| (key, handle.clone()));
    }

    /// Remembers `path` of the rail's list of `list` as the entry of the menu
    /// scrolled by `handle`.
    pub(crate) fn mark_place_list_menu(
        &mut self,
        list: PlaceList,
        path: &str,
        handle: &UniformListScrollHandle,
    ) {
        self.regions.sidebar_menu = Some((place_list_key(list, path), handle.clone()));
    }

    /// Puts the cursor on the entry of the folder shown when it has none, or lost it.
    pub(super) fn settle_sidebar_cursor(&mut self) {
        let items = self.shown_sidebar_items();
        let known = |key: &str| {
            items
                .iter()
                .any(|item| item_key(item).as_deref() == Some(key))
        };
        if self.regions.sidebar_cursor.as_deref().is_some_and(known) {
            return;
        }
        let shown = self
            .state
            .find_pane(&self.state.active_pane_id)
            .map(|pane| pane.active_tab().path.clone());
        let selected = shown.and_then(|shown| {
            items.iter().find(|item| {
                location(item).is_some_and(|path| crate::paths::paths_match(&path, &shown))
            })
        });
        self.regions.sidebar_cursor = selected
            .or_else(|| items.iter().find(|item| item_key(item).is_some()))
            .and_then(item_key);
    }

    /// A key on the sidebar; true when it took it.
    pub(super) fn sidebar_key(
        &mut self,
        keystroke: &Keystroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if Command::find(keystroke) == Some(Command::ContextMenu) {
            self.open_sidebar_menu(window, cx);
            return true;
        }
        if keystroke.modifiers.modified() {
            return false;
        }
        self.settle_sidebar_cursor();
        let items = self.shown_sidebar_items();
        let Some(current) = self.regions.sidebar_cursor.as_deref().and_then(|cursor| {
            items
                .iter()
                .position(|item| item_key(item).as_deref() == Some(cursor))
        }) else {
            return false;
        };
        let entries: Vec<usize> = (0..items.len())
            .filter(|index| item_key(&items[*index]).is_some())
            .collect();
        let at = entries
            .iter()
            .position(|index| *index == current)
            .unwrap_or(0);
        let last = entries.len().saturating_sub(1);
        let target = match keystroke.key.as_str() {
            "up" => Some(entries[at.saturating_sub(1)]),
            "down" => Some(entries[(at + 1).min(last)]),
            "pageup" => Some(entries[at.saturating_sub(PAGE)]),
            "pagedown" => Some(entries[(at + PAGE).min(last)]),
            "home" => entries.first().copied(),
            "end" => entries.last().copied(),
            "enter" | "space" => {
                self.activate_sidebar_item(&items[current], cx);
                None
            }
            "right" => {
                if self.sidebar_unfolds(&items[current], cx) {
                    None
                } else {
                    // Unfolded: down to its first entry.
                    items
                        .get(current + 1)
                        .filter(|next| level(next) > level(&items[current]))
                        .map(|_| current + 1)
                }
            }
            "left" => {
                if self.sidebar_folds(&items[current], cx) {
                    None
                } else {
                    // Folded or a leaf: up to the entry holding it.
                    let own = level(&items[current]);
                    (own > 0)
                        .then(|| {
                            (0..current).rev().find(|index| {
                                item_key(&items[*index]).is_some() && level(&items[*index]) < own
                            })
                        })
                        .flatten()
                }
            }
            _ => return false,
        };
        if let Some(target) = target {
            self.regions.sidebar_cursor = item_key(&items[target]);
            self.reveal_sidebar_row(&items, target);
        }
        cx.notify();
        true
    }

    /// Enter on an entry does what a click does: opens its location, unfolds a group,
    /// mounts a volume.
    fn activate_sidebar_item(&mut self, item: &SidebarItem, cx: &mut Context<Self>) {
        match item {
            SidebarItem::Favorites { .. } => {
                self.toggle_place_list_expanded(PlaceList::Favorites, cx)
            }
            SidebarItem::PinnedGroup { .. } => {
                self.toggle_place_list_expanded(PlaceList::Pinned, cx)
            }
            SidebarItem::Volume { volume } => {
                self.mount_volume(volume.id.clone(), super::AfterMount::Open, cx)
            }
            _ => {
                if let Some(path) = location(item) {
                    self.sidebar_selected_path = Some(path.clone());
                    let pane = self.state.active_pane_id.clone();
                    self.navigate_to(&pane, path, cx);
                }
            }
        }
    }

    /// Unfolds a folded entry that has some; true when it did.
    fn sidebar_unfolds(&mut self, item: &SidebarItem, cx: &mut Context<Self>) -> bool {
        match item {
            SidebarItem::Favorites { is_expanded: false } => {
                self.toggle_place_list_expanded(PlaceList::Favorites, cx)
            }
            SidebarItem::PinnedGroup { is_expanded: false } => {
                self.toggle_place_list_expanded(PlaceList::Pinned, cx)
            }
            SidebarItem::Linux { is_expanded: false } => {
                self.toggle_sidebar_path(crate::platform::WSL_ROOT.to_string(), cx)
            }
            SidebarItem::Drive {
                drive,
                is_expanded: false,
            } if self.drive_has_folders(&drive.path) => {
                self.toggle_sidebar_path(drive.path.clone(), cx)
            }
            SidebarItem::Directory {
                node,
                is_expanded: false,
                ..
            } if node.has_subdirs => self.toggle_sidebar_path(node.path.clone(), cx),
            _ => return false,
        }
        true
    }

    /// Folds an unfolded entry; true when it did.
    fn sidebar_folds(&mut self, item: &SidebarItem, cx: &mut Context<Self>) -> bool {
        match item {
            SidebarItem::Favorites { is_expanded: true } => {
                self.toggle_place_list_expanded(PlaceList::Favorites, cx)
            }
            SidebarItem::PinnedGroup { is_expanded: true } => {
                self.toggle_place_list_expanded(PlaceList::Pinned, cx)
            }
            SidebarItem::Linux { is_expanded: true } => {
                self.toggle_sidebar_path(crate::platform::WSL_ROOT.to_string(), cx)
            }
            SidebarItem::Drive {
                drive,
                is_expanded: true,
            } => self.toggle_sidebar_path(drive.path.clone(), cx),
            SidebarItem::Directory {
                node,
                is_expanded: true,
                ..
            } => self.toggle_sidebar_path(node.path.clone(), cx),
            _ => return false,
        }
        true
    }

    /// Whether a drive's tree has a folder to show, as its chevron tells.
    fn drive_has_folders(&self, path: &str) -> bool {
        if crate::platform::platform().is_portable_path(path) {
            return true;
        }
        self.places.sidebar_nodes.get(path).is_some_and(|nodes| {
            nodes.iter().any(|node| {
                (self.show_hidden || !node.is_hidden) && (self.show_system || !node.is_system)
            })
        })
    }

    /// Menu and Shift+F10 open the menu of the cursor's entry under it, as a right click
    /// does over it.
    fn open_sidebar_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settle_sidebar_cursor();
        let items = self.shown_sidebar_items();
        let Some(index) = self.regions.sidebar_cursor.as_deref().and_then(|cursor| {
            items
                .iter()
                .position(|item| item_key(item).as_deref() == Some(cursor))
        }) else {
            return;
        };
        self.reveal_sidebar_row(&items, index);
        let scroll = self.sidebar_scroll.0.borrow().base_handle.clone();
        let bounds = scroll.bounds();
        let padding = crate::scale::rem_pixels(LIST_PADDING).as_f32();
        let bottom = padding + items[..=index].iter().map(sidebar_item_height).sum::<f32>();
        let position = point(
            bounds.left() + px(crate::scale::logical(32.0)),
            (bounds.top() + scroll.offset().y + px(bottom)).min(bounds.bottom()),
        );
        let item = items[index].clone();
        let handle = cx.entity();
        // The menu reads this view, which is being updated now.
        window.defer(cx, move |_, cx| {
            crate::components::sidebar::open_item_menu(&item, handle, position, cx)
        });
    }

    /// Scrolls the sidebar so that row `index` of `items` shows whole.
    fn reveal_sidebar_row(&self, items: &[SidebarItem], index: usize) {
        let scroll = self.sidebar_scroll.0.borrow().base_handle.clone();
        let viewport = scroll.bounds().size.height.as_f32();
        if viewport <= 0.0 {
            return;
        }
        let padding = crate::scale::rem_pixels(LIST_PADDING).as_f32();
        let top = padding + items[..index].iter().map(sidebar_item_height).sum::<f32>();
        let bottom = top + sidebar_item_height(&items[index]);
        let offset = -scroll.offset().y.as_f32();
        let next = if top < offset {
            top - padding
        } else if bottom > offset + viewport {
            bottom + padding - viewport
        } else {
            return;
        };
        scroll.set_offset(point(scroll.offset().x, px(-next.max(0.0))));
    }
}
