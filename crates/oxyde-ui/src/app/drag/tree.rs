//! Folders of the directory tree open under a drag that rests on them, as tabs activate.
use super::super::OxydeApp;
use gpui::*;

/// A collapsed tree folder waiting for the drag; dropping it cancels its timer.
pub(crate) struct DragTreeExpand {
    path: String,
    _timer: Task<()>,
}

impl OxydeApp {
    /// Expands the hovered tree folder once a drag has rested on it as long as on a tab.
    pub(crate) fn hover_tree_during_drag(&mut self, path: &str, cx: &mut Context<Self>) {
        if self.state.expanded_paths.contains(path) {
            self.drag_tree_expand = None;
            return;
        }
        if self
            .drag_tree_expand
            .as_ref()
            .is_some_and(|pending| pending.path == path)
        {
            return;
        }
        let expanded = path.to_owned();
        let window = self.current_window;
        let timer = cx.spawn(async move |this, cx| {
            cx.background_executor()
                .timer(super::DRAG_TAB_SWITCH_DELAY)
                .await;
            let _ = this.update(cx, |this, cx| {
                this.drag_tree_expand = None;
                if cx.has_active_drag()
                    && this.return_to_window(window)
                    && !this.state.expanded_paths.contains(&expanded)
                {
                    this.toggle_sidebar_path(expanded, cx);
                }
            });
        });
        self.drag_tree_expand = Some(DragTreeExpand {
            path: path.to_owned(),
            _timer: timer,
        });
    }

    /// Cancels a pending expansion when the drag leaves that folder.
    pub(crate) fn leave_tree_during_drag(&mut self, path: &str) {
        if self
            .drag_tree_expand
            .as_ref()
            .is_some_and(|pending| pending.path == path)
        {
            self.drag_tree_expand = None;
        }
    }
}
