//! Clicks of controls whose window handles Space and Enter itself.
use gpui::{App, ClickEvent, StatefulInteractiveElement, Window};

pub(crate) trait PointerClickExt: StatefulInteractiveElement + Sized {
    /// `on_click` without the click that GPUI adds when Space or Enter is released on the
    /// focused element: it would undo what the window did when the key was pressed.
    fn on_pointer_click(
        self,
        listener: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
    ) -> Self {
        self.on_click(move |event, window, cx| {
            if !event.is_keyboard() {
                listener(event, window, cx);
            }
        })
    }
}

impl<E: StatefulInteractiveElement> PointerClickExt for E {}
