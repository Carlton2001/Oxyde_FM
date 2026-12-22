//! Oxyde's own order for pinned folders, kept apart from the system file
//! manager's order, and the sidebar gesture that reorders them and the favorites.
use super::OxydeApp;
use gpui::*;
use oxyde_platform_api::models::QuickAccessItem;

/// Pointer travel, in pixels, that turns a press into a move, as for tabs.
const DRAG_THRESHOLD: f32 = 4.0;

/// The sidebar's lists of folders the user orders: a folder can be in both, and
/// each reorders on its own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PlaceList {
    Pinned,
    Favorites,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct PinnedReorder {
    pub(crate) list: PlaceList,
    pub(crate) path: String,
    /// Row the folder would land next to, and whether it goes after it; `None` until
    /// the pointer moves.
    pub(crate) target: Option<(String, bool)>,
    /// Window position of the pointer, where the floating row follows it.
    pub(crate) pointer: Point<Pixels>,
}

/// Saved paths first, in their saved order; others keep the system order after them.
pub(crate) fn apply_order(items: Vec<QuickAccessItem>, order: &[String]) -> Vec<QuickAccessItem> {
    let mut items: Vec<(usize, QuickAccessItem)> = items
        .into_iter()
        .map(|item| {
            (
                order
                    .iter()
                    .position(|path| *path == item.path)
                    .unwrap_or(usize::MAX),
                item,
            )
        })
        .collect();
    items.sort_by_key(|(rank, _)| *rank);
    items.into_iter().map(|(_, item)| item).collect()
}

/// Moves `path` before or after `target`, or returns `None` when nothing changes.
pub(crate) fn moved(
    items: &[QuickAccessItem],
    path: &str,
    target: &str,
    after: bool,
) -> Option<Vec<QuickAccessItem>> {
    if path == target {
        return None;
    }
    let mut moved = items.to_vec();
    let from = moved.iter().position(|item| item.path == path)?;
    let item = moved.remove(from);
    let to = moved.iter().position(|item| item.path == target)? + usize::from(after);
    moved.insert(to, item);
    (to != from).then_some(moved)
}

/// Absent folders kept in the saved order: unpinned ones are never told apart.
const MAX_ABSENT: usize = 64;

/// The saved order once `shown` was reordered: a folder saved but absent for now (an
/// unplugged drive's) keeps its place after the folder it followed.
pub(crate) fn merged_order(saved: &[String], shown: &[String]) -> Vec<String> {
    let mut order = shown.to_vec();
    let mut absent = 0;
    for (index, path) in saved.iter().enumerate() {
        if order.contains(path) {
            continue;
        }
        absent += 1;
        if absent > MAX_ABSENT {
            break;
        }
        let place = saved[..index]
            .iter()
            .rev()
            .find_map(|before| order.iter().position(|known| known == before))
            .map_or(0, |position| position + 1);
        order.insert(place, path.clone());
    }
    order
}

impl OxydeApp {
    pub(crate) fn press_pinned(&mut self, list: PlaceList, path: String, pointer: Point<Pixels>) {
        self.pinned_press = Some((list, path, pointer));
    }

    /// The folders of `list`, in their order.
    pub(crate) fn place_list(&self, list: PlaceList) -> &[QuickAccessItem] {
        match list {
            PlaceList::Pinned => &self.places.pinned_items,
            PlaceList::Favorites => &self.places.favorites.items,
        }
    }

    /// Starts the reorder once the pressed folder has moved far enough.
    pub(crate) fn drag_pinned(&mut self, pointer: Point<Pixels>, cx: &mut Context<Self>) {
        let Some((_, _, origin)) = &self.pinned_press else {
            return;
        };
        let travel = pointer - *origin;
        if travel.x.as_f32().hypot(travel.y.as_f32()) < DRAG_THRESHOLD {
            return;
        }
        let Some((list, path, _)) = self.pinned_press.take() else {
            return;
        };
        self.pinned_reorder = Some(PinnedReorder {
            list,
            path,
            target: None,
            pointer,
        });
        cx.notify();
    }

    /// Ends a press or a reorder in `list` whose folder left it, or the layer would stay.
    pub(crate) fn drop_vanished_press(&mut self, list: PlaceList) {
        let present =
            |this: &Self, path: &str| this.place_list(list).iter().any(|item| item.path == path);
        if self
            .pinned_press
            .as_ref()
            .is_some_and(|(pressed, path, _)| *pressed == list && !present(self, path))
        {
            self.pinned_press = None;
        }
        if self
            .pinned_reorder
            .as_ref()
            .is_some_and(|reorder| reorder.list == list && !present(self, &reorder.path))
        {
            self.pinned_reorder = None;
        }
    }

    pub(crate) fn move_pinned_reorder(
        &mut self,
        pointer: Point<Pixels>,
        target: Option<(String, bool)>,
        cx: &mut Context<Self>,
    ) {
        if let Some(reorder) = &mut self.pinned_reorder {
            reorder.pointer = pointer;
            // Over its own slot too: the room stays open and releasing changes nothing.
            reorder.target = target;
            cx.notify();
        }
    }

    /// Ends the press or the reorder; `commit` applies the hovered position.
    pub(crate) fn release_pinned(&mut self, commit: bool, cx: &mut Context<Self>) {
        self.pinned_press = None;
        let Some(reorder) = self.pinned_reorder.take() else {
            return;
        };
        cx.notify();
        let Some((target, after)) = reorder.target.filter(|_| commit) else {
            return;
        };
        let Some(items) = moved(self.place_list(reorder.list), &reorder.path, &target, after)
        else {
            return;
        };
        let shown: Vec<String> = items.iter().map(|item| item.path.clone()).collect();
        match reorder.list {
            PlaceList::Pinned => {
                self.config.pinned_order = merged_order(&self.config.pinned_order, &shown);
                self.places.pinned_items = items;
                self.refresh_system_menus(cx);
            }
            // Oxyde keeps the favorites themselves: their order is the list.
            PlaceList::Favorites => {
                self.config.favorites = shown;
                self.places.favorites.items = items;
            }
        }
        self.refresh_sidebars();
        self.save_preferences(cx);
    }
}

#[cfg(test)]
#[path = "pinned_order/tests/order.rs"]
mod tests;
