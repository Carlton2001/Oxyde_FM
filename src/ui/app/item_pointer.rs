use super::{DragTarget, OxydeApp};
use gpui::*;
use std::collections::HashSet;

pub(super) struct ItemPress {
    pane_id: String,
    position: Point<Pixels>,
    modifiers: Modifiers,
    initial_selection: std::sync::Arc<HashSet<String>>,
    on_label: bool,
}

/// What a press becomes as it moves: `Some(true)` a file drag, `Some(false)` a
/// selection rectangle, `None` undecided. As in Explorer and Dolphin, the icon and
/// the name drag the item and the rest of its row or card selects.
fn gesture(on_label: bool, modifiers: Modifiers, distance: f64, threshold: f64) -> Option<bool> {
    if on_label && !modifiers.control && !modifiers.shift {
        // Let GPUI apply its ordinary drag threshold without adding a delay.
        Some(true)
    } else {
        (distance > threshold).then_some(false)
    }
}

impl OxydeApp {
    /// Note a press on an item's icon or name, before the item's own press handler.
    pub(crate) fn mark_item_label_press(&mut self) {
        self.item_label_press = true;
    }

    /// Record the selection before mouse-down changes it, for additive rectangles.
    pub(crate) fn begin_item_press(&mut self, pane_id: &str, event: &MouseDownEvent) {
        self.item_selection_drag = false;
        let on_label = std::mem::take(&mut self.item_label_press);
        self.item_press = (event.click_count == 1
            || event.modifiers.control
            || event.modifiers.shift)
            .then(|| ItemPress {
                pane_id: pane_id.to_owned(),
                position: event.position,
                modifiers: event.modifiers,
                initial_selection: self.rectangle_initial_selection(pane_id, event.modifiers),
                on_label,
            });
    }

    /// Collapse a plain click only on release, so a press can still drag the whole group.
    pub(crate) fn finish_item_selection_click(
        &mut self,
        pane_id: &str,
        path: &str,
        event: &ClickEvent,
        cx: &mut Context<Self>,
    ) {
        let modifiers = match event {
            ClickEvent::Mouse(event) => [event.down.modifiers, event.up.modifiers],
            _ => [event.modifiers(); 2],
        };
        if self.suppress_item_selection_click
            || modifiers
                .iter()
                .any(|modifiers| modifiers.control || modifiers.shift)
        {
            return;
        }
        if let Some(pane) = self.state.find_pane_mut(pane_id) {
            let tab = pane.active_tab_mut();
            if tab.selected_paths.len() > 1 {
                tab.selected_paths.clear();
                tab.selected_paths.insert(path.to_owned());
                tab.selection_anchor = Some(path.to_owned());
                tab.keyboard_cursor = Some(path.to_owned());
                cx.notify();
            }
        }
    }

    /// Capture movements until the gesture is decided, before GPUI starts a file drag.
    pub(super) fn move_item_press(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        if let Some(press) = &self.item_press {
            let decision = gesture(
                press.on_label,
                press.modifiers,
                (event.position - press.position).magnitude(),
                crate::ui::scale::logical(4.0) as f64,
            );
            match decision {
                None => {
                    cx.stop_propagation();
                    return;
                }
                Some(true) => {
                    self.item_press = None;
                }
                Some(false) => {
                    let press = self.item_press.take().expect("pending item press");
                    self.item_selection_drag = true;
                    self.suppress_item_selection_click = true;
                    self.rename_click_candidate = None;
                    self.drag_target = Some(DragTarget::SelectionRectangle {
                        pane_id: press.pane_id,
                        start_pos: press.position,
                        current_pos: event.position,
                        modifiers: press.modifiers,
                        initial_selection: press.initial_selection,
                        covered: None,
                    });
                    cx.notify();
                }
            }
        }
        if self.item_selection_drag {
            cx.stop_propagation();
        }
    }
}

#[cfg(test)]
#[path = "item_pointer/tests/gestures.rs"]
mod tests;
