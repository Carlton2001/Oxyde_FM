//! The bar that narrows what a search found by what no column of its list filters: a text and
//! the folders left out. Quick and advanced searches show it over their list, duplicates over
//! their groups.
mod filters;
mod folders;

use crate::app::results::FolderTree;
use crate::app::OxydeApp;
use crate::workspace::TabState;
use gpui::prelude::*;
use gpui::*;

/// The search whose results the bar narrows, for its parts to share.
pub(crate) struct ResultsBar<'a> {
    app: &'a OxydeApp,
    tab: &'a TabState,
    tree: &'a FolderTree,
    pane_id: &'a str,
    handle: Entity<OxydeApp>,
    /// What a press on the bar gives the keyboard to, unless a field in it took it.
    keyboard: FocusHandle,
}

impl<'a> ResultsBar<'a> {
    /// `None` until the tab has results to narrow.
    pub(crate) fn new(
        app: &'a OxydeApp,
        tab: &'a TabState,
        pane_id: &'a str,
        handle: Entity<OxydeApp>,
        keyboard: FocusHandle,
    ) -> Option<Self> {
        Some(Self {
            app,
            tab,
            tree: tab.folder_tree()?,
            pane_id,
            handle,
            keyboard,
        })
    }

    pub(crate) fn render(&self, cx: &App) -> Div {
        div()
            .flex_none()
            .flex()
            .flex_col()
            .child(filters::render(self, cx))
            .children(filters::ignored(self, cx))
            .when(self.tree.is_open(), |bar| {
                bar.child(folders::render(self, cx))
            })
    }

    fn takes_keyboard<E: InteractiveElement>(&self, part: E) -> E {
        let (handle, pane) = (self.handle.clone(), self.pane_id.to_owned());
        let keyboard = self.keyboard.clone();
        part.on_any_mouse_down(move |_, window, cx| {
            handle.update(cx, |this, cx| this.activate_pane(&pane, cx));
            if !window.default_prevented() {
                window.focus(&keyboard, cx);
                window.prevent_default();
            }
        })
    }

    fn id(&self, part: &str) -> SharedString {
        SharedString::from(format!("results-{part}-{}", self.pane_id))
    }
}
