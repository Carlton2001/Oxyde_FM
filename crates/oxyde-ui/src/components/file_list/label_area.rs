//! Where the icon and the name of an item were painted last: a press there drags the item,
//! elsewhere on its row or card it starts a selection rectangle, and a click on the name of
//! the selected item renames it.
use crate::app::OxydeApp;
use gpui::*;
use std::cell::Cell;
use std::rc::Rc;

#[derive(Clone, Default)]
pub(super) struct LabelArea(Rc<Cell<(Bounds<Pixels>, Bounds<Pixels>)>>);

impl LabelArea {
    pub(super) fn set(&self, icon: Bounds<Pixels>, name: Bounds<Pixels>) {
        self.0.set((icon, name));
    }

    /// Tells the view that a press on the item is on its label, before it reads the press.
    pub(super) fn note_press(&self, event: &MouseDownEvent, view: &mut OxydeApp) {
        let (icon, name) = self.0.get();
        if icon.contains(&event.position) || name.contains(&event.position) {
            view.mark_item_label_press();
        }
    }

    /// Whether a click started and ended on the name.
    pub(super) fn name_clicked(&self, event: &ClickEvent) -> bool {
        let (_, name) = self.0.get();
        matches!(event, ClickEvent::Mouse(click)
            if name.contains(&click.down.position) && name.contains(&click.up.position))
    }
}
