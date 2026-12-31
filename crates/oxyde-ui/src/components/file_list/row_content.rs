//! What a row of the details view shows, painted as one element. Its columns have known
//! widths: only its handlers, and what is seldom there, are left to the layout engine.
use super::cloud_status::{StatusGlyph, ICON_SIZE as STATUS_SIZE};
use super::label_area::LabelArea;
use super::presentation::SELECTION_CHECKBOX_TARGET_SIZE;
use crate::components::icons::FileGlyph;
use crate::elements::painted::{Line, Painting};
use gpui::*;

/// The padding at both sides of a cell, and the gap between the icon, the name and what
/// follows it.
pub(super) const CELL_PADDING: Rems = rems(0.5);
pub(super) const ROW_ICON: Rems = rems(1.0);
const CHEVRON_SIZE: Rems = rems(0.75);

/// What a row shows, for each part it does not leave to an element drawn over it: a system
/// icon, the field of a name being changed or a size being measured.
pub(super) struct RowContent {
    pub(super) name_width: f32,
    /// Whether the first cell starts with the selection checkbox, an element of its own.
    pub(super) checkbox: bool,
    pub(super) icon: Option<FileGlyph>,
    pub(super) name: Option<Line>,
    pub(super) status: Option<StatusGlyph>,
    /// The chevron of a folder that holds others.
    pub(super) chevron: Option<Hsla>,
    /// The other cells, with their widths.
    pub(super) columns: Vec<(f32, Option<Line>)>,
}

impl RowContent {
    pub(super) fn place(self, row: Bounds<Pixels>, area: &LabelArea, painting: &mut Painting) {
        let padding = painting.rems(CELL_PADDING);
        let width = painting.snapped(px(self.name_width));
        let cell = Bounds::new(row.origin, size(width, row.size.height));
        painting.crop(cell);

        let icon_side = painting.rems(ROW_ICON);
        let mut left = row.left() + padding;
        if self.checkbox {
            left += painting.rems(SELECTION_CHECKBOX_TARGET_SIZE) + padding;
        }
        let icon = painting.square(row, left, icon_side);
        if let Some(glyph) = self.icon {
            glyph.place(icon, painting);
        }

        let status_side = painting.rems(STATUS_SIZE);
        let chevron_side = painting.rems(CHEVRON_SIZE);
        let left = icon.right() + padding;
        let mut right = cell.right() - padding;
        if self.status.is_some() {
            right -= padding + status_side;
        }
        if self.chevron.is_some() {
            right -= padding + chevron_side;
        }
        let room = Bounds::from_corners(point(left, row.top()), point(right, row.bottom()));
        let name = self
            .name
            .map(|name| painting.text(name, room))
            .unwrap_or_default();
        // The gap before the name drags too.
        let icon = Bounds::new(icon.origin, size(icon_side + padding, icon_side));
        area.set(icon, name);

        let mut left = name.right() + padding;
        if let Some(status) = self.status {
            let bounds = painting.square(row, left, status_side);
            status.place(bounds, painting);
            left = bounds.right() + padding;
        }
        if let Some(color) = self.chevron {
            let bounds = painting.square(row, left, chevron_side);
            painting.icon("icons/chevron-right.svg", bounds, color);
        }

        let mut left = cell.right();
        for (width, line) in self.columns {
            let width = painting.snapped(px(width));
            let cell = Bounds::new(point(left, row.top()), size(width, row.size.height));
            left = cell.right();
            if let Some(line) = line {
                painting.crop(cell);
                let left = point(cell.left() + padding, cell.top());
                let right = point(cell.right() - padding, cell.bottom());
                painting.text(line, Bounds::from_corners(left, right));
            }
        }
    }
}
