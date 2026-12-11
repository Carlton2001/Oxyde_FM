//! Keep GPUI's hover detection and delay, but present the result in its owned surface.
use gpui::*;

pub(crate) trait NativeTooltipExt: StatefulInteractiveElement + Sized {
    fn native_tooltip(self, builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self {
        self.tooltip(move |window, cx| {
            let view = builder(window, cx);
            let view = super::hover::native_window::proxy(view, Window::window_handle(window), cx);
            cx.new(|_| UnderMenu { view: Some(view) }).into()
        })
    }

    /// Place the tooltip below this element; it no longer follows the pointer.
    fn fixed_tooltip(self, builder: impl Fn(&mut Window, &mut App) -> AnyView + 'static) -> Self
    where
        Self: ParentElement,
    {
        let bounds = std::rc::Rc::new(std::cell::Cell::new(Bounds::<Pixels>::default()));
        let measured = bounds.clone();
        self.native_tooltip(super::Tooltip::anchored(builder, bounds))
            .child(
                canvas(move |rect, _, _| measured.set(rect), |_, _, _, _| {})
                    .absolute()
                    .left_0()
                    .top_0()
                    .size_full(),
            )
    }
}
impl<T: StatefulInteractiveElement> NativeTooltipExt for T {}

/// A control's tooltip, which a menu open in its window hides until the pointer leaves the
/// control, as under Windows' and GTK's menus: the menu stands for its button's tooltip.
/// A menu opened from the keyboard hides one already shown.
struct UnderMenu {
    view: Option<AnyView>,
}
impl Render for UnderMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if crate::ui::components::popup::covers_tooltips(window, cx) {
            // Released, its surface closes.
            self.view = None;
        }
        match &self.view {
            Some(view) => view.clone().into_any_element(),
            None => Empty.into_any_element(),
        }
    }
}
