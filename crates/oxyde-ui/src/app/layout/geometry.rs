use crate::app::OxydeApp;
use crate::components::title_bar::titlebar_h;
use crate::scale::logical;
use crate::workspace::{LayoutAxis, LayoutNode};
use gpui::Size;
use std::collections::HashMap;

// Match the split containers' flex basis and equal flex growth. Separators
// overlap their neighbours, so they do not consume space on either axis.
fn collect_sizes(
    node: &LayoutNode,
    size: Size<f32>,
    panes: &mut HashMap<String, Size<f32>>,
    splits: &mut HashMap<String, f32>,
) {
    match node {
        LayoutNode::Pane(pane) => {
            panes.insert(pane.id.clone(), size);
        }
        LayoutNode::Split {
            id,
            axis,
            children,
            weights,
        } => {
            let total: f32 = weights.iter().sum();
            let denominator = total.max(0.1);
            let growth = (1.0 - total / denominator) / children.len().max(1) as f32;
            splits.insert(
                id.clone(),
                match axis {
                    LayoutAxis::Horizontal => size.width,
                    LayoutAxis::Vertical => size.height,
                },
            );
            for (child, weight) in children.iter().zip(weights) {
                let fraction = weight / denominator + growth;
                let child_size = match axis {
                    LayoutAxis::Horizontal => Size {
                        width: size.width * fraction,
                        ..size
                    },
                    LayoutAxis::Vertical => Size {
                        height: size.height * fraction,
                        ..size
                    },
                };
                collect_sizes(child, child_size, panes, splits);
            }
        }
    }
}

impl OxydeApp {
    /// The height of the panes: the content under the title bar, less the actions bar
    /// over them. The sidebar beside them keeps the whole `list_height`.
    pub(crate) fn panes_height(&self) -> f32 {
        (self.list_height - self.action_bar_height()).max(1.0)
    }

    /// Gives the panes what the title bar and the sidebar leave of a window this large.
    pub(in crate::app) fn fit_lists(&mut self, window: Size<f32>) {
        self.list_width = (window.width - self.sidebar_display_width() - logical(1.0)).max(1.0);
        self.list_height = (window.height - titlebar_h()).max(1.0);
    }

    /// The size of the window `fit_lists` was last given.
    pub(in crate::app) fn fitted_window(&self) -> Size<f32> {
        Size {
            width: self.list_width + self.sidebar_display_width() + logical(1.0),
            height: self.list_height + titlebar_h(),
        }
    }

    /// The sizes of the panes and of the splits, from the window's and the split weights.
    pub(in crate::app) fn measure_panes(
        &self,
    ) -> (HashMap<String, Size<f32>>, HashMap<String, f32>) {
        let mut panes = HashMap::new();
        let mut splits = HashMap::new();
        collect_sizes(
            &self.state.layout,
            Size {
                width: self.list_width,
                height: self.panes_height(),
            },
            &mut panes,
            &mut splits,
        );
        (panes, splits)
    }

    /// The viewport and split weights are available before rendering. Derive
    /// pane geometry now instead of painting with the preceding frame's sizes.
    /// `resized`, the cursor is kept in view in the panes whose height changed.
    pub(in crate::app) fn sync_layout_sizes(&mut self, resized: bool) {
        let (panes, splits) = self.measure_panes();
        for (id, size) in &panes {
            let previous = self.pane_sizes.get(id);
            if resized && previous.is_some_and(|old| (old.height - size.height).abs() > 1.0) {
                // The copies of a duplicates tab only have a part of the pane.
                if let Some(pane) = self
                    .state
                    .find_pane_mut(id)
                    .filter(|pane| !pane.active_tab().is_duplicates())
                {
                    pane.active_tab_mut().keep_cursor_visible(*size);
                }
            }
            if previous.is_none_or(|old| (old.width - size.width).abs() > 1.0) {
                if let Some(pane) = self.state.find_pane(id) {
                    // Prepaint clamps the offset to this frame's maximum: the breadcrumb
                    // ends on the blank after its final segment, shown whole.
                    pane.active_tab()
                        .breadcrumb_scroll
                        .set_offset(gpui::point(gpui::px(f32::MIN), gpui::px(0.0)));
                }
            }
        }
        self.pane_sizes = panes;
        self.split_sizes = splits;
    }
}
