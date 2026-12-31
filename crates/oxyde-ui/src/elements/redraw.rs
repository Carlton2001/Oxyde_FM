use gpui::Window;

/// Draws the current view again at the next frame, for what this one measured too late to show.
/// A refresh asked for while drawing is dropped, and a notification waits for a frame that
/// nothing requests.
pub(crate) fn at_next_frame(window: &mut Window) {
    let view = window.current_view();
    window.on_next_frame(move |_, cx| cx.notify(view));
}
