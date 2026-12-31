//! The icon and the lines of a card, painted as one element at the measures of
//! `style::cards`.
use super::cloud_status::{StatusGlyph, ICON_SIZE as STATUS_SIZE};
use super::label_area::LabelArea;
use super::presentation::SELECTION_CHECKBOX_TARGET_SIZE;
use crate::components::icons::FileGlyph;
use crate::elements::painted::{Line, Painting};
use crate::style::{
    CardSpec, CARD_DETAIL_HEIGHT, CARD_NAME_HEIGHT, GRID_CARD_GAP, GRID_CARD_PADDING_X,
    GRID_CARD_PADDING_Y, TILE_PADDING_X,
};
use gpui::*;

pub(super) const CHEVRON_SIZE: Rems = rems(0.75);
/// Space between the parts of a tile, and between those of its detail line.
pub(super) const TILE_GAP: Rems = rems(0.625);
const TILE_DETAIL_GAP: Rems = rems(0.25);
const TILE_STATUS_GAP: Rems = rems(0.375);

/// A grid card's icon above its name and its type. None is what something else shows: a
/// thumbnail, the field of a name being changed or the overlay of a long name.
pub(super) struct GridFace {
    pub(super) spec: CardSpec,
    pub(super) icon: Option<FileGlyph>,
    pub(super) chevron: Option<Hsla>,
    pub(super) name: Option<Line>,
    /// Whether a click on the name's line, drawn here or in the overlay, is on the name.
    pub(super) named: bool,
    pub(super) kind: Option<Line>,
}

impl GridFace {
    pub(super) fn place(self, card: Bounds<Pixels>, area: &LabelArea, painting: &mut Painting) {
        let left = card.left() + painting.rems(GRID_CARD_PADDING_X);
        let width = card.size.width - painting.rems(GRID_CARD_PADDING_X) * 2.0;
        let gap = painting.rems(GRID_CARD_GAP);
        let mut top = card.top() + painting.rems(GRID_CARD_PADDING_Y);
        let mut line = |height: Rems| {
            let height = painting.rems(height);
            let bounds = Bounds::new(point(left, top), size(width, height));
            top = bounds.bottom() + gap;
            bounds
        };
        let media = line(self.spec.media);
        let name = line(CARD_NAME_HEIGHT);
        let kind = line(CARD_DETAIL_HEIGHT);

        let mut dragged = Bounds::default();
        if let Some(glyph) = self.icon {
            let side = painting.rems(self.spec.icon);
            let left = painting.centered(left, width, side);
            dragged = painting.square(media, left, side);
            glyph.place(dragged, painting);
        }
        if let Some(color) = self.chevron {
            let side = painting.rems(CHEVRON_SIZE);
            let bounds = painting.square(media, media.right() - side, side);
            painting.icon("icons/chevron-right.svg", bounds, color);
        }
        for (text, bounds) in [(self.name, name), (self.kind, kind)] {
            if let Some(text) = text {
                painting.crop(bounds);
                painting.text(text.align(TextAlign::Center), bounds);
            }
        }
        area.set(dragged, if self.named { name } else { Bounds::default() });
    }
}

/// What a tile's detail line starts with, before the date.
pub(super) enum TileLead {
    Size(Line),
    /// The dots of a size being measured, drawn by another element.
    Dots(Rems),
}

/// A tile's icon beside its three lines.
pub(super) struct TileFace {
    pub(super) spec: CardSpec,
    /// Whether the tile starts with the selection checkbox, an element of its own.
    pub(super) checkbox: bool,
    pub(super) icon: Option<FileGlyph>,
    pub(super) chevron: Option<Hsla>,
    pub(super) name: Option<Line>,
    pub(super) status: Option<StatusGlyph>,
    pub(super) lead: Option<TileLead>,
    /// The point between a size and the date.
    pub(super) point: Line,
    pub(super) detail: Line,
    pub(super) kind: Line,
}

impl TileFace {
    pub(super) fn place(self, card: Bounds<Pixels>, area: &LabelArea, painting: &mut Painting) {
        let gap = painting.rems(TILE_GAP);
        let mut left = card.left() + painting.rems(TILE_PADDING_X);
        if self.checkbox {
            left += painting.rems(SELECTION_CHECKBOX_TARGET_SIZE) + gap;
        }
        let media_side = painting.rems(self.spec.media);
        let media = painting.square(card, left, media_side);
        let mut dragged = Bounds::default();
        if let Some(glyph) = self.icon {
            let side = painting.rems(self.spec.icon);
            let left = painting.centered(media.left(), media_side, side);
            // In the middle of the card, as its area: two halves of a pixel would add up.
            dragged = painting.square(card, left, side);
            glyph.place(dragged, painting);
        }

        let left = media.right() + gap;
        let mut right = card.right() - painting.rems(TILE_PADDING_X);
        if let Some(color) = self.chevron {
            let side = painting.rems(CHEVRON_SIZE);
            let bounds = painting.square(card, right - side, side);
            painting.icon("icons/chevron-right.svg", bounds, color);
            right = bounds.left() - gap;
        }

        let name_height = painting.rems(CARD_NAME_HEIGHT);
        let detail_height = painting.rems(CARD_DETAIL_HEIGHT);
        let lines = name_height + detail_height * 2.0;
        let mut top = painting.centered(card.top(), card.size.height, lines);
        let mut line = |height: Pixels| {
            let bounds = Bounds::from_corners(point(left, top), point(right, top + height));
            top = bounds.bottom();
            bounds
        };
        let (name, detail, kind) = (line(name_height), line(detail_height), line(detail_height));

        let mut room = name;
        let status = self
            .status
            .map(|status| (status, painting.rems(STATUS_SIZE)));
        let status_gap = painting.rems(TILE_STATUS_GAP);
        if let Some((_, side)) = status {
            room.size.width -= status_gap + side;
        }
        painting.crop(name);
        let label = self
            .name
            .map(|line| painting.text(line, room))
            .unwrap_or_default();
        if let Some((status, side)) = status {
            let bounds = painting.square(name, label.right() + status_gap, side);
            status.place(bounds, painting);
        }
        area.set(dragged, label);

        painting.crop(detail);
        let gap = painting.rems(TILE_DETAIL_GAP);
        let mut room = detail;
        let mut past = |right: Pixels| {
            room = Bounds::from_corners(point(right + gap, detail.top()), detail.bottom_right());
            room
        };
        let room = match self.lead {
            None => detail,
            Some(lead) => {
                let end = match lead {
                    TileLead::Size(size) => painting.text(size, detail).right(),
                    TileLead::Dots(width) => detail.left() + painting.rems(width),
                };
                let point = painting.text(self.point, past(end));
                past(point.right())
            }
        };
        painting.text(self.detail, room);
        painting.crop(kind);
        painting.text(self.kind, kind);
    }
}
