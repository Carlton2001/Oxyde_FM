//! The parts of a main window that are drawn again only when what they read changes: while a
//! list scrolls or the pointer moves over it, the bars and the sidebar stay as they were.
use crate::app::OxydeApp;
use crate::workspace::PaneState;
use gpui::prelude::*;
use gpui::*;

/// Draws a part. Kept from the first frame that shows it, it holds nothing that changes: it
/// reads the rest from the application.
type Draw = dyn Fn(&mut OxydeApp, &mut Window, &mut Context<OxydeApp>) -> AnyElement;

/// A part as a view of its own. What GPUI redraws by itself, such as a hovered button or a
/// scrolled list, is notified to it alone; anything else goes through the application.
struct Section {
    app: Entity<OxydeApp>,
    draw: Box<Draw>,
}

impl Render for Section {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(self.app.update(cx, |app, cx| (self.draw)(app, window, cx)))
    }
}

impl OxydeApp {
    /// The part `name` of the window being drawn, in `place`, which must give its size: what a
    /// part holds is not laid out again to know it.
    pub(in crate::app) fn section(
        &self,
        name: impl Into<ElementId>,
        place: Div,
        window: &mut Window,
        cx: &mut Context<Self>,
        draw: impl Fn(&mut Self, &mut Window, &mut Context<Self>) -> AnyElement + 'static,
    ) -> Div {
        let app = cx.entity();
        let section = window.with_global_id(name.into(), |id, window| {
            window.with_element_state(id, |section: Option<Entity<Section>>, _| {
                let section = section.unwrap_or_else(|| {
                    cx.new(|_| Section {
                        app,
                        draw: Box::new(draw),
                    })
                });
                (section.clone(), section)
            })
        });
        // A drag changes the application at each frame, not always with a notification.
        if self.drag_target.is_some() || cx.has_active_drag() {
            place.child(section)
        } else {
            place.child(section.cached(StyleRefinement::default().size_full()))
        }
    }

    /// The part `name` of the pane `pane_id`, drawn while the pane is there.
    pub(super) fn pane_section(
        &self,
        name: &str,
        pane_id: &str,
        place: Div,
        window: &mut Window,
        cx: &mut Context<Self>,
        draw: impl Fn(&Self, &PaneState, Entity<Self>, &mut Window, &mut Context<Self>) -> AnyElement
            + 'static,
    ) -> Div {
        let (id, app) = (pane_id.to_owned(), cx.entity());
        self.section(
            SharedString::from(format!("pane-{name}-{pane_id}")),
            place,
            window,
            cx,
            move |this, window, cx| match this.state.find_pane(&id) {
                Some(pane) => draw(this, pane, app.clone(), window, cx),
                None => Empty.into_any_element(),
            },
        )
    }
}
