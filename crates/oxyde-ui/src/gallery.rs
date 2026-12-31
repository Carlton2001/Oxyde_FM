//! The gallery, an option of the grid: columns of one width, where each picture keeps its
//! proportions and fills its card. Entries without a picture keep the grid's card.
//! Every measure (rendering, scrolling, the keyboard, rectangle selection) comes from here.
use crate::date_groups::DisplayRow;
use crate::scale::{logical, rem_pixels};
use crate::style::{CardLayout, GridSize, CARD_MARGIN};
use gpui::{rems, Rems};
use oxyde_platform_api::models::FileEntry;
use std::sync::Arc;

pub(crate) mod measuring;
pub(crate) mod shapes;
use shapes::Shape;

/// What a layout is made for: the same frame over the same rows gives the same layout.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Frame {
    /// Width of the pane.
    pub(crate) width: f32,
    size: GridSize,
    scrollbar: f32,
    /// One rem, in pixels.
    scale: f32,
    /// Revision of the known shapes.
    shapes: u64,
}

impl Frame {
    pub(crate) fn current(width: f32) -> Self {
        Self {
            width,
            size: crate::style::grid_size(),
            scrollbar: crate::components::scrollbar::track_width(),
            scale: rem_pixels(rems(1.0)).as_f32(),
            shapes: shapes::revision(),
        }
    }

    /// Narrowest column: as many as fit, then they share the width.
    fn min_column(&self) -> Rems {
        match self.size {
            GridSize::Small => rems(8.0),
            GridSize::Medium => rems(12.0),
            GridSize::Large => rems(18.0),
        }
    }
}

/// Where a card stands, its margin included, from the top left of the content.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Place {
    /// The entry, in the pane's filtered files.
    pub(crate) index: usize,
    pub(crate) column: usize,
    pub(crate) top: f32,
    pub(crate) height: f32,
    /// Filled by its picture; the grid's card otherwise.
    pub(crate) picture: bool,
    group: usize,
}

impl Place {
    fn bottom(&self) -> f32 {
        self.top + self.height
    }
    fn middle(&self) -> f32 {
        self.top + self.height / 2.0
    }
}

pub(crate) struct Gallery {
    pub(crate) frame: Frame,
    pub(crate) rows: Arc<Vec<DisplayRow>>,
    pub(crate) column_width: f32,
    /// In display order, their tops never going back up.
    pub(crate) places: Vec<Place>,
    /// The rows that head groups, with their tops.
    pub(crate) headers: Vec<(usize, f32)>,
    pub(crate) height: f32,
    tallest: f32,
    /// The place of each entry, `NOWHERE` in a folded group.
    by_file: Vec<u32>,
}

const NOWHERE: u32 = u32::MAX;

impl Gallery {
    pub(crate) fn of_files(rows: Arc<Vec<DisplayRow>>, files: &[FileEntry], frame: Frame) -> Self {
        Self::lay_out(rows, files.len(), frame, |index| {
            shapes::shape(&files[index])
        })
    }

    /// Each card goes to the shortest column, the leftmost of equal ones; a group starts
    /// below the longest column of the one before it.
    fn lay_out(
        rows: Arc<Vec<DisplayRow>>,
        files: usize,
        frame: Frame,
        shape: impl Fn(usize) -> Shape,
    ) -> Self {
        let min_column = rem_pixels(frame.min_column()).as_f32();
        let content = (frame.width - logical(8.0) - frame.scrollbar).max(min_column);
        let columns = (content / min_column).floor().max(1.0) as usize;
        let column_width = content / columns as f32;
        let margins = 2.0 * rem_pixels(CARD_MARGIN).as_f32();
        let card = CardLayout::Grid(frame.size).row_height();
        let mut bottoms = vec![0.0f32; columns];
        let mut places = Vec::new();
        let mut headers = Vec::new();
        let mut by_file = vec![NOWHERE; files];
        let mut tallest = 0.0f32;
        for (row, content) in rows.iter().enumerate() {
            match content {
                DisplayRow::Header(..) => {
                    let top = longest(&bottoms);
                    headers.push((row, top));
                    bottoms.fill(top + crate::style::row_height());
                }
                DisplayRow::Files(indices) => {
                    for &index in indices {
                        let shortest = bottoms.iter().copied().fold(f32::INFINITY, f32::min);
                        // Sums of the same heights may differ by a rounding.
                        let column = bottoms
                            .iter()
                            .position(|bottom| *bottom <= shortest + 0.01)
                            .unwrap_or(0);
                        let (height, picture) = match shape(index) {
                            Shape::Picture(ratio) => {
                                ((column_width - margins) / ratio + margins, true)
                            }
                            Shape::Card => (card, false),
                        };
                        by_file[index] = places.len() as u32;
                        places.push(Place {
                            index,
                            column,
                            // Not the column's own bottom: the tops then stay in order.
                            top: shortest.max(bottoms[column]),
                            height,
                            picture,
                            group: headers.len(),
                        });
                        bottoms[column] += height;
                        tallest = tallest.max(height);
                    }
                }
            }
        }
        Self {
            frame,
            rows,
            column_width,
            places,
            headers,
            height: longest(&bottoms),
            tallest,
            by_file,
        }
    }

    /// The place of an entry, unless its group is folded.
    pub(crate) fn place(&self, index: usize) -> Option<&Place> {
        self.places.get(self.position(index)?)
    }

    fn position(&self, index: usize) -> Option<usize> {
        self.by_file
            .get(index)
            .filter(|place| **place != NOWHERE)
            .map(|place| *place as usize)
    }

    /// The cards between two heights, in display order.
    pub(crate) fn between(&self, top: f32, bottom: f32) -> impl Iterator<Item = &Place> {
        let start = self
            .places
            .partition_point(|place| place.top < top - self.tallest);
        let end = self.places.partition_point(|place| place.top < bottom);
        self.places[start..end.max(start)]
            .iter()
            .filter(move |place| place.bottom() > top)
    }

    /// Where the display order stands at a height.
    pub(crate) fn position_at(&self, top: f32) -> usize {
        self.between(top, f32::INFINITY)
            .next()
            .and_then(|place| self.position(place.index))
            .unwrap_or(self.places.len())
    }

    /// The left edge of a card's slot.
    pub(crate) fn left(&self, place: &Place) -> f32 {
        place.column as f32 * self.column_width
    }

    /// The entries whose painted card meets a rectangle, in display order.
    pub(crate) fn meeting(&self, left: f32, right: f32, top: f32, bottom: f32) -> Vec<usize> {
        let margin = rem_pixels(CARD_MARGIN).as_f32();
        self.between(top, bottom)
            .filter(|place| {
                let from = self.left(place) + margin;
                place.top + margin < bottom
                    && place.bottom() - margin > top
                    && from < right
                    && from + self.column_width - 2.0 * margin > left
            })
            .map(|place| place.index)
            .collect()
    }

    /// The entry a key of the keyboard leads to from `current`: up and down stay in the
    /// column, left and right go to the card beside.
    pub(crate) fn step(&self, current: Option<usize>, key: &str, viewport: f32) -> Option<usize> {
        let first = self.places.first()?;
        match key {
            "home" => return Some(first.index),
            "end" => return self.places.last().map(|place| place.index),
            _ => {}
        }
        let Some(position) = current.and_then(|index| self.position(index)) else {
            return Some(first.index);
        };
        let place = &self.places[position];
        let found = match key {
            "up" => self.next_in_column(position, false),
            "down" => self.next_in_column(position, true),
            "left" => place
                .column
                .checked_sub(1)
                .and_then(|column| self.beside(position, column)),
            "right" => self.beside(position, place.column + 1),
            "pageup" | "pagedown" => self.page(position, key == "pagedown", viewport),
            _ => None,
        };
        Some(found.unwrap_or(place).index)
    }

    /// The card above or below, past the header of a group too.
    fn next_in_column(&self, position: usize, down: bool) -> Option<&Place> {
        let from = self.places[position];
        let mut others: Box<dyn Iterator<Item = &Place>> = if down {
            Box::new(self.places[position + 1..].iter())
        } else {
            Box::new(self.places[..position].iter().rev())
        };
        let mut nearest: Option<&Place> = None;
        others
            .find_map(|place| {
                if let Some(nearest) = nearest.filter(|nearest| nearest.group != place.group) {
                    return Some(nearest);
                }
                if place.column == from.column {
                    return Some(place);
                }
                // A group with fewer cards than columns: the one closest to this column.
                let closer = nearest.is_none_or(|nearest| {
                    nearest.column.abs_diff(from.column) > place.column.abs_diff(from.column)
                });
                if place.group != from.group && closer {
                    nearest = Some(place);
                }
                None
            })
            .or(nearest)
    }

    /// The card of `column` level with the middle of the one at `position`, in its group.
    fn beside(&self, position: usize, column: usize) -> Option<&Place> {
        let from = self.places[position];
        let distance = |place: &Place| (place.middle() - from.middle()).abs();
        let level = |place: &&Place| place.column == column && place.group == from.group;
        // Tops are in order: past the card, the first of the column is the closest.
        let after = self.places[position..].iter().find(level);
        let before = self.places[..position]
            .iter()
            .rev()
            .filter(level)
            .take_while(|place| place.bottom() > from.top - self.tallest);
        before
            .chain(after)
            .min_by(|a, b| distance(a).total_cmp(&distance(b)))
    }

    /// One screen further in the column, less a little kept in view.
    fn page(&self, position: usize, down: bool, viewport: f32) -> Option<&Place> {
        let from = self.places[position];
        let distance = (viewport * 0.9).max(1.0);
        let target = if down {
            from.top + distance
        } else {
            from.top - distance
        };
        let ahead = |place: &&Place| {
            place.column == from.column
                && if down {
                    place.top > from.top
                } else {
                    place.top < from.top
                }
        };
        self.places
            .iter()
            .filter(ahead)
            .min_by(|a, b| (a.top - target).abs().total_cmp(&(b.top - target).abs()))
            .or_else(|| self.next_in_column(position, down))
    }
}

fn longest(bottoms: &[f32]) -> f32 {
    bottoms.iter().copied().fold(0.0, f32::max)
}

#[cfg(test)]
#[path = "gallery/tests/layout.rs"]
mod tests;
