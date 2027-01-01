//! The place of every list, kept while the interface or the cards change size.
use super::OxydeApp;
use crate::scale::logical;
use crate::workspace::Place;
use gpui::{point, px, Context, Size};

/// What one window shows, before the change.
struct Places {
    window: Size<f32>,
    /// The sidebar's offset, in lengths of the scale.
    sidebar: f32,
    /// By tab, hidden ones included, in the order of the panes: its place, and whether its
    /// cursor shows.
    tabs: Vec<(Option<Place>, bool)>,
}

impl OxydeApp {
    /// Runs `change`, which gives the rows or the cards another size. Every list of every
    /// window then shows at its top what it showed, or the cursor if it was in view.
    pub(crate) fn keep_places(&mut self, cx: &mut Context<Self>, change: impl FnOnce(&mut Self)) {
        let mut places = Vec::new();
        self.for_each_main_window(cx, |this, _| places.push(this.places_shown()));
        change(self);
        let mut places = places.into_iter();
        self.for_each_main_window(cx, |this, _| {
            if let Some(places) = places.next() {
                this.show_places(places);
            }
        });
    }

    fn places_shown(&self) -> Places {
        let (sizes, _) = self.measure_panes();
        let mut tabs = Vec::new();
        self.state.layout.visit_panes(&mut |pane| {
            let width = sizes.get(&pane.id).map_or(0.0, |size| size.width);
            for (index, tab) in pane.tabs.iter().enumerate() {
                // The copies of a duplicates tab only have a part of the pane.
                let shown = index == pane.active_tab_index && !tab.is_duplicates();
                tabs.push((tab.place_shown(width), shown && tab.cursor_in_view(width)));
            }
        });
        let sidebar = self.sidebar_scroll.0.borrow().base_handle.offset().y;
        Places {
            window: self.fitted_window(),
            sidebar: sidebar.as_f32() / logical(1.0),
            tabs,
        }
    }

    fn show_places(&mut self, places: Places) {
        self.fit_lists(places.window);
        self.sync_layout_sizes(false);
        let mut tabs = places.tabs.into_iter();
        self.state.layout.visit_panes(&mut |pane| {
            let size = self.pane_sizes.get(&pane.id).copied().unwrap_or_default();
            for tab in &pane.tabs {
                let Some((place, cursor)) = tabs.next() else {
                    return;
                };
                if let Some(place) = place {
                    tab.show_place(place, size.width);
                }
                if cursor {
                    tab.keep_cursor_visible(size);
                }
            }
        });
        let scroll = &self.sidebar_scroll.0.borrow().base_handle;
        let sidebar = places.sidebar * logical(1.0);
        scroll.set_offset(point(scroll.offset().x, px(sidebar)));
    }
}
